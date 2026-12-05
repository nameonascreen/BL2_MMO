//! Owner: BL2_MMO fork. Two actor collision natives in `ParityMode::Off` that no NATIVE note covers, coded from the
//! records nearest them. AI-assisted (Claude Code, BL2_MMO fork). **UNVERIFIED**: neither was read in the executable.
//!
//! - `Actor.SetCollisionAndCollisionType(byte CollisionType)`: the interactive objects' `InitializeFromDefinition`
//!   passes its definition's `CollisionType` (an `Actor.ECollisionType`). Coded as the name says: the actor's own
//!   `CollisionType` is set to the value, and the value's row of the collision table recorded for body composition
//!   (NATIVE_INITIALIZE_BODY_COMPOSITION.md section 4.1, step 5; `ow_world`'s `collision_flags`) is applied to the
//!   actor's `CollisionComponent` (its flags set and cleared, when it is a `PrimitiveComponent`) and to the actor (its
//!   flags set). That the actor-level native uses the same table is the stand-in. The host's collision is built from
//!   the placements at load, so these writes change what script reads, not what the pawn collides with.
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
