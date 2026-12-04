//! Owner: BL2_MMO fork. The player controller's FOV helper natives in `ParityMode::Off`, coded from
//! docs/verification/NATIVE_PLAYER_MOVEMENT.md section 18 ("FOV helpers (natives, exact maths)"). AI-assisted
//! (Claude Code, BL2_MMO fork). **UNVERIFIED** in the running game: the note's maths is read from the executable
//! (high), never measured live.
//!
//! All angles are degrees, against the game's fixed 16:9 reference:
//! - `ToVFOV(h)` = 2 atan(tan(h/2) x 0.5625); `ToHFOV(v)` = 2 atan(tan(v/2) x 1.77778);
//!   `ScaleFOV(fov, s)` = 2 atan(tan(fov/2) x s);
//! - `GetDefaultDefaultFOV` = the globals definition's `DefaultFOV`, or 70 with no globals (none installed, or its
//!   definition unset); `GetVerticalDefaultDefaultFOV` = `ToVFOV` of it.
//!
//! Bound keep-existing (`ow_combat::hit::bind_fn`), so a later upstream binding of the same native wins.

use ow_core::num::{atan_f64, tan_f64};
use ow_object::ids::PropAddr;
use ow_object::value::Value;
use ow_vm::api::{NativeCall, Vm};
use ow_vm::error::VmError;
use ow_world::query::WorldQuery;

/// The default horizontal FOV with no globals (the note).
pub const NO_GLOBALS_FOV: f64 = 70.0;
const TO_V: f64 = 0.5625;
const TO_H: f64 = 1.77778;

/// 2 atan(tan(fov/2) x s), in degrees.
pub fn scale_fov(fov: f64, s: f64) -> f64 {
    let rad = std::f64::consts::PI / 180.0;
    2.0 * atan_f64(tan_f64(fov * 0.5 * rad) * s) / rad
}

pub fn to_vfov(h: f64) -> f64 {
    scale_fov(h, TO_V)
}

pub fn to_hfov(v: f64) -> f64 {
    scale_fov(v, TO_H)
}

/// The globals definition's `DefaultFOV`, or [`NO_GLOBALS_FOV`] when there is no globals object or definition.
fn default_default_fov(vm: &Vm) -> Result<f64, VmError> {
    let Some(globals) = vm.service::<WorldQuery>().and_then(|q| q.try_borrow().ok().and_then(|q| q.globals())) else {
        return Ok(NO_GLOBALS_FOV);
    };
    let read = |o, name: &str| -> Result<Option<Value>, VmError> {
        let class = vm.space.heap.get(o)?.class;
        Ok(match vm.space.prop(class, name) {
            Some(p) => Some(vm.space.read(o, PropAddr::scalar(p))?.clone()),
            None => None,
        })
    };
    let Some(Value::Object(Some(def))) = read(globals, "TheGlobalsDefinition")? else {
        return Ok(NO_GLOBALS_FOV);
    };
    match read(def, "DefaultFOV")? {
        Some(Value::Float(f)) => Ok(f64::from(f)),
        Some(other) => Err(VmError::Script {
            function: "WillowPlayerController.GetDefaultDefaultFOV".into(),
            message: format!("GlobalsDefinition.DefaultFOV holds {}, not a float", other.kind_name()),
        }),
        None => Err(VmError::Script {
            function: "WillowPlayerController.GetDefaultDefaultFOV".into(),
            message: "the globals definition declares no DefaultFOV".into(),
        }),
    }
}

fn float(x: f64) -> Value {
    #[allow(clippy::cast_possible_truncation)]
    Value::Float(x as f32)
}

fn arg(c: &NativeCall<'_>, i: usize) -> Result<f64, VmError> {
    ow_combat::hit::arg_number(c, i)
}

/// Binds the helpers (Off only; the caller checks the mode).
pub fn register(vm: &mut Vm) -> Result<(), VmError> {
    use ow_combat::hit::bind_fn;
    const C: &str = "WillowGame.WillowPlayerController.";
    bind_fn(vm, &format!("{C}ToVFOV"), |c| Ok(float(to_vfov(arg(c, 0)?))))?;
    bind_fn(vm, &format!("{C}ToHFOV"), |c| Ok(float(to_hfov(arg(c, 0)?))))?;
    bind_fn(vm, &format!("{C}ScaleFOV"), |c| Ok(float(scale_fov(arg(c, 0)?, arg(c, 1)?))))?;
    bind_fn(vm, &format!("{C}GetDefaultDefaultFOV"), |c| Ok(float(default_default_fov(c.vm)?)))?;
    bind_fn(vm, &format!("{C}GetVerticalDefaultDefaultFOV"), |c| Ok(float(to_vfov(default_default_fov(c.vm)?))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_note_s_fov_values() {
        // NATIVE_PLAYER_MOVEMENT.md section 18: 70 horizontal is about 43.0 vertical, and back.
        let v = to_vfov(70.0);
        assert!((v - 43.0).abs() < 0.1, "{v}");
        assert!((to_hfov(v) - 70.0).abs() < 0.01);
        assert!((scale_fov(50.0, 1.0) - 50.0).abs() < 1e-9);
    }
}
