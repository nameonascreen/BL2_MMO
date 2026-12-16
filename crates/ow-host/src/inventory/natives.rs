//! Lane R9-INVENTORY (BL2_MMO fork, AI-assisted, Claude Code). Stand-ins for the natives the inventory's script paths
//! stop at: the weapon construction (`crate::inventory::world_items`), the StatusMenu's lists and cards and the menu
//! actions. Decision: [`crate::inventory::RECORD_R9`].
//!
//! **None of these natives was read**: bl-sdk live reads, REA and Ghidra are not available on this machine. Each
//! answer below is a reading from the native's name, its declaration and its script callers, written where it is
//! bound, and **UNVERIFIED** in the running game. Every call is counted in the run's report under its name, so a
//! stand-in never hides. A native another lane already binds is replaced only where the list says so.

use ow_object::ids::ObjRef;
use ow_object::value::Value;
use ow_vm::api::{NativeCall, Vm};
use ow_vm::error::VmError;

use super::world_items::WorldItems;

/// Counts `what` in the world items' report.
pub(crate) fn note(vm: &Vm, what: &str) {
    if let Some(s) = vm.service::<WorldItems>()
        && let Ok(mut s) = s.try_borrow_mut()
    {
        s.count(format!("native {what}"));
    }
}

fn bind(vm: &mut Vm, path: &str, what: &'static str, f: impl Fn(&mut NativeCall<'_>) -> Result<Value, VmError> + 'static) -> Result<(), VmError> {
    if vm.find_function(path).is_err() {
        return Ok(());
    }
    ow_combat::hit::bind_fn(vm, path, move |c| {
        note(c.vm, what);
        f(c)
    })
}

/// BL2_MMO fork (decision 2026-12-14-14): the two natives the weapons' and items' name builder
/// (`GenerateHumanReadableNameFromDefinitionParts`) calls, bound here and in the loadout's own VM (`crate::loadout`).
pub fn name_natives(vm: &mut Vm) -> Result<(), VmError> {
    // `ManufacturerDefinition.GetManufacturerGradeDisplayName(Grade)`, in our words from the executable: the
    // `DisplayName` of `Grades[Grade]` (the grade as a byte), or, past the end of `Grades`, the text "<the object's
    // name> INVALID <grade>".
    bind(vm, "Engine.ManufacturerDefinition.GetManufacturerGradeDisplayName", "ManufacturerDefinition.GetManufacturerGradeDisplayName", |c| {
        let grade = match c.arg(0)? {
            Value::Int(i) => i32::from(*i as u8),
            Value::Byte(b) => i32::from(*b),
            _ => 0,
        };
        let Some(me) = c.this else { return Ok(Value::string("")) };
        let class = c.vm.space.heap.get(me)?.class;
        let grades = match c.vm.space.prop(class, "Grades").map(|p| c.vm.space.read(me, ow_object::ids::PropAddr::scalar(p))) {
            Some(Ok(Value::Array(a))) => a.as_ref().clone(),
            _ => Vec::new(),
        };
        if let Some(Value::Struct(g)) = grades.get(grade as usize)
            && let Some(layout) = c.vm.space.classes.struct_layout(g.ty)
            && let Some(id) = c.vm.space.names.find("DisplayName")
            && let Some((i, _)) = layout.field(id)
            && let Some(Value::Str(name)) = g.fields.get(i as usize)
        {
            return Ok(Value::Str(name.clone()));
        }
        let name = c.vm.space.heap.get(me).map(|o| c.vm.space.names.text(o.name).into_owned()).unwrap_or_default();
        Ok(Value::string(&format!("{name} INVALID {grade}")))
    })?;
    // `WillowInventoryPartDefinition.GetRarityLevel()` (not read): the part's `Rarity` init value evaluated with the
    // part as context, truncated (the term NATIVE_INVENTORY_VALUE.md section 2 adds per part). UNVERIFIED.
    bind(vm, "Engine.WillowInventoryPartDefinition.GetRarityLevel", "WillowInventoryPartDefinition.GetRarityLevel (stand-in: its Rarity term)", |c| {
        let Some(me) = c.this else { return Ok(Value::Int(0)) };
        Ok(Value::Int(i32::try_from(init_trunc(c.vm, me, "Rarity")).unwrap_or(0)))
    })?;
    Ok(())
}

/// A void native bound as a counted no-op, only when its declaration has no return value and no out parameter.
fn void_noop(vm: &mut Vm, path: &str, what: &'static str) -> Result<(), VmError> {
    let Ok(id) = vm.find_function(path) else { return Ok(()) };
    let Some(decl) = vm.function(id) else { return Ok(()) };
    if decl.result.is_some() || decl.params.iter().any(|p| p.is_out()) {
        return Ok(());
    }
    bind(vm, path, what, |_| Ok(Value::None))
}

/// A presentation native bound as a counted no-op that answers its declared return type's zero (no out parameter
/// written). Only for natives whose effect is drawing or sound, said where each is bound.
fn zero_noop(vm: &mut Vm, path: &str, what: &'static str) -> Result<(), VmError> {
    use ow_object::layout::PropKind;
    let Ok(id) = vm.find_function(path) else { return Ok(()) };
    let Some(decl) = vm.function(id) else { return Ok(()) };
    let zero = match decl.result.as_ref().map(|r| &r.kind) {
        None => Value::None,
        Some(PropKind::Float | PropKind::FloatAttribute) => Value::Float(0.0),
        Some(PropKind::Int | PropKind::IntAttribute) => Value::Int(0),
        Some(PropKind::Bool) => Value::Bool(false),
        Some(PropKind::Byte { .. } | PropKind::ByteAttribute { .. }) => Value::Byte(0),
        Some(PropKind::Object { .. } | PropKind::Interface { .. }) => Value::Object(None),
        Some(PropKind::Name) => Value::Name(vm.space.names.intern("None")),
        Some(PropKind::Str) => Value::string(""),
        Some(k) => vm.space.classes.zero_value(k),
    };
    bind(vm, path, what, move |_| Ok(zero.clone()))
}


/// Binds the stand-ins (once per VM; the caller keeps the flag).
pub fn register(vm: &mut Vm) -> Result<(), VmError> {
    // `WillowWeapon.IsScoped()`: whether the weapon looks through a scope when zoomed. Its only reader on the
    // construction path is `SetZoomState` (the muzzle flash adjusted for the zoom). Stand-in: false (no weapon is
    // treated as scoped; the fork draws no zoom). UNVERIFIED.
    bind(vm, "WillowGame.WillowWeapon.IsScoped", "WillowWeapon.IsScoped (stand-in) answered false", |_| Ok(Value::Bool(false)))?;
    // `WillowWeapon.SetViewDistanceScaleWeaponZoomFactor` and `PreRemoveNotify`: the combat pack's own opt-in headless
    // presentation stand-ins (hub ruling R2 of decision 2026-12-04-32), turned on here for the inventory's weapons.
    if vm.service::<ow_combat::l5_pickup_spawn::HeadlessWeaponPresentationNoOp>().is_none() {
        ow_combat::l5_pickup_spawn::enable_headless_weapon_presentation_no_op(vm)?;
    }
    // `SkeletalMeshComponent.AttachComponentToSocket(Component, SocketName)`: attaches a part's particle component
    // to a socket of the weapon mesh (`WillowWeapon.InitPartParticles`). The fork draws weapons with its own view
    // models (`crate::weapon::view`), not from world components, so this attachment draws nothing here: a counted
    // no-op. UNVERIFIED.
    void_noop(vm, "Engine.SkeletalMeshComponent.AttachComponentToSocket", "SkeletalMeshComponent.AttachComponentToSocket (weapon part particles not drawn from world components; counted no-op)")?;
    instance_data(vm)?;
    get_explosion(vm)?;
    rarity(vm)?;
    rarity_levels(vm)?;
    menu(vm)?;
    anim_nodes(vm)?;
    card(vm)?;
    held_weapon_queries(vm)?;
    name_natives(vm)?;
    // `WillowWeapon.PostInitNotify(Component)`: told after a mesh's animation tree is set up (its pair
    // `PreRemoveNotify` is the combat pack's headless no-op). The fork's view model owns the held gun's animation: a
    // counted no-op.
    zero_noop(vm, "WillowGame.WillowWeapon.PostInitNotify", "WillowWeapon.PostInitNotify (counted no-op)")?;
    // `WillowPlayerPawn.ComputeIronsightsTransformOffset()`: the first-person weapon's offset while aiming down the
    // sights; the fork's view model places the gun itself, so its zero (no offset), counted.
    zero_noop(vm, "WillowGame.WillowPlayerPawn.ComputeIronsightsTransformOffset", "WillowPlayerPawn.ComputeIronsightsTransformOffset (view model places the gun; counted zero)")?;
    // `InventoryListPanelGFxObject.GetInventoryType(Thing)` (not read): the thing's inventory type, which the menu
    // keeps as `FrozenThingType` during an equip (rows of other types are frozen). Its enum's values are not read:
    // 0 for every thing. UNVERIFIED.
    bind(vm, "WillowGame.InventoryListPanelGFxObject.GetInventoryType", "InventoryListPanelGFxObject.GetInventoryType (stand-in: 0)", |_| Ok(Value::Byte(0)))?;
    // `PrimitiveComponent.SetShadowParent(Parent)`: which component's shadow a weapon mesh joins (drawing only).
    zero_noop(vm, "Engine.PrimitiveComponent.SetShadowParent", "PrimitiveComponent.SetShadowParent (drawing only; counted no-op)")?;
    // `AnimNode.FindAnimNode(InNodeName)` (reached when the world's weapon is equipped, `WillowWeapon.InitMeshAnimation`):
    // public UE3 behaviour (UNVERIFIED for BL2): this node when its `NodeName` is the name, else a depth-first search
    // through the blend nodes' `Children[i].Anim`; None when no node has it.
    bind(vm, "Engine.AnimNode.FindAnimNode", "AnimNode.FindAnimNode (public UE3 depth-first search by NodeName)", |c| {
        let Some(me) = c.this else { return Ok(Value::Object(None)) };
        let Value::Name(want) = c.arg(0)?.clone() else { return Ok(Value::Object(None)) };
        let want = c.vm.space.names.text(want).to_ascii_lowercase();
        let mut stack = vec![me];
        let mut seen = Vec::new();
        while let Some(n) = stack.pop() {
            if seen.contains(&n) || seen.len() > 4096 {
                continue;
            }
            seen.push(n);
            if let Some(Value::Name(name)) = super::world_items::read(c.vm, n, "NodeName")
                && c.vm.space.names.text(name).eq_ignore_ascii_case(&want)
            {
                return Ok(Value::Object(Some(n)));
            }
            if let Some(Value::Array(children)) = super::world_items::read(c.vm, n, "Children") {
                for ch in children.iter().rev() {
                    if let Some(Value::Object(Some(a))) = super::world_items::field(c.vm, ch, "Anim") {
                        stack.push(a);
                    }
                }
            }
        }
        Ok(Value::Object(None))
    })?;
    super::list::register(vm)?;
    for path in super::list::NOOPS {
        void_noop(vm, path, "inventory list panel (sort and labels; counted no-op)")?;
    }
    // `WillowWeapon.SelectAnimation(Animations, Optional)` (not read): picks one name of a weapon type's animation list
    // (idle, equip, put-down, reload). Stand-in: the first entry (its name, or the first name field of a struct
    // entry), None for an empty list; any random or conditional pick is not modelled. The fork's view model plays its
    // own clips (`crate::weapon::view`), so the pick only names what the world's weapon would play. UNVERIFIED.
    bind(vm, "WillowGame.WillowWeapon.SelectAnimation", "WillowWeapon.SelectAnimation (stand-in: the list's first entry)", |c| {
        let none = Value::Name(c.vm.space.names.intern("None"));
        let first = match c.arg(0)? {
            Value::Array(a) => a.first().cloned(),
            _ => None,
        };
        Ok(match first {
            Some(Value::Name(n)) => Value::Name(n),
            Some(Value::Struct(st)) => st.fields.iter().find(|f| matches!(f, Value::Name(_))).cloned().unwrap_or(none),
            _ => none,
        })
    })?;
    // Animation and sound presentation of the world's weapon: the fork's view model draws and animates the held gun
    // itself (`crate::weapon::view`), so these answer their zero and are counted. UNVERIFIED (the returned zero, a
    // duration where one is returned, is not the game's).
    for (path, what) in [
        ("WillowGame.WillowWeapon.PlayAnimation", "WillowWeapon.PlayAnimation (view model plays its own clips; counted zero)"),
        ("WillowGame.WillowWeapon.StopAnimation", "WillowWeapon.StopAnimation (counted no-op)"),
        ("WillowGame.WillowWeapon.PlayFirstPersonBodyAnimation", "WillowWeapon.PlayFirstPersonBodyAnimation (view model plays its own clips; counted zero)"),
        ("WillowGame.WillowWeapon.StopFirstPersonBodyAnimation", "WillowWeapon.StopFirstPersonBodyAnimation (counted no-op)"),
        ("WillowGame.WillowWeapon.PlayFiringSound", "WillowWeapon.PlayFiringSound (counted no-op)"),
        ("WillowGame.WillowWeapon.AddWeaponBoneControllers", "WillowWeapon.AddWeaponBoneControllers (counted no-op)"),
    ] {
        zero_noop(vm, path, what)?;
    }
    // The equip path's world layers, as `ow-package --slice-gate`'s pickup world sets them up (the hub's rulings
    // there, UNVERIFIED): an empty component registry (`SetAnimTreeTemplate`'s registry walk finds nothing) and an
    // empty scene layer (`Actor.AttachComponent` makes only its script-visible writes), each only when the world has
    // none; and the pickup at-rest body pose for a dropped weapon's pickup. A refusal is counted, not fatal.
    if vm.service::<ow_inventory::anim_tree::ComponentRegistry>().is_none()
        && let Err(e) = ow_inventory::anim_tree::add_empty_registry(vm)
    {
        note(vm, &format!("empty component registry not added: {e}"));
    }
    if vm.service::<ow_inventory::attach_mesh::SceneLayer>().is_none()
        && let Err(e) = ow_inventory::attach_mesh::add_empty_scene(vm)
    {
        note(vm, &format!("empty scene layer not added: {e}"));
    }
    if vm.service::<ow_inventory::pickup_take::AtRestBodyPose>().is_none()
        && let Err(e) = ow_inventory::pickup_take::enable_at_rest_body_pose(vm)
    {
        note(vm, &format!("pickup at-rest body pose not enabled: {e}"));
    }
    // `MissionTracker.EvaluateStat(StatId)`: re-evaluates the mission objectives that count a player stat (after a
    // weapon is equipped, `AddInventory` increments its equip stat and calls it). No mission objective counts stats
    // in the fork's world: a counted no-op. UNVERIFIED.
    void_noop(vm, "WillowGame.MissionTracker.EvaluateStat", "MissionTracker.EvaluateStat (no stat objectives tracked; counted no-op)")?;
    // `WillowInventoryManager.ReplaceHolsteredWeapon` and `SetHolsteredWeapon`: NATIVE_INVENTORY_EQUIP.md reads them as
    // presentation (the weapons shown holstered on the body), forwarded to the pawn, "no gameplay effect; may be a
    // no-op in the host". Counted no-ops (the fork draws no holstered weapons).
    void_noop(vm, "WillowGame.WillowInventoryManager.ReplaceHolsteredWeapon", "WillowInventoryManager.ReplaceHolsteredWeapon (presentation; counted no-op per NATIVE_INVENTORY_EQUIP.md)")?;
    void_noop(vm, "WillowGame.WillowInventoryManager.SetHolsteredWeapon", "WillowInventoryManager.SetHolsteredWeapon (presentation; counted no-op per NATIVE_INVENTORY_EQUIP.md)")?;
    // `ResourcePool.AddCurrentValueImpulse(Delta)` (the ammo a weapon gives back before it goes to the backpack,
    // `GiveStoredAmmoBeforeGoingToBackpack`): NATIVE_DAMAGE_DEATH.md records it as `SetCurrentValue(current + pending
    // impulse + Delta)`. Here: the pool's own `SetCurrentValue` (whatever binds it) with `GetCurrentValue() + Delta`;
    // the pending impulse is not modelled (0). UNVERIFIED in game.
    bind(vm, "Engine.ResourcePool.AddCurrentValueImpulse", "ResourcePool.AddCurrentValueImpulse (NATIVE_DAMAGE_DEATH.md rule, no pending impulse)", |c| {
        let Some(me) = c.this else { return Ok(Value::None) };
        let delta = match c.arg(0)? {
            Value::Float(x) => *x,
            _ => 0.0,
        };
        let current = match call_method(c.vm, me, "GetCurrentValue", Vec::new()) {
            Some(Value::Float(x)) => x,
            _ => return Ok(Value::None),
        };
        let _ = call_method(c.vm, me, "SetCurrentValue", vec![Value::Float(current + delta)]);
        Ok(Value::None)
    })?;
    // `WillowPlayerPawn.GetExpLevelForEquip()` and `WillowPawn.GetExpLevelForEquip()`: by the name, the level the
    // equip requirement checks compare with. Stand-in: the pawn's own `GetExpLevel()` (through the VM, whatever binds
    // it), 1 when that does not answer. Any difference between the two levels (a level-for-equip bonus) is not
    // modelled. UNVERIFIED.
    for path in ["WillowGame.WillowPlayerPawn.GetExpLevelForEquip", "WillowGame.WillowPawn.GetExpLevelForEquip"] {
        bind(vm, path, "GetExpLevelForEquip (stand-in: the pawn's GetExpLevel)", |c| {
            let Some(me) = c.this else { return Ok(Value::Int(1)) };
            Ok(match call_method(c.vm, me, "GetExpLevel", Vec::new()) {
                Some(Value::Int(n)) => Value::Int(n),
                _ => Value::Int(1),
            })
        })?;
    }
    // `InstanceDataHelper.GetFirstInstanceDataObject(Context, Name, Default)`: the behaviour lanes bind it and refuse
    // any context with instance data (NATIVE_RUN_BEHAVIORS.md open question 2). For a `WillowWeapon` context the answer
    // here is the default: the set above keeps nothing for weapons, so no entry can be found (consistent with it,
    // UNVERIFIED against the game, where the weapon keeps its part particle components). Every other context still
    // goes to the behaviour lanes' binding.
    wrap(vm, "Engine.InstanceDataHelper.GetFirstInstanceDataObject", "InstanceDataHelper.GetFirstInstanceDataObject on a weapon (stand-in: the default; nothing kept)", |c| {
        let weapon = c.vm.find_class(super::world_items::WEAPON_CLASS).ok();
        let context = ow_combat::hit::arg_object(c, 0).ok().flatten();
        let is_weapon = match (context, weapon) {
            (Some(o), Some(w)) => c.vm.space.heap.get(o).is_ok_and(|x| c.vm.space.classes.is_child_of(x.class, w)),
            _ => false,
        };
        if is_weapon {
            Some(if c.arg_count() > 2 { c.arg(2).cloned().unwrap_or(Value::Object(None)) } else { Value::Object(None) })
        } else {
            None
        }
    })?;
    Ok(())
}

/// Calls `name` on `on` by its class (and state), with `args`; its return value, `None` when missing or stopped.
pub(crate) fn call_method(vm: &mut Vm, on: ObjRef, name: &str, args: Vec<Value>) -> Option<Value> {
    let (class, state) = {
        let o = vm.space.heap.get(on).ok()?;
        (o.class, o.state)
    };
    let f = vm.find_method(class, name, state).ok()??;
    vm.call(f, Some(on), args).ok().map(|r| r.ret)
}

/// The first `RarityLevelColors` entry of the globals definition `me` whose `[MinLevel, MaxLevel]` holds `level`
/// (the band rule NATIVE_WEAPON_RULES.md section 4 and `ow_inventory::globals` record).
fn rarity_entry(vm: &Vm, me: ObjRef, level: i32) -> Option<Value> {
    use super::world_items::field;
    let Some(Value::Array(rows)) = super::world_items::read(vm, me, "RarityLevelColors") else { return None };
    rows.iter()
        .find(|r| {
            let lo = matches!(field(vm, r, "MinLevel"), Some(Value::Int(x)) if x <= level);
            let hi = matches!(field(vm, r, "MaxLevel"), Some(Value::Int(x)) if x >= level);
            lo && hi
        })
        .cloned()
}

/// `GlobalsDefinition.GetRarityForLevel(Level)` and `GetRarityColorForLevel(Level)` (not read): the band and the
/// colour of the first `RarityLevelColors` entry holding the level (the rule `GetDropLifeSpanType` has in
/// `ow_inventory::globals`, by analogy); the band's `RarityRating`, and the entry's colour field. With no entry: band
/// 0 and the first entry's colour shape zeroed. UNVERIFIED.
fn rarity_levels(vm: &mut Vm) -> Result<(), VmError> {
    fn level_arg(c: &NativeCall<'_>) -> i32 {
        match c.arg(0) {
            Ok(Value::Int(n)) => *n,
            Ok(Value::Byte(b)) => i32::from(*b),
            _ => 0,
        }
    }
    bind(vm, "WillowGame.GlobalsDefinition.GetRarityForLevel", "GlobalsDefinition.GetRarityForLevel (stand-in: the band of the first RarityLevelColors entry)", |c| {
        let Some(me) = c.this else { return Ok(Value::Byte(0)) };
        let entry = rarity_entry(c.vm, me, level_arg(c));
        Ok(match entry.and_then(|e| super::world_items::field(c.vm, &e, "RarityRating")) {
            Some(Value::Byte(b)) => Value::Byte(b),
            _ => Value::Byte(0),
        })
    })?;
    bind(vm, "WillowGame.GlobalsDefinition.GetRarityColorForLevel", "GlobalsDefinition.GetRarityColorForLevel (stand-in: the colour of the first RarityLevelColors entry)", |c| {
        let Some(me) = c.this else { return Ok(Value::None) };
        let level = level_arg(c);
        let colour_of = |vm: &Vm, e: &Value| -> Option<Value> {
            let Value::Struct(s) = e else { return None };
            let layout = vm.space.classes.struct_layout(s.ty)?;
            layout
                .fields()
                .find(|(_, d)| vm.space.names.text(d.name).to_ascii_lowercase().contains("color"))
                .and_then(|(i, _)| s.fields.get(i as usize).cloned())
        };
        if let Some(e) = rarity_entry(c.vm, me, level)
            && let Some(col) = colour_of(c.vm, &e)
        {
            return Ok(col);
        }
        let first = match super::world_items::read(c.vm, me, "RarityLevelColors") {
            Some(Value::Array(rows)) => rows.first().cloned(),
            _ => None,
        };
        Ok(first.and_then(|e| colour_of(c.vm, &e)).map(zeroed).unwrap_or(Value::None))
    })
}

/// A value of the same shape with every scalar zeroed.
fn zeroed(v: Value) -> Value {
    match v {
        Value::Struct(mut s) => {
            for f in std::rc::Rc::make_mut(&mut s).fields.iter_mut() {
                *f = zeroed(f.clone());
            }
            Value::Struct(s)
        }
        Value::Byte(_) => Value::Byte(0),
        Value::Int(_) => Value::Int(0),
        Value::Float(_) => Value::Float(0.0),
        other => other,
    }
}

/// The StatusMenu's own natives met on its open path (module documentation).
fn menu(vm: &mut Vm) -> Result<(), VmError> {
    // `WillowGFxMovie.GetCappedDisplayCurrencyAmount(CurrencyType, Amount)` (not read): by its name, the amount as the
    // menu may display it, capped. The cap is not read: the amount is answered unchanged (a value past the counter's
    // digits would show cut). UNVERIFIED.
    bind(vm, "WillowGame.WillowGFxMovie.GetCappedDisplayCurrencyAmount", "WillowGFxMovie.GetCappedDisplayCurrencyAmount (stand-in: the amount unchanged)", |c| {
        Ok(match c.arg(1)? {
            Value::Int(n) => Value::Int(*n),
            _ => Value::Int(0),
        })
    })?;
    // `WillowGFxMovie3D.AddSlidingObject(Object, Info)`: registers a clip for the 3D menu's sliding tween. The fork
    // draws the menu flat (the movie path counts `Set3DMatrices` as not modelled), so a counted no-op.
    void_noop(vm, "WillowGame.WillowGFxMovie3D.AddSlidingObject", "WillowGFxMovie3D.AddSlidingObject (3D sliding not modelled; counted no-op)")?;
    // `WillowGlobals.ResolveCustomMarkupString(Text)`: the game's `[tag]...[-tag]` markup through the globals' text
    // markup dictionary (BL2_MMO fork, decision 2026-12-16-01; `world::movies::resolve_custom_markup`). Was a stand-in
    // answering the text unchanged.
    bind(vm, "WillowGame.WillowGlobals.ResolveCustomMarkupString", "WillowGlobals.ResolveCustomMarkupString", |c| {
        let text = match c.arg(0)? {
            Value::Str(s) => s.to_string(),
            _ => String::new(),
        };
        Ok(Value::string(&crate::world::movies::resolve_custom_markup(c.vm, &text)))
    })?;
    // `Object.GetLanguage()`: the language the game runs in; the fork's movies are converted with the English
    // localization (`INT`), so `INT`. UNVERIFIED for other installs.
    bind(vm, "Core.Object.GetLanguage", "Object.GetLanguage (stand-in: INT, the localization the movies use)", |_| Ok(Value::string("INT")))?;
    Ok(())
}

/// The world weapon's animation nodes (its first-person mesh's tree, set up when it is equipped). The fork draws and
/// animates the held gun with its own view model (`crate::weapon::view`), so these keep only the script-visible
/// fields public UE3 gives them (UNVERIFIED for BL2): `SetAnim(Name)` stores `AnimSeqName` (the sequence lookup in
/// the mesh's animation sets is not done: `AnimSeq` is left as it is); `PlayAnim(bLoop, Rate, StartTime)` sets
/// `bPlaying`, `bLooping` and `Rate`; `StopAnim()` clears `bPlaying`; the rest answer their zero, counted.
fn anim_nodes(vm: &mut Vm) -> Result<(), VmError> {
    use super::world_items::write;
    bind(vm, "Engine.AnimNodeSequence.SetAnim", "AnimNodeSequence.SetAnim (stand-in: AnimSeqName kept, no sequence lookup)", |c| {
        if let (Some(me), Value::Name(n)) = (c.this, c.arg(0)?.clone()) {
            let _ = write(c.vm, me, "AnimSeqName", Value::Name(n));
        }
        Ok(Value::None)
    })?;
    bind(vm, "Engine.AnimNodeSequence.PlayAnim", "AnimNodeSequence.PlayAnim (stand-in: bPlaying, bLooping, Rate kept)", |c| {
        if let Some(me) = c.this {
            let looping = matches!(c.arg(0), Ok(Value::Bool(true)));
            let _ = write(c.vm, me, "bPlaying", Value::Bool(true));
            let _ = write(c.vm, me, "bLooping", Value::Bool(looping));
            if let Ok(Value::Float(r)) = c.arg(1) {
                let r = *r;
                let _ = write(c.vm, me, "Rate", Value::Float(r));
            }
        }
        Ok(Value::None)
    })?;
    bind(vm, "Engine.AnimNodeSequence.StopAnim", "AnimNodeSequence.StopAnim (stand-in: bPlaying cleared)", |c| {
        if let Some(me) = c.this {
            let _ = write(c.vm, me, "bPlaying", Value::Bool(false));
        }
        Ok(Value::None)
    })?;
    for (path, what) in [
        ("Engine.AnimNodeSequence.SetPosition", "AnimNodeSequence.SetPosition (counted no-op)"),
        ("Engine.AnimNodeSequence.GetAnimPlaybackLength", "AnimNodeSequence.GetAnimPlaybackLength (no sequence; counted zero)"),
        ("Engine.AnimNodeSequence.GetNormalizedPosition", "AnimNodeSequence.GetNormalizedPosition (counted zero)"),
        ("Engine.AnimNodeSequence.GetTimeLeft", "AnimNodeSequence.GetTimeLeft (counted zero)"),
        ("Engine.AnimNodeSequence.ReplayAnim", "AnimNodeSequence.ReplayAnim (counted no-op)"),
    ] {
        zero_noop(vm, path, what)?;
    }
    Ok(())
}

/// Queries the HUD's and the controller's ticks start to ask once the world's pawn holds a weapon (before, their
/// branches never reached them). Public UE3 declarations; readings UNVERIFIED for BL2:
/// - `Pawn.IsFirstPerson()`: true for a pawn whose controller is a local player's (the fork plays first person and
///   has no behind view), false for any other pawn;
/// - `PlayerController.IsMoveInputIgnored()`: the controller's `bIgnoreMoveInput` above 0 (public UE3's script body
///   of the same name).
fn held_weapon_queries(vm: &mut Vm) -> Result<(), VmError> {
    bind(vm, "Engine.Pawn.IsFirstPerson", "Pawn.IsFirstPerson (stand-in: true for the local player's pawn)", |c| {
        let Some(me) = c.this else { return Ok(Value::Bool(false)) };
        let local = c.vm.service::<ow_world::actors::Actors>().and_then(|a| a.try_borrow().ok().map(|a| a.local_players().to_vec())).unwrap_or_default();
        let controller = super::world_items::object(c.vm, me, "Controller");
        Ok(Value::Bool(controller.is_some_and(|pc| local.contains(&pc))))
    })?;
    bind(vm, "Engine.PlayerController.IsMoveInputIgnored", "PlayerController.IsMoveInputIgnored (public UE3: bIgnoreMoveInput > 0)", |c| {
        let Some(me) = c.this else { return Ok(Value::Bool(false)) };
        Ok(Value::Bool(match super::world_items::read(c.vm, me, "bIgnoreMoveInput") {
            Some(Value::Byte(b)) => b > 0,
            Some(Value::Int(i)) => i > 0,
            Some(Value::Bool(b)) => b,
            _ => false,
        }))
    })?;
    Ok(())
}

/// A world weapon's card numbers from its own fields (`InstantHitDamage[0]`, `FireInterval[0]`,
/// `ProjectilesPerShot`, `ReloadTime`, `ClipSize`); `None` without a damage or fire interval value.
fn world_weapon_numbers(vm: &Vm, w: ObjRef) -> Option<super::model::CardNumbers> {
    let first_float = |name: &str| match super::world_items::read(vm, w, name)? {
        Value::Array(a) => match a.first()? {
            Value::Float(f) => Some(f64::from(*f)),
            _ => None,
        },
        Value::Float(f) => Some(f64::from(f)),
        _ => None,
    };
    let number = |name: &str| match super::world_items::read(vm, w, name)? {
        Value::Float(f) => Some(f64::from(f)),
        Value::Int(i) => Some(f64::from(i)),
        Value::Byte(b) => Some(f64::from(b)),
        _ => None,
    };
    let damage = first_float("InstantHitDamage").filter(|d| d.is_finite() && *d > 0.0)?;
    let fire_interval = first_float("FireInterval").filter(|f| f.is_finite() && *f > 0.0)?;
    Some(super::model::CardNumbers {
        damage,
        projectiles: number("ProjectilesPerShot"),
        fire_interval,
        clip_size: number("ClipSize").map(|c| c as i32),
        reload_time: number("ReloadTime"),
    })
}

/// The item card's natives (`ItemCardGFxObject.SetItemCardEx` and the weapon's `IItemCardable` side).
fn card(vm: &mut Vm) -> Result<(), VmError> {
    // `WillowWeapon.GetInventoryStatNumberData(out TopStats, CompareAgainst, WPC)` (not read): the card's stat rows.
    // Stand-in: the rows lane R8-UPINV ported from upstream (`crate::inventory::model::card`: Damage, Fire Rate,
    // Reload Speed, Magazine Size with upstream's card rounding), for the loadout weapon whose definition data this
    // weapon has (`world_items::key_of_weapon`), with the compare arrows against `CompareAgainst` the same way. Which
    // rows the native picks, its labels (localized), icons and rounding are not read. UNVERIFIED.
    bind(vm, "WillowGame.WillowWeapon.GetInventoryStatNumberData", "WillowWeapon.GetInventoryStatNumberData (stand-in: R8's ported rows)", |c| {
        let Some(me) = c.this else { return Ok(Value::None) };
        let kind = c.vm.function(c.function).and_then(|d| d.params.first().map(|p| p.kind.clone()));
        let Some(ow_object::layout::PropKind::Array(inner)) = kind else { return Ok(Value::None) };
        let zero = c.vm.space.classes.zero_value(&inner);
        let inv = super::model::published();
        let card_of = |vm: &Vm, w: ObjRef| -> Option<super::model::Card> {
            let from_loadout = super::world_items::key_of_weapon(vm, w).and_then(|key| {
                inv.as_ref()?.items.iter().find(|i| super::world_items::key_of_item(i) == key).map(super::model::card)
            });
            // BL2_MMO fork (decision 2026-12-11-14): a weapon the loadout does not hold (a shop's, a drop's) gets the
            // same rows from its own initialized fields: `InstantHitDamage[0]`, `FireInterval[0]`,
            // `ProjectilesPerShot`, `ReloadTime`, `ClipSize`. UNVERIFIED, as the rows themselves are.
            from_loadout.or_else(|| {
                let rows = super::model::stat_rows(&world_weapon_numbers(vm, w)?);
                Some(super::model::Card { stats: rows, ..Default::default() })
            })
        };
        let Some(card) = card_of(c.vm, me) else {
            note(c.vm, "WillowWeapon.GetInventoryStatNumberData: no loadout weapon with this definition data (no rows)");
            return Ok(Value::None);
        };
        let other = ow_combat::hit::arg_object(c, 1)?.filter(|o| *o != me).and_then(|o| card_of(c.vm, o));
        let mut rows = Vec::new();
        for row in &card.stats {
            let arrow = other.as_ref().map_or(super::model::CompareArrow::None, |o| super::model::compare(row, &o.stats));
            let byte = match arrow {
                super::model::CompareArrow::None => 0u8,
                super::model::CompareArrow::Better => 1,
                super::model::CompareArrow::Worse => 2,
                super::model::CompareArrow::Equal => 3,
            };
            let mut v = zero.clone();
            for (name, value) in [
                ("LabelText", Value::string(row.label)),
                ("ValueText", Value::string(&row.display)),
                ("CompareArrow", Value::Byte(byte)),
                ("AuxText", Value::string("")),
                ("IconName", Value::string(row.icon)),
            ] {
                if let Some(n) = with_field(c.vm, &v, name, value) {
                    v = n;
                }
            }
            rows.push(v);
        }
        c.set_out(0, Value::Array(std::rc::Rc::new(rows)))?;
        Ok(Value::None)
    })?;
    // `GenerateFunStatsText()`: the red text of the card, from the parts' presentations; not read, so empty (the card
    // shows no red text). UNVERIFIED.
    for path in ["WillowGame.WillowWeapon.GenerateFunStatsText", "WillowGame.WillowItem.GenerateFunStatsText"] {
        bind(vm, path, "GenerateFunStatsText (stand-in: no red text)", |_| Ok(Value::string("")))?;
    }
    // `WillowInventory.GetCurrencyTypeInventoryIsValuedIn()`: credits (0) for every item here; an Eridium-valued item
    // (the Black Market's) would be 1. UNVERIFIED.
    bind(vm, "Engine.WillowInventory.GetCurrencyTypeInventoryIsValuedIn", "WillowInventory.GetCurrencyTypeInventoryIsValuedIn (stand-in: credits)", |_| Ok(Value::Byte(0)))?;
    // `WillowInventory.GetMonetaryValue()`: the `MonetaryValue` `ComputeValueOfParts` stored (NATIVE_INVENTORY_VALUE.md
    // section 1), 0 when unset. UNVERIFIED (whether the getter adds a multiplier).
    bind(vm, "Engine.WillowInventory.GetMonetaryValue", "WillowInventory.GetMonetaryValue (stand-in: the stored MonetaryValue)", |c| {
        Ok(match c.this.and_then(|me| super::world_items::read(c.vm, me, "MonetaryValue")) {
            Some(Value::Int(n)) => Value::Int(n),
            Some(Value::Float(f)) => Value::Int(f as i32),
            _ => Value::Int(0),
        })
    })?;
    // `IsDLCRequirementMet(WPC)`: true (the fork's weapons come from the base game's packages here);
    // `GetDLCRestrictedMessage`: empty. UNVERIFIED.
    bind(vm, "Engine.WillowInventory.IsDLCRequirementMet", "WillowInventory.IsDLCRequirementMet (stand-in: true)", |_| Ok(Value::Bool(true)))?;
    bind(vm, "Engine.WillowInventory.GetDLCRestrictedMessage", "WillowInventory.GetDLCRestrictedMessage (stand-in: empty)", |_| Ok(Value::string("")))?;
    // Presentation natives of the card and the cells: the rainbow card's HUD registration, render-target thumbnails
    // (the fork draws its own 3D thumbnails, `crate::inventory::thumbs`), the 3D menu's focus and panning. Counted
    // zero answers.
    for (path, what) in [
        ("WillowGame.ItemCardGFxObject.RegisterRainbowCardToHUD", "ItemCardGFxObject.RegisterRainbowCardToHUD (counted no-op)"),
        ("WillowGame.ItemCardGFxObject.UnregisterRainbowCardToHUD", "ItemCardGFxObject.UnregisterRainbowCardToHUD (counted no-op)"),
        ("WillowGame.WillowGFxMovie.GetRecommendedThumbnail", "WillowGFxMovie.GetRecommendedThumbnail (no render-target thumbnails; None)"),
        ("GearboxFramework.GearboxGFxMovie.SetExternalTexture", "GearboxGFxMovie.SetExternalTexture (no render-target thumbnails; counted zero)"),
        ("WillowGame.WillowGFxMovie3D.FocusOn", "WillowGFxMovie3D.FocusOn (3D focus not modelled; counted no-op)"),
        ("WillowGame.WillowGFxMovie3D.ClearSplitscreenPanningCache", "WillowGFxMovie3D.ClearSplitscreenPanningCache (counted no-op)"),
    ] {
        zero_noop(vm, path, what)?;
    }
    Ok(())
}

/// Replaces the binding at `path` with one that answers `f`'s value when it has one (counted as `what`), and runs
/// the earlier binding otherwise. Nothing when the function is missing or not bound.
pub(crate) fn wrap(vm: &mut Vm, path: &str, what: &'static str, f: impl Fn(&mut NativeCall<'_>) -> Option<Value> + 'static) -> Result<(), VmError> {
    let Ok(id) = vm.find_function(path) else { return Ok(()) };
    let Some(key) = vm.function(id).and_then(|d| d.native_key.clone()) else { return Ok(()) };
    let package = path.split('.').next().unwrap_or_default().to_string();
    let Some(old) = vm.native_in(&package, &key) else {
        return bind(vm, path, what, move |c| Ok(f(c).unwrap_or(Value::None)));
    };
    vm.replace_native_for(
        id,
        std::rc::Rc::new(move |c: &mut NativeCall<'_>| match f(c) {
            Some(v) => {
                note(c.vm, what);
                Ok(v)
            }
            None => old(c),
        }),
    )
}

/// An init-data property of `holder` evaluated with `holder` itself as context, truncated toward zero; 0 when the
/// class declares none or it does not evaluate.
fn init_trunc(vm: &mut Vm, holder: ObjRef, name: &str) -> i64 {
    if vm.defs.is_unloaded(&vm.space, holder) {
        let _ = vm.defs.ensure_loaded(&mut vm.space, holder);
        let log = vm.defs.take_log();
        vm.log.extend(log);
    }
    let Some(v) = super::world_items::read(vm, holder, name) else { return 0 };
    let Ok(data) = ow_attr::eval::init_data(&vm.space, &v) else { return 0 };
    let attrs = vm.attrs.clone();
    match attrs.evaluate_init(&data, Some(holder), None, &mut ow_attr::api::EvalCx::new(vm)) {
        Ok(x) if x.is_finite() => f64::from(x).trunc() as i64,
        _ => 0,
    }
}

/// `WillowWeapon.StaticCalculateWeaponRarityLevel(DefinitionData)` and `WillowItem.StaticCalculateItemRarityLevel`
/// (neither read): by their names, the rarity level of definition data. Answered with the `RarityLevel` rule that
/// NATIVE_INVENTORY_VALUE.md section 2 records for `ComputeValueOfParts` (the definition's `BaseRarity` plus each
/// filled part's and name part's `Rarity`, each evaluated with its own object as context and truncated); that the
/// static functions use the same rule is this lane's reading, UNVERIFIED. The item's mission-item exception is not
/// applied (no mission item reaches the inventory here).
fn rarity(vm: &mut Vm) -> Result<(), VmError> {
    fn level(c: &mut NativeCall<'_>, definition: &str, slots: &[&str]) -> Value {
        let data = c.arg(0).cloned().unwrap_or(Value::None);
        let obj = |vm: &Vm, n: &str| match super::world_items::field(vm, &data, n) {
            Some(Value::Object(o)) => o,
            _ => None,
        };
        let mut total = 0i64;
        if let Some(d) = obj(c.vm, definition) {
            total += init_trunc(c.vm, d, "BaseRarity");
        }
        let parts: Vec<ObjRef> = slots.iter().filter_map(|s| obj(c.vm, s)).collect();
        for p in parts {
            total += init_trunc(c.vm, p, "Rarity");
        }
        Value::Int(i32::try_from(total).unwrap_or(0))
    }
    const WEAPON_SLOTS: [&str; 11] = [
        "BodyPartDefinition",
        "GripPartDefinition",
        "BarrelPartDefinition",
        "SightPartDefinition",
        "StockPartDefinition",
        "ElementalPartDefinition",
        "Accessory1PartDefinition",
        "Accessory2PartDefinition",
        "MaterialPartDefinition",
        "PrefixPartDefinition",
        "TitlePartDefinition",
    ];
    const ITEM_SLOTS: [&str; 10] = [
        "AlphaItemPartDefinition",
        "BetaItemPartDefinition",
        "GammaItemPartDefinition",
        "DeltaItemPartDefinition",
        "EpsilonItemPartDefinition",
        "ZetaItemPartDefinition",
        "EtaItemPartDefinition",
        "ThetaItemPartDefinition",
        "MaterialItemPartDefinition",
        "PrefixItemNamePartDefinition",
    ];
    bind(vm, "WillowGame.WillowWeapon.StaticCalculateWeaponRarityLevel", "WillowWeapon.StaticCalculateWeaponRarityLevel (NATIVE_INVENTORY_VALUE.md section 2 rule)", |c| {
        Ok(level(c, "WeaponTypeDefinition", &WEAPON_SLOTS))
    })?;
    bind(vm, "WillowGame.WillowItem.StaticCalculateItemRarityLevel", "WillowItem.StaticCalculateItemRarityLevel (NATIVE_INVENTORY_VALUE.md section 2 rule)", |c| {
        let mut slots = ITEM_SLOTS.to_vec();
        slots.push("TitleItemNamePartDefinition");
        Ok(level(c, "ItemDefinition", &slots))
    })
}

/// One `AttributeExpressionData` struct value as `ow-attr`'s expression; `None` for a value of another shape.
fn expr_of(vm: &Vm, v: &Value) -> Option<ow_attr::api::ExprData> {
    use super::world_items::field;
    let byte = |n: &str| match field(vm, v, n)? {
        Value::Byte(b) => Some(i64::from(b)),
        _ => None,
    };
    let obj = |n: &str| match field(vm, v, n)? {
        Value::Object(o) => Some(o),
        _ => None,
    };
    Some(ow_attr::api::ExprData {
        attribute_operand1: obj("AttributeOperand1")?,
        comparison_operator: ow_attr::api::Comparison::from_raw(byte("ComparisonOperator")?)?,
        operand2_usage: ow_attr::api::Operand2Usage::from_raw(byte("Operand2Usage")?)?,
        attribute_operand2: obj("AttributeOperand2")?,
        constant_operand2: match field(vm, v, "ConstantOperand2")? {
            Value::Float(x) => x,
            _ => return None,
        },
    })
}

/// `ExplosionCollectionDefinition.GetExplosion(Context)` (not read by this lane): the rule recorded in
/// WEAPON_PROJECTILES.md section 8 (a native read of 2026-11-03, `UNVERIFIED` in game except the one live number it
/// reproduces): the collection's `Explosions` entries in order, the first whose `Expression` holds with the context
/// as the attribute source gives its `Explosion`; None when none holds. An entry whose expression does not read
/// (another shape) is skipped and counted.
fn get_explosion(vm: &mut Vm) -> Result<(), VmError> {
    bind(vm, "WillowGame.ExplosionCollectionDefinition.GetExplosion", "ExplosionCollectionDefinition.GetExplosion (WEAPON_PROJECTILES.md section 8 rule)", |c| {
        let Some(me) = c.this else { return Ok(Value::Object(None)) };
        let context = ow_combat::hit::arg_object(c, 0)?;
        let Some(Value::Array(entries)) = super::world_items::read(c.vm, me, "Explosions") else { return Ok(Value::Object(None)) };
        let sys = c.vm.attrs.clone();
        for e in entries.iter() {
            let Some(expr) = super::world_items::field(c.vm, e, "Expression") else { continue };
            if let Value::Object(Some(evaluator)) = expr {
                // An evaluator object (`AttributeExpressionEvaluator` and kin): its own `Evaluate(Context)`.
                if matches!(call_method(c.vm, evaluator, "Evaluate", vec![Value::Object(context)]), Some(Value::Bool(true))) {
                    return Ok(match super::world_items::field(c.vm, e, "Explosion") {
                        Some(Value::Object(o)) => Value::Object(o),
                        _ => Value::Object(None),
                    });
                }
                continue;
            }
            let exprs: Vec<ow_attr::api::ExprData> = match &expr {
                Value::Array(a) => a.iter().filter_map(|x| expr_of(c.vm, x)).collect(),
                other => match expr_of(c.vm, other) {
                    Some(x) => vec![x],
                    None => {
                        let shape = match other {
                            Value::Struct(st) => c.vm.space.classes.struct_layout(st.ty).map(|l| {
                                l.fields().map(|(_, d)| c.vm.space.names.text(d.name).to_string()).collect::<Vec<_>>().join(",")
                            }).unwrap_or_default(),
                            v => v.kind_name().to_string(),
                        };
                        note(c.vm, &format!("ExplosionCollectionDefinition.GetExplosion: an entry's Expression did not read (skipped; {shape})"));
                        continue;
                    }
                },
            };
            let holds = sys
                .expressions_hold(&exprs, ow_attr::api::ExprMode::And, context, None, &mut ow_attr::api::EvalCx::new(c.vm))
                .unwrap_or(false);
            if holds {
                return Ok(match super::world_items::field(c.vm, e, "Explosion") {
                    Some(Value::Object(o)) => Value::Object(o),
                    _ => Value::Object(None),
                });
            }
        }
        Ok(Value::Object(None))
    })
}

/// A struct value with field `name` replaced (a copy).
pub(crate) fn with_field(vm: &Vm, v: &Value, name: &str, new: Value) -> Option<Value> {
    let Value::Struct(s) = v else { return None };
    let layout = vm.space.classes.struct_layout(s.ty)?;
    let (i, _) = layout.fields().find(|(_, d)| vm.space.names.text(d.name).eq_ignore_ascii_case(name))?;
    let mut out = v.clone();
    if let Value::Struct(o) = &mut out {
        *std::rc::Rc::make_mut(o).fields.get_mut(i as usize)? = new;
    }
    Some(out)
}

/// `InstanceDataHelper.SetInstanceDataState(Owner, DataSet, Data, bReplicate)` (its body was not read).
fn instance_data(vm: &mut Vm) -> Result<(), VmError> {
    // Stored nothing: `GetFirstInstanceDataObject` is bound by the behaviour lanes and refuses a context whose
    // instance data is not empty (its open question), and what the weapon stores here are its parts' first-person
    // particle components, which the fork does not draw from world components. So the set is a counted no-op that
    // answers true (added). UNVERIFIED.
    bind(vm, "Engine.InstanceDataHelper.SetInstanceDataState", "InstanceDataHelper.SetInstanceDataState (part particle components not kept; counted no-op answering true)", |_| Ok(Value::Bool(true)))?;
    Ok(())
}
