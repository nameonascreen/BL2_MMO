//! Lane V7-OPTIONS (BL2_MMO fork, AI-assisted, Claude Code): the host's own settings file and the typed values the
//! renderer, the window and the play mode read. Maintainer ruling 2026-12-08-07: the host reads and writes its own
//! file in its own folder and never the game's own configuration; what the original takes from its shipped
//! configuration is recorded as a finding and seeded here. The census of the options menu these values come from is
//! `docs/verification/OPTIONS_MENU.md`.
//!
//! **The file.** [`FILE_NAME`] in the folder [`DIR_ENV`] names, else the folder of the running executable. Plain text,
//! one `key = value` per line, `#` comments; unknown lines are kept as they are when the file is written back:
//! - `system.<Name> = <choice>`: a `WillowSystemSettings.SystemOptions` entry by name, the menu's choice index (the
//!   `CurrValue` the menu shows; index 0 is the first choice of the entry's list, "On" for the on/off entries);
//! - `profile.<Id> = <value>`: a profile setting of the menu's pages (`WillowProfileSettings` ids), its value id or
//!   slider value; a text value is quoted;
//! - `window.width`, `window.height`, `window.fullscreen`, `window.windowed_fullscreen`: the resolution and window
//!   mode the menu's resolution and window-mode pages confirm.
//!
//! **Live state.** One process-wide copy ([`with_live`], [`update`]): the world thread's natives (`crate::menu::options`)
//! change it, the main thread reads it; every change bumps [`generation`] and is written to the file when it is a saved
//! value. Values the host applies go to the renderer's handles at once ([`register_renderer`]) and to the window and
//! surface on the next frame ([`WindowApply`]).
//!
//! Every mapping from a choice to an effect is the game's script's (`WillowSystemSettings.UpdateSystemOption`, read
//! locally with `research/script_disasm.py`; own words in the census); how the original's natives load the values back
//! is not read and is UNVERIFIED.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

/// The settings file's name (the host's own; not a game file name or format).
pub const FILE_NAME: &str = "ow-host-settings.txt";
/// The environment variable naming the folder that holds [`FILE_NAME`] (tests and portable runs).
pub const DIR_ENV: &str = "OW_SETTINGS_DIR";
/// The format number written on the file's first value line.
pub const FORMAT: u32 = 1;

/// Whether the host applies an option, and how; or why not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Applied {
    Yes(&'static str),
    No(&'static str),
}

impl Applied {
    pub fn is_applied(&self) -> bool {
        matches!(self, Applied::Yes(_))
    }

    pub fn text(&self) -> &'static str {
        match self {
            Applied::Yes(t) | Applied::No(t) => t,
        }
    }
}

/// One `WillowSystemSettings.SystemOptions` entry: its name and choice count (the class defaults' array, installed
/// `WillowGame.upk`), the seed the host's file starts with and how it was found, and what the host does with it.
#[derive(Debug, Clone, Copy)]
pub struct SystemOption {
    pub name: &'static str,
    pub count: i32,
    pub seed: i32,
    pub found: &'static str,
    pub applied: Applied,
}

const NOT_SHIPPED: &str = "not found: the original takes it from the install's shipped engine configuration, which this \
     machine's copy of the install does not carry; host choice, UNVERIFIED";

/// The class defaults' entries, in their order (index 0 is `Resolution`, which the file keeps as `window.*`).
pub const SYSTEM_OPTIONS: &[SystemOption] = &[
    SystemOption {
        name: "Resolution",
        count: 0,
        seed: 0,
        found: "the list is the display's modes (native, not read); the file keeps window.width and window.height",
        applied: Applied::Yes("window inner size (SetRes, confirmed by SCALE SET ResX/ResY)"),
    },
    SystemOption {
        name: "AmbientOcclusion",
        count: 2,
        seed: 0,
        found: "shipped engine default AmbientOcclusion=True, recorded from the maintainer's install in \
                docs/BL2_REMASTER_ANALYSIS.md section 4.2; True is choice 0 by UpdateSystemOption's even/odd rule",
        applied: Applied::Yes("the AO pass's system switch (crate::post::dof)"),
    },
    SystemOption {
        name: "MaxAnisotropy",
        count: 5,
        // Lane R2-OPTIONS: 8x, the anisotropy the host's samplers used before this option drove them (host choice).
        seed: 3,
        found: NOT_SHIPPED,
        applied: Applied::Yes("the scene, terrain and water samplers' anisotropy, when the renderer is built (R2-OPTIONS)"),
    },
    SystemOption {
        name: "NumberOfDecals",
        count: 3,
        seed: 2,
        found: NOT_SHIPPED,
        applied: Applied::Yes("combat decals off at Off (DynamicDecals); the pool cap on close (R2-OPTIONS)"),
    },
    SystemOption {
        name: "DepthOfField",
        count: 2,
        seed: 0,
        found: NOT_SHIPPED,
        applied: Applied::Yes("the DOF pass's system switch (crate::post::dof); On allows it, the packages decide"),
    },
    SystemOption {
        name: "LensFlares",
        count: 2,
        seed: 0,
        found: NOT_SHIPPED,
        applied: Applied::No("not on the menu's pages; kept"),
    },
    SystemOption {
        name: "FoliageDistance",
        count: 2,
        seed: 1,
        found: NOT_SHIPPED,
        applied: Applied::Yes("the foliage placements' cull distances times 0.5 or 1.0 (R2-OPTIONS)"),
    },
    SystemOption {
        name: "Fullscreen",
        count: 3,
        seed: 0, // BL2_MMO fork (decision 2026-12-14-01): fullscreen, matching `WindowSettings::default`
        found: NOT_SHIPPED,
        applied: Applied::Yes("window mode; the file keeps window.fullscreen and window.windowed_fullscreen"),
    },
    SystemOption {
        name: "VSync",
        count: 2,
        seed: 0,
        found: NOT_SHIPPED,
        applied: Applied::Yes("the surface's present mode"),
    },
    SystemOption {
        name: "TextureQuality",
        count: 3,
        seed: 2,
        found: NOT_SHIPPED,
        applied: Applied::Yes("the samplers' lowest mip (2 - choice mips dropped), when the renderer is built (R2-OPTIONS)"),
    },
    SystemOption {
        name: "bNVIDIA3d",
        count: 2,
        seed: 1,
        found: NOT_SHIPPED,
        applied: Applied::No("not on the menu's pages; kept"),
    },
    SystemOption {
        name: "GameDetail",
        count: 3,
        seed: 2,
        found: NOT_SHIPPED,
        applied: Applied::No("kept as PopulationAdjustment (crate::settings::population_adjustment): the host spawns no population"),
    },
    SystemOption {
        name: "ViewDistance",
        count: 4,
        seed: 2,
        found: NOT_SHIPPED,
        applied: Applied::Yes("every placement's cull distance times the view distance scale (R2-OPTIONS)"),
    },
    SystemOption {
        name: "FramerateLocking",
        count: 7,
        seed: 6,
        found: NOT_SHIPPED,
        applied: Applied::Yes("the window loop's frame cap (R2-OPTIONS)"),
    },
    SystemOption {
        name: "PhysXLevel",
        count: 3,
        seed: 0,
        found: "shipped engine default PhysXLevel=0, recorded from the maintainer's install in \
                docs/BL2_REMASTER_ANALYSIS.md section 4.2; UpdateSystemOption passes the choice as the level",
        applied: Applied::No("the host has no PhysX effects"),
    },
    SystemOption {
        name: "AudioFocus",
        count: 2,
        seed: 1,
        found: NOT_SHIPPED,
        applied: Applied::No("kept for the host's audio (crate::settings::audio): the host has no audio"),
    },
    SystemOption {
        name: "FXAA",
        count: 2,
        seed: 0,
        found: "not found (NOT_SHIPPED); seeded on, lane V5-AA's host default, UNVERIFIED",
        applied: Applied::Yes("the FXAA pass (crate::post::aa)"),
    },
    SystemOption {
        name: "TextureFade",
        count: 2,
        seed: 0,
        found: NOT_SHIPPED,
        applied: Applied::No("the host has no texture fade-in"),
    },
];

/// One profile setting the options pages show: its id and name (`WillowProfileSettings` class defaults), the page,
/// its seed (the class defaults' `DefaultSettings` value, installed `WillowGame.upk`; the live run reads the same list
/// from the packages and takes its values first), and what the host does with it.
#[derive(Debug, Clone, Copy)]
pub struct ProfileOption {
    pub id: i32,
    pub name: &'static str,
    pub page: &'static str,
    pub seed: i32,
    pub applied: Applied,
}

// Lane R2-OPTIONS: the audio and gamepad values have typed readers (`crate::settings::audio`, `gamepad`) for the
// systems that will play sound and read a pad; the host has neither yet.
const NO_AUDIO: Applied = Applied::No("kept for the host's audio (crate::settings::audio): the host has no audio");
const NO_PAD: Applied = Applied::No("kept for a gamepad (crate::settings::gamepad): the host reads no gamepad");
const KEPT: Applied = Applied::No("kept; the host's systems do not read it yet");
const HUD_SCALE: Applied = Applied::Yes("the HUD movie's scale about the stage centre, live (R2-OPTIONS)");

/// The profile settings of the options pages (ids from the pages' `Populate` script), plus id 16, the colour blind
/// mode the video page stores through `SetColorBlindModeProfileSetting`.
pub const PROFILE_OPTIONS: &[ProfileOption] = &[
    ProfileOption { id: 118, name: "DisableTrainingMessages", page: "gameplay", seed: 0, applied: KEPT },
    ProfileOption { id: 109, name: "AcceptDuels", page: "gameplay", seed: 1, applied: KEPT },
    ProfileOption { id: 135, name: "ZoomToggle", page: "gameplay", seed: 0, applied: KEPT },
    ProfileOption { id: 134, name: "CrouchToggle", page: "gameplay", seed: 0, applied: KEPT },
    ProfileOption { id: 140, name: "AbsoluteMinimap", page: "gameplay", seed: 0, applied: KEPT },
    ProfileOption { id: 153, name: "ItemRotationNew", page: "gameplay", seed: 1, applied: KEPT },
    ProfileOption { id: 145, name: "DriftCameraLock", page: "gameplay", seed: 0, applied: KEPT },
    ProfileOption { id: 165, name: "InvertedReverseSteering", page: "gameplay", seed: 0, applied: KEPT },
    ProfileOption { id: 148, name: "TradingDisabled", page: "gameplay", seed: 0, applied: KEPT },
    ProfileOption { id: 157, name: "ShouldCensorContent", page: "gameplay", seed: 0, applied: KEPT },
    ProfileOption { id: 159, name: "GunzerkingAutoSwitch", page: "gameplay", seed: 0, applied: KEPT },
    ProfileOption { id: 160, name: "EasterEggOption", page: "gameplay", seed: 0, applied: KEPT },
    ProfileOption { id: 107, name: "MusicVolume", page: "audio", seed: 10, applied: NO_AUDIO },
    ProfileOption { id: 108, name: "SFXVolume", page: "audio", seed: 10, applied: NO_AUDIO },
    ProfileOption { id: 127, name: "VOVolume", page: "audio", seed: 10, applied: NO_AUDIO },
    ProfileOption { id: 111, name: "EnableSubtitles", page: "audio", seed: 1, applied: KEPT },
    ProfileOption { id: 117, name: "DisableOptionalVO", page: "audio", seed: 0, applied: NO_AUDIO },
    ProfileOption { id: 125, name: "PushToTalk", page: "audio", seed: 1, applied: NO_AUDIO },
    ProfileOption { id: 124, name: "VoiceVolume", page: "audio", seed: 10, applied: NO_AUDIO },
    // Lane R2-OPTIONS: the master volume has no menu item, but the audio step applies it (profile 101, class default
    // 12); kept so the host's audio can read it.
    ProfileOption { id: 101, name: "MasterVolume (no menu item)", page: "audio", seed: 12, applied: NO_AUDIO },
    ProfileOption {
        id: 112,
        name: "Brightness",
        page: "video",
        seed: 7,
        applied: Applied::Yes("the post chain's output gamma, 1.5 + 0.1 x value (R2-OPTIONS)"),
    },
    ProfileOption { id: 147, name: "SplitDirection", page: "video", seed: 0, applied: KEPT },
    ProfileOption { id: 141, name: "HUDScaleX", page: "video", seed: 100, applied: HUD_SCALE },
    ProfileOption { id: 142, name: "HUDScaleY", page: "video", seed: 100, applied: HUD_SCALE },
    ProfileOption { id: 120, name: "HUDScaleE", page: "video", seed: 100, applied: HUD_SCALE },
    ProfileOption {
        id: 163,
        name: "DisableUISway",
        page: "video",
        seed: 0,
        applied: Applied::No("read by the HUD on close (crate::settings::ui_sway); the host's HUD has no sway motion to turn off"),
    },
    ProfileOption {
        id: 129,
        name: "PlayerFOV",
        page: "video",
        seed: 90,
        applied: Applied::Yes("the play camera's horizontal FOV at 16:9 (ToVFOV, as SetPlayerFOV)"),
    },
    ProfileOption { id: 16, name: "AutoAim (colour blind mode, 1..4)", page: "video", seed: 1, applied: KEPT },
    ProfileOption {
        id: 105,
        name: "InvertMouseLook",
        page: "keyboard/mouse",
        seed: 0,
        applied: Applied::Yes("the play mode's mouse pitch"),
    },
    ProfileOption {
        id: 121,
        name: "MouseSensitivity",
        page: "keyboard/mouse",
        seed: 60,
        applied: Applied::Yes("the play mode's mouse turn, scaled from the host's own rate at the seed"),
    },
    ProfileOption { id: 152, name: "MouseSmoothing", page: "keyboard/mouse", seed: 0, applied: KEPT },
    ProfileOption { id: 167, name: "MouseAutoAim", page: "keyboard/mouse", seed: 0, applied: KEPT },
    ProfileOption { id: 2, name: "InvertGamepadLook", page: "controller", seed: 0, applied: NO_PAD },
    ProfileOption { id: 154, name: "GamepadInvertTurn", page: "controller", seed: 0, applied: NO_PAD },
    ProfileOption { id: 155, name: "GamepadInvertMove", page: "controller", seed: 0, applied: NO_PAD },
    ProfileOption { id: 156, name: "GamepadInvertStrafe", page: "controller", seed: 0, applied: NO_PAD },
    ProfileOption { id: 102, name: "ControllerSensitivityX", page: "controller", seed: 6, applied: NO_PAD },
    ProfileOption { id: 103, name: "ControllerSensitivityY", page: "controller", seed: 6, applied: NO_PAD },
    ProfileOption { id: 113, name: "AutoAim", page: "controller", seed: 1, applied: NO_PAD },
    ProfileOption { id: 128, name: "PerShotForceFeedback", page: "controller", seed: 1, applied: NO_PAD },
];

/// The profile ids the play mode reads.
pub mod ids {
    pub const PLAYER_FOV: i32 = 129;
    pub const INVERT_MOUSE: i32 = 105;
    pub const MOUSE_SENSITIVITY: i32 = 121;
    // Lane R2-OPTIONS: the ids the other applied options read (the pages' script).
    pub const BRIGHTNESS: i32 = 112;
    pub const MASTER_VOLUME: i32 = 101;
    pub const MUSIC_VOLUME: i32 = 107;
    pub const SFX_VOLUME: i32 = 108;
    pub const VO_VOLUME: i32 = 127;
    pub const VOICE_VOLUME: i32 = 124;
    pub const HUD_SCALE_X: i32 = 141;
    pub const HUD_SCALE_Y: i32 = 142;
    pub const HUD_SCALE_E: i32 = 120;
    pub const DISABLE_UI_SWAY: i32 = 163;
    pub const INVERT_GAMEPAD_LOOK: i32 = 2;
    pub const GAMEPAD_INVERT_TURN: i32 = 154;
    pub const GAMEPAD_INVERT_MOVE: i32 = 155;
    pub const GAMEPAD_INVERT_STRAFE: i32 = 156;
    pub const CONTROLLER_SENSITIVITY_X: i32 = 102;
    pub const CONTROLLER_SENSITIVITY_Y: i32 = 103;
    pub const AUTO_AIM: i32 = 113;
    pub const PER_SHOT_FORCE_FEEDBACK: i32 = 128;
    pub const KEY_REBINDING: i32 = 149;
}

/// A stored profile value.
#[derive(Debug, Clone, PartialEq)]
pub enum ProfileValue {
    Int(i32),
    Float(f32),
    Text(String),
}

impl ProfileValue {
    pub fn as_int(&self) -> Option<i32> {
        match self {
            ProfileValue::Int(v) => Some(*v),
            ProfileValue::Float(f) => Some(*f as i32),
            ProfileValue::Text(_) => None,
        }
    }
}

/// The resolution and window mode the menu confirmed (the file's `window.*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowSettings {
    pub width: u32,
    pub height: u32,
    pub fullscreen: bool,
    pub windowed_fullscreen: bool,
}

impl Default for WindowSettings {
    fn default() -> Self {
        // BL2_MMO fork (decision 2026-12-14-01): fullscreen, as the original opens on a first start (seen in the
        // maintainer's recording); 1920x1080, which a monitor without that mode opens borderless (`set_window_mode`).
        // Was the host's 1280x720 window.
        WindowSettings { width: 1920, height: 1080, fullscreen: true, windowed_fullscreen: false }
    }
}

impl WindowSettings {
    /// The window-mode choice the menu shows: 0 fullscreen, 1 windowed, 2 fullscreen windowed (the order of the
    /// `Fullscreen` entry's choices; `GetWindowModeString`'s `f`, `w`, `z`).
    pub fn mode(&self) -> i32 {
        if self.windowed_fullscreen {
            2
        } else if self.fullscreen {
            0
        } else {
            1
        }
    }

    pub fn set_mode(&mut self, mode: i32) {
        self.fullscreen = mode == 0;
        self.windowed_fullscreen = mode == 2;
    }
}

/// The settings: what the file holds.
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub system: BTreeMap<String, i32>,
    pub profile: BTreeMap<i32, ProfileValue>,
    pub window: WindowSettings,
    /// BL2_MMO fork (decision 2026-12-14-17): whether the game's achievement unlocks are written to the player's
    /// Steam account. Off unless the file turns it on (`steam.achievements = true`): this host does not yet run the
    /// whole game, so an unlock it reaches early would be a real, lasting change to the account.
    pub steam_achievements: bool,
    /// Lines the reader did not take, kept as they are.
    pub unknown: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings::seeded()
    }
}

impl Settings {
    /// The seeds: every system option at its seed and every page's profile option at its class default.
    pub fn seeded() -> Settings {
        let system =
            SYSTEM_OPTIONS.iter().filter(|o| o.count > 0).map(|o| (o.name.to_string(), o.seed)).collect();
        let profile = PROFILE_OPTIONS.iter().map(|o| (o.id, ProfileValue::Int(o.seed))).collect();
        Settings { system, profile, window: WindowSettings::default(), steam_achievements: false, unknown: Vec::new() }
    }

    /// A system option's choice, clamped to its count; `None` for a name the table does not hold.
    pub fn choice(&self, name: &str) -> Option<i32> {
        let def = system_option(name)?;
        let v = self.system.get(name).copied().unwrap_or(def.seed);
        Some(if def.count > 0 { v.clamp(0, def.count - 1) } else { v })
    }

    /// Sets a system option's choice (refused when out of range or unknown).
    pub fn set_choice(&mut self, name: &str, choice: i32) -> bool {
        match system_option(name) {
            Some(def) if def.count > 0 && (0..def.count).contains(&choice) => {
                self.system.insert(def.name.to_string(), choice);
                true
            }
            _ => false,
        }
    }

    /// An on/off option is on at even choices (UpdateSystemOption's `Value % 2 == 0` -> TRUE).
    pub fn on(&self, name: &str) -> bool {
        self.choice(name).is_some_and(|c| c % 2 == 0)
    }

    pub fn profile_int(&self, id: i32) -> Option<i32> {
        self.profile.get(&id).and_then(ProfileValue::as_int)
    }

    // ---- typed accessors (what the host applies) ----

    /// FXAA on.
    pub fn fxaa(&self) -> bool {
        self.on("FXAA")
    }

    /// The depth of field system switch as `crate::post::dof::SystemSettings` takes it: `Some(false)` off; on is
    /// `Some(true)`, which allows the effect and leaves it to the packages (the passes draw unless it is false).
    pub fn depth_of_field(&self) -> Option<bool> {
        Some(self.on("DepthOfField"))
    }

    /// The ambient occlusion switch (as [`Settings::depth_of_field`]).
    pub fn ambient_occlusion(&self) -> Option<bool> {
        Some(self.on("AmbientOcclusion"))
    }

    pub fn vsync(&self) -> bool {
        self.on("VSync")
    }

    /// The horizontal FOV at 16:9, degrees (profile `PlayerFOV`).
    pub fn fov_h_deg(&self) -> f64 {
        f64::from(self.profile_int(ids::PLAYER_FOV).unwrap_or(seed_of(ids::PLAYER_FOV)))
    }

    pub fn invert_mouse(&self) -> bool {
        self.profile_int(ids::INVERT_MOUSE) == Some(1)
    }

    /// The factor on the host's own mouse turn rate: the profile's `MouseSensitivity` over its seed, so the seed
    /// keeps the host's rate. Host choice: how the game's `PlayerInput.SetSensitivity` scales input is native and not
    /// read (UNVERIFIED).
    pub fn mouse_scale(&self) -> f64 {
        let seed = f64::from(seed_of(ids::MOUSE_SENSITIVITY));
        let v = f64::from(self.profile_int(ids::MOUSE_SENSITIVITY).unwrap_or(seed_of(ids::MOUSE_SENSITIVITY)));
        if seed > 0.0 { v / seed } else { 1.0 }
    }

    // ---- the file ----

    /// Reads the file's text over the seeds. Bad lines are kept verbatim in [`Settings::unknown`] and reported.
    pub fn parse(text: &str) -> (Settings, Vec<String>) {
        let mut s = Settings::seeded();
        let mut problems = Vec::new();
        for (n, raw) in text.lines().enumerate() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                problems.push(format!("line {}: no `=`", n + 1));
                s.unknown.push(raw.to_string());
                continue;
            };
            let (key, value) = (key.trim(), strip_comment(value.trim()));
            let ok = if key == "format" {
                value.parse::<u32>().is_ok()
            } else if let Some(name) = key.strip_prefix("system.") {
                value.parse::<i32>().ok().is_some_and(|v| s.set_choice(name, v))
            } else if let Some(id) = key.strip_prefix("profile.") {
                match (id.parse::<i32>(), parse_profile_value(value)) {
                    (Ok(id), Some(v)) => {
                        s.profile.insert(id, v);
                        true
                    }
                    _ => false,
                }
            } else if key == "steam.achievements" {
                parse_bool(value).map(|v| s.steam_achievements = v).is_some()
            } else if let Some(field) = key.strip_prefix("window.") {
                let w = &mut s.window;
                match field {
                    "width" => value.parse().ok().filter(|v| *v > 0).map(|v| w.width = v).is_some(),
                    "height" => value.parse().ok().filter(|v| *v > 0).map(|v| w.height = v).is_some(),
                    "fullscreen" => parse_bool(value).map(|v| w.fullscreen = v).is_some(),
                    "windowed_fullscreen" => parse_bool(value).map(|v| w.windowed_fullscreen = v).is_some(),
                    _ => false,
                }
            } else {
                false
            };
            if !ok {
                problems.push(format!("line {}: `{line}` not taken", n + 1));
                s.unknown.push(raw.to_string());
            }
        }
        (s, problems)
    }

    /// The file's text: every system option, every page's profile option (and any other profile value held), the
    /// window, then the kept unknown lines.
    pub fn to_text(&self) -> String {
        use std::fmt::Write as _;
        let mut out = String::new();
        out.push_str("# BL2_MMO host settings: ow-host's own file, written by the host and its options menu.\n");
        out.push_str("# It is not the game's configuration, which the host never reads or writes.\n");
        let _ = writeln!(out, "format = {FORMAT}");
        out.push_str("\n# System options: the menu's choice index (0 is the first choice; On for on/off options).\n");
        for o in SYSTEM_OPTIONS.iter().filter(|o| o.count > 0) {
            let applied = if o.applied.is_applied() { "applied" } else { "not applied" };
            let _ = writeln!(out, "system.{} = {}   # {} choices, {applied}", o.name, self.choice(o.name).unwrap_or(o.seed), o.count);
        }
        out.push_str("\n# Profile settings of the options pages, by profile id.\n");
        for (id, v) in &self.profile {
            let name = PROFILE_OPTIONS.iter().find(|o| o.id == *id).map(|o| o.name).unwrap_or("");
            let text = match v {
                ProfileValue::Int(i) => i.to_string(),
                ProfileValue::Float(f) => format!("{f:?}"),
                ProfileValue::Text(t) => format!("\"{}\"", t.replace('\\', "\\\\").replace('"', "\\\"")),
            };
            let _ = writeln!(out, "profile.{id} = {text}   # {name}");
        }
        out.push_str("\n# Resolution and window mode, as the menu confirmed them.\n");
        let w = &self.window;
        let _ = writeln!(out, "window.width = {}", w.width);
        let _ = writeln!(out, "window.height = {}", w.height);
        let _ = writeln!(out, "window.fullscreen = {}", w.fullscreen);
        let _ = writeln!(out, "window.windowed_fullscreen = {}", w.windowed_fullscreen);
        out.push_str("\n# Steam: write the game's achievement unlocks to your Steam account (true or false).\n");
        let _ = writeln!(out, "steam.achievements = {}", self.steam_achievements);
        if !self.unknown.is_empty() {
            out.push_str("\n# Lines the host did not understand, kept.\n");
            for l in &self.unknown {
                out.push_str(l);
                out.push('\n');
            }
        }
        out
    }

    /// Reads `path`; a missing file gives the seeds (and `created` true: the caller writes it).
    pub fn load(path: &Path) -> Result<Loaded, String> {
        match std::fs::read_to_string(path) {
            Ok(text) => {
                let (settings, problems) = Settings::parse(&text);
                Ok(Loaded { settings, problems, created: false })
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                Ok(Loaded { settings: Settings::seeded(), problems: Vec::new(), created: true })
            }
            Err(e) => Err(format!("{}: {e}", path.display())),
        }
    }

    /// Writes the file (through a temporary file beside it, then a rename).
    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        let tmp = path.with_extension("txt.tmp");
        std::fs::write(&tmp, self.to_text()).map_err(|e| format!("{}: {e}", tmp.display()))?;
        std::fs::rename(&tmp, path).map_err(|e| format!("{}: {e}", path.display()))
    }
}

/// What [`Settings::load`] read.
#[derive(Debug, Clone)]
pub struct Loaded {
    pub settings: Settings,
    pub problems: Vec<String>,
    pub created: bool,
}

fn strip_comment(v: &str) -> &str {
    if v.starts_with('"') {
        return v;
    }
    v.split_once('#').map_or(v, |(a, _)| a).trim()
}

fn parse_bool(v: &str) -> Option<bool> {
    match v.to_ascii_lowercase().as_str() {
        "true" | "1" => Some(true),
        "false" | "0" => Some(false),
        _ => None,
    }
}

fn parse_profile_value(v: &str) -> Option<ProfileValue> {
    if let Some(rest) = v.strip_prefix('"') {
        let end = rest.rfind('"')?;
        let mut out = String::new();
        let mut esc = false;
        for ch in rest[..end].chars() {
            if esc {
                out.push(ch);
                esc = false;
            } else if ch == '\\' {
                esc = true;
            } else {
                out.push(ch);
            }
        }
        return Some(ProfileValue::Text(out));
    }
    if let Ok(i) = v.parse::<i32>() {
        return Some(ProfileValue::Int(i));
    }
    v.parse::<f32>().ok().filter(|f| f.is_finite()).map(ProfileValue::Float)
}

/// The table entry of a system option.
pub fn system_option(name: &str) -> Option<&'static SystemOption> {
    SYSTEM_OPTIONS.iter().find(|o| o.name.eq_ignore_ascii_case(name))
}

/// A page profile option's seed (0 for an id the table does not hold).
pub fn seed_of(id: i32) -> i32 {
    PROFILE_OPTIONS.iter().find(|o| o.id == id).map_or(0, |o| o.seed)
}

/// Whether the file keeps a profile id (the pages' options; other profile values stay in memory).
pub fn kept_in_file(id: i32) -> bool {
    // Lane R2-OPTIONS: the key rebinding text (profile 149) too, with no seed (the class default, empty).
    PROFILE_OPTIONS.iter().any(|o| o.id == id) || id == ids::KEY_REBINDING
}

// ------------------------------------------------------------------------------------------ the engine commands

/// The engine commands `WillowSystemSettings.UpdateSystemOption` issues for `choice` of `name`, as (key, value) of
/// its `SCALE SET <key> <value>` console commands (own words of the script; the census lists them). Empty for the
/// options it does not send that way (resolution, window mode, vsync go through the queued path; audio focus and
/// texture fade set engine state directly).
pub fn scale_set_for(name: &str, choice: i32) -> Vec<(&'static str, String)> {
    let tf = |b: bool| if b { "TRUE".to_string() } else { "FALSE".to_string() };
    let even = choice % 2 == 0;
    match name {
        "AmbientOcclusion" => vec![("AmbientOcclusion", tf(even))],
        "MaxAnisotropy" => vec![("MaxAnisotropy", if choice > 0 { (1i64 << choice.min(30)).to_string() } else { choice.to_string() })],
        "DepthOfField" => vec![("DepthOfField", tf(even))],
        "FXAA" => vec![("FXAA", tf(even))],
        "LensFlares" => vec![("LensFlares", tf(even))],
        "FoliageDistance" => vec![("FoliageDrawRadiusMultiplier", if even { "0.5".into() } else { "1.0".into() })],
        "NumberOfDecals" => vec![("NumberOfDecals", choice.to_string()), ("DynamicDecals", tf(choice > 0))],
        "TextureQuality" => vec![("TextureQuality", (2 - choice).to_string())],
        "bNVIDIA3d" => vec![("bNVIDIA3d", tf(even))],
        "GameDetail" => vec![("PopulationAdjustment", ((2 - choice) * -20).to_string())],
        "ViewDistance" => vec![("ViewDistance", choice.to_string())],
        "FramerateLocking" => vec![("FramerateLocking", choice.to_string())],
        "PhysXLevel" => vec![("PhysXLevel", choice.to_string())],
        _ => Vec::new(),
    }
}

/// A parsed console command the options path sends.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    /// `SCALE SET <key> <value>`.
    ScaleSet(String, String),
    /// `SetRes <w>x<h>[w|f|z]`.
    SetRes { width: u32, height: u32, mode: Option<char> },
    /// `gamma <value>`.
    Gamma(f32),
    Other(String),
}

/// Parses a console command (case of the verbs ignored).
pub fn parse_command(text: &str) -> Command {
    let t = text.trim();
    let mut words = t.split_whitespace();
    let first = words.next().unwrap_or("").to_ascii_lowercase();
    match first.as_str() {
        "scale" => {
            let second = words.next().unwrap_or("");
            if second.eq_ignore_ascii_case("set")
                && let (Some(k), Some(v)) = (words.next(), words.next())
            {
                return Command::ScaleSet(k.to_string(), v.to_string());
            }
        }
        "setres" => {
            if let Some(arg) = words.next() {
                let lower = arg.to_ascii_lowercase();
                let (dims, mode) = match lower.chars().last() {
                    Some(c @ ('w' | 'f' | 'z')) => (&lower[..lower.len() - 1], Some(c)),
                    _ => (lower.as_str(), None),
                };
                if let Some((w, h)) = dims.split_once('x')
                    && let (Ok(width), Ok(height)) = (w.parse(), h.parse())
                {
                    return Command::SetRes { width, height, mode };
                }
            }
        }
        "gamma" => {
            if let Some(v) = words.next().and_then(|v| v.parse().ok()) {
                return Command::Gamma(v);
            }
        }
        _ => {}
    }
    Command::Other(t.to_string())
}

fn truthy(v: &str) -> Option<bool> {
    match v.to_ascii_lowercase().as_str() {
        "true" | "1" => Some(true),
        "false" | "0" => Some(false),
        _ => None,
    }
}

/// The inverse of [`scale_set_for`]: the option and choice a `SCALE SET` names (`None` for a key this path does not
/// send, or a value it cannot give). `DynamicDecals` follows `NumberOfDecals` and names nothing of its own.
pub fn choice_from_scale_set(key: &str, value: &str) -> Option<(&'static str, i32)> {
    let on_off = |name: &'static str| truthy(value).map(|b| (name, if b { 0 } else { 1 }));
    let int = || value.trim().parse::<i32>().ok();
    match key.to_ascii_lowercase().as_str() {
        "ambientocclusion" => on_off("AmbientOcclusion"),
        "depthoffield" => on_off("DepthOfField"),
        "fxaa" => on_off("FXAA"),
        "lensflares" => on_off("LensFlares"),
        "bnvidia3d" => on_off("bNVIDIA3d"),
        "usevsync" => on_off("VSync"),
        "maxanisotropy" => match int()? {
            v if v <= 1 => Some(("MaxAnisotropy", 0)),
            v => Some(("MaxAnisotropy", (31 - (v as u32).leading_zeros()) as i32)),
        },
        "foliagedrawradiusmultiplier" => {
            let f: f32 = value.trim().parse().ok()?;
            Some(("FoliageDistance", if f < 0.75 { 0 } else { 1 }))
        }
        "numberofdecals" => Some(("NumberOfDecals", int()?)),
        "texturequality" => Some(("TextureQuality", 2 - int()?)),
        "populationadjustment" => Some(("GameDetail", 2 + int()? / 20)),
        "viewdistance" => Some(("ViewDistance", int()?)),
        "frameratelocking" => Some(("FramerateLocking", int()?)),
        "physxlevel" => Some(("PhysXLevel", int()?)),
        _ => None,
    }
}

// ------------------------------------------------------------------------------------------------ live state

/// The process-wide state: the saved settings, where they live, and the window as it is now (a `SetRes` the menu has
/// not confirmed yet changes the window but not the file).
#[derive(Debug, Clone)]
pub struct Live {
    pub saved: Settings,
    pub path: Option<PathBuf>,
    /// The window now (size and mode), and the vsync now.
    pub window_now: WindowSettings,
    pub vsync_now: bool,
    /// Whether [`load_at_startup`] ran (the play camera then takes the FOV from here).
    pub loaded: bool,
    /// Lane R2-OPTIONS: the settings as of start-up or the options menu's last close (`OptionsGFxMovie.OnClose`), for
    /// what the original applies on close (`SetSettingsFromProfile`, the decal cap): see `crate::settings::apply`.
    pub closed: Settings,
    /// Lane R2-OPTIONS: the gamma the last `gamma` console command set (`SetGammaFromProfile`), until then none.
    pub gamma_now: Option<f32>,
    /// Lane R2-OPTIONS: the decal pool's cap now (the class default until an options close sets another) and the
    /// pool clears so far.
    pub decal_cap_now: usize,
    pub decal_pool_clears: u64,
    /// What the run did with the file (report lines).
    pub notes: Vec<String>,
}

impl Live {
    fn new(saved: Settings) -> Live {
        let window_now = saved.window;
        let vsync_now = saved.vsync();
        let closed = saved.clone();
        Live { saved, path: None, window_now, vsync_now, loaded: false, notes: Vec::new(), closed, gamma_now: None,
               decal_cap_now: MAX_ACTIVE_DECALS, decal_pool_clears: 0 }
    }
}

static LIVE: Mutex<Option<Live>> = Mutex::new(None);
static GENERATION: AtomicU64 = AtomicU64::new(0);

/// The number of changes so far (the main thread compares it to apply what changed).
pub fn generation() -> u64 {
    GENERATION.load(Ordering::Acquire)
}

/// Runs `f` on the live state (seeded on first use).
pub fn with_live<R>(f: impl FnOnce(&mut Live) -> R) -> R {
    let mut g = LIVE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let live = g.get_or_insert_with(|| Live::new(Settings::seeded()));
    f(live)
}

/// A copy of the saved settings.
pub fn current() -> Settings {
    with_live(|l| l.saved.clone())
}

/// Changes the live state; when `save` the file is written (if there is one). Bumps [`generation`] and applies the
/// renderer's switches.
pub fn update(save: bool, f: impl FnOnce(&mut Live)) {
    let (snapshot, path) = with_live(|l| {
        f(l);
        (l.saved.clone(), l.path.clone())
    });
    if save && let Some(path) = path {
        let r = snapshot.save(&path);
        with_live(|l| match r {
            Ok(()) => {}
            Err(e) => l.notes.push(format!("settings: not written: {e}")),
        });
    }
    GENERATION.fetch_add(1, Ordering::AcqRel);
    apply_renderer(&snapshot);
}

/// The settings file's path: [`DIR_ENV`]'s folder, else the running executable's.
pub fn default_path() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os(DIR_ENV) {
        return Some(PathBuf::from(dir).join(FILE_NAME));
    }
    std::env::current_exe().ok()?.parent().map(|d| d.join(FILE_NAME))
}

/// Loads the host's file at start-up (writing the seeds when there is none) and returns the report lines.
pub fn load_at_startup() -> Vec<String> {
    let Some(path) = default_path() else {
        return vec!["settings: no folder for the settings file; seeds used, nothing written".into()];
    };
    let mut lines = Vec::new();
    match Settings::load(&path) {
        Ok(loaded) => {
            let mut live = Live::new(loaded.settings);
            live.path = Some(path.clone());
            live.loaded = true;
            if loaded.created {
                match live.saved.save(&path) {
                    Ok(()) => lines.push(format!("settings: {} written with the seeds", path.display())),
                    Err(e) => lines.push(format!("settings: seeds not written: {e}")),
                }
            } else {
                lines.push(format!("settings: {} read", path.display()));
            }
            for p in &loaded.problems {
                lines.push(format!("settings: {p}"));
            }
            let s = live.saved.clone();
            *LIVE.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(live);
            GENERATION.fetch_add(1, Ordering::AcqRel);
            apply_renderer(&s);
            lines.push(summary_line(&s));
            lines.push(applied_line(&s)); // Lane R2-OPTIONS
        }
        Err(e) => lines.push(format!("settings: {e}; seeds used")),
    }
    lines
}

/// One line naming what the host applies.
pub fn summary_line(s: &Settings) -> String {
    let w = &s.window;
    format!(
        "settings applied: FXAA {}, depth of field {}, ambient occlusion {}, vsync {}, window {}x{} mode {}, FOV {}, \
         mouse x{:.2}{}",
        on_off(s.fxaa()),
        on_off(s.on("DepthOfField")),
        on_off(s.on("AmbientOcclusion")),
        on_off(s.vsync()),
        w.width,
        w.height,
        ["fullscreen", "windowed", "fullscreen windowed"][w.mode().clamp(0, 2) as usize],
        s.fov_h_deg(),
        s.mouse_scale(),
        if s.invert_mouse() { ", inverted" } else { "" }
    )
}

fn on_off(b: bool) -> &'static str {
    if b { "on" } else { "off" }
}

/// Whether achievement unlocks go to the player's Steam account ([`Settings::steam_achievements`]).
pub fn steam_achievements() -> bool {
    with_live(|l| l.saved.steam_achievements)
}

/// The play camera's horizontal FOV when the settings were loaded at start-up (`None` otherwise: the play mode keeps
/// its own default, as its tests expect).
pub fn loaded_fov_h_deg() -> Option<f64> {
    with_live(|l| l.loaded.then(|| l.saved.fov_h_deg()))
}

/// The window size to open with when the settings were loaded (`None` otherwise).
pub fn loaded_window_size() -> Option<(u32, u32)> {
    with_live(|l| l.loaded.then_some((l.window_now.width, l.window_now.height)))
}

/// The vsync to open with: the settings' when loaded, else on (the host's default).
pub fn loaded_vsync() -> bool {
    with_live(|l| !l.loaded || l.vsync_now)
}

/// The window mode to open with when the settings were loaded and it is not windowed.
pub fn loaded_window_mode() -> Option<WindowSettings> {
    with_live(|l| (l.loaded && l.window_now.mode() != 1).then_some(l.window_now))
}

/// The mouse factors the play mode applies: (turn scale, invert pitch).
/// Lane R2-OPTIONS: read from the settings as of the options menu's last close: the original applies sensitivity and
/// invert in `SetSettingsFromProfile`, which the menu runs on close, not while it is open.
pub fn mouse() -> (f64, bool) {
    with_live(|l| if l.loaded { (l.closed.mouse_scale(), l.closed.invert_mouse()) } else { (1.0, false) })
}

// ------------------------------------------------------------------------------------------- the renderer

/// The renderer's switches the settings drive (registered by the play mode when it builds the renderer).
#[derive(Clone)]
pub struct RendererHandles {
    pub aa: crate::post::aa::AaHandle,
    pub dof: crate::post::dof::DofHandle,
}

static RENDERER: Mutex<Option<RendererHandles>> = Mutex::new(None);

/// Registers the renderer's handles and applies the current settings to them.
pub fn register_renderer(handles: RendererHandles) {
    let s = current();
    *RENDERER.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(handles);
    apply_renderer(&s);
}

fn apply_renderer(s: &Settings) {
    let g = RENDERER.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(h) = g.as_ref() {
        h.aa.set_enabled(s.fxaa());
        h.dof.set_system(s.depth_of_field(), s.ambient_occlusion());
    }
}

/// What the main thread applies to the window and the surface: kept by the app, compared each frame.
#[derive(Debug, Clone, Copy, Default)]
pub struct WindowApply {
    seen: u64,
    /// The window and vsync last applied.
    last: Option<(WindowSettings, bool)>,
}

impl WindowApply {
    /// The window and vsync to apply now, when they changed since the last call.
    pub fn poll(&mut self) -> Option<(WindowSettings, bool)> {
        let g = generation();
        if g == self.seen {
            return None;
        }
        self.seen = g;
        let now = with_live(|l| (l.window_now, l.vsync_now));
        if self.last == Some(now) {
            return None;
        }
        let first = self.last.is_none();
        self.last = Some(now);
        // The first poll records what the window was opened with (start-up applies it there).
        if first { None } else { Some(now) }
    }
}

static WINDOW_APPLY: Mutex<WindowApply> = Mutex::new(WindowApply { seen: 0, last: None });

/// Called by the app when the window opens: records the display's modes for the resolution page, applies a
/// non-windowed mode from the settings, and marks the opening state as applied.
pub fn on_window_open(window: &winit::window::Window) {
    if let Some(monitor) = window.current_monitor() {
        set_display_modes(monitor.video_modes().map(|m| (m.size().width, m.size().height)).collect());
    }
    if let Some(w) = loaded_window_mode() {
        set_window_mode(window, w);
    }
    let _ = WINDOW_APPLY.lock().map(|mut a| a.poll());
}

/// Called by the app every frame: applies a resolution, window mode or vsync the menu changed.
pub fn apply_window(window: Option<&winit::window::Window>, gpu: Option<&mut crate::gpu::Gpu>) {
    let Some(window) = window else { return };
    let Some((w, vsync)) = WINDOW_APPLY.lock().ok().and_then(|mut a| a.poll()) else { return };
    set_window_mode(window, w);
    if w.mode() == 1 {
        let _ = window.request_inner_size(winit::dpi::PhysicalSize::new(w.width, w.height));
    }
    if let Some(gpu) = gpu {
        gpu.set_vsync(vsync);
    }
}

/// Window mode: fullscreen takes the monitor's video mode of the chosen size when it has one, else borderless (host
/// stand-in, UNVERIFIED against the game's exclusive mode); fullscreen windowed is borderless; windowed is neither.
fn set_window_mode(window: &winit::window::Window, w: WindowSettings) {
    use winit::window::Fullscreen;
    let target = match w.mode() {
        0 => window
            .current_monitor()
            .and_then(|m| m.video_modes().find(|v| v.size().width == w.width && v.size().height == w.height))
            .map(Fullscreen::Exclusive)
            .or(Some(Fullscreen::Borderless(None))),
        2 => Some(Fullscreen::Borderless(None)),
        _ => None,
    };
    window.set_fullscreen(target);
}

/// The display's modes for the resolution page (set by the window when it opens; empty headless).
static DISPLAY_MODES: Mutex<Vec<(u32, u32)>> = Mutex::new(Vec::new());

/// Records the display's modes (deduplicated, sorted by area).
pub fn set_display_modes(mut modes: Vec<(u32, u32)>) {
    modes.sort_by_key(|&(w, h)| (u64::from(w) * u64::from(h), w));
    modes.dedup();
    *DISPLAY_MODES.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = modes;
}

/// The resolution page's list: the display's modes, else (headless) a host list of common sizes, with the window's
/// own size added when missing. The original lists the adapter's modes (native, not read; UNVERIFIED).
pub fn resolutions(current: (u32, u32)) -> Vec<(u32, u32)> {
    let mut list = DISPLAY_MODES.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
    if list.is_empty() {
        list = vec![(1024, 768), (1280, 720), (1280, 800), (1366, 768), (1600, 900), (1680, 1050), (1920, 1080), (1920, 1200), (2560, 1440), (3840, 2160)];
    }
    if !list.contains(&current) {
        list.push(current);
        list.sort_by_key(|&(w, h)| (u64::from(w) * u64::from(h), w));
    }
    list
}

// Lane R2-OPTIONS: the typed values of the other options and the readers the host's systems call.
mod apply;
pub use apply::*;
// Lane R2-OPTIONS: the keyboard bindings by the game's action names and the key rebinding text.
pub mod bindings;

#[cfg(test)]
mod tests;
