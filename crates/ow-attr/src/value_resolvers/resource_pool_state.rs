//! `WillowGame.ResourcePoolStateAttributeValueResolver` (NATIVE_ATTRIBUTES.md section 6, NATIVE_ATTR_RESOLVER_GAPS.md
//! section 4): 1.0 if the context pool is in `PoolState` (`EResourcePoolState`: 0 `RPS_Depleted`, 1 `RPS_Filled`, 2
//! `RPS_Regenerating`), else 0.
//!
//! **Off** (BL2_MMO fork, decision 2026-12-18-12; AI-assisted, Claude Code): the native rule as the gaps note section
//! 4.1 records it, checked again against the executable's `IsResourcePoolInState` (listings under ignored
//! `local/analysis/`). A context that is not a `ResourcePool` answers 0. `MaxValue` is truncated toward zero first when
//! the pool definition's resource has `bIntegerOnlyUpdates`. Then, with a tolerance of 0.0001 on the absolute single
//! precision difference:
//! - `RPS_Depleted`: `CurrentValue` within the tolerance of `MinValue`, and `CurrentValue` below the raw `MaxValue`;
//! - `RPS_Filled`: `CurrentValue` within the tolerance of the (truncated) `MaxValue`;
//! - `RPS_Regenerating`: `IsRegenerating` is not zero;
//! - any other byte: 0 (the note's ruling R1, Off only).
//!
//! UNVERIFIED in the running game. **Reference** keeps the C++ reference's answer: `NotYet { NotRead }` naming the
//! state, and bad data for a byte outside the enum.

use ow_core::{NotYet, ParityMode};
use ow_object::ids::ObjRef;
use ow_object::value::Value;

use super::RECORD;
use crate::api::{AttrError, EvalCx, ValueResolver};
use crate::context_resolvers::is_a;
use crate::eval::{byte, flag, number, object, parity, property, required};
use crate::registry::AttributeSystem;

pub(crate) struct ResourcePoolState;

const STATES: [&str; 3] = ["RPS_Depleted", "RPS_Filled", "RPS_Regenerating"];

const WHAT: &str = "ResourcePoolStateAttributeValueResolver";

/// The native's tolerance, compared in double precision.
const TOLERANCE: f64 = 0.0001;

/// The pool values the native test reads.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Pool {
    pub min: f32,
    pub max: f32,
    pub current: f32,
    pub regenerating: i32,
    pub integer_only: bool,
}

/// `ResourcePool.IsResourcePoolInState` (module documentation).
pub(crate) fn in_state(pool: Pool, state: u8) -> bool {
    let near = |a: f32, b: f32| f64::from((a - b).abs()) < TOLERANCE;
    match state {
        0 => near(pool.current, pool.min) && pool.current < pool.max,
        1 => {
            let max = if pool.integer_only { (pool.max as i32) as f32 } else { pool.max };
            near(pool.current, max)
        }
        2 => pool.regenerating != 0,
        _ => false,
    }
}

fn float_of(cx: &mut EvalCx<'_>, o: ObjRef, name: &str) -> Result<f32, AttrError> {
    match property(cx, o, name)? {
        Some(v) => number(name, &v),
        None => Ok(0.0),
    }
}

/// The pool's definition's resource's `bIntegerOnlyUpdates`; false along a missing link.
fn integer_only(cx: &mut EvalCx<'_>, pool: ObjRef) -> Result<bool, AttrError> {
    let mut o = pool;
    for link in ["Definition", "Resource"] {
        let Some(v) = property(cx, o, link)? else { return Ok(false) };
        let Some(next) = object(link, &v)? else { return Ok(false) };
        let parts = cx.world.parts();
        if let Some(defs) = parts.defs
            && defs.is_unloaded(parts.space, next)
        {
            return Err(NotYet::not_read(
                format!("{WHAT}: the pool's {link} is not loaded (no load inside a read-only resolver)"),
                "NATIVE_ATTR_RESOLVER_GAPS.md section 4.1",
            )
            .into());
        }
        o = next;
    }
    match property(cx, o, "bIntegerOnlyUpdates")? {
        Some(v) => flag("bIntegerOnlyUpdates", &v),
        None => Ok(false),
    }
}

impl ValueResolver for ResourcePoolState {
    fn value(
        &self,
        _sys: &AttributeSystem,
        resolver: ObjRef,
        context: ObjRef,
        _previous: f32,
        cx: &mut EvalCx<'_>,
    ) -> Result<f32, AttrError> {
        let raw = byte("PoolState", &required(cx, resolver, "PoolState")?)?;
        if parity(cx) == ParityMode::Off {
            if raw >= 3 || !is_a(cx.world.parts().space, context, "Engine.ResourcePool")? {
                return Ok(0.0);
            }
            let regenerating = match property(cx, context, "IsRegenerating")? {
                Some(Value::Int(n)) => n,
                _ => 0,
            };
            let pool = Pool {
                min: float_of(cx, context, "MinValue")?,
                max: float_of(cx, context, "MaxValue")?,
                current: float_of(cx, context, "CurrentValue")?,
                regenerating,
                integer_only: if raw == 1 { integer_only(cx, context)? } else { false },
            };
            return Ok(if in_state(pool, raw) { 1.0 } else { 0.0 });
        }
        let state = STATES.get(usize::from(raw)).ok_or_else(|| AttrError::BadData {
            reason: format!("{WHAT} PoolState {raw} is outside the enum").into(),
        })?;
        Err(NotYet::not_read(format!("{WHAT}: how a pool is found to be in state {state}"), RECORD).into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pool(min: f32, max: f32, current: f32) -> Pool {
        Pool { min, max, current, regenerating: 0, integer_only: false }
    }

    #[test]
    fn filled_is_current_at_max_within_the_tolerance() {
        assert!(in_state(pool(0.0, 100.0, 100.0), 1));
        assert!(in_state(pool(0.0, 100.0, 99.99995), 1));
        assert!(!in_state(pool(0.0, 100.0, 99.5), 1));
    }

    #[test]
    fn an_integer_only_pool_compares_with_the_truncated_max() {
        let p = Pool { integer_only: true, ..pool(0.0, 280.6, 280.0) };
        assert!(in_state(p, 1));
        assert!(!in_state(Pool { integer_only: false, ..p }, 1));
    }

    #[test]
    fn depleted_is_current_at_min_and_below_max() {
        assert!(in_state(pool(0.0, 100.0, 0.0), 0));
        assert!(!in_state(pool(0.0, 100.0, 1.0), 0));
        // A zero-span pool is not depleted.
        assert!(!in_state(pool(0.0, 0.0, 0.0), 0));
    }

    #[test]
    fn regenerating_reads_the_flag_and_other_states_are_false() {
        assert!(in_state(Pool { regenerating: 1, ..pool(0.0, 1.0, 0.5) }, 2));
        assert!(!in_state(pool(0.0, 1.0, 0.5), 2));
        assert!(!in_state(pool(0.0, 1.0, 1.0), 3));
    }
}
