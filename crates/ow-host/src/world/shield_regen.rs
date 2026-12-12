//! BL2_MMO fork (AI-assisted, Claude Code). Shield pools refill over time: decision 2026-12-12-04.
//!
//! A `ResourcePool`'s regeneration is native and per tick in the game, and it has not been read (NATIVE_RESOURCE_POOL_
//! IDLE.md, "Not read": `GetTotalRegenRate`, `GetCurrentPulseSpeed` and the pool's tick). Without it no shield ever
//! filled: the player's shield pool was created empty and stayed at 0. This is a host stand-in, UNVERIFIED, for shield
//! pools only (`ShieldResourcePool`), from what the notes do say:
//!
//! - the idle delay is `HasIdleDelayPassed`'s rule (NATIVE_RESOURCE_POOL_IDLE.md): passed when `PoolIdleDelayStartTime`
//!   is 0 or below, or the world time has reached `PoolIdleDelayStartTime + OnIdleRegenerationDelay`; the stamp is
//!   left as it is here (the native clears it when asked; nothing here asks);
//! - while the delay has passed the pool gains `OnIdleRegenerationRate` per second, and `ActiveRegenerationRate` per
//!   second always (both the attribute fields' current values), up to `MaxValue`;
//! - the value is written to `CurrentValue` directly, not through `SetCurrentValue`, which would restart the idle
//!   timer and so stop the refill it is part of.
//!
//! How the game combines the rates, whether it pulses, and whether a pool starts full are not read.

use ow_object::ids::{ObjRef, PropAddr};
use ow_object::value::Value;
use ow_vm::api::Vm;

fn float(vm: &Vm, o: ObjRef, name: &str) -> Option<f32> {
    let class = vm.space.heap.get(o).ok()?.class;
    let p = vm.space.prop(class, name)?;
    match vm.space.read(o, PropAddr::scalar(p)).ok()? {
        Value::Float(f) => Some(*f),
        _ => None,
    }
}

/// The world time (`WorldInfo.TimeSeconds`) by the first pool's `GetTimeSeconds` stand-in: the pools' own clock.
fn world_time(vm: &Vm, pool: ObjRef) -> Option<f32> {
    let class = vm.space.heap.get(pool).ok()?.class;
    let p = vm.space.prop(class, "WorldInfo").or_else(|| vm.space.prop(class, "Owner"))?;
    let Value::Object(Some(owner)) = vm.space.read(pool, PropAddr::scalar(p)).ok()?.clone() else { return None };
    float(vm, owner, "TimeSeconds")
}

/// The new current value of a shield pool after `dt` seconds at `now` (module documentation), or `None` when it does
/// not change.
pub fn refilled(current: f32, max: f32, idle_rate: f32, active_rate: f32, delay: f32, stamp: f32, now: f32, dt: f32) -> Option<f32> {
    if !(dt > 0.0) || !(max > current) {
        return None;
    }
    let passed = stamp <= 0.0 || now >= stamp + delay;
    let gain = active_rate.max(0.0) * dt + if passed { idle_rate.max(0.0) * dt } else { 0.0 };
    (gain > 0.0).then(|| (current + gain).min(max))
}

/// Each listed pawn's shield pool (`ShieldArmor`) refilled by `dt` seconds; how many pools changed.
pub fn tick(vm: &mut Vm, pawns: &[ObjRef], dt: f32, now: f32) -> usize {
    let mut changed = 0;
    for &pawn in pawns {
        let Some(class) = vm.space.heap.get(pawn).ok().map(|o| o.class) else { continue };
        let Some(p) = vm.space.prop(class, "ShieldArmor") else { continue };
        let Ok(reference) = vm.space.read(pawn, PropAddr::scalar(p)).cloned() else { continue };
        let Ok(r) = ow_world::pools::read_ref(&vm.space, &reference) else { continue };
        let Ok((_, Some(pool))) = ow_world::pools::resolve(&vm.space, r) else { continue };
        let shield = vm.space.classes.by_path("Engine.ShieldResourcePool").or_else(|| vm.space.classes.by_path("WillowGame.ShieldResourcePool"));
        let Some(pool_class) = vm.space.heap.get(pool).ok().map(|o| o.class) else { continue };
        if shield.is_some_and(|s| !vm.space.classes.is_child_of(pool_class, s)) {
            continue;
        }
        let read = |n: &str| float(vm, pool, n).unwrap_or(0.0);
        let (current, max) = (read("CurrentValue"), read("MaxValue"));
        let now = world_time(vm, pool).unwrap_or(now);
        let Some(value) = refilled(
            current,
            max,
            read("OnIdleRegenerationRate"),
            read("ActiveRegenerationRate"),
            read("OnIdleRegenerationDelay"),
            read("PoolIdleDelayStartTime"),
            now,
            dt,
        ) else {
            continue;
        };
        if let Some(cp) = vm.space.prop(pool_class, "CurrentValue")
            && vm.space.write(pool, PropAddr::scalar(cp), Value::Float(value)).is_ok()
        {
            changed += 1;
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::refilled;

    #[test]
    fn a_pool_waits_out_its_delay_then_fills_to_its_max() {
        // Stamped at 10 s with a 2 s delay: nothing at 11 s, a gain at 12 s, capped at the max.
        assert_eq!(refilled(0.0, 50.0, 20.0, 0.0, 2.0, 10.0, 11.0, 0.5), None);
        assert_eq!(refilled(0.0, 50.0, 20.0, 0.0, 2.0, 10.0, 12.0, 0.5), Some(10.0));
        assert_eq!(refilled(45.0, 50.0, 20.0, 0.0, 2.0, 0.0, 99.0, 0.5), Some(50.0));
        // A full pool, or no time, changes nothing; an active rate gains even inside the delay.
        assert_eq!(refilled(50.0, 50.0, 20.0, 0.0, 2.0, 0.0, 99.0, 0.5), None);
        assert_eq!(refilled(0.0, 50.0, 20.0, 0.0, 2.0, 0.0, 99.0, 0.0), None);
        assert_eq!(refilled(0.0, 50.0, 0.0, 4.0, 2.0, 10.0, 11.0, 0.5), Some(2.0));
    }
}
