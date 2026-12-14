//! BL2_MMO fork (decision 2026-12-13-07): the game's script sounds played through the host's Wwise audio.
//! AI-assisted (Claude Code).
//!
//! `Actor.PlayAkEvent`, `Actor.PostAkEvent`, `Weapon.WeaponPlayAkEvent` and `WorldSoundManager.StaticPlayWorldAkEvent`
//! were refused or counted no-ops ("no audio layer"). Here each posts its AkEvent to the dialog audio queue
//! (`super::dialog::play_event_at`), which the play mode's audio bridge drains:
//! - an actor's event plays at the actor's `Location`;
//! - a weapon's event plays at its instigator's, or 2D when the instigator is the local player's pawn (first person);
//! - a world event plays at its `SoundLocation`.
//!
//! The event's `MaxAttenuationRadius` bounds it: past that it is not played, inside it is scaled linearly by distance
//! and panned by the listener's right axis ([`spatial`]). A radius of 0 plays it unattenuated. Wwise's own
//! attenuation curves, RTPCs, switches and stop events are not read: the linear falloff and the pan are a host
//! stand-in, UNVERIFIED. Each native returns its declared return type's default (no playing id). With no live audio
//! bridge the events are dropped, as before.

use ow_object::ids::{ObjRef, PropAddr};
use ow_object::value::Value;
use ow_vm::api::{NativeCall, Vm};
use ow_vm::error::VmError;

/// The listener-relative gain (0..1) and pan (-1 left .. 1 right) of a sound at `pos` with attenuation radius
/// `radius`, heard from `eye` facing `rotation`; `None` beyond the radius.
pub fn spatial(pos: [f32; 3], radius: f32, eye: [f32; 3], rotation: ow_core::units::Rotator) -> Option<(f32, f32)> {
    let d = [pos[0] - eye[0], pos[1] - eye[1], pos[2] - eye[2]];
    let dist = ow_core::num::sqrt_f64(f64::from(d[0] * d[0] + d[1] * d[1] + d[2] * d[2])) as f32;
    let gain = if radius > 0.0 {
        if dist > radius {
            return None;
        }
        1.0 - dist / radius
    } else {
        1.0
    };
    let yaw = (rotation.yaw as f32) * std::f32::consts::TAU / 65536.0;
    let right = [-(ow_core::num::sin_f64(f64::from(yaw)) as f32), ow_core::num::cos_f64(f64::from(yaw)) as f32];
    let flat = ow_core::num::sqrt_f64(f64::from(d[0] * d[0] + d[1] * d[1])) as f32;
    let pan = if flat > 1.0 { (d[0] * right[0] + d[1] * right[1]) / flat } else { 0.0 };
    Some((gain, pan.clamp(-1.0, 1.0)))
}

fn read(vm: &Vm, o: ObjRef, name: &str) -> Option<Value> {
    let class = vm.space.heap.get(o).ok()?.class;
    let p = vm.space.prop(class, name)?;
    vm.space.read(o, PropAddr::scalar(p)).ok().cloned()
}

/// An actor's `Location` as a point.
pub(crate) fn actor_location(vm: &Vm, actor: ObjRef) -> Option<[f32; 3]> {
    vector(vm, &read(vm, actor, "Location")?)
}

fn vector(vm: &Vm, v: &Value) -> Option<[f32; 3]> {
    let f = |n: &str| match crate::world::field(&vm.space, v, n) {
        Some(Value::Float(x)) => Some(*x),
        _ => None,
    };
    Some([f("X")?, f("Y")?, f("Z")?])
}

/// The event's name and attenuation radius.
pub(crate) fn event(vm: &mut Vm, e: &Value) -> Option<(String, f32)> {
    let Value::Object(Some(e)) = e else { return None };
    let _ = vm.defs.ensure_loaded(&mut vm.space, *e);
    let path = ow_attr::eval::object_path(&vm.space, *e);
    let name = path.rsplit('.').next().unwrap_or(&path).to_string();
    let radius = match read(vm, *e, "MaxAttenuationRadius") {
        Some(Value::Float(r)) if r.is_finite() && r > 0.0 => r,
        _ => 0.0,
    };
    Some((name, radius))
}

/// The function's declared return default.
fn default_return(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let kind = c.vm.function(c.function).and_then(|d| d.result.as_ref().map(|r| r.kind.clone()));
    match kind {
        Some(k) => Ok(c.vm.space.classes.default_value(&k).map_err(ow_object::heap::HeapError::from)?),
        None => Ok(Value::None),
    }
}

fn post(vm: &mut Vm, e: &Value, at: Option<[f32; 3]>) {
    if let Some((name, radius)) = event(vm, e) {
        if std::env::var_os("OW_SOUND_TRACE").is_some() {
            eprintln!("sound: {name} at {at:?} radius {radius}");
        }
        super::dialog::play_event_at(&name, at.map(|p| (p, radius)));
        if let Some(n) = vm.service::<SoundCount>()
            && let Ok(mut n) = n.try_borrow_mut()
        {
            n.0 += 1;
        }
    }
}

/// The script sounds posted (for the run's report).
#[derive(Debug, Default)]
pub struct SoundCount(pub u64);

/// Whether `pawn` is the local player's pawn.
fn local_pawn(vm: &Vm, pawn: ObjRef) -> bool {
    vm.service::<ow_world::actors::Actors>()
        .and_then(|a| a.try_borrow().ok().map(|a| a.local_players().to_vec()))
        .unwrap_or_default()
        .into_iter()
        .any(|pc| matches!(read(vm, pc, "Pawn"), Some(Value::Object(Some(p))) if p == pawn))
}

/// Replaces the four sound natives. Call after the inventory and combat registrations (their refusals and no-ops
/// are replaced).
pub fn register(vm: &mut Vm) -> Result<(), VmError> {
    if vm.service::<SoundCount>().is_none() {
        vm.add_service(SoundCount::default())?;
    }
    let replace = |vm: &mut Vm, path: &str, f: fn(&mut NativeCall<'_>) -> Result<(), VmError>| -> Result<(), VmError> {
        let Ok(id) = vm.find_function(path) else { return Ok(()) };
        vm.replace_native_for(
            id,
            std::rc::Rc::new(move |c: &mut NativeCall<'_>| {
                f(c)?;
                default_return(c)
            }),
        )
    };
    replace(vm, "Engine.Actor.PlayAkEvent", |c| {
        let e = c.arg(0)?.clone();
        let at = c.this.and_then(|o| read(c.vm, o, "Location")).and_then(|v| vector(c.vm, &v));
        post(c.vm, &e, at);
        Ok(())
    })?;
    replace(vm, "Engine.Actor.PostAkEvent", |c| {
        let e = c.arg(0)?.clone();
        let at = c.this.and_then(|o| read(c.vm, o, "Location")).and_then(|v| vector(c.vm, &v));
        post(c.vm, &e, at);
        Ok(())
    })?;
    replace(vm, "Engine.Weapon.WeaponPlayAkEvent", |c| {
        let e = c.arg(0)?.clone();
        let instigator = c.this.and_then(|w| match read(c.vm, w, "Instigator") {
            Some(Value::Object(Some(p))) => Some(p),
            _ => None,
        });
        let at = match instigator {
            Some(p) if local_pawn(c.vm, p) => None,
            Some(p) => read(c.vm, p, "Location").and_then(|v| vector(c.vm, &v)),
            None => c.this.and_then(|o| read(c.vm, o, "Location")).and_then(|v| vector(c.vm, &v)),
        };
        post(c.vm, &e, at);
        Ok(())
    })?;
    replace(vm, "Engine.WorldSoundManager.StaticPlayWorldAkEvent", |c| {
        let e = c.arg(0)?.clone();
        let at = vector(c.vm, &c.arg(1)?.clone());
        post(c.vm, &e, at);
        Ok(())
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use ow_core::units::Rotator;

    /// Decision 2026-12-13-07: inside the radius the gain falls linearly; beyond it nothing plays; a sound to the
    /// listener's right (+Y when facing +X) pans right; radius 0 is unattenuated.
    #[test]
    fn spatial_gain_and_pan() {
        let r = Rotator::new(0, 0, 0);
        let (g, p) = super::spatial([0.0, 500.0, 0.0], 1000.0, [0.0; 3], r).unwrap();
        assert!((g - 0.5).abs() < 1e-4 && (p - 1.0).abs() < 1e-4);
        assert!(super::spatial([0.0, 1500.0, 0.0], 1000.0, [0.0; 3], r).is_none());
        let (g, p) = super::spatial([800.0, 0.0, 0.0], 0.0, [0.0; 3], r).unwrap();
        assert!((g - 1.0).abs() < 1e-4 && p.abs() < 1e-4);
        // Facing +Y (yaw 16384), a sound at +Y is ahead: no pan.
        let (_, p) = super::spatial([0.0, 500.0, 0.0], 1000.0, [0.0; 3], Rotator::new(0, 16384, 0)).unwrap();
        assert!(p.abs() < 1e-3);
    }
}
