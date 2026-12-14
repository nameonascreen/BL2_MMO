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
    /// BL2_MMO fork (decision 2026-12-13-06): `AspectRatio` when `bConstrainAspectRatio` is set: the frame keeps this
    /// shape and black bars fill the rest of the window (public UE3's camera rule, UNVERIFIED for BL2).
    pub aspect: Option<f32>,
}

impl CameraView {
    /// The vertical FOV (degrees) for a `window_aspect` (width over height) window: UE3's FOV is horizontal. A
    /// constrained frame keeps its own shape (its height when the window is wider, its width otherwise); an
    /// unconstrained one keeps its horizontal FOV across the window. `None` without a FOV.
    pub fn vertical_fov_deg(&self, window_aspect: f32) -> Option<f32> {
        let h = self.fov_h_deg?;
        let frame = match self.aspect {
            Some(a) if window_aspect > a => a,
            _ => window_aspect,
        };
        let half = ow_core::num::tan_f64(f64::from(h).to_radians() / 2.0) / f64::from(frame.max(1e-3));
        Some((2.0 * ow_core::num::atan_f64(half)).to_degrees() as f32)
    }

    /// The part of a `width` x `height` window the constrained frame covers, as (x, y, w, h) pixels; `None` when the
    /// camera is unconstrained or the shapes match (no bars).
    pub fn frame_rect(&self, width: u32, height: u32) -> Option<(u32, u32, u32, u32)> {
        let a = self.aspect.filter(|a| a.is_finite() && *a > 0.1)?;
        let (w, h) = (width as f32, height as f32);
        if w <= 0.0 || h <= 0.0 {
            return None;
        }
        let window = w / h;
        if (window - a).abs() < 0.01 {
            return None;
        }
        if window > a {
            let fw = (h * a).round() as u32;
            Some(((width - fw.min(width)) / 2, 0, fw.min(width), height))
        } else {
            let fh = (w / a).round() as u32;
            Some((0, (height - fh.min(height)) / 2, width, fh.min(height)))
        }
    }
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
    let aspect = match (read_value(vm, camera, "bConstrainAspectRatio"), read_value(vm, camera, "AspectRatio")) {
        (Some(Value::Bool(true)), Some(Value::Float(a))) if a.is_finite() && a > 0.1 => Some(a),
        _ => None,
    };
    Some(CameraView { eye, rotation: ow_core::units::Rotator::new(i("Pitch"), i("Yaw"), i("Roll")), fov_h_deg, aspect })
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
    set_post(op, None);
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
    if let Ok(mut p) = POST.lock() {
        *p = None;
    }
}

// --- The director camera's post-process override (decision 2026-12-13-16) ---------------------------------------

/// The director camera's `CamOverridePostProcess` (as the post chain's settings) and `CamOverridePostProcessAlpha`,
/// while its `bCamOverridePostProcess` is set; kept by the Matinee op that set it.
static POST: std::sync::Mutex<Option<(ObjRef, crate::post::chain::Settings, f32)>> = std::sync::Mutex::new(None);

/// A VM value as a post-chain field (bools, ints, floats, bytes, names, nested structs; anything else described).
fn chain_field(vm: &Vm, v: &Value) -> crate::post::chain::Field {
    use crate::post::chain::Field;
    match v {
        Value::Bool(b) => Field::Bool(*b),
        Value::Int(i) => Field::Int(*i),
        Value::Float(f) => Field::Float(*f),
        Value::Byte(b) => Field::Byte(*b, None),
        Value::Name(n) => Field::Text(vm.space.names.text(*n).into_owned()),
        Value::Struct(_) => Field::Struct(chain_settings(vm, v).unwrap_or(crate::post::chain::Settings { fields: Vec::new() })),
        other => Field::Other(other.kind_name().to_string()),
    }
}

/// A VM struct as post-chain settings, field by field in its declared order.
fn chain_settings(vm: &Vm, v: &Value) -> Option<crate::post::chain::Settings> {
    let s = v.as_struct()?;
    let layout = vm.space.classes.struct_layout(s.ty)?;
    let mut fields = Vec::new();
    for (i, d) in layout.fields() {
        let Some(value) = s.fields.get(i as usize) else { continue };
        fields.push((vm.space.names.text(d.name).into_owned(), chain_field(vm, value)));
    }
    Some(crate::post::chain::Settings { fields })
}

/// Camera actor `camera`'s post-process override, when its `bCamOverridePostProcess` is set: its
/// `CamOverridePostProcess` settings (with their `bOverride_` flags) and `CamOverridePostProcessAlpha` (1 when not
/// declared). Public UE3's camera actor rule; UNVERIFIED for BL2.
pub fn camera_post(vm: &Vm, camera: ObjRef) -> Option<(crate::post::chain::Settings, f32)> {
    if !matches!(read_value(vm, camera, "bCamOverridePostProcess"), Some(Value::Bool(true))) {
        return None;
    }
    let settings = chain_settings(vm, &read_value(vm, camera, "CamOverridePostProcess")?)?;
    let alpha = match read_value(vm, camera, "CamOverridePostProcessAlpha") {
        Some(Value::Float(a)) if a.is_finite() => a.clamp(0.0, 1.0),
        _ => 1.0,
    };
    Some((settings, alpha))
}

/// Matinee op `op`'s director camera asks `post` (`None`: no override).
pub fn set_post(op: ObjRef, post: Option<(crate::post::chain::Settings, f32)>) {
    if let Ok(mut p) = POST.lock() {
        match post {
            Some((s, a)) => *p = Some((op, s, a)),
            None if p.as_ref().is_some_and(|(o, _, _)| *o == op) => *p = None,
            None => {}
        }
    }
}

/// The director camera's post-process override now (only while a director camera is the view).
pub fn post_override() -> Option<(crate::post::chain::Settings, f32)> {
    current_camera()?;
    // Debug: `OW_CAMERA_POST=0` turns the override off (for comparison shots).
    if std::env::var("OW_CAMERA_POST").is_ok_and(|v| v == "0") {
        return None;
    }
    POST.lock().ok().and_then(|p| p.as_ref().map(|(_, s, a)| (s.clone(), *a)))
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
    ow_combat::hit::bind_fn(vm, "WillowGame.MissionDirectiveWaypointComponent.RemoveWaypoint", |_| Ok(Value::None))?;
    // Decision 2026-12-13-08: void natives the intro's cinematic toggles and destroys reach before anything else binds
    // them, as counted no-ops (bodies not read). `HUDIsClosing` is the status menu's own no-op
    // (`crate::inventory::status_menu`), bound there only when the menu first opens: the intro's first toggle hit it
    // unbound and failed. `EndMeleeOverTime` ends a pawn's melee-over-time effect on destroy; the host keeps none.
    for path in ["WillowGame.WillowHUD.HUDIsClosing", "WillowGame.WillowPawn.EndMeleeOverTime"] {
        let Ok(id) = vm.find_function(path) else { continue };
        if vm.function(id).is_some_and(|d| d.result.is_some()) {
            continue; // never invent a return value
        }
        let what: &'static str = if path.ends_with("HUDIsClosing") { "HUDIsClosing" } else { "EndMeleeOverTime" };
        ow_combat::hit::bind_fn(vm, path, move |c| {
            if let Some(n) = c.vm.service::<VoidNoops>()
                && let Ok(mut n) = n.try_borrow_mut()
            {
                *n.0.entry(what).or_default() += 1;
            }
            Ok(Value::None)
        })?;
    }
    if vm.service::<VoidNoops>().is_none() {
        vm.add_service(VoidNoops::default())?;
    }
    Ok(())
}

/// Calls of the counted void no-ops [`register`] binds (decision 2026-12-13-08).
#[derive(Debug, Default)]
pub struct VoidNoops(pub std::collections::BTreeMap<&'static str, u64>);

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

#[cfg(test)]
mod camera_tests {
    use super::CameraView;

    fn cam(aspect: Option<f32>) -> CameraView {
        CameraView { eye: [0.0; 3], rotation: ow_core::units::Rotator::new(0, 0, 0), fov_h_deg: Some(90.0), aspect }
    }

    /// Decision 2026-12-13-06: a constrained 2:1 frame is pillarboxed in a wider window and letterboxed in a narrower
    /// one, keeping its FOVs; an unconstrained camera keeps its horizontal FOV.
    #[test]
    fn constrained_frames_get_bars_and_keep_their_fov() {
        let c = cam(Some(2.0));
        assert_eq!(c.frame_rect(400, 100), Some((100, 0, 200, 100)));
        assert_eq!(c.frame_rect(200, 200), Some((0, 50, 200, 100)));
        assert_eq!(c.frame_rect(200, 100), None);
        assert_eq!(cam(None).frame_rect(400, 100), None);
        let near = |a: f32, b: f32| (a - b).abs() < 1e-3;
        // tan(45 deg) / 2 = 0.5: about 53.13 degrees, in the frame's shape whatever the wider window.
        assert!(near(c.vertical_fov_deg(4.0).unwrap(), 53.130));
        assert!(near(c.vertical_fov_deg(1.0).unwrap(), 90.0));
        assert!(near(cam(None).vertical_fov_deg(4.0).unwrap(), 28.072));
    }
}
