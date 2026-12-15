//! BL2_MMO fork (decision 2026-12-14-20): two natives a Sanctuary session reached, each from our own reading of the
//! executable (local Ghidra, listings under ignored `local/`). AI-assisted (Claude Code).
//!
//! **`WillowGameReplicationInfo.IsDaytime()`.** The replication info's time of day against the globals
//! definition's dawn and dusk times, with wrap-around: when dusk is at or before dawn (the installed globals keep
//! `DawnTime` 103 and `DuskTime` 21) it is day after dawn or before dusk; otherwise it is day strictly between them
//! (a time at or before dawn is night). The three values are read by name (`TimeOfDay`, `DawnTime`, `DuskTime`):
//! the executable reads them at offsets whose names are fitted from those properties, UNVERIFIED. Before comparing,
//! the executable checks two engine objects (an engine-held object exists; a flag bit on an object it reaches
//! through the engine's first local player is set) whose identities were not traced. The host treats both checks as
//! passing (UNVERIFIED stand-in): with either failing the original answers night.
//!
//! **`WillowInteractiveObject.TouchDenied(Other)`** (and `TravelStation`'s, which shares the code). The executable
//! denies a touch from an actor of one engine class when the object has its collision component and the toucher
//! stands outside that component's larger radius on the horizontal plane. The host fires touches only on overlap,
//! where a toucher is inside that radius, so it answers false (not denied): an UNVERIFIED stand-in that holds for
//! overlap touches only.

use std::rc::Rc;

use ow_object::ids::ObjRef;
use ow_object::value::Value;
use ow_vm::api::{NativeCall, Vm};
use ow_vm::error::VmError;

/// The globals definition the dawn and dusk times are read from (the one the installed packages name).
const GLOBALS: &str = "GD_Globals.General.Globals";

fn float_of(vm: &Vm, o: ObjRef, name: &str) -> Option<f32> {
    match crate::inventory::world_items::read(vm, o, name)? {
        Value::Float(f) => Some(f),
        Value::Int(i) => Some(i as f32),
        _ => None,
    }
}

/// Day by the executable's rule (module notes).
pub fn is_day(time: f32, dawn: f32, dusk: f32) -> bool {
    if dusk <= dawn {
        dawn < time || time < dusk
    } else {
        dawn < time && time < dusk
    }
}

fn is_daytime(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let Some(gri) = c.this else { return Ok(Value::Bool(false)) };
    let globals = {
        let Ok(path) = ow_core::ObjectPath::parse(GLOBALS) else { return Ok(Value::Bool(false)) };
        let found = c.vm.defs.find(&mut c.vm.space, &path);
        c.vm.log.extend(c.vm.defs.take_log());
        match found {
            Ok(Some(o)) => {
                let _ = c.vm.defs.ensure_loaded(&mut c.vm.space, o);
                c.vm.log.extend(c.vm.defs.take_log());
                o
            }
            _ => return Ok(Value::Bool(false)),
        }
    };
    let vm: &Vm = c.vm;
    let (Some(time), Some(dawn), Some(dusk)) = (float_of(vm, gri, "TimeOfDay"), float_of(vm, globals, "DawnTime"), float_of(vm, globals, "DuskTime"))
    else {
        return Ok(Value::Bool(false));
    };
    Ok(Value::Bool(is_day(time, dawn, dusk)))
}

pub fn register(vm: &mut Vm) -> Result<(), VmError> {
    vm.register_native("WillowGameReplicationInfo.IsDaytime()", Rc::new(is_daytime))?;
    for k in ["WillowInteractiveObject.TouchDenied(object)", "TravelStation.TouchDenied(object)"] {
        vm.register_native(k, Rc::new(|_c: &mut NativeCall<'_>| Ok(Value::Bool(false))))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::is_day;

    /// Invented times: the wrap-around rule, both ways round.
    #[test]
    fn day_wraps_when_dusk_is_before_dawn() {
        assert!(is_day(0.0, 103.0, 21.0));
        assert!(is_day(150.0, 103.0, 21.0));
        assert!(!is_day(50.0, 103.0, 21.0));
        assert!(!is_day(103.0, 103.0, 21.0));
        assert!(is_day(50.0, 20.0, 100.0));
        assert!(!is_day(20.0, 20.0, 100.0));
        assert!(!is_day(150.0, 20.0, 100.0));
    }
}
