//! Lane R13-LOOT (BL2_MMO fork, AI-assisted, Claude Code): the loot a spawned loot container hands its
//! `Behavior_AttachItems` (module notes in [`crate::population`]).
//!
//! `Behavior_AttachItems.ApplyBehaviorToContext` (script, read with `research/script_disasm.py`) asks the container,
//! through `ILootable.GetAttachedLoot(out SpawnedLoot)`, for its spawned loot (each entry an inventory and the
//! attachment point it goes on), then for each entry asks the inventory's pickup (`GetPickup`) and attaches it to the
//! container's body at that point (`AttachPickupToWorldBody`). `WillowInteractiveObject.GetAttachedLoot` is native and
//! not read, and no own-words note exists for it (`tools/native_index_find.py GetAttachedLoot`: no rows).
//!
//! **Stand-in, UNVERIFIED** (counted in the population report under "stand-in: GetAttachedLoot"):
//! - the container's `Loot` (its balance's `DefaultLoot`, which R12's `SetupInteractiveObjectLoot` stand-in copies)
//!   is a list of loot configurations; one is drawn by its `Weight`, from the VM's engine-seeded stream (the game's
//!   pick and its stream are not read). A weight is an `AttributeInitializationData`: its constant part,
//!   `BaseValueConstant * BaseValueScaleConstant`, is taken; a weight that names an attribute or an initialisation
//!   definition is counted and still takes the constant part;
//! - each of the configuration's `ItemAttachments` is kept when a draw from the same stream falls below its
//!   `PoolProbability` (its constant part, as above); its `ItemPool` is rolled through the game's own
//!   `ItemPool.SpawnBalancedInventoryFromPool` (bound by `ow_combat::loot` in Off), with the container's `GameStage`
//!   and `AwesomeLevel` and the container as the context source; every inventory it spawns becomes one entry with
//!   the attachment's `AttachmentPointName`;
//! - `InventoryBalanceDefinition.GetInventoryPartListCollection(Class, Manufacturer, GradeIndex)`, where the item
//!   pool's construction stops, follows NATIVE_LOOT.md's own-words note: the balance answers with its own collection
//!   when it lists no manufacturers, or lists the manufacturer and interpolates the experience level or has the grade
//!   index in range; otherwise (or when the collection is not of the asked class) its `BaseDefinition` is asked; no
//!   base is None. The note leaves the collection getter unread and calls it the `PartListCollection` field; where
//!   that field is None the class's own `RuntimePartListCollection`, then `ItemPartListCollection` /
//!   `WeaponPartListCollection`, are taken (this lane's reading, counted, UNVERIFIED);
//! - the answer is whether any entry was made. A second call on the same container answers the same entries (the
//!   game's caching of the spawned loot is not read; the host keeps the first answer per container).

use std::rc::Rc;

use ow_object::ids::ObjRef;
use ow_object::layout::PropKind;
use ow_object::value::Value;
use ow_vm::api::{NativeCall, Vm};
use ow_vm::error::VmError;

use super::world::{count, loaded, number_of, read};

pub const GET_ATTACHED_LOOT: &str = "WillowGame.WillowInteractiveObject.GetAttachedLoot";
pub(crate) const FROM_POOL: &str = "WillowGame.ItemPool.SpawnBalancedInventoryFromPool";

/// The answers already given, by container (the host keeps the first; module documentation).
#[derive(Debug, Default)]
struct Given(Vec<(ObjRef, Vec<(ObjRef, Value)>)>);

fn field(vm: &Vm, v: &Value, n: &str) -> Option<Value> {
    crate::world::damage::struct_field(&vm.space, v, n)
}

/// The constant part of an `AttributeInitializationData` value (module documentation).
fn constant(vm: &Vm, v: Option<&Value>, what: &str) -> f64 {
    let Some(v) = v else { return 0.0 };
    let base = field(vm, v, "BaseValueConstant").as_ref().and_then(number_of).unwrap_or(0.0);
    let scale = field(vm, v, "BaseValueScaleConstant").as_ref().and_then(number_of).unwrap_or(1.0);
    let named = [field(vm, v, "BaseValueAttribute"), field(vm, v, "InitializationDefinition")]
        .iter()
        .any(|f| matches!(f, Some(Value::Object(Some(_)))));
    if named {
        count(vm, format!("stand-in: GetAttachedLoot took the constant part of a {what} that names an attribute"));
    }
    base * scale
}

fn draw(vm: &mut Vm) -> f64 {
    f64::from(ow_core::rand::frand_f32(vm.rng.engine_seeded()))
}

/// Field `n` of struct value `v` set to `new` (by the struct's layout); false when it has no such field.
pub(crate) fn set_field(vm: &Vm, v: &mut Value, n: &str, new: Value) -> bool {
    let Value::Struct(sv) = v else { return false };
    let Some(layout) = vm.space.classes.struct_layout(sv.ty) else { return false };
    let Some((i, _)) = layout.fields().find(|(_, d)| vm.space.names.text(d.name).eq_ignore_ascii_case(n)) else {
        return false;
    };
    match Rc::make_mut(sv).fields.get_mut(i as usize) {
        Some(slot) => {
            *slot = new;
            true
        }
        None => false,
    }
}

/// Rolls container `o`'s loot (module documentation): each spawned inventory with its attachment point name.
fn roll(vm: &mut Vm, o: ObjRef) -> Result<Vec<(ObjRef, Value)>, VmError> {
    let configs: Vec<Value> = match read(vm, o, "Loot") {
        Some(Value::Array(items)) => items.iter().cloned().collect(),
        _ => Vec::new(),
    };
    if configs.is_empty() {
        count(vm, "stand-in: GetAttachedLoot: the container holds no loot configuration");
        return Ok(Vec::new());
    }
    let weights: Vec<f64> = configs.iter().map(|c| constant(vm, field(vm, c, "Weight").as_ref(), "configuration weight").max(0.0)).collect();
    let total: f64 = weights.iter().sum();
    let pick = if total > 0.0 {
        let mut at = draw(vm) * total;
        let mut chosen = weights.len() - 1;
        for (i, w) in weights.iter().enumerate() {
            if at < *w {
                chosen = i;
                break;
            }
            at -= w;
        }
        chosen
    } else {
        0
    };
    let config = &configs[pick];
    let attachments: Vec<Value> = field(vm, config, "ItemAttachments").and_then(|v| v.elements().map(<[Value]>::to_vec)).unwrap_or_default();
    count(vm, format!("stand-in: GetAttachedLoot drew configuration {} of {} ({} attachments)", pick + 1, configs.len(), attachments.len()));
    let stage = read(vm, o, "GameStage").as_ref().and_then(number_of).unwrap_or(1.0) as i32;
    let awesome = read(vm, o, "AwesomeLevel").as_ref().and_then(number_of).unwrap_or(0.0) as i32;
    let f = vm.find_function(FROM_POOL)?;
    let mut out = Vec::new();
    for a in attachments {
        let Some(Value::Object(Some(pool))) = field(vm, &a, "ItemPool") else {
            count(vm, "stand-in: GetAttachedLoot: an attachment with no item pool");
            continue;
        };
        let p = constant(vm, field(vm, &a, "PoolProbability").as_ref(), "pool probability");
        if draw(vm) >= p {
            count(vm, "stand-in: GetAttachedLoot: an attachment left out by its PoolProbability draw");
            continue;
        }
        let point = field(vm, &a, "AttachmentPointName").unwrap_or(Value::None);
        match spawn_from_pool(vm, f, pool, stage, awesome, o) {
            Ok(made) => {
                count(vm, format!("stand-in: GetAttachedLoot: an item pool roll made {} inventories", made.len()));
                out.extend(made.into_iter().map(|inv| (inv, point.clone())));
            }
            Err(text) => count(vm, format!("stand-in: GetAttachedLoot: the item pool roll stopped: {text}")),
        }
    }
    Ok(out)
}

/// Lane R14-LOOT (moved out of [`roll`]): one `ItemPool.SpawnBalancedInventoryFromPool` call (function `f`) of `pool`
/// at `stage` and `awesome` with `context` as the context source; no `GameStageVarianceFormula` (its variance step is
/// not ported, `ow_combat::loot`), `OuterPoolChance` 1.0 and `bInventoryMayDropOnDeath` true (the vending note's
/// "scale 1.0, quantity/drop flag 1", NATIVE_MISSION_VENDORS_AND_ATTR_RESOLVER_GAPS.md section 3.1; for the chest's
/// `GetAttachedLoot`, which is not read, the same values are a stand-in, UNVERIFIED). The inventories it made, or the
/// refusal's first line.
pub(crate) fn spawn_from_pool(vm: &mut Vm, f: ow_object::ids::FuncId, pool: ObjRef, stage: i32, awesome: i32, context: ObjRef) -> Result<Vec<ObjRef>, String> {
    loaded(vm, pool);
    let params = vm.function(f).map(|d| d.params.clone()).unwrap_or_default();
    let args: Vec<Value> = params
        .iter()
        .enumerate()
        .map(|(i, prm)| match (i, &prm.kind) {
            (0, _) => Value::Object(Some(pool)),
            (1, _) => Value::Int(stage),
            (2, _) => Value::Int(awesome),
            (3, _) => Value::Object(Some(context)),
            (_, PropKind::Float) => Value::Float(1.0),
            (_, PropKind::Bool) => Value::Bool(true),
            _ => vm.space.classes.zero_value(&prm.kind),
        })
        .collect();
    match vm.call(f, None, args) {
        Ok(called) => Ok(called
            .outs
            .get(4)
            .and_then(Value::elements)
            .map(|e| e.iter().filter_map(|v| if let Value::Object(Some(x)) = v { Some(*x) } else { None }).collect())
            .unwrap_or_default()),
        Err(e) => Err(e.to_string().lines().next().unwrap_or_default().chars().take(150).collect()),
    }
}

fn get_attached_loot(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let Some(o) = c.this else { return Ok(Value::Bool(false)) };
    // Lane R14-LOOT: the pickup set-up runs once, at the population's start (`super::world::start`); a roll before
    // it (none is expected) makes it here.
    for line in crate::inventory::natives_r11::pickup_world_setup(c.vm) {
        count(c.vm, format!("R14-LOOT {line}"));
    }
    let known = c.vm.service::<Given>().and_then(|g| g.borrow().0.iter().find(|(k, _)| *k == o).map(|(_, v)| v.clone()));
    let entries = match known {
        Some(v) => v,
        None => {
            let v = roll(c.vm, o)?;
            if let Some(g) = c.vm.service::<Given>() {
                g.borrow_mut().0.push((o, v.clone()));
            }
            v
        }
    };
    let Some(PropKind::Array(inner)) = c.vm.function(c.function).and_then(|d| d.params.first()).map(|p| p.kind.clone()) else {
        count(c.vm, "stand-in: GetAttachedLoot: its parameter is not an array");
        return Ok(Value::Bool(false));
    };
    let mut list = Vec::new();
    for (inv, point) in &entries {
        let mut v = c.vm.space.classes.zero_value(&inner);
        set_field(c.vm, &mut v, "Inv", Value::Object(Some(*inv)));
        set_field(c.vm, &mut v, "AttachmentPointName", point.clone());
        list.push(v);
    }
    count(c.vm, format!("stand-in: GetAttachedLoot answered {} entries", list.len()));
    c.set_out(0, Value::array(list))?;
    Ok(Value::Bool(!entries.is_empty()))
}

pub const PART_LIST_COLLECTION: &str = "WillowGame.InventoryBalanceDefinition.GetInventoryPartListCollection";

fn is_instance(vm: &Vm, o: ObjRef, class: Option<ow_object::ids::ClassId>) -> bool {
    let Some(k) = class else { return true };
    vm.space.heap.get(o).is_ok_and(|x| vm.space.classes.is_child_of(x.class, k))
}

/// The balance's own collection (module documentation): `PartListCollection`, else the class's own fields.
fn own_collection(vm: &mut Vm, balance: ObjRef) -> Option<ObjRef> {
    for (i, n) in ["PartListCollection", "RuntimePartListCollection", "ItemPartListCollection", "WeaponPartListCollection"].iter().enumerate() {
        if let Some(Value::Object(Some(c))) = read(vm, balance, n) {
            if i > 0 {
                count(vm, format!("stand-in: GetInventoryPartListCollection took {n} (PartListCollection is None)"));
            }
            loaded(vm, c);
            return Some(c);
        }
    }
    None
}

fn part_list_collection(vm: &mut Vm, balance: ObjRef, class: Option<ow_object::ids::ClassId>, manufacturer: Option<ObjRef>, grade: i32, depth: u32) -> Option<ObjRef> {
    if depth > 64 {
        return None;
    }
    loaded(vm, balance);
    let makers: Vec<Value> = match read(vm, balance, "Manufacturers") {
        Some(Value::Array(items)) => items.iter().cloned().collect(),
        _ => Vec::new(),
    };
    let interpolate = matches!(read(vm, balance, "bInterpolateExpLevel"), Some(Value::Bool(true)));
    let answers = makers.is_empty()
        || makers.iter().any(|m| {
            let listed = matches!((field(vm, m, "Manufacturer"), manufacturer), (Some(Value::Object(Some(a))), Some(b)) if a == b);
            let grades = field(vm, m, "Grades").and_then(|g| g.elements().map(<[Value]>::len)).unwrap_or(0);
            listed && (interpolate || usize::try_from(grade).is_ok_and(|g| g < grades))
        });
    if answers
        && let Some(c) = own_collection(vm, balance)
        && is_instance(vm, c, class)
    {
        return Some(c);
    }
    match read(vm, balance, "BaseDefinition") {
        Some(Value::Object(Some(base))) => part_list_collection(vm, base, class, manufacturer, grade, depth + 1),
        _ => None,
    }
}

fn part_list_collection_native(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let Some(balance) = c.this else { return Ok(Value::Object(None)) };
    let class = match c.arg(0)? {
        Value::Class(k) => *k,
        _ => None,
    };
    let manufacturer = match c.arg(1)? {
        Value::Object(o) => *o,
        _ => None,
    };
    let grade = match c.arg(2)? {
        Value::Int(i) => *i,
        _ => 0,
    };
    let found = part_list_collection(c.vm, balance, class, manufacturer, grade, 0);
    count(c.vm, format!("stand-in: GetInventoryPartListCollection (NATIVE_LOOT.md) answered {}", if found.is_some() { "a collection" } else { "None" }));
    Ok(Value::Object(found))
}

/// Lane R14-LOOT: `BalanceModifierDefinition.GetCommonGearDropWeightBaseValue()`.
pub const COMMON_GEAR_WEIGHT: &str = "WillowGame.BalanceModifierDefinition.GetCommonGearDropWeightBaseValue";

/// Lane R14-LOOT: `GetCommonGearDropWeightBaseValue` from NATIVE_LOOT.md ("BalanceModifierDefinition natives": "same
/// shape" as `GetUncommonChestItemPoolWeightMultiplier`, low confidence): on the first playthrough the modifier's
/// `GearDrops_CommonWeightModifier_PT1_BaseValueOverride`, evaluated with no context; a result below 1e-8 in size, or
/// no value, answers 1.0. **Stand-ins, UNVERIFIED:** the playthrough is taken as the first (the host has no other), and
/// the modifier object is the receiver, else the class default object (the note's third-playthrough modifier lookup,
/// NATIVE_ITEM_POOL_ROLL_GAPS.md section 4.1, finds none on the first playthrough's fields' owner here).
fn common_gear_weight(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    const FIELD: &str = "GearDrops_CommonWeightModifier_PT1_BaseValueOverride";
    let holder = match c.this {
        Some(o) => Some(o),
        None => {
            let path = ow_core::ObjectPath::parse("WillowGame.Default__BalanceModifierDefinition").ok();
            path.and_then(|p| c.vm.defs.find(&mut c.vm.space, &p).ok().flatten())
        }
    };
    let value = holder.and_then(|h| read(c.vm, h, FIELD));
    let v = match &value {
        Some(Value::Float(x)) => f64::from(*x),
        Some(v @ Value::Struct(_)) => ow_combat::hit::evaluate_for(c.vm, v, None).map(f64::from).unwrap_or(0.0),
        _ => 0.0,
    };
    let answer = if v.abs() < 1e-8 { 1.0 } else { v };
    count(c.vm, format!("R14-LOOT stand-in: GetCommonGearDropWeightBaseValue (first playthrough) answered {answer}"));
    Ok(Value::Float(answer as f32))
}

/// Binds the stand-ins where the package set declares them native and nothing bound them.
pub fn register(vm: &mut Vm) -> Result<(), VmError> {
    if vm.service::<Given>().is_none() {
        vm.add_service(Given::default())?;
    }
    ow_combat::hit::bind_fn(vm, PART_LIST_COLLECTION, part_list_collection_native)?;
    ow_combat::hit::bind_fn(vm, GET_ATTACHED_LOOT, get_attached_loot)?;
    // Lane R14-LOOT: the inventory stand-ins the item construction meets (`crate::inventory::natives*`, bound at the
    // first inventory tick otherwise), bound now: the population rolls loot and stock before that tick. Each binds only
    // what nothing bound yet, so the later call binds nothing new.
    crate::inventory::natives::register(vm)?;
    crate::inventory::natives_r10::register(vm)?;
    crate::inventory::natives_r11::register(vm)?;
    ow_combat::hit::bind_fn(vm, COMMON_GEAR_WEIGHT, common_gear_weight)?;
    // Lane R14-LOOT: the part pick (`ow_inventory::random_parts`), each call counted in the population report.
    let on: std::rc::Rc<dyn Fn(&Vm, ow_inventory::random_parts::Kind, &ow_inventory::random_parts::PartsReport)> =
        std::rc::Rc::new(|vm: &Vm, kind, r: &ow_inventory::random_parts::PartsReport| {
            count(vm, format!("R14-LOOT ChooseRandomParts ({kind:?}): {} slots filled, {} empty, {} absent", r.filled, r.empty, r.absent));
            for s in &r.stand_ins {
                count(vm, format!("R14-LOOT stand-in: {s}"));
            }
        });
    ow_inventory::random_parts::register(vm, on)?;
    wrap_trace(vm)
}

// ------------------------------------------------------------------------------------------- the point's ground trace

/// Lane R13-LOOT: `Actor.Trace` asked of a population opportunity (`PopulationFactoryInteractiveObject.GetSpawnLocation`
/// with `bSpawnObjectOnGround`: a trace down from the spawn location; on a hit the object goes at the hit, raised by
/// its mesh's box, else at the location as given). The shared Off `Actor.Trace` (`ow_world::world::actor_trace`)
/// refuses this source class (its virtual is not read) and answers no level hit at all. **Stand-in, UNVERIFIED**: for a
/// receiver of class `PopulationOpportunity` (or a child) only, a point sweep from `TraceStart` (else the receiver's
/// `Location`) to `TraceEnd` through the world's own collision service (the level's BSP, which is what that service
/// holds); a hit writes `HitLocation` and `HitNormal` and answers the `WorldInfo` (the level), a clear sweep zeroes
/// them and answers None. Actors are not traced. Every other receiver goes to the earlier binding unchanged.
pub const TRACE: &str = "Engine.Actor.Trace";

fn vector_of(vm: &Vm, v: &Value) -> Option<[f32; 3]> {
    let f = |n: &str| match field(vm, v, n) {
        Some(Value::Float(x)) => Some(x),
        _ => None,
    };
    Some([f("X")?, f("Y")?, f("Z")?])
}

fn with_vector(vm: &Vm, template: &Value, at: [f32; 3]) -> Value {
    let mut v = template.clone();
    for (n, x) in ["X", "Y", "Z"].iter().zip(at) {
        set_field(vm, &mut v, n, Value::Float(x));
    }
    v
}

/// `None` when the call is not one this stand-in answers (the earlier binding runs).
fn point_trace(c: &mut NativeCall<'_>) -> Result<Option<Value>, VmError> {
    let Some(me) = c.this else { return Ok(None) };
    let Ok(base) = c.vm.find_class("GearboxFramework.PopulationOpportunity") else { return Ok(None) };
    if !c.vm.space.heap.get(me).is_ok_and(|x| c.vm.space.classes.is_child_of(x.class, base)) {
        return Ok(None);
    }
    let template = c.arg(0)?.clone();
    let Some(end) = vector_of(c.vm, &c.arg(2)?.clone()) else { return Ok(None) };
    let start = if c.has(3) { vector_of(c.vm, &c.arg(3)?.clone()) } else { None };
    let start = match start {
        Some(s) => s,
        None => match read(c.vm, me, "Location").as_ref().and_then(|l| vector_of(c.vm, l)) {
            Some(s) => s,
            None => return Ok(None),
        },
    };
    let Some(model) = ow_world::placement::collision_model(c.vm)? else {
        // No world collision service: play's level collision snapshot when there is one (a straight line trace, as
        // the dropped pickups' floor), else no geometry to meet at all (the population starts before play hands the
        // world its snapshot): a miss, so the object goes at the spawn location as given. Both counted, UNVERIFIED.
        let zero = with_vector(c.vm, &template, [0.0; 3]);
        if let Some(world) = crate::world::damage::level_collision() {
            let ray = crate::movement::collide::Shape::Cylinder { radius: 0.0, half_height: 0.0 };
            let hit = world.trace(&ray, start.map(f64::from), end.map(f64::from));
            if hit.blocked() {
                #[allow(clippy::cast_possible_truncation)]
                let at = hit.end.map(|x| x as f32);
                c.set_out(0, with_vector(c.vm, &template, at))?;
                c.set_out(1, with_vector(c.vm, &template, [0.0, 0.0, 1.0]))?;
                count(c.vm, "stand-in: the opportunity's ground trace hit play's level collision");
                let wi = ow_world::actors::actors_of(c.vm)?.try_borrow().map_err(|_| VmError::ServiceBorrowed("Actors"))?.world_info();
                return Ok(Some(Value::Object(wi)));
            }
        }
        c.set_out(0, zero.clone())?;
        c.set_out(1, zero)?;
        count(c.vm, "stand-in: the opportunity's ground trace had no level geometry to meet (the spawn location as given)");
        return Ok(Some(Value::Object(None)));
    };
    match model.point_sweep(start, end)? {
        ow_world::placement::Sweep::Hit { location, normal, .. } => {
            let (l, n) = (with_vector(c.vm, &template, location), with_vector(c.vm, &template, normal));
            c.set_out(0, l)?;
            c.set_out(1, n)?;
            count(c.vm, "stand-in: the opportunity's ground trace hit the level");
            let wi = ow_world::actors::actors_of(c.vm)?.try_borrow().map_err(|_| VmError::ServiceBorrowed("Actors"))?.world_info();
            Ok(Some(Value::Object(wi)))
        }
        ow_world::placement::Sweep::Clear => {
            let z = with_vector(c.vm, &template, [0.0; 3]);
            c.set_out(0, z.clone())?;
            c.set_out(1, z)?;
            count(c.vm, "stand-in: the opportunity's ground trace met nothing (the spawn location as given)");
            Ok(Some(Value::Object(None)))
        }
        ow_world::placement::Sweep::Unsupported => {
            count(c.vm, "stand-in: the opportunity's ground trace: the level sweep is unsupported (the earlier binding answers)");
            Ok(None)
        }
    }
}

/// Wraps the bound `Actor.Trace` with [`point_trace`] (binds it alone when nothing was bound).
pub fn wrap_trace(vm: &mut Vm) -> Result<(), VmError> {
    let Ok(id) = vm.find_function(TRACE) else { return Ok(()) };
    let Some(key) = vm.function(id).and_then(|d| d.native_key.clone()) else { return Ok(()) };
    match vm.native_in("Engine", &key) {
        Some(old) => vm.replace_native_for(
            id,
            Rc::new(move |c: &mut NativeCall<'_>| match point_trace(c)? {
                Some(v) => Ok(v),
                None => old(c),
            }),
        ),
        None => ow_combat::hit::bind_fn(vm, TRACE, |c| {
            point_trace(c)?.ok_or_else(|| VmError::NotYet(ow_core::NotYet::not_read("Actor.Trace: a receiver that is not a population opportunity", "docs/verification/NATIVE_ACTOR_TRACE.md")))
        }),
    }
}
