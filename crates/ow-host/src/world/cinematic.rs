//! BL2_MMO fork (AI-assisted, Claude Code; decision 2026-12-12-14): cinematic mode and the camera fade, read from the
//! local player's controller for the play side.
//!
//! **What the game's script leaves behind** (Engine, `PlayerController.SetCinematicMode` and
//! `ClientSetCinematicMode`, run by Kismet's `SeqAct_ToggleCinematicMode` through its handler): `bCinematicMode`, and
//! per effect `bCinemaDisableInputMove`, `bCinemaDisableInputLook`, `bCinemaDisableInputButton`,
//! `bCinematicModeHidePlayer` (the pawn hidden) and the HUD's `bShowHUD` (cleared while the mode hides the HUD).
//! [`read`] reports them as [`Cinematic`].
//!
//! **The fade.** BL2's `SeqAct_CameraFade` handler is `WillowPlayerController.OnCameraFade`, which calls
//! `ClientStartFade(FadeOpacity, FadeTime, FadeColor)` and so the HUD's native `WillowHUD.StartFade`, already ported
//! (`ow_combat::l14_respawn_tail`, NATIVE_L14_BLEED_OUT_RESPAWN.md 2.6): it stores `ScreenFadeStartOpacity` (the last
//! target), `ScreenFadeOpacity` (the new target), `ScreenFadeDuration`, `ScreenFadeStartTime` and `ScreenFadeColor` on
//! the HUD. How the HUD draws them is native and not read. HOST STAND-IN (UNVERIFIED): a straight blend from the start
//! opacity to the target over the duration from the start time (`WorldInfo.TimeSeconds`), in the colour; [`read`]
//! reports it.

use ow_object::ids::{ObjRef, PropAddr};
use ow_object::value::Value;
use ow_vm::api::Vm;

/// The local player's cinematic state and screen fade after a tick.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Cinematic {
    /// `bCinematicMode`.
    pub on: bool,
    /// Move, look and button input held (`bCinemaDisableInput*`).
    pub no_move: bool,
    pub no_look: bool,
    pub no_buttons: bool,
    /// The pawn hidden by the mode (`bCinematicModeHidePlayer`): the first-person arms and weapon are not drawn.
    pub hide_player: bool,
    /// The HUD hidden (`myHUD.bShowHUD` false).
    pub hide_hud: bool,
    /// The screen fade: amount 0..1 and colour (sRGB bytes), when the camera fades.
    pub fade: Option<(f32, [u8; 3])>,
}

fn read_value(vm: &Vm, o: ObjRef, name: &str) -> Option<Value> {
    let class = vm.space.heap.get(o).ok()?.class;
    let p = vm.space.prop(class, name)?;
    vm.space.read(o, PropAddr::scalar(p)).ok().cloned()
}

fn read_bool(vm: &Vm, o: ObjRef, name: &str) -> bool {
    matches!(read_value(vm, o, name), Some(Value::Bool(true)))
}


fn read_obj(vm: &Vm, o: ObjRef, name: &str) -> Option<ObjRef> {
    match read_value(vm, o, name)? {
        Value::Object(o) => o,
        _ => None,
    }
}



/// A `Color` struct's member byte.
fn member_u8(vm: &Vm, v: &Value, name: &str) -> u8 {
    match crate::world::field(&vm.space, v, name) {
        Some(Value::Byte(b)) => *b,
        _ => 0,
    }
}

/// The local player's [`Cinematic`] (module notes); `None` without a local controller.
pub fn read(vm: &Vm) -> Option<Cinematic> {
    let (pc, _) = super::player_pawn(vm)?;
    let hud = read_obj(vm, pc, "myHUD");
    let mut c = Cinematic {
        on: read_bool(vm, pc, "bCinematicMode"),
        no_move: read_bool(vm, pc, "bCinemaDisableInputMove"),
        no_look: read_bool(vm, pc, "bCinemaDisableInputLook"),
        no_buttons: read_bool(vm, pc, "bCinemaDisableInputButton"),
        hide_player: read_bool(vm, pc, "bCinematicModeHidePlayer"),
        hide_hud: hud.is_some_and(|h| matches!(read_value(vm, h, "bShowHUD"), Some(Value::Bool(false)))),
        fade: None,
    };
    c.fade = hud.and_then(|h| hud_fade(vm, h));
    // Decision 2026-12-13-02: a Matinee fade track fades to black on top of the HUD's fade (the stronger wins).
    if let Some(f) = director_fade()
        && f > c.fade.map_or(0.0, |(a, _)| a)
    {
        c.fade = Some((f, [0, 0, 0]));
    }
    // A director camera is a cinematic view: the first-person view is not drawn under it.
    if current_camera().is_some() {
        c.on = true;
        c.hide_player = true;
    }
    Some(c)
}

// --- The Matinee director (BL2_MMO fork, decision 2026-12-13-02) ------------------------------------------------

/// A Matinee director's camera: its actor's `Location`, `Rotation` and `FOVAngle` (horizontal degrees), as the
/// director's current cut names it. Public UE3's director rule (the cut's camera group's actor is the view); BL2's
/// native is not read (UNVERIFIED). The camera's aspect-ratio constraint is not applied.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CameraView {
    pub eye: [f32; 3],
    pub rotation: ow_core::units::Rotator,
    pub fov_h_deg: Option<f32>,
}

/// The director state the world last published: (op, camera, fade). World thread writes, the window reads.
static DIRECTOR: std::sync::Mutex<Option<(ObjRef, Option<CameraView>, Option<f32>)>> = std::sync::Mutex::new(None);

/// A Matinee colour-scale track's value (decision 2026-12-13-04): (op, linear RGB multiplier).
static COLOUR_SCALE: std::sync::Mutex<Option<(ObjRef, [f32; 3])>> = std::sync::Mutex::new(None);

/// Matinee op `op`'s colour-scale track asks `scale`.
pub fn set_colour_scale(op: ObjRef, scale: [f32; 3]) {
    if let Ok(mut c) = COLOUR_SCALE.lock() {
        *c = Some((op, scale));
    }
}

/// A Matinee's sun (decision 2026-12-13-05): (op, linear colour times brightness).
static SUN: std::sync::Mutex<Option<(ObjRef, [f32; 3])>> = std::sync::Mutex::new(None);

/// Matinee op `op`'s property tracks left the dominant directional light at `rgb`.
pub fn set_sun(op: ObjRef, rgb: [f32; 3]) {
    if let Ok(mut s) = SUN.lock() {
        *s = Some((op, rgb));
    }
}

/// The sun a Matinee drives now, if any (the scene's own otherwise).
pub fn sun() -> Option<[f32; 3]> {
    SUN.lock().ok().and_then(|s| s.map(|(_, v)| v))
}

/// The colour scale now (none: 1).
pub fn colour_scale() -> Option<[f32; 3]> {
    COLOUR_SCALE.lock().ok().and_then(|c| c.map(|(_, s)| s))
}

/// The view of camera actor `camera` now.
pub fn camera_view(vm: &Vm, camera: ObjRef) -> Option<CameraView> {
    let loc = read_value(vm, camera, "Location")?;
    let f = |v: &Value, n: &str| match crate::world::field(&vm.space, v, n) {
        Some(Value::Float(x)) => Some(*x),
        _ => None,
    };
    let eye = [f(&loc, "X")?, f(&loc, "Y")?, f(&loc, "Z")?];
    let rot = read_value(vm, camera, "Rotation")?;
    let i = |n: &str| match crate::world::field(&vm.space, &rot, n) {
        Some(Value::Int(x)) => *x,
        _ => 0,
    };
    let fov_h_deg = match read_value(vm, camera, "FOVAngle") {
        Some(Value::Float(x)) if x.is_finite() && x > 1.0 && x < 179.0 => Some(x),
        _ => None,
    };
    Some(CameraView { eye, rotation: ow_core::units::Rotator::new(i("Pitch"), i("Yaw"), i("Roll")), fov_h_deg })
}

/// Matinee op `op`'s director asks `view` (`None`: the player's view) and `fade`.
pub fn set_director(op: ObjRef, view: Option<CameraView>, fade: Option<f32>) {
    if let Ok(mut d) = DIRECTOR.lock() {
        *d = Some((op, view, fade));
    }
}

/// Matinee op `op` stopped: its director's view and fade go (another op's stay), and its colour scale.
pub fn release_director(op: ObjRef) {
    if let Ok(mut s) = SUN.lock()
        && s.as_ref().is_some_and(|(o, _)| *o == op)
    {
        *s = None;
    }
    if let Ok(mut c) = COLOUR_SCALE.lock()
        && c.as_ref().is_some_and(|(o, _)| *o == op)
    {
        *c = None;
    }
    if let Ok(mut d) = DIRECTOR.lock()
        && d.as_ref().is_some_and(|(o, _, _)| *o == op)
    {
        *d = None;
    }
}

/// The level changed: no director carries over.
pub fn clear_director() {
    if let Ok(mut s) = SUN.lock() {
        *s = None;
    }
    if let Ok(mut c) = COLOUR_SCALE.lock() {
        *c = None;
    }
    if let Ok(mut d) = DIRECTOR.lock() {
        *d = None;
    }
}

/// The director's camera now, if a Matinee's cut names one.
pub fn current_camera() -> Option<CameraView> {
    DIRECTOR.lock().ok().and_then(|d| d.as_ref().and_then(|(_, v, _)| *v))
}

/// The director's fade now, if a Matinee has a fade track.
pub fn director_fade() -> Option<f32> {
    DIRECTOR.lock().ok().and_then(|d| d.as_ref().and_then(|(_, _, f)| *f))
}

/// Advances nothing: the fade is computed from the HUD's stored state and the world's time when read ([`read`]).
/// Kept as the world tick's hook.
pub fn tick_fade(_vm: &mut Vm, _dt: f32) -> bool {
    false
}

/// Binds the cinematic path's stand-ins (module notes).
pub fn register(vm: &mut Vm) -> Result<(), ow_vm::error::VmError> {
    // Not read; host stand-ins (UNVERIFIED): the host draws no mission waypoints, so a waypoint has nothing to remove.
    // (`WillowHUD.HUDIsClosing` is a counted no-op of `crate::inventory::status_menu`.)
    ow_combat::hit::bind_fn(vm, "WillowGame.MissionDirectiveWaypointComponent.RemoveWaypoint", |_| Ok(Value::None))?;
    Ok(())
}

/// The HUD's fade now (module notes): amount 0..1 and colour, `None` with nothing to fade.
fn hud_fade(vm: &Vm, hud: ObjRef) -> Option<(f32, [u8; 3])> {
    let f = |name: &str| match read_value(vm, hud, name) {
        Some(Value::Float(x)) => Some(x),
        _ => None,
    };
    let (start, target, duration, since) = (f("ScreenFadeStartOpacity")?, f("ScreenFadeOpacity")?, f("ScreenFadeDuration").unwrap_or(0.0), f("ScreenFadeStartTime").unwrap_or(0.0));
    let now = read_obj(vm, hud, "WorldInfo").and_then(|wi| match read_value(vm, wi, "TimeSeconds") {
        Some(Value::Float(t)) => Some(t),
        _ => None,
    })?;
    let left = (duration - (now - since)).max(0.0);
    let amount = faded(start, target, duration, left).clamp(0.0, 1.0);
    let colour = read_value(vm, hud, "ScreenFadeColor").map_or([0, 0, 0], |v| [member_u8(vm, &v, "R"), member_u8(vm, &v, "G"), member_u8(vm, &v, "B")]);
    (amount > 0.0).then_some((amount, colour))
}

/// The fade amount with `left` of `total` seconds to go, from `from` to `to` (a straight blend; at `left` 0, `to`).
pub fn faded(from: f32, to: f32, total: f32, left: f32) -> f32 {
    if !(total > 0.0) {
        return to;
    }
    let done = (1.0 - left / total).clamp(0.0, 1.0);
    from + (to - from) * done
}

/// Whether the game's cinematic mode hides the HUD this frame (set by the play drawer): the window then draws no UI
/// movies unless one takes input (a menu).
static HUD_HIDDEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Sets [`HUD_HIDDEN`].
pub fn set_hud_hidden(on: bool) {
    HUD_HIDDEN.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// [`HUD_HIDDEN`].
pub fn hud_hidden() -> bool {
    HUD_HIDDEN.load(std::sync::atomic::Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::faded;

    #[test]
    fn the_fade_blends_from_the_first_alpha_to_the_second() {
        assert_eq!(faded(1.0, 0.0, 2.0, 2.0), 1.0);
        assert_eq!(faded(1.0, 0.0, 2.0, 1.0), 0.5);
        assert_eq!(faded(1.0, 0.0, 2.0, 0.0), 0.0);
        assert_eq!(faded(0.0, 1.0, 0.0, 0.0), 1.0, "a zero-time fade lands on its target");
    }
}
