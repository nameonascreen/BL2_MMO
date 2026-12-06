//! Owner: BL2_MMO fork. Actor, component and station natives in `ParityMode::Off` that no NATIVE note covers, coded from
//! records nearest them. AI-assisted (Claude Code, BL2_MMO fork). **UNVERIFIED**: neither was read in the executable.
//!
//! - `Actor.SetCollisionAndCollisionType(byte CollisionType)`: the interactive objects' `InitializeFromDefinition`
//!   passes its definition's `CollisionType` (an `Actor.ECollisionType`). Coded as the name says: the actor's own
//!   `CollisionType` is set to the value, and the value's row of the collision table recorded for body composition
//!   (NATIVE_INITIALIZE_BODY_COMPOSITION.md section 4.1, step 5; `ow_world`'s `collision_flags`) is applied to the
//!   actor's `CollisionComponent` (its flags set and cleared, when it is a `PrimitiveComponent`) and to the actor (its
//!   flags set). That the actor-level native uses the same table is the stand-in. The host's collision is built from
//!   the placements at load, so these writes change what script reads, not what the pawn collides with.
//! - `Actor.SetTickGroup(byte NewTickGroup)` (stock UE3, `ETickingGroup`): the actor's `TickGroup` is set to the
//!   value. The engine also moves the actor between its per-group tick lists; the host ticks its actors in its own
//!   order and keeps no such lists, so the field is the whole effect here (UNVERIFIED as to any other write).
//! - `PrimitiveComponent.GetRootBodyInstance()`: None. The host makes no rigid bodies (the `InitializeRBPhys`
//!   natives are its counted no-ops, `host_noops.rs`), so no component has a root body instance; the answer follows
//!   from that layer being absent and changes when one is built.
//! - `TravelStation.GetTravelStationDefinition()` and its `FastTravelStation` and `LevelTravelStation` overrides: the
//!   station's own `TravelDefinition` (the field each override's class declares), None for a class without one (the
//!   base, which `ResurrectTravelStation` uses). A getter by its name and the fields beside it.
//! - `MissionTracker.RegisterLevelTransition(LevelTransition, TargetLevel)`: the pair is appended to the tracker's
//!   `LevelTransitions` (an array of `LevelTransitionData { LevelTransition, TargetLevel }`, the struct whose members
//!   are the native's two parameters by name), once: a pair already listed is not added again (UNVERIFIED). The level
//!   travel stations call it from `PostBeginPlay`; mission waypoints toward another level read the list.
//! - `MissionTracker.RegisterMissionDirector(MissionDirector)` and `UnregisterMissionDirector(MissionDirector)`: the
//!   director is added to the tracker's `MissionDirectors` (once) or removed from it. The minimap and the mission
//!   markers read the list (UNVERIFIED: the list's other bookkeeping, if any, is not read).
//! - `MissionDefinition.CanBeFailed()`: the mission's `bCanBeFailed` (a getter by its name and the field beside it).
//! - `BehaviorVolume.IsWaterVolume()`: the volume's `bWaterVolume` (the stock `PhysicsVolume` field it inherits), by
//!   the name. A class without that field keeps the gap (`NotYet`).

use ow_core::NotYet;
use ow_object::ids::{ObjRef, PropAddr};
use ow_object::value::Value;
use ow_vm::api::{NativeCall, Vm};
use ow_vm::error::VmError;

const RECORD: &str = "docs/fork/FORK_NOTES.md";

pub fn register(vm: &mut Vm) -> Result<(), VmError> {
    ow_combat::hit::bind_fn(vm, "Engine.Actor.SetCollisionAndCollisionType", set_collision_and_collision_type)?;
    ow_combat::hit::bind_fn(vm, "WillowGame.BehaviorVolume.IsWaterVolume", is_water_volume)?;
    ow_combat::hit::bind_fn(vm, "Engine.PrimitiveComponent.GetRootBodyInstance", |_| Ok(Value::Object(None)))?;
    ow_combat::hit::bind_fn(vm, "WillowGame.MissionTracker.RegisterLevelTransition", register_level_transition)?;
    ow_combat::hit::bind_fn(vm, "WillowGame.MissionTracker.RegisterMissionDirector", |c| director_list(c, true))?;
    ow_combat::hit::bind_fn(vm, "WillowGame.MissionTracker.UnregisterMissionDirector", |c| director_list(c, false))?;
    ow_combat::hit::bind_fn(vm, "WillowGame.MissionDefinition.CanBeFailed", |c| {
        let Some(me) = c.this else { return Ok(Value::Bool(false)) };
        match read(c.vm, me, "bCanBeFailed") {
            Some(Value::Bool(b)) => Ok(Value::Bool(b)),
            _ => Err(NotYet::not_read("MissionDefinition.CanBeFailed: a mission without bCanBeFailed", RECORD).into()),
        }
    })?;
    for path in [
        "WillowGame.TravelStation.GetTravelStationDefinition",
        "WillowGame.FastTravelStation.GetTravelStationDefinition",
        "WillowGame.LevelTravelStation.GetTravelStationDefinition",
    ] {
        ow_combat::hit::bind_fn(vm, path, |c| {
            let Some(me) = c.this else { return Ok(Value::Object(None)) };
            Ok(match read(c.vm, me, "TravelDefinition") {
                Some(v @ Value::Object(_)) => v,
                _ => Value::Object(None),
            })
        })?;
    }
    ow_combat::hit::bind_fn(vm, "Engine.Actor.SetTickGroup", |c| {
        let Some(me) = c.this else { return Ok(Value::None) };
        let group = match c.arg(0)? {
            Value::Byte(b) => *b,
            Value::Int(i) => u8::try_from(*i).unwrap_or(0),
            _ => return Ok(Value::None),
        };
        write(c.vm, me, "TickGroup", Value::Byte(group))?;
        Ok(Value::None)
    })?;
    Ok(())
}

fn read(vm: &Vm, o: ObjRef, name: &str) -> Option<Value> {
    let class = vm.space.heap.get(o).ok()?.class;
    let p = vm.space.prop(class, name)?;
    vm.space.read(o, PropAddr::scalar(p)).ok().cloned()
}

/// Writes `name` on `o` when its class declares it; a class without it is skipped.
fn write(vm: &mut Vm, o: ObjRef, name: &str, v: Value) -> Result<(), VmError> {
    let class = vm.space.heap.get(o)?.class;
    if let Some(p) = vm.space.prop(class, name) {
        vm.space.write(o, PropAddr::scalar(p), v)?;
    }
    Ok(())
}

fn is_primitive(vm: &mut Vm, o: ObjRef) -> bool {
    let Ok(primitive) = vm.find_class("Engine.PrimitiveComponent") else { return false };
    let Ok(obj) = vm.space.heap.get(o) else { return false };
    vm.space.classes.is_child_of(obj.class, primitive)
}

fn set_collision_and_collision_type(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let Some(me) = c.this else { return Ok(Value::None) };
    let t = match c.arg(0)? {
        Value::Byte(b) => *b,
        Value::Int(i) => u8::try_from(*i).unwrap_or(u8::MAX),
        _ => 0,
    };
    write(c.vm, me, "CollisionType", Value::Byte(t))?;
    let (on, off, owner_on) = ow_world::world::body_composition::collision_flags(t);
    if let Some(Value::Object(Some(component))) = read(c.vm, me, "CollisionComponent")
        && is_primitive(c.vm, component)
    {
        for f in on {
            write(c.vm, component, f, Value::Bool(true))?;
        }
        for f in off {
            write(c.vm, component, f, Value::Bool(false))?;
        }
    }
    for f in owner_on {
        write(c.vm, me, f, Value::Bool(true))?;
    }
    Ok(Value::None)
}

fn is_water_volume(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let Some(me) = c.this else { return Ok(Value::Bool(false)) };
    match read(c.vm, me, "bWaterVolume") {
        Some(Value::Bool(b)) => Ok(Value::Bool(b)),
        _ => Err(NotYet::not_read("BehaviorVolume.IsWaterVolume: a volume without bWaterVolume", RECORD).into()),
    }
}

fn register_level_transition(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let Some(me) = c.this else { return Ok(Value::None) };
    let transition = c.arg(0)?.clone();
    let level = c.arg(1)?.clone();
    let class = c.vm.space.heap.get(me)?.class;
    let Some(p) = c.vm.space.prop(class, "LevelTransitions") else {
        return Err(NotYet::not_read("MissionTracker.RegisterLevelTransition: a tracker without LevelTransitions", RECORD).into());
    };
    let Some(ow_object::layout::PropKind::Array(inner)) = c.vm.space.classes.decl(p).map(|d| d.kind.clone()) else {
        return Err(NotYet::not_read("MissionTracker.RegisterLevelTransition: LevelTransitions is not an array", RECORD).into());
    };
    let ow_object::layout::PropKind::Struct(ty) = *inner else {
        return Err(NotYet::not_read("MissionTracker.RegisterLevelTransition: LevelTransitions holds no structs", RECORD).into());
    };
    let Value::Struct(zero) = c.vm.space.classes.zero_value(&ow_object::layout::PropKind::Struct(ty)) else {
        return Ok(Value::None);
    };
    let Some(layout) = c.vm.space.classes.struct_layout(ty) else { return Ok(Value::None) };
    let slot = |name: &str| {
        layout.fields().find(|(_, d)| c.vm.space.names.text(d.name).eq_ignore_ascii_case(name)).map(|(i, _)| i as usize)
    };
    let (Some(ts), Some(ls)) = (slot("LevelTransition"), slot("TargetLevel")) else {
        return Err(NotYet::not_read("MissionTracker.RegisterLevelTransition: LevelTransitionData's members", RECORD).into());
    };
    let mut fields = zero.fields.clone();
    fields[ts] = transition;
    fields[ls] = level;
    let entry = Value::structure(ty, fields);
    let mut list = match c.vm.space.read(me, PropAddr::scalar(p))? {
        Value::Array(items) => items.as_ref().clone(),
        _ => Vec::new(),
    };
    if !list.contains(&entry) {
        list.push(entry);
        c.vm.space.write(me, PropAddr::scalar(p), Value::array(list))?;
    }
    Ok(Value::None)
}

fn director_list(c: &mut NativeCall<'_>, add: bool) -> Result<Value, VmError> {
    let Some(me) = c.this else { return Ok(Value::None) };
    let director = c.arg(0)?.clone();
    if matches!(director, Value::Interface(None) | Value::Object(None) | Value::None) {
        return Ok(Value::None);
    }
    let class = c.vm.space.heap.get(me)?.class;
    let Some(p) = c.vm.space.prop(class, "MissionDirectors") else {
        return Err(NotYet::not_read("MissionTracker: a tracker without MissionDirectors", RECORD).into());
    };
    let mut list = match c.vm.space.read(me, PropAddr::scalar(p))? {
        Value::Array(items) => items.as_ref().clone(),
        _ => Vec::new(),
    };
    // As the array's element kind: an interface list holds interface values (the argument may come as an object).
    let director = match (c.vm.space.classes.decl(p).map(|d| d.kind.clone()), director) {
        (Some(ow_object::layout::PropKind::Array(inner)), Value::Object(o))
            if matches!(*inner, ow_object::layout::PropKind::Interface { .. }) =>
        {
            Value::Interface(o)
        }
        (Some(ow_object::layout::PropKind::Array(inner)), Value::Interface(o))
            if matches!(*inner, ow_object::layout::PropKind::Object { .. }) =>
        {
            Value::Object(o)
        }
        (_, d) => d,
    };
    let same = |v: &Value| ow_object::value::same_value(v, &director);
    let before = list.len();
    if add {
        if !list.iter().any(same) {
            list.push(director);
        }
    } else {
        list.retain(|v| !same(v));
    }
    if list.len() != before {
        c.vm.space.write(me, PropAddr::scalar(p), Value::array(list))?;
    }
    Ok(Value::None)
}
