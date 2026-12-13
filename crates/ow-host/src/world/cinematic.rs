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
    Some(c)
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
