//! Owner: BL2_MMO fork. Touch and untouch for the local player's pawn (AI-assisted, Claude Code). **A host stand-in,
//! UNVERIFIED in game.**
//!
//! **Why.** The engine raises an actor's `Touch` and `UnTouch` events when collision primitives start and stop
//! overlapping, and keeps each actor's `Touching` list. The port has no collision hash, so nothing was ever touched:
//! the interactive objects' touch behaviors (a level exit's travel among them) never ran. The mission slice already
//! reports one waypoint's touch the same way (`ow_mission::bridge`, "the host reports the overlap").
//!
//! **What, after each world step:** the player's pawn's cylinder (its `CylinderComponent`'s `CollisionRadius` and
//! `CollisionHeight` at its `Location`) against every live actor that collides with actors (`bCollideActors` set)
//! and has a non-blocking cylinder: its `CylinderComponent`, else its `CollisionComponent`, else the first of its
//! `Components`, exactly an `Engine.CylinderComponent` with `CollideActors` set and `BlockActors` clear, at the actor's `Location` plus the
//! component's `Translation` (an interactive object's trigger cylinder is sized from its definition's `TriggerRadius`
//! and `TriggerHeight`). Two cylinders overlap when the horizontal distance of their centres
//! is below the sum of their radii and the vertical distance below the sum of their half heights (UE3's
//! cylinder-cylinder test). A pair that starts overlapping is added to both actors' `Touching` and gets `Touch` on the
//! other actor (`Other`, `OtherComp`, `HitLocation` the other's location, `HitNormal` up), then on the pawn; a pair that
//! stops gets `UnTouch` both ways and leaves both lists. An event's error is counted by class and the step goes on.
//! Volumes (brushes) are not tested.
//!
//! **Volumes:** an actor that collides with actors and blocks none whose `CollisionComponent` is a
//! `BrushComponent` (a trigger volume; the level-travel stations' `TouchVolumes` are such volumes) is touched when the
//! pawn's centre is inside one of its brush's convex hulls (`ow_assets::collision::read_brush_aggregate` on the brush
//! component's export, the reader the blocking volumes' collision uses), each face pushed out by the pawn's radius.
//! The hulls are placed at the volume's `Location`, with no rotation or scale (a volume with a non-zero `Rotation` or a
//! scale other than 1 is skipped).
//!
//! **Use** (the window's E key, [`request_use`]): the nearest touched actor that implements `WillowGame.IUsable`
//! becomes the controller's `CurrentUsableObject` (the engine picks it natively each tick by a rule not read), then the
//! game's own `WillowPlayerController.Use` runs (`ServerUse`, `PerformedUseAction`, `UseObject`, the object's
//! `OnUsedBy` behaviors). Nothing touched that is usable: nothing.
//!
//! Also `TravelStation.TouchDenied(Other)` (a stand-in: only a pawn a local player controls is let through), and
//! `Actor.IsOverlapping(Other)`: whether the two are a touching pair this step keeps, else whether two cylinders
//! of theirs overlap by the same test.

use ow_core::{DetMap, DetSet};
use ow_object::ids::{ObjRef, PropAddr};
use ow_object::value::Value;
use ow_vm::api::Vm;
use ow_vm::error::VmError;

/// The actors the player's pawn touches, and what happened, by kind (a VM service).
#[derive(Debug, Default)]
pub struct Touches {
    pub pawn: Option<ObjRef>,
    pub touching: DetSet<ObjRef>,
    pub counts: DetMap<String, u64>,
    /// Each non-blocking volume's face planes in the world (outward normal, offset), read once; `None` for a volume
    /// whose brush does not read.
    pub volumes: DetMap<ObjRef, Option<Vec<([f64; 3], f64)>>>,
    /// Steps taken (for the headless use input).
    pub steps: u64,
}

impl Touches {
    pub fn lines(&self) -> Vec<String> {
        self.counts.iter().map(|(k, n)| format!("touch (host stand-in) {k} x{n}")).collect()
    }
}

pub fn register(vm: &mut Vm) -> Result<(), VmError> {
    if vm.service::<Touches>().is_none() {
        vm.add_service(Touches::default())?;
    }
    if vm.service::<ow_behavior::kernel::ScriptBehaviors>().is_none() {
        vm.add_service(ow_behavior::kernel::ScriptBehaviors::default())?;
    }
    if vm.service::<ow_behavior::kernel::natives::DefinitionEvents>().is_none() {
        vm.add_service(ow_behavior::kernel::natives::DefinitionEvents::default())?;
    }
    // TravelStation.TouchDenied(Other) (no record): a stand-in that denies every toucher but a pawn a player controls.
    // The station's own conditions (its active state, its definition's MissionDependencies) are not read. UNVERIFIED.
    ow_combat::hit::bind_fn(vm, "WillowGame.TravelStation.TouchDenied", |c| {
        let Value::Object(Some(other)) = c.arg(0)?.clone() else { return Ok(Value::Bool(true)) };
        let controller = match read(c.vm, other, "Controller") {
            Some(Value::Object(Some(pc))) => Some(pc),
            _ => None,
        };
        let players: Vec<ObjRef> = c
            .vm
            .service::<ow_world::actors::Actors>()
            .and_then(|a| a.try_borrow().ok().map(|a| a.local_players().to_vec()))
            .unwrap_or_default();
        Ok(Value::Bool(!controller.is_some_and(|pc| players.contains(&pc))))
    })?;
    // WillowPlayerController.DoesObjectCostToUse(UsableObject, UsabilityType, out CurrencyType, out CostsAmount) and
    // CanAffordToUseUsableObject(UsedObject, UsabilityType) (no record): an interactive object's `bCostsToUse`,
    // `CostsToUseType` and `CostsToUseAmount` at the usability type's index (the fields beside the natives, by name).
    // An object that costs nothing can be afforded; one that costs stays `NotYet` (the currency check is not read).
    // Any other object costs nothing. UNVERIFIED.
    ow_combat::hit::bind_fn(vm, "WillowGame.WillowPlayerController.DoesObjectCostToUse", |c| {
        let target = object_arg(c.arg(0)?);
        let usability = byte_arg(c.arg(1)?);
        let Some((cost_type, amount)) = target.and_then(|t| object_cost(c.vm, t, usability)) else {
            return Ok(Value::Bool(false));
        };
        if c.arg_count() > 2 {
            c.set_out(2, cost_type)?;
        }
        if c.arg_count() > 3 {
            c.set_out(3, amount)?;
        }
        Ok(Value::Bool(true))
    })?;
    ow_combat::hit::bind_fn(vm, "WillowGame.WillowPlayerController.CanAffordToUseUsableObject", |c| {
        let target = object_arg(c.arg(0)?);
        let usability = byte_arg(c.arg(1)?);
        match target.and_then(|t| object_cost(c.vm, t, usability)) {
            None => Ok(Value::Bool(true)),
            Some(_) => Err(ow_core::NotYet::not_read(
                "WillowPlayerController.CanAffordToUseUsableObject: an object that costs (the currency check)",
                "docs/fork/FORK_NOTES.md",
            )
            .into()),
        }
    })?;
    // WillowInteractiveObject.IsComponentUsable(Component, UsabilityType) (no record): the object's instance-data entry
    // that holds the component, its `ComponentData.bIsUsable` (primary) or `bIsSecondaryUsable` (secondary); false for
    // no component or none held (the object-level `bCanBeUsed` covers that use). UNVERIFIED.
    // BL2_MMO fork (decision 2026-12-18-11): `WillowAIPawn.IsComponentUsable` is the same rule over the pawn's own
    // instance data (read in the executable: the same search and flag bits), bound by the same body. It was unbound,
    // so talking to an NPC stopped in `UseObject`.
    for class in ["WillowGame.WillowInteractiveObject", "WillowGame.WillowAIPawn"] {
    ow_combat::hit::bind_fn(vm, &format!("{class}.IsComponentUsable"), |c| {
        let Some(me) = c.this else { return Ok(Value::Bool(false)) };
        let Some(component) = object_arg(c.arg(0)?) else { return Ok(Value::Bool(false)) };
        let flag_name = if byte_arg(c.arg(1)?) == 1 { "bIsSecondaryUsable" } else { "bIsUsable" };
        // The object's instance data (`InstanceState` on an interactive object, `InstanceDataState` on a pawn).
        let Some(state) = read(c.vm, me, "InstanceState").or_else(|| read(c.vm, me, "InstanceDataState")) else {
            return Ok(Value::Bool(false));
        };
        let field = |v: &Value, n: &str| -> Option<Value> {
            let Value::Struct(sv) = v else { return None };
            let layout = c.vm.space.classes.struct_layout(sv.ty)?;
            let (i, _) = layout.fields().find(|(_, d)| c.vm.space.names.text(d.name).eq_ignore_ascii_case(n))?;
            sv.fields.get(i as usize).cloned()
        };
        let Some(Value::Array(data)) = field(&state, "Data") else { return Ok(Value::Bool(false)) };
        for e in data.iter() {
            let Some(cd) = field(e, "ComponentData") else { continue };
            if field(&cd, "Component") == Some(Value::Object(Some(component))) {
                return Ok(Value::Bool(matches!(field(&cd, flag_name), Some(Value::Bool(true)))));
            }
        }
        Ok(Value::Bool(false))
    })?;
    }
    // WillowInteractiveObject.SetUsabilityForComponent(bUsable, Component, UsabilityType) (no record): the writing side
    // of IsComponentUsable above: the instance-data entry that holds the component gets `ComponentData.bIsUsable`
    // (primary) or `bIsSecondaryUsable` (secondary) := bUsable. No entry holding it: nothing. UNVERIFIED.
    ow_combat::hit::bind_fn(vm, "WillowGame.WillowInteractiveObject.SetUsabilityForComponent", |c| {
        let Some(me) = c.this else { return Ok(Value::None) };
        let usable = matches!(c.arg(0)?, Value::Bool(true));
        let Some(component) = object_arg(c.arg(1)?) else { return Ok(Value::None) };
        let flag_name = if byte_arg(c.arg(2)?) == 1 { "bIsSecondaryUsable" } else { "bIsUsable" };
        edit_instance_data(c.vm, me, |vm, entry| {
            let Some(cd) = struct_field(vm, entry, "ComponentData") else { return false };
            if struct_field(vm, &cd, "Component") != Some(Value::Object(Some(component))) {
                return false;
            }
            let mut cd = cd;
            set_struct_field(vm, &mut cd, flag_name, Value::Bool(usable)) && set_struct_field(vm, entry, "ComponentData", cd)
        })?;
        Ok(Value::None)
    })?;
    // WillowInteractiveObject.ChangeInstanceDataSwitch(Switch, NewValue) (no record; decision 2026-12-05-68): the first
    // instance-data entry named `Switch` gets `Int` := NewValue, the field the body composition's switch test reads
    // (decision 58's walk). The body composition is not rebuilt (the host draws the placements loaded with the map),
    // and replication is not modelled. No entry of that name: nothing. UNVERIFIED.
    for (path, state) in [
        ("WillowGame.WillowInteractiveObject.ChangeInstanceDataSwitch", "InstanceState"),
        // The pawn's own key, on its `InstanceDataState` (decision 2026-12-06-02).
        ("WillowGame.WillowPawn.ChangeInstanceDataSwitch", "InstanceDataState"),
    ] {
    ow_combat::hit::bind_fn(vm, path, move |c| {
        let Some(me) = c.this else { return Ok(Value::None) };
        let Value::Name(want) = c.arg(0)?.clone() else { return Ok(Value::None) };
        let value = i32::try_from(byte_arg(c.arg(1)?)).unwrap_or(0);
        edit_instance_data_in(c.vm, me, state, |vm, entry| {
            if struct_field(vm, entry, "Name") != Some(Value::Name(want)) {
                return false;
            }
            set_struct_field(vm, entry, "Int", Value::Int(value))
        })?;
        Ok(Value::None)
    })?;
    }
    // WillowInteractiveObject.SetInteractionIcon(Icon, UsedType) (no record; decision 2026-12-05-68): the object's
    // `InteractionIconOverride` entry for the use type (primary 0, secondary 1) := Icon, when the field is an array or
    // a static array of objects. The host's use prompt does not show icons yet. UNVERIFIED.
    for path in ["WillowGame.WillowInteractiveObject.SetInteractionIcon", "WillowGame.WillowAIPawn.SetInteractionIcon"] {
        ow_combat::hit::bind_fn(vm, path, set_interaction_icon)?;
    }
    // WillowAIPawn.SetUsable(bUsable, Component, UsabilityType) (no record; decision 2026-12-05-68): the pawn's
    // instance-data entry holding the component (`InstanceDataState.Data`) gets `ComponentData.bIsUsable` (primary) or
    // `bIsSecondaryUsable` := bUsable, as `SetUsabilityForComponent` does on interactive objects. With no component, or
    // no entry holding it, nothing (the pawn-level usability is not read). UNVERIFIED.
    ow_combat::hit::bind_fn(vm, "WillowGame.WillowAIPawn.SetUsable", |c| {
        let Some(me) = c.this else { return Ok(Value::None) };
        let usable = matches!(c.arg(0)?, Value::Bool(true));
        let Some(component) = object_arg(c.arg(1)?) else { return Ok(Value::None) };
        let flag_name = if byte_arg(c.arg(2)?) == 1 { "bIsSecondaryUsable" } else { "bIsUsable" };
        edit_instance_data_in(c.vm, me, "InstanceDataState", |vm, entry| {
            let Some(cd) = struct_field(vm, entry, "ComponentData") else { return false };
            if struct_field(vm, &cd, "Component") != Some(Value::Object(Some(component))) {
                return false;
            }
            let mut cd = cd;
            set_struct_field(vm, &mut cd, flag_name, Value::Bool(usable)) && set_struct_field(vm, entry, "ComponentData", cd)
        })?;
        Ok(Value::None)
    })?;
    // WorldSoundManager.StaticRegisterEventSource(...) (no record; decision 2026-12-05-68): nothing. The host has no
    // audio yet, so there is no sound manager to register an ambient source with; the answer is None and the sound is
    // not played. UNVERIFIED.
    ow_combat::hit::bind_fn(vm, "Engine.WorldSoundManager.StaticRegisterEventSource", |_| Ok(Value::Object(None)))?;
    // `WorldSoundManager.StaticPlayWorldAkEvent` (decision 2026-12-06-02): nothing plays (no host audio); the answer
    // is None.
    ow_combat::hit::bind_fn(vm, "Engine.WorldSoundManager.StaticPlayWorldAkEvent", |_| Ok(Value::Object(None)))?;
    // WillowPlayerController.PayForUsedObject(UsedObject, UsabilityType) (no record): nothing for an object that costs
    // nothing; one that costs stays `NotYet` (the currency debit is not read). UNVERIFIED.
    ow_combat::hit::bind_fn(vm, "WillowGame.WillowPlayerController.PayForUsedObject", |c| {
        let target = object_arg(c.arg(0)?);
        let usability = byte_arg(c.arg(1)?);
        match target.and_then(|t| object_cost(c.vm, t, usability)) {
            None => Ok(Value::None),
            Some(_) => Err(ow_core::NotYet::not_read(
                "WillowPlayerController.PayForUsedObject: an object that costs (the currency debit)",
                "docs/fork/FORK_NOTES.md",
            )
            .into()),
        }
    })?;
    // WillowGameInfo.TravelCountdownInProcess() (no record): the co-op countdown before a level change; nothing in this
    // host starts one, so none is running: false. UNVERIFIED.
    ow_combat::hit::bind_fn(vm, "WillowGame.WillowGameInfo.TravelCountdownInProcess", |_| Ok(Value::Bool(false)))?;
    ow_combat::hit::bind_fn(vm, "Engine.Actor.IsOverlapping", |c| {
        let Some(me) = c.this else { return Ok(Value::Bool(false)) };
        let Value::Object(Some(other)) = c.arg(0)?.clone() else { return Ok(Value::Bool(false)) };
        if let Some(t) = c.vm.service::<Touches>() {
            let t = t.borrow();
            if (t.pawn == Some(me) && t.touching.contains(&other)) || (t.pawn == Some(other) && t.touching.contains(&me)) {
                return Ok(Value::Bool(true));
            }
        }
        Ok(Value::Bool(match (cylinder(c.vm, me, true), cylinder(c.vm, other, true)) {
            (Some(a), Some(b)) => overlap(a, b),
            _ => false,
        }))
    })
}

fn read(vm: &Vm, o: ObjRef, name: &str) -> Option<Value> {
    let class = vm.space.heap.get(o).ok()?.class;
    let p = vm.space.prop(class, name)?;
    vm.space.read(o, PropAddr::scalar(p)).ok().cloned()
}

fn flag(vm: &Vm, o: ObjRef, name: &str) -> bool {
    matches!(read(vm, o, name), Some(Value::Bool(true)))
}

fn float(vm: &Vm, o: ObjRef, name: &str) -> Option<f32> {
    match read(vm, o, name)? {
        Value::Float(f) => Some(f),
        _ => None,
    }
}

fn vector(vm: &Vm, v: &Value) -> Option<[f32; 3]> {
    let Value::Struct(s) = v else { return None };
    let layout = vm.space.classes.struct_layout(s.ty)?;
    let mut out = [0.0; 3];
    for (k, n) in ["X", "Y", "Z"].iter().enumerate() {
        let (i, _) = layout.fields().find(|(_, d)| vm.space.names.text(d.name).eq_ignore_ascii_case(n))?;
        out[k] = match s.fields.get(i as usize)? {
            Value::Float(f) => *f,
            _ => return None,
        };
    }
    Some(out)
}

fn make_vector(vm: &Vm, at: [f32; 3]) -> Value {
    match vm.space.classes.struct_by_path("Core.Object.Vector") {
        Some(ty) => Value::structure(ty, at.iter().map(|f| Value::Float(*f)).collect()),
        None => Value::None,
    }
}

/// The actor's cylinder: centre, radius, half height and the component, when its collision component is exactly a
/// cylinder with `CollideActors` set (`pawn`: the pawn's `CylinderComponent` field is asked first).
fn cylinder(vm: &Vm, o: ObjRef, pawn: bool) -> Option<([f32; 3], f32, f32, ObjRef)> {
    cylinder_of(vm, o, pawn, vm.space.classes.by_path("Engine.CylinderComponent"))
}

/// [`cylinder`] with `Engine.CylinderComponent` already looked up (BL2_MMO fork: once per step, not per actor).
fn cylinder_of(
    vm: &Vm,
    o: ObjRef,
    pawn: bool,
    cylinder_class: Option<ow_object::ids::ClassId>,
) -> Option<([f32; 3], f32, f32, ObjRef)> {
    let usable = |c: ObjRef| {
        vm.space.heap.get(c).ok().map(|x| x.class) == cylinder_class
            && flag(vm, c, "CollideActors")
            && (pawn || !flag(vm, c, "BlockActors"))
    };
    let named = ["CylinderComponent", "CollisionComponent"].iter().find_map(|n| match read(vm, o, n) {
        Some(Value::Object(Some(c))) if usable(c) => Some(c),
        _ => None,
    });
    // A touched actor's trigger cylinder may sit in its `Components` alone (the level-travel stations' does).
    let component = match named {
        Some(c) => c,
        None if !pawn => match read(vm, o, "Components") {
            Some(Value::Array(items)) => items.iter().find_map(|v| match v {
                Value::Object(Some(c)) if usable(*c) => Some(*c),
                _ => None,
            })?,
            _ => return None,
        },
        None => return None,
    };
    let mut at = vector(vm, &read(vm, o, "Location")?)?;
    if let Some(t) = read(vm, component, "Translation").and_then(|v| vector(vm, &v)) {
        for k in 0..3 {
            at[k] += t[k];
        }
    }
    Some((at, float(vm, component, "CollisionRadius")?, float(vm, component, "CollisionHeight")?, component))
}

fn overlap(a: ([f32; 3], f32, f32, ObjRef), b: ([f32; 3], f32, f32, ObjRef)) -> bool {
    let (dx, dy, dz) = (a.0[0] - b.0[0], a.0[1] - b.0[1], a.0[2] - b.0[2]);
    let r = a.1 + b.1;
    dx * dx + dy * dy < r * r && dz.abs() < a.2 + b.2
}

fn list_edit(vm: &mut Vm, o: ObjRef, other: ObjRef, add: bool) -> Result<(), VmError> {
    let class = vm.space.heap.get(o)?.class;
    let Some(p) = vm.space.prop(class, "Touching") else { return Ok(()) };
    let mut items = match vm.space.read(o, PropAddr::scalar(p))? {
        Value::Array(a) => a.as_ref().clone(),
        _ => Vec::new(),
    };
    let v = Value::Object(Some(other));
    let had = items.contains(&v);
    if add && !had {
        items.push(v);
    } else if !add && had {
        items.retain(|x| *x != v);
    } else {
        return Ok(());
    }
    vm.space.write(o, PropAddr::scalar(p), Value::array(items))?;
    Ok(())
}

fn count(vm: &Vm, what: String) {
    if let Some(t) = vm.service::<Touches>()
        && let Ok(mut t) = t.try_borrow_mut()
    {
        *t.counts.entry(what).or_insert(0) += 1;
    }
}

fn event(vm: &mut Vm, o: ObjRef, name: &str, args: Vec<Value>) {
    let class = ow_attr::eval::class_path(&vm.space, o);
    match ow_world::actors::send_event(vm, o, name, args) {
        Ok(_) => count(vm, format!("{name} on {class}")),
        Err(e) => count(vm, format!("{name} on {class} stopped: {}", e.to_string().chars().take(160).collect::<String>())),
    }
}

/// Whether the player touched something usable at the last step (the window's use prompt reads it).
static USABLE_NEARBY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether the player touched something usable at the last touch step (BL2_MMO fork): the use prompt's input.
pub fn usable_nearby() -> bool {
    USABLE_NEARBY.load(std::sync::atomic::Ordering::Relaxed)
}

/// Use requests from the window (the E key) not yet carried out (BL2_MMO fork).
static USE_REQUESTS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Asks for one use of what the player is at (the window's E key).
pub fn request_use() {
    USE_REQUESTS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

/// `OW_TEST_CREDITS=N`, a harness input for test runs only (decision 2026-12-11-08): before the first use, the local
/// player's credits on hand are set to N, so a shop purchase can be tried without a save applied to the world.
/// Logged as a harness input; nothing in play sets it.
fn test_credits(vm: &mut Vm, pc: ObjRef) {
    static DONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let Some(n) = std::env::var("OW_TEST_CREDITS").ok().and_then(|v| v.trim().parse::<i64>().ok()) else { return };
    if DONE.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let info = match read(vm, pc, "PlayerReplicationInfo") {
        Some(Value::Object(Some(i))) => i,
        _ => return,
    };
    match ow_combat::down::set_currency_on_hand(vm, info, 0, n.clamp(0, 99_999_999)) {
        Ok(()) => count(vm, format!("harness input: OW_TEST_CREDITS set the credits on hand to {n}")),
        Err(e) => count(vm, format!("harness input: OW_TEST_CREDITS not applied: {e}")),
    }
}

/// BL2_MMO fork (decision 2026-12-18-10): an interaction proxy that rides on the player's own pawn (its `Base` or
/// `Owner`: the pawn's trade and revive proxies), or one whose `AllowUseEvent(primary)` is false. The player's touch
/// cylinder always overlaps its own proxies; the game does not offer them to their own pawn (the engine's pick is not
/// read; UNVERIFIED stand-in), and an unusable proxy is not a use target.
fn own_proxy(vm: &Vm, a: ObjRef, pawn: ObjRef) -> bool {
    let Some(proxy) = vm.space.classes.by_path("WillowGame.InteractionProxy") else { return false };
    let Ok(class) = vm.space.heap.get(a).map(|x| x.class) else { return false };
    if !vm.space.classes.is_child_of(class, proxy) {
        return false;
    }
    let rides = ["Base", "Owner"].iter().any(|n| matches!(read(vm, a, n), Some(Value::Object(Some(o))) if o == pawn));
    rides || !super::interaction_icon::proxy_allows_use(vm, a, 0)
}

/// The usable object the player has (BL2_MMO fork; a host stand-in for the engine's native pick, not read,
/// UNVERIFIED): the nearest touched actor that implements `WillowGame.IUsable`, else the one looked at (`seen`).
/// The inner value is `(squared distance from at, actor)`, `None` when nothing is usable; the outer `None` when the
/// interface is not loaded. `report` counts the looked-at case.
fn usable_target(vm: &mut Vm, pc: ObjRef, pawn: ObjRef, at: [f32; 3], report: bool) -> Option<Option<(f32, ObjRef)>> {
    let touching: Vec<ObjRef> = vm.service::<Touches>().map(|t| t.borrow().touching.iter().copied().collect()).unwrap_or_default();
    let usable = vm.find_class("WillowGame.IUsable").ok()?;
    let mut best: Option<(f32, ObjRef)> = None;
    for a in touching {
        if a == pawn || ow_world::actors::is_destroyed(&vm.space, a).unwrap_or(true) {
            continue;
        }
        let Ok(class) = vm.space.heap.get(a).map(|x| x.class) else { continue };
        if !vm.implements(class, usable) || own_proxy(vm, a, pawn) {
            continue;
        }
        let Some(p) = read(vm, a, "Location").and_then(|v| vector(vm, &v)) else { continue };
        let d = (p[0] - at[0]).powi(2) + (p[1] - at[1]).powi(2) + (p[2] - at[2]).powi(2);
        if best.is_none_or(|(b, _)| d < b) {
            best = Some((d, a));
        }
    }
    // R12-POPULATION: with nothing usable touched, the usable the player looks at, by `seen`'s stand-in (the nearest
    // IUsable within PlayerInteractionDistance of the eye and in front of the facing; the engine's look-at trace is
    // native and not read, UNVERIFIED). A spawned loot container has no trigger cylinder to touch: its mesh is used.
    if best.is_none()
        && let Ok(target) = seen(vm, pc, pawn, usable)
        && !own_proxy(vm, target, pawn)
    {
        if report {
            count(vm, format!("use: looked-at {} (stand-in)", ow_attr::eval::class_path(&vm.space, target)));
        }
        let d = read(vm, target, "Location")
            .and_then(|v| vector(vm, &v))
            .map_or(0.0, |p| (p[0] - at[0]).powi(2) + (p[1] - at[1]).powi(2) + (p[2] - at[2]).powi(2));
        best = Some((d, target));
    }
    Some(best)
}

/// The use stand-in (module documentation): the nearest touched actor that implements `WillowGame.IUsable` becomes
/// the controller's `CurrentUsableObject`, then the game's `WillowPlayerController.Use` runs on it.
fn perform_use(vm: &mut Vm, pawn: ObjRef, at: [f32; 3]) {
    let Some(pc) = vm.service::<ow_world::actors::Actors>().and_then(|a| a.try_borrow().ok()?.local_players().first().copied())
    else {
        return;
    };
    test_credits(vm, pc);
    let Some(best) = usable_target(vm, pc, pawn, at, true) else {
        count(vm, "use: no IUsable interface".into());
        return;
    };
    // BL2_MMO fork: a pickup the player looks at (`seen`'s stand-in) no farther than the usable chosen above is
    // picked up instead, so the loot lying in an opened chest is taken rather than the chest used again (the game
    // decides this from its native look-at trace, not read: UNVERIFIED). Distances are from the pawn's location.
    if let Some((usable_d, _)) = best
        && let Ok(pickable) = vm.find_class("Engine.IPickupable")
        && let Ok(pickup) = seen(vm, pc, pawn, pickable)
        && let Some(p) = read(vm, pickup, "Location").and_then(|v| vector(vm, &v))
        && (p[0] - at[0]).powi(2) + (p[1] - at[1]).powi(2) + (p[2] - at[2]).powi(2) <= usable_d.max(1.0)
        && pick_up(vm, pc, pawn, at)
    {
        return;
    }
    let Some((_, target)) = best else {
        // R11-INVENTORY: a touched pickup (Engine.IPickupable) is picked up the game's way instead.
        if pick_up(vm, pc, pawn, at) {
            return;
        }
        count(vm, "use: nothing usable touched".into());
        return;
    };
    let class = vm.space.heap.get(pc).map(|x| x.class);
    if let Ok(class) = class
        && let Some(p) = vm.space.prop(class, "CurrentUsableObject")
        && vm.space.write(pc, PropAddr::scalar(p), Value::Interface(Some(target))).is_err()
    {
        let _ = vm.space.write(pc, PropAddr::scalar(p), Value::Object(Some(target)));
    }
    let name = ow_attr::eval::class_path(&vm.space, target);
    match vm.find_function("WillowGame.WillowPlayerController.Use") {
        Ok(f) => match vm.call(f, Some(pc), Vec::new()) {
            Ok(_) => count(vm, format!("use on {name}")),
            Err(e) => count(vm, format!("use on {name} stopped: {}", e.to_string().chars().take(160).collect::<String>())),
        },
        Err(_) => count(vm, "use: no WillowPlayerController.Use".into()),
    }
}

/// R11-INVENTORY (BL2_MMO fork, AI-assisted, Claude Code; decision 2026-12-10, the inventory's gear slots, drop and
/// pick-up). **A host stand-in, UNVERIFIED.** In the game the use key on a pickup goes through the controller's
/// `PickupSomething(bReadyAfterPickup)` (script), which takes `GetCurrentPickupable()`: the touched pickup the
/// pickup's own `Touch` reported (`TouchedPickupable`, after `DroppedPickup.TouchPickupTrace`, which needs the world's
/// collision service the play world does not install), else the one the player looks at, which the engine reports
/// natively through the controller's `SawPickupable` event (the look-at trace is not read). Stand-in: the nearest
/// touched actor that implements `Engine.IPickupable`, else the nearest one within the globals definition's
/// `PlayerInteractionDistance` of the eye and in front of the controller's facing ([`seen`]), is reported through
/// `SawPickupable(Pickup)`, then `PickupSomething(false)` runs (a tap: the script's own rule decides where it goes).
fn pick_up(vm: &mut Vm, pc: ObjRef, pawn: ObjRef, at: [f32; 3]) -> bool {
    let Ok(pickable) = vm.find_class("Engine.IPickupable") else { return false };
    let touching: Vec<ObjRef> = vm.service::<Touches>().map(|t| t.borrow().touching.iter().copied().collect()).unwrap_or_default();
    let mut best: Option<(f32, ObjRef)> = None;
    for a in touching {
        if a == pawn || ow_world::actors::is_destroyed(&vm.space, a).unwrap_or(true) {
            continue;
        }
        let Ok(class) = vm.space.heap.get(a).map(|x| x.class) else { continue };
        if !vm.implements(class, pickable) {
            continue;
        }
        let Some(p) = read(vm, a, "Location").and_then(|v| vector(vm, &v)) else { continue };
        let d = (p[0] - at[0]).powi(2) + (p[1] - at[1]).powi(2) + (p[2] - at[2]).powi(2);
        if best.is_none_or(|(b, _)| d < b) {
            best = Some((d, a));
        }
    }
    // Else the one the player looks at: the engine reports it natively (the look-at trace, not read). Stand-in: the
    // nearest live pickup within the globals definition's `PlayerInteractionDistance` of the pawn's eye
    // (`Location + BaseEyeHeight`), in front of the view (a positive dot with the controller's facing).
    let target = match best {
        Some((_, t)) => t,
        None => match seen(vm, pc, pawn, pickable) {
            Ok(t) => t,
            Err(why) => {
                count(vm, format!("use: no pickup touched or seen ({why})"));
                return false;
            }
        },
    };
    let name = ow_attr::eval::class_path(&vm.space, target);
    match ow_world::actors::send_event(vm, pc, "SawPickupable", vec![Value::Interface(Some(target))]) {
        Ok(_) => count(vm, format!("use: SawPickupable({name}) sent (stand-in for the native look-at report)")),
        Err(e) => {
            count(vm, format!("use: SawPickupable({name}) stopped: {}", e.to_string().chars().take(160).collect::<String>()));
            return true;
        }
    }
    match vm.find_function("WillowGame.WillowPlayerController.PickupSomething") {
        Ok(f) => match {
            // The credits on hand before and after, for the report (a money pickup changes them).
            let info = read(vm, pc, "PlayerReplicationInfo").and_then(|v| match v {
                Value::Object(o) => o,
                _ => None,
            });
            let credits = |vm: &mut Vm| info.and_then(|i| ow_combat::down::currency_on_hand(vm, i, 0).ok());
            let before = credits(vm);
            let r = vm.call(f, Some(pc), vec![Value::Bool(false)]);
            (r, before, credits(vm))
        } {
            (Ok(_), before, after) => count(
                vm,
                match (before, after) {
                    (Some(b), Some(a)) if a != b => format!("use: PickupSomething on {name} (credits {b} -> {a})"),
                    _ => format!("use: PickupSomething on {name}"),
                },
            ),
            (Err(e), ..) => count(vm, format!("use: PickupSomething on {name} stopped: {}", e.to_string().chars().take(200).collect::<String>())),
        },
        Err(_) => count(vm, "use: no WillowPlayerController.PickupSomething".into()),
    }
    true
}

/// R11-INVENTORY: the pickup the player looks at, by the stand-in in [`pick_up`]; Err says why none.
fn seen(vm: &mut Vm, pc: ObjRef, pawn: ObjRef, pickable: ow_object::ids::ClassId) -> Result<ObjRef, String> {
    let reach = (|| {
        let f = vm.find_function("WillowGame.WillowGlobals.GetWillowGlobals").ok()?;
        let Value::Object(Some(globals)) = vm.call(f, None, Vec::new()).ok()?.ret else { return None };
        let g = vm.find_function("WillowGame.WillowGlobals.GetGlobalsDefinition").ok()?;
        let Value::Object(Some(def)) = vm.call(g, Some(globals), Vec::new()).ok()?.ret else { return None };
        match read(vm, def, "PlayerInteractionDistance") {
            Some(Value::Float(d)) if d.is_finite() && d > 0.0 => Some(d),
            _ => None,
        }
    })()
    .ok_or("the globals definition's PlayerInteractionDistance not read")?;
    let at = read(vm, pawn, "Location").and_then(|v| vector(vm, &v)).ok_or("no pawn location")?;
    let eye_z = match read(vm, pawn, "BaseEyeHeight") {
        Some(Value::Float(h)) => h,
        _ => 0.0,
    };
    let eye = [at[0], at[1], at[2] + eye_z];
    let yaw = read(vm, pc, "Rotation").and_then(|r| match r {
        Value::Struct(s) => vm.space.classes.struct_layout(s.ty).and_then(|l| {
            let (i, _) = vm.space.names.find("Yaw").and_then(|id| l.field(id))?;
            match s.fields.get(i as usize) {
                Some(Value::Int(y)) => Some(*y),
                _ => None,
            }
        }),
        _ => None,
    });
    let facing = yaw.map(|y| {
        let a = f64::from(y) * std::f64::consts::PI / 32768.0;
        [a.cos() as f32, a.sin() as f32]
    });
    let actors: Vec<ObjRef> = vm.service::<ow_world::actors::Actors>().and_then(|a| a.try_borrow().ok().map(|a| a.list().to_vec())).unwrap_or_default();
    let mut best: Option<(f32, ObjRef)> = None;
    let mut nearest = f32::INFINITY;
    for a in actors {
        if ow_world::actors::is_destroyed(&vm.space, a).unwrap_or(true) {
            continue;
        }
        let Ok(class) = vm.space.heap.get(a).map(|x| x.class) else { continue };
        if !vm.implements(class, pickable) {
            continue;
        }
        let Some(p) = read(vm, a, "Location").and_then(|v| vector(vm, &v)) else { continue };
        let d = [p[0] - eye[0], p[1] - eye[1], p[2] - eye[2]];
        let dist = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        nearest = nearest.min(dist);
        if dist > reach || facing.is_some_and(|f| f[0] * d[0] + f[1] * d[1] <= 0.0) {
            continue;
        }
        if best.is_none_or(|(b, _)| dist < b) {
            best = Some((dist, a));
        }
    }
    best.map(|(_, a)| a).ok_or_else(|| format!("the nearest pickup is {nearest:.0} uu from the eye; PlayerInteractionDistance {reach:.0}"))
}

/// The step after a world tick (module documentation).
pub fn step(vm: &mut Vm, pawn: Option<ObjRef>) -> Result<(), VmError> {
    let Some(cell) = vm.service::<Touches>() else { return Ok(()) };
    let (old_pawn, old) = {
        let t = cell.borrow();
        (t.pawn, t.touching.clone())
    };
    // A new pawn starts with nothing touched (the old one's pairs are dropped without events).
    let old = if old_pawn == pawn { old } else { DetSet::new() };
    let Some(pawn) = pawn else {
        let mut t = cell.borrow_mut();
        t.pawn = None;
        t.touching = DetSet::new();
        USABLE_NEARBY.store(false, std::sync::atomic::Ordering::Relaxed);
        drop(t);
        super::interaction_icon::update(vm, None, None);
        return Ok(());
    };
    let Some(me) = cylinder(vm, pawn, true) else { return Ok(()) };
    let actors: Vec<ObjRef> = match vm.service::<ow_world::actors::Actors>() {
        Some(a) => a.try_borrow().map_err(|_| VmError::ServiceBorrowed("Actors"))?.list().to_vec(),
        None => return Ok(()),
    };
    let mut now = DetSet::new();
    let cylinder_class = vm.space.classes.by_path("Engine.CylinderComponent");
    for a in actors {
        if a == pawn || ow_world::actors::is_destroyed(&vm.space, a).unwrap_or(true) {
            continue;
        }
        if !flag(vm, a, "bCollideActors") {
            continue;
        }
        if let Some(c) = cylinder_of(vm, a, false, cylinder_class)
            && overlap(me, c)
        {
            now.insert(a);
        } else if !flag(vm, a, "bBlockActors") && inside_volume(vm, &cell, a, me.0, f64::from(me.1)) {
            now.insert(a);
        }
    }
    {
        let mut t = cell.borrow_mut();
        t.pawn = Some(pawn);
        t.touching = now.clone();
    }
    // A headless test input: `OW_USE_AFTER_TICKS=N` asks for one use on the N-th step.
    {
        let mut t = cell.borrow_mut();
        t.steps += 1;
        // BL2_MMO fork: the variable is read once per run, not once per step.
        static USE_AFTER: std::sync::OnceLock<Option<u64>> = std::sync::OnceLock::new();
        let use_after =
            *USE_AFTER.get_or_init(|| std::env::var("OW_USE_AFTER_TICKS").ok().and_then(|v| v.parse::<u64>().ok()));
        if use_after == Some(t.steps) {
            request_use();
        }
    }
    let up = make_vector(vm, [0.0, 0.0, 1.0]);
    for &a in now.iter().filter(|a| !old.contains(a)) {
        list_edit(vm, a, pawn, true)?;
        list_edit(vm, pawn, a, true)?;
        let pawn_at = make_vector(vm, me.0);
        event(vm, a, "Touch", vec![Value::Object(Some(pawn)), Value::Object(Some(me.3)), pawn_at, up.clone()]);
        match cylinder(vm, a, false) {
            Some(c) => {
                let at = make_vector(vm, c.0);
                event(vm, pawn, "Touch", vec![Value::Object(Some(a)), Value::Object(Some(c.3)), at, up.clone()]);
            }
            None => {
                // A volume: its collision component and location.
                let comp = match read(vm, a, "CollisionComponent") {
                    Some(v @ Value::Object(_)) => v,
                    _ => Value::Object(None),
                };
                let at = read(vm, a, "Location").unwrap_or(Value::None);
                event(vm, pawn, "Touch", vec![Value::Object(Some(a)), comp, at, up.clone()]);
            }
        }
    }
    for &a in old.iter().filter(|a| !now.contains(a)) {
        if !ow_world::actors::is_destroyed(&vm.space, a).unwrap_or(true) {
            list_edit(vm, a, pawn, false)?;
            event(vm, a, "UnTouch", vec![Value::Object(Some(pawn))]);
        }
        list_edit(vm, pawn, a, false)?;
        event(vm, pawn, "UnTouch", vec![Value::Object(Some(a))]);
    }
    let nearby = match vm.find_class("WillowGame.IUsable") {
        Ok(usable) => {
            let classes: Vec<_> = now
                .iter()
                .filter(|&&a| a != pawn && !ow_world::actors::is_destroyed(&vm.space, a).unwrap_or(true))
                .filter_map(|&a| vm.space.heap.get(a).ok().map(|x| x.class))
                .collect();
            classes.into_iter().any(|c| vm.implements(c, usable))
        }
        Err(_) => false,
    };
    USABLE_NEARBY.store(nearby, std::sync::atomic::Ordering::Relaxed);
    // BL2_MMO fork (decision 2026-12-18-01): the HUD's use prompt for the object a use would reach now.
    let pc = vm.service::<ow_world::actors::Actors>().and_then(|a| a.try_borrow().ok()?.local_players().first().copied());
    let target = pc.and_then(|pc| usable_target(vm, pc, pawn, me.0, false)).flatten().map(|(_, a)| a);
    super::interaction_icon::update(vm, pc, target);
    if USE_REQUESTS.swap(0, std::sync::atomic::Ordering::Relaxed) > 0 {
        perform_use(vm, pawn, me.0);
    }
    Ok(())
}

/// Whether `at` is inside a hull of volume `a`'s brush, each face pushed out by `pad` (module documentation).
fn inside_volume(vm: &Vm, cell: &std::rc::Rc<std::cell::RefCell<Touches>>, a: ObjRef, at: [f32; 3], pad: f64) -> bool {
    if !cell.borrow().volumes.contains_key(&a) {
        let planes = volume_planes(vm, a);
        cell.borrow_mut().volumes.insert(a, planes);
    }
    let t = cell.borrow();
    let Some(Some(planes)) = t.volumes.get(&a) else { return false };
    let p = [f64::from(at[0]), f64::from(at[1]), f64::from(at[2])];
    // Planes come per hull, separated by a zero normal.
    let mut inside = true;
    let mut any = false;
    for (n, d) in planes {
        if *n == [0.0; 3] {
            if inside && any {
                return true;
            }
            inside = true;
            any = false;
            continue;
        }
        any = true;
        if n[0] * p[0] + n[1] * p[1] + n[2] * p[2] - d > pad {
            inside = false;
        }
    }
    inside && any
}

/// The world planes of volume `a`'s hulls (outward normals), each hull's planes followed by a zero-normal separator.
fn volume_planes(vm: &Vm, a: ObjRef) -> Option<Vec<([f64; 3], f64)>> {
    let brush_class = vm.space.classes.by_path("Engine.BrushComponent")?;
    let Some(Value::Object(Some(component))) = read(vm, a, "CollisionComponent") else { return None };
    let class = vm.space.heap.get(component).ok()?.class;
    if !vm.space.classes.is_child_of(class, brush_class) {
        return None;
    }
    if let Some(Value::Struct(r)) = read(vm, a, "Rotation")
        && r.fields.iter().any(|f| !matches!(f, Value::Int(0)))
    {
        return None;
    }
    if float(vm, a, "DrawScale").is_some_and(|s| (s - 1.0).abs() > 1e-6) {
        return None;
    }
    if let Some(s) = read(vm, a, "DrawScale3D").and_then(|v| vector(vm, &v))
        && s.iter().any(|x| (x - 1.0).abs() > 1e-6)
    {
        return None;
    }
    let (package, index) = match vm.space.heap.get(component).ok()?.origin {
        ow_object::heap::Origin::Export { package, index } | ow_object::heap::Origin::Resource { package, index } => {
            (package, index)
        }
        _ => return None,
    };
    let body = ow_assets::collision::read_brush_aggregate(vm.defs.packages().get(package), index).ok()?;
    let at = vector(vm, &read(vm, a, "Location")?)?;
    let at = [f64::from(at[0]), f64::from(at[1]), f64::from(at[2])];
    let mut out = Vec::new();
    for hull in &body.hulls {
        if hull.vertices.is_empty() {
            continue;
        }
        let pts: Vec<[f64; 3]> = hull.vertices.iter().map(|v| [v[0] + at[0], v[1] + at[1], v[2] + at[2]]).collect();
        let n = pts.len() as f64;
        let c = pts.iter().fold([0.0; 3], |s, v| [s[0] + v[0] / n, s[1] + v[1] / n, s[2] + v[2] / n]);
        for t in &hull.triangles {
            let (Some(a0), Some(b0), Some(c0)) = (pts.get(t[0] as usize), pts.get(t[1] as usize), pts.get(t[2] as usize)) else {
                continue;
            };
            let u = [b0[0] - a0[0], b0[1] - a0[1], b0[2] - a0[2]];
            let w = [c0[0] - a0[0], c0[1] - a0[1], c0[2] - a0[2]];
            let mut nrm = [u[1] * w[2] - u[2] * w[1], u[2] * w[0] - u[0] * w[2], u[0] * w[1] - u[1] * w[0]];
            let len = (nrm[0] * nrm[0] + nrm[1] * nrm[1] + nrm[2] * nrm[2]).sqrt();
            if len < 1e-9 {
                continue;
            }
            nrm = [nrm[0] / len, nrm[1] / len, nrm[2] / len];
            let mut d = nrm[0] * a0[0] + nrm[1] * a0[1] + nrm[2] * a0[2];
            // Outward: the hull's centre lies behind the face.
            if nrm[0] * c[0] + nrm[1] * c[1] + nrm[2] * c[2] - d > 0.0 {
                nrm = [-nrm[0], -nrm[1], -nrm[2]];
                d = -d;
            }
            out.push((nrm, d));
        }
        out.push(([0.0; 3], 0.0));
    }
    (!out.is_empty()).then_some(out)
}

/// `SetInteractionIcon(Icon, UsedType)` on an interactive object or an AI pawn (decision 2026-12-05-68; the pawn
/// added by 2026-12-06-02): the `InteractionIconOverride` entry for the use type := Icon. UNVERIFIED.
fn set_interaction_icon(c: &mut ow_vm::api::NativeCall<'_>) -> Result<Value, VmError> {
        let Some(me) = c.this else { return Ok(Value::None) };
    let icon = c.arg(0)?.clone();
    let index = byte_arg(c.arg(1)?) as usize;
    let class = c.vm.space.heap.get(me)?.class;
    let Some(p) = c.vm.space.prop(class, "InteractionIconOverride") else { return Ok(Value::None) };
    let dim = c.vm.space.classes.decl(p).map(|d| d.array_dim).unwrap_or(1) as usize;
    if dim > 1 {
        if index < dim {
            c.vm.space.write(me, PropAddr::element(p, index as u32), icon)?;
        }
        return Ok(Value::None);
    }
    match c.vm.space.read(me, PropAddr::scalar(p))?.clone() {
        Value::Array(list) => {
            let mut list = list.as_ref().clone();
            while list.len() <= index {
                list.push(Value::Object(None));
            }
            list[index] = icon;
            c.vm.space.write(me, PropAddr::scalar(p), Value::array(list))?;
        }
        Value::Object(_) if index == 0 => {
            c.vm.space.write(me, PropAddr::scalar(p), icon)?;
        }
        _ => {}
    }
    Ok(Value::None)
}

/// Field `n` of struct value `v`, by name.
fn struct_field(vm: &Vm, v: &Value, n: &str) -> Option<Value> {
    let Value::Struct(sv) = v else { return None };
    let layout = vm.space.classes.struct_layout(sv.ty)?;
    let (i, _) = layout.fields().find(|(_, d)| vm.space.names.text(d.name).eq_ignore_ascii_case(n))?;
    sv.fields.get(i as usize).cloned()
}

/// Sets field `n` of struct value `v` to `new`; false when the struct has no such field.
fn set_struct_field(vm: &Vm, v: &mut Value, n: &str, new: Value) -> bool {
    let Value::Struct(sv) = v else { return false };
    let Some(layout) = vm.space.classes.struct_layout(sv.ty) else { return false };
    let Some((i, _)) = layout.fields().find(|(_, d)| vm.space.names.text(d.name).eq_ignore_ascii_case(n)) else {
        return false;
    };
    let sv = std::rc::Rc::make_mut(sv);
    match sv.fields.get_mut(i as usize) {
        Some(slot) => {
            *slot = new;
            true
        }
        None => false,
    }
}

/// Runs `edit` on each entry of `o`'s `InstanceState.Data`, in order, until one answers true (it changed that
/// entry); the state is written back once when one did.
fn edit_instance_data(vm: &mut Vm, o: ObjRef, edit: impl FnMut(&Vm, &mut Value) -> bool) -> Result<bool, VmError> {
    edit_instance_data_in(vm, o, "InstanceState", edit)
}

/// [`edit_instance_data`] on the instance-data state held in field `state_field` (`InstanceState` on interactive
/// objects, `InstanceDataState` on pawns).
fn edit_instance_data_in(
    vm: &mut Vm,
    o: ObjRef,
    state_field: &str,
    mut edit: impl FnMut(&Vm, &mut Value) -> bool,
) -> Result<bool, VmError> {
    let Some(mut state) = read(vm, o, state_field) else { return Ok(false) };
    let Some(Value::Array(data)) = struct_field(vm, &state, "Data") else { return Ok(false) };
    let mut data: Vec<Value> = data.as_ref().clone();
    let mut changed = false;
    for e in data.iter_mut() {
        if edit(vm, e) {
            changed = true;
            break;
        }
    }
    if !changed || !set_struct_field(vm, &mut state, "Data", Value::array(data)) {
        return Ok(false);
    }
    let class = vm.space.heap.get(o)?.class;
    let Some(p) = vm.space.prop(class, state_field) else { return Ok(false) };
    vm.space.write(o, PropAddr::scalar(p), state)?;
    Ok(true)
}

fn object_arg(v: &Value) -> Option<ObjRef> {
    match v {
        Value::Object(o) | Value::Interface(o) => *o,
        _ => None,
    }
}

fn byte_arg(v: &Value) -> u32 {
    match v {
        Value::Byte(b) => u32::from(*b),
        Value::Int(i) => u32::try_from(*i).unwrap_or(0),
        _ => 0,
    }
}

/// An object's cost to use at usability index `i`: `Some((CostsToUseType, CostsToUseAmount))` when `bCostsToUse` is
/// set there, `None` when it is clear or the object has no such fields.
fn object_cost(vm: &Vm, o: ObjRef, i: u32) -> Option<(Value, Value)> {
    let class = vm.space.heap.get(o).ok()?.class;
    let at = |name: &str| -> Option<Value> {
        let p = vm.space.prop(class, name)?;
        let dim = vm.space.classes.decl(p).map(|d| d.array_dim).unwrap_or(1);
        let addr = if dim > 1 { PropAddr::element(p, i.min(u32::try_from(dim - 1).unwrap_or(0))) } else { PropAddr::scalar(p) };
        vm.space.read(o, addr).ok().cloned()
    };
    match at("bCostsToUse")? {
        Value::Bool(true) => Some((at("CostsToUseType")?, at("CostsToUseAmount")?)),
        _ => None,
    }
}
