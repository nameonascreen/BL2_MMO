//! Lane R2-OPTIONS (BL2_MMO fork, AI-assisted, Claude Code): the typed values of the options lane V7-OPTIONS stored
//! but did not apply, and the readers the host's systems call. Census: `docs/verification/OPTIONS_MENU.md`; decision:
//! `docs/decisions/2026-12/2026-12-08-*-every-stored-option-takes-effect-in-the-host.md`.
//!
//! Each choice-to-value rule is the game's script's (read locally with `research/script_disasm.py`; listings under
//! ignored `local/analysis/`), or a class default read with `ow-package --object-dump`; what the engine then does with
//! the value is native, not read, and **UNVERIFIED**: each reader says which public UE3 behaviour or host choice it
//! stands in for.
//!
//! **When a value takes effect.** As the original, by where its script applies it:
//! - **at once** (the system options' `SCALE SET`, `UpdateRealtimeSetting`): brightness (`gamma`), the volumes, HUD
//!   scale, frame cap, view and foliage distance, combat decals on/off, FOV: the readers take [`Live::saved`];
//! - **on close** (`OptionsGFxMovie.OnClose` -> `SaveOptions` -> `SetSettingsFromProfile`, and the decal cap set after
//!   it): UI sway, mouse sensitivity and invert, the gamepad values, the key rebinding, the decal pool cap: the readers
//!   take [`Live::closed`], copied from the saved settings by [`options_closed`];
//! - **when the renderer is built** (a host limit): anisotropy and texture quality go into the samplers, which every
//!   material bind group holds; the original changes them at once (UNVERIFIED how fast its texture streaming follows).
//!
//! Every reader answers the host's own behaviour (identity) unless the settings file was loaded
//! ([`Live::loaded`]: window runs, and headless runs and captures with `OW_SETTINGS_DIR`), so scripted runs and tests
//! that never load it draw as before.

use std::time::{Duration, Instant};

use super::{Live, Settings, ids, seed_of, with_live};

// ------------------------------------------------------------------------------------------------ brightness

/// The gamma the original's `SetGammaFromProfile` sends for a brightness value: `1.5 + 0.1 x value` (script).
pub fn gamma_for_brightness(value: i32) -> f32 {
    1.5 + 0.1 * value as f32
}

/// The gamma the host's output reproduces as is: its sRGB encode, taken as UE3's default display gamma 2.2 (public
/// UE3 default; the brightness seed 7 gives exactly this, so the seed draws as before).
pub const HOST_GAMMA: f32 = 2.2;

/// The exponent the post chain's output pass puts on linear colour before its encode, so that the whole is
/// `linear^(1 / gamma)` where the host's encode alone is about `linear^(1 / 2.2)`: `2.2 / gamma`. Public UE3 applies
/// `1 / DisplayGamma` in its final pass (UNVERIFIED for BL2's `gamma` console command: native, not read).
pub fn output_exponent(gamma: f32) -> f32 {
    if !gamma.is_finite() || gamma <= 0.0 {
        return 1.0;
    }
    let e = HOST_GAMMA / gamma;
    // The default brightness's 2.2 reached through the script's float sum and the console text: exactly 1.
    if (e - 1.0).abs() < 1e-5 { 1.0 } else { e }
}

impl Settings {
    /// The gamma from the brightness setting (profile 112).
    pub fn gamma(&self) -> f32 {
        gamma_for_brightness(self.profile_int(ids::BRIGHTNESS).unwrap_or(seed_of(ids::BRIGHTNESS)))
    }
}

/// The display gamma now: the last `gamma` command's, else the saved brightness's; [`HOST_GAMMA`] when the file was
/// not loaded.
pub fn display_gamma() -> f32 {
    with_live(|l| if l.loaded { l.gamma_now.unwrap_or_else(|| l.saved.gamma()) } else { HOST_GAMMA })
}

/// The post chain's output exponent now ([`output_exponent`] of [`display_gamma`]).
pub fn gamma_exponent() -> f32 {
    output_exponent(display_gamma())
}

// ------------------------------------------------------------------------------------------- texture quality

/// What the samplers take: anisotropy (1 = off) and the lowest mip drawn (the texture quality's LOD bias).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SamplerQuality {
    pub anisotropy: u16,
    pub lod_min_clamp: f32,
}

/// The host's samplers before this lane: 8x, every mip.
pub const HOST_SAMPLERS: SamplerQuality = SamplerQuality { anisotropy: 8, lod_min_clamp: 0.0 };

impl Settings {
    /// `MaxAnisotropy`: the script sends `0` for Off, else `2^choice` (2x .. 16x); Off is anisotropy 1 here.
    pub fn max_anisotropy(&self) -> u16 {
        match self.choice("MaxAnisotropy").unwrap_or(0) {
            c if c <= 0 => 1,
            c => 1u16 << c.min(4),
        }
    }

    /// `TextureQuality`: the script sends `2 - choice` (High 0, Medium 1, Low 2). The host takes it as a LOD bias:
    /// that many top mips are not sampled (public UE3's texture LOD bias; UNVERIFIED what BL2's native does with it).
    /// Here the bias counts from the top mip the host uploaded, which is the full chain on a full install.
    pub fn texture_lod_bias(&self) -> u32 {
        (2 - self.choice("TextureQuality").unwrap_or(2)).clamp(0, 2) as u32
    }

    pub fn sampler_quality(&self) -> SamplerQuality {
        SamplerQuality { anisotropy: self.max_anisotropy(), lod_min_clamp: self.texture_lod_bias() as f32 }
    }
}

/// The samplers' quality for a renderer built now ([`HOST_SAMPLERS`] when the file was not loaded).
pub fn sampler_quality() -> SamplerQuality {
    with_live(|l| if l.loaded { l.saved.sampler_quality() } else { HOST_SAMPLERS })
}

// ---------------------------------------------------------------------------------- view and foliage distance

/// The view distance scale of each `ViewDistance` choice (Low, Medium, High, Ultra high). The script sends the choice
/// as is (`SCALE SET ViewDistance <choice>`, then `SetGlobalViewDistance(choice)`); what the engine scales is native.
/// Ultra high's 2.0 is the shipped engine default `ViewDistanceUltraHighScale=2.0` (maintainer's install, recorded in
/// `docs/BL2_REMASTER_ANALYSIS.md` section 4.2). High 1.0 keeps the packages' own distances. Low 0.5 and Medium 0.75
/// are host choices: the shipped values for those levels are not on record (UNVERIFIED; the maintainer's engine
/// configuration has them). Taken as public UE3's `MaxDrawDistanceScale` (a factor on every cull distance).
pub const VIEW_DISTANCE_SCALES: [f32; 4] = [0.5, 0.75, 1.0, 2.0];

/// `FoliageDistance`: the script's `FoliageDrawRadiusMultiplier`, 0.5 at Near (choice 0), 1.0 at Far.
pub const FOLIAGE_MULTIPLIERS: [f32; 2] = [0.5, 1.0];

/// The factors on cull distances: all placements, and foliage placements on top.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DrawScales {
    pub view: f32,
    pub foliage: f32,
}

impl DrawScales {
    pub const HOST: DrawScales = DrawScales { view: 1.0, foliage: 1.0 };

    /// The factor on one placement's distance.
    pub fn factor(&self, foliage: bool) -> f32 {
        self.view * if foliage { self.foliage } else { 1.0 }
    }
}

impl Settings {
    pub fn draw_scales(&self) -> DrawScales {
        let v = self.choice("ViewDistance").unwrap_or(2).clamp(0, 3) as usize;
        let f = self.choice("FoliageDistance").unwrap_or(1).clamp(0, 1) as usize;
        DrawScales { view: VIEW_DISTANCE_SCALES[v], foliage: FOLIAGE_MULTIPLIERS[f] }
    }
}

/// The cull factors now (applied at once, as the original's `SCALE SET`); [`DrawScales::HOST`] when the file was not
/// loaded.
pub fn draw_scales() -> DrawScales {
    with_live(|l| if l.loaded { l.saved.draw_scales() } else { DrawScales::HOST })
}

// ------------------------------------------------------------------------------------------------ frame cap

/// `FramerateLocking`'s choices, as its captions in the class defaults name them: smoothed 22-62, capped 30, 50, 60,
/// 72, 120, unlimited. The script sends the choice index (`SCALE SET FramerateLocking <choice>`); the numbers come
/// from the captions, the engine's handling is native (UNVERIFIED).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FrameCap {
    /// Public UE3's smoothed frame rate: the tick rate held to the running average, clamped to `min..=max` fps.
    Smoothed { min: f64, max: f64 },
    Fixed(f64),
    Unlimited,
}

pub const FRAME_CAPS: [FrameCap; 7] = [
    FrameCap::Smoothed { min: 22.0, max: 62.0 },
    FrameCap::Fixed(30.0),
    FrameCap::Fixed(50.0),
    FrameCap::Fixed(60.0),
    FrameCap::Fixed(72.0),
    FrameCap::Fixed(120.0),
    FrameCap::Unlimited,
];

impl Settings {
    pub fn frame_cap(&self) -> FrameCap {
        FRAME_CAPS[self.choice("FramerateLocking").unwrap_or(6).clamp(0, 6) as usize]
    }
}

/// The frame cap now; unlimited when the file was not loaded.
pub fn frame_cap() -> FrameCap {
    with_live(|l| if l.loaded { l.saved.frame_cap() } else { FrameCap::Unlimited })
}

/// Paces the window loop's frames under a [`FrameCap`]. Public UE3's smoothing keeps a running average of the frame
/// time; the weight here (1/30 per frame) is a host choice (UNVERIFIED).
#[derive(Debug, Clone, Copy, Default)]
pub struct FramePacer {
    average: Option<f64>,
}

impl FramePacer {
    const WEIGHT: f64 = 1.0 / 30.0;

    /// Takes the last frame's length `dt` (seconds) and gives the shortest time the next frame may take under `cap`
    /// (`None`: no wait).
    pub fn min_interval(&mut self, cap: FrameCap, dt: f64) -> Option<Duration> {
        if dt.is_finite() && dt > 0.0 {
            self.average = Some(match self.average {
                Some(a) => a + (dt - a) * Self::WEIGHT,
                None => dt,
            });
        }
        let fps = match cap {
            FrameCap::Unlimited => return None,
            FrameCap::Fixed(fps) => fps,
            FrameCap::Smoothed { min, max } => match self.average {
                Some(a) if a > 0.0 => (1.0 / a).clamp(min, max),
                _ => max,
            },
        };
        (fps > 0.0).then(|| Duration::from_secs_f64(1.0 / fps))
    }

    /// When the next frame may start, given when the last one started and how long it took.
    pub fn next_frame_at(&mut self, cap: FrameCap, last_start: Instant, dt: f64) -> Option<Instant> {
        self.min_interval(cap, dt).map(|i| last_start + i)
    }
}

// --------------------------------------------------------------------------------------------------- decals

/// The decal pool caps: the cap a world starts with (`DecalManager.MaxActiveDecals`) and the caps the options' close
/// applies (`MaxActiveDecalsLow` at Normal, `MaxActiveDecalsHigh` at High; `OptionsGFxMovie.OnClose`). The installed
/// `Engine.upk`'s `Default__DecalManager` tags none of the three (`ow-package --object-dump`: 0 own properties), so
/// they come from the engine configuration, which this machine's copy of the install does not carry. Host choices,
/// UNVERIFIED: the start and High keep the host's own cap (`crate::decals::MAX_SPAWNED`, 256), Normal is half of it.
pub const MAX_ACTIVE_DECALS: usize = 256;
pub const MAX_ACTIVE_DECALS_LOW: usize = 128;
pub const MAX_ACTIVE_DECALS_HIGH: usize = 256;

impl Settings {
    /// `DynamicDecals`: TRUE when `NumberOfDecals` is above Off (script).
    pub fn dynamic_decals(&self) -> bool {
        self.choice("NumberOfDecals").unwrap_or(2) > 0
    }
}

/// What the options' close does to the decal pool for a `NumberOfDecals` choice, given the cap now (script, own
/// words): High sets the high cap; Normal sets the low cap and, when that changed it, clears the pool; Off leaves
/// both. Returns the new cap and whether the pool is cleared.
pub fn decal_close(choice: i32, cap_now: usize) -> (usize, bool) {
    match choice {
        2 => (MAX_ACTIVE_DECALS_HIGH, false),
        1 if cap_now != MAX_ACTIVE_DECALS_LOW => (MAX_ACTIVE_DECALS_LOW, true),
        _ => (cap_now, false),
    }
}

/// Whether combat decals spawn now (at once: `SCALE SET DynamicDecals`); true when the file was not loaded.
pub fn dynamic_decals() -> bool {
    with_live(|l| !l.loaded || l.saved.dynamic_decals())
}

/// The spawned-decal pool's cap: the class default until an options close sets another; `None` (the host's own cap)
/// when the file was not loaded.
pub fn decal_cap() -> Option<usize> {
    with_live(|l| l.loaded.then_some(l.decal_cap_now))
}

/// How many times an options close cleared the decal pool (the decals drop their spawned ones when it changes).
pub fn decal_pool_clears() -> u64 {
    with_live(|l| l.decal_pool_clears)
}

// ---------------------------------------------------------------------------------------------------- audio

/// The volumes the original's `SetAudioGroupVolumesFromProfile` applies, each `value / 10` (script): the master,
/// music, effects and dialogue to the audio engine's parameters (Wwise RTPCs), effects and dialogue also to the
/// engine's own volumes, and VOIP clamped to 0..1. Applied at once. The host has no audio yet: this is where it will
/// read them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AudioVolumes {
    pub master: f32,
    pub music: f32,
    pub sfx: f32,
    pub voice_over: f32,
    pub voip: f32,
    /// `AudioFocus` On (choice 0): mute when the window loses focus.
    pub mute_on_focus_loss: bool,
}

impl Settings {
    pub fn audio(&self) -> AudioVolumes {
        let v = |id: i32| self.profile_int(id).unwrap_or(seed_of(id)) as f32 / 10.0;
        AudioVolumes {
            master: v(ids::MASTER_VOLUME),
            music: v(ids::MUSIC_VOLUME),
            sfx: v(ids::SFX_VOLUME),
            voice_over: v(ids::VO_VOLUME),
            voip: v(ids::VOICE_VOLUME).clamp(0.0, 1.0),
            mute_on_focus_loss: self.on("AudioFocus"),
        }
    }
}

/// The volumes now (live).
pub fn audio() -> AudioVolumes {
    with_live(|l| l.saved.audio())
}

// ------------------------------------------------------------------------------------------------------ HUD

/// The HUD scales the original's `SetHUDScaleFromProfile` sets on the controller, each `value / 100` (script), at
/// once: H. bounds (x), V. bounds (y), HUD scale (e).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HudScale {
    pub x: f32,
    pub y: f32,
    pub e: f32,
}

impl HudScale {
    pub const ONE: HudScale = HudScale { x: 1.0, y: 1.0, e: 1.0 };

    /// The movie's horizontal and vertical scale: bounds times the overall scale. How the original's native turns the
    /// three into its 3D movie's matrices is not read; the host scales the flat movie about the stage centre
    /// (UNVERIFIED).
    pub fn movie_scale(&self) -> (f32, f32) {
        (self.x * self.e, self.y * self.e)
    }
}

impl Settings {
    pub fn hud_scale(&self) -> HudScale {
        let v = |id: i32| self.profile_int(id).unwrap_or(seed_of(id)) as f32 / 100.0;
        HudScale { x: v(ids::HUD_SCALE_X), y: v(ids::HUD_SCALE_Y), e: v(ids::HUD_SCALE_E) }
    }

    /// UI sway on: the controller's `bDisableUISway` is `value == 1` (On is value id 0).
    pub fn ui_sway(&self) -> bool {
        self.profile_int(ids::DISABLE_UI_SWAY) != Some(1)
    }
}

/// The HUD scale now (live); one when the file was not loaded.
pub fn hud_scale() -> HudScale {
    with_live(|l| if l.loaded { l.saved.hud_scale() } else { HudScale::ONE })
}

/// UI sway as of the last close (set in `SetSettingsFromProfile`).
pub fn ui_sway() -> bool {
    with_live(|l| !l.loaded || l.closed.ui_sway())
}

// -------------------------------------------------------------------------------------------------- gamepad

/// The gamepad values `SetSettingsFromProfile` applies on close (script): sensitivity `0.25 + (value / 10) x 2.5`
/// into `WillowPlayerInput.ControllerSensitivityX/Y`, the four inverts (value 1), aim assist and per-shot vibration.
/// The host reads no gamepad yet; this is where it will read them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Gamepad {
    pub sensitivity_x: f32,
    pub sensitivity_y: f32,
    pub invert_look: bool,
    pub invert_turn: bool,
    pub invert_move: bool,
    pub invert_strafe: bool,
    pub aim_assist: bool,
    pub per_shot_vibration: bool,
}

/// `0.25 + (value / 10) x 2.5` (script).
pub fn controller_sensitivity(value: i32) -> f32 {
    0.25 + (value as f32 / 10.0) * 2.5
}

impl Settings {
    pub fn gamepad(&self) -> Gamepad {
        let int = |id: i32| self.profile_int(id).unwrap_or(seed_of(id));
        Gamepad {
            sensitivity_x: controller_sensitivity(int(ids::CONTROLLER_SENSITIVITY_X)),
            sensitivity_y: controller_sensitivity(int(ids::CONTROLLER_SENSITIVITY_Y)),
            invert_look: int(ids::INVERT_GAMEPAD_LOOK) == 1,
            invert_turn: int(ids::GAMEPAD_INVERT_TURN) == 1,
            invert_move: int(ids::GAMEPAD_INVERT_MOVE) == 1,
            invert_strafe: int(ids::GAMEPAD_INVERT_STRAFE) == 1,
            aim_assist: int(ids::AUTO_AIM) == 1,
            per_shot_vibration: int(ids::PER_SHOT_FORCE_FEEDBACK) == 1,
        }
    }

    /// `GameDetail`'s `PopulationAdjustment`: `(2 - choice) x -20` (script): -40, -20, 0.
    pub fn population_adjustment(&self) -> i32 {
        (2 - self.choice("GameDetail").unwrap_or(2)) * -20
    }
}

/// The gamepad values as of the last close.
pub fn gamepad() -> Gamepad {
    with_live(|l| l.closed.gamepad())
}

/// The population adjustment now (kept; the host spawns no population yet).
pub fn population_adjustment() -> i32 {
    with_live(|l| l.saved.population_adjustment())
}

// ---------------------------------------------------------------------------------------------- the close

/// The options menu closed (`OptionsGFxMovie.OnClose`): what the original applies on close takes the saved values.
pub fn options_closed() {
    super::update(false, |l: &mut Live| {
        l.closed = l.saved.clone();
        let (cap, clear) = decal_close(l.saved.choice("NumberOfDecals").unwrap_or(2), l.decal_cap_now);
        l.decal_cap_now = cap;
        if clear {
            l.decal_pool_clears += 1;
        }
    });
}

/// Records the gamma a `gamma` console command set (live).
pub fn set_gamma_now(gamma: f32) {
    if gamma.is_finite() && gamma > 0.0 {
        super::update(false, |l: &mut Live| l.gamma_now = Some(gamma));
    }
}

fn on_off(b: bool) -> &'static str {
    if b { "on" } else { "off" }
}

/// One line naming what lane R2-OPTIONS applies from `s`.
pub fn applied_line(s: &Settings) -> String {
    let q = s.sampler_quality();
    let d = s.draw_scales();
    let h = s.hud_scale();
    let a = s.audio();
    format!(
        "settings applied (R2-OPTIONS): gamma {:.2}, anisotropy {}x, mips dropped {}, view distance x{}, foliage x{}, \
         frame cap {:?}, combat decals {}, HUD scale {:.2}/{:.2}/{:.2}, UI sway {}; kept for audio: \
         master {:.1} music {:.1} sfx {:.1} dialogue {:.1} voip {:.1}",
        s.gamma(),
        q.anisotropy,
        q.lod_min_clamp,
        d.view,
        d.foliage,
        s.frame_cap(),
        on_off(s.dynamic_decals()),
        h.x,
        h.y,
        h.e,
        on_off(s.ui_sway()),
        a.master,
        a.music,
        a.sfx,
        a.voice_over,
        a.voip
    )
}

#[cfg(test)]
mod tests;
