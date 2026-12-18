//! Lane V7-HUD (BL2_MMO fork, AI-assisted, Claude Code). The in-play HUD: the game's own HUD movie, run by the UI
//! movies service (`crate::world::movies`, Ruffle) as the menus are, and fed from play's own values.
//!
//! **Which movie, and who opens it.** The game's script opens it: `WillowHUD.OpenHUDMovie` -> `_OpenHUDMovie` ->
//! `CreateHUDMovie`, which spawns `HUDDefinition.HUDMovieDefinition` through `GFxMovieDefinition.SpawnPlayerMovie` and
//! calls its `Start` (read with `research/script_disasm.py`; listings stay under ignored `local/analysis/hud/`). The
//! movies service converts and loads it like any other movie. This module only finds that movie (the local
//! controller's `myHUD.HUDMovie`) and writes to its clips; when the script has not opened one there is nothing to
//! draw, and the report says so ([`HudDriver::lines`]).
//!
//! **What feeds it.** In the game the vitals reach the movie through native functions of `WillowHUDGFxMovie`
//! (`UpdateHealth`, `UpdateShield`, `UpdateAmmo`, ... called from its native tick); their bodies were not read (no
//! executable analysis on this machine, and neither bl-sdk nor REA is installed here). So the clip writes below are the
//! retired UE5 host's rules from docs/verification/HUD_PARITY.md and HUD_MINIMAP.md (`tools/hud_overlay/*.js`): clip
//! names, frame directions and labels observed in a Ruffle bench, and texts, weapon frames and minimap rules read from
//! the running game on 2026-10-22. They are a stand-in for the natives, **UNVERIFIED** as a whole: this host has not
//! been compared with a real-game frame.
//!
//! | Clip | Rule ([`plan`]) | Source in play |
//! |---|---|---|
//! | the root (`_level1`) | the frame `16_9` for the 16:9 stage ([`root_label`]; a stand-in for an unread native) | the movies' stage |
//! | `p1.health` | bar frame `1 + round((1 - c/m) * 99)` (frame 1 full); `health.health_disp` the pool rounded | the player pawn's health (`post::screen::read_vitals`) |
//! | `p1.shield` | the same; the label `none` when the pawn has no shield capacity | the pawn's shield |
//! | `p1.bullets` | the same over magazine / size, `bullet_c` `<mag> / <reserve>` with no-break spaces | the play mode's held weapon (`crate::ammo`, lane R3-AMMO: `ReloadCnt`, `ClipSize`, `AmmoNotInClip`) through [`set_play_ammo`]; hidden without one |
//! | `p1.crosshairs.outer`, `.weapon`, `p1.bullets.bullet_icon` | style / idle spread / ammo icon frames, pistol 3/9/3, shotgun 7/17/5 (the only two types read) | no input yet: the movie's own frames |
//! | `p1.minimapEcho.minimap` (the compass) | `mapPlaceholder._rotation = -yaw` in [-180, 180); the `north` marker where north (world +X) meets the 58 x 48 box, plus `NorthMarkerOffset` (-16, -18.8), twips rounded down; `DirArrow._rotation` 0 | the player controller's `Rotation.Yaw` (the host's view, `world::apply_player_pose`) |
//!
//! **No input yet, so not drawn or left static** (counted in the report):
//! - Ammo without a held weapon: the game's player pawn in play holds no weapon (`Pawn.Weapon` None: no loadout is
//!   ported), so the panel is fed from the play mode's own gun (`--weapon`, lane R3-AMMO) when its ammunition was
//!   read, and hidden otherwise rather than left showing the movie's placeholder digits. The weapon type key (the
//!   crosshair and ammo icon frames) is not read: the crosshair keeps the movie's own frames. The reload and empty
//!   prompts (`reload`) are native (`UpdateAmmo`, not read): not driven.
//! - The minimap's icons (BL2_MMO fork, decision 2026-12-18-02: its map movie is loaded and placed under the player
//!   by [`minimap`], and the fog of war over it cleared by the game's own script).
//! - The damage direction indicators (`dmg_u`, `dmg_d`, `dmg_l`, `dmg_r`; the HUD definition's 3 indicators of 0.5 s,
//!   lane V5-SCREENFX): play has no hit-direction input (nothing in play damages the player with a known source), so
//!   they are not driven.
//! - The boss bar (`bossModule`) and the grenade panel (`grenades`) would show the movie's placeholders (a full bar, a
//!   count): no boss, target or grenade ammunition in play, so they are hidden ([`HIDDEN_WITHOUT_INPUT`]).
//! - Everything else in the movie (XP bar and level, the action-skill emblem, the mission tracker, prompts) keeps what
//!   the movie and the game's script give it: static.
//!
//! **Cost.** A write goes to the movie only when its value changed since the last write ([`HudDriver`]), so a still
//! HUD costs no movie calls; and the movies service renders the movie only when Ruffle says it needs it (a frame ran or
//! something changed), not every host frame (`world::movies::tick`, lane V7-HUD edit).

use std::collections::BTreeMap;

use ow_core::DetMap;
use ow_object::ids::{ObjRef, PropAddr};
use ow_object::value::Value;
use ow_vm::api::Vm;
use ruffle_core::external::Value as Ext;

/// The HUD movie's main clip (the movie is loaded into `_level1` by the wrapper, `ow_ui::harness`).
pub const P1: &str = "_level1.p1";
/// The minimap clip inside the HUD movie (HUD_MINIMAP.md).
pub const MINIMAP: &str = "_level1.p1.minimapEcho.minimap";

/// The minimap's box, half width and half height in minimap units (HUD_MINIMAP.md, read live).
pub const BOX_HALF: (f64, f64) = (58.0, 48.0);
/// `HUDWidget_Minimap.NorthMarkerOffset` (read live; a float, kept as the game holds it).
pub const NORTH_OFFSET: (f64, f64) = (-16.0, -18.800003051757812);

/// Lane R3-AMMO: the play mode's held weapon's ammunition. `crate::play` sets it on the simulation thread and
/// [`inputs`] reads it on the world thread, where the HUD runs; `None` while play holds no weapon whose ammunition
/// was read.
static PLAY_AMMO: std::sync::Mutex<Option<Ammo>> = std::sync::Mutex::new(None);

/// Lane R3-AMMO: sets the ammunition the HUD shows (`None`: hidden).
pub fn set_play_ammo(ammo: Option<Ammo>) {
    if let Ok(mut slot) = PLAY_AMMO.lock() {
        *slot = ammo;
    }
}

/// Lane R3-AMMO: the ammunition last set by play.
pub fn play_ammo() -> Option<Ammo> {
    PLAY_AMMO.lock().ok().and_then(|slot| *slot)
}

/// Lane R7-POLISH: the grenade pool's (count, maximum) as play last set it (`None`: no grenade pool in play).
static PLAY_GRENADES: std::sync::Mutex<Option<(i32, f64)>> = std::sync::Mutex::new(None);

/// Lane R7-POLISH: sets the grenade count the HUD shows: the grenade resource pool's `GetAmmoCount` and maximum
/// (`crate::loadout::AmmoPool`, the pool `crate::melee` throws from); `None` hides the panel.
pub fn set_play_grenades(g: Option<(i32, f64)>) {
    if let Ok(mut slot) = PLAY_GRENADES.lock() {
        *slot = g;
    }
}

/// Lane R7-POLISH: the grenade count last set by play.
pub fn play_grenades() -> Option<(i32, f64)> {
    PLAY_GRENADES.lock().ok().and_then(|slot| *slot)
}

/// Lane R7-POLISH: the grenade panel's text `<count> / <max>`, no-break spaces around the slash (HUD_PARITY.md, read
/// live: the retired host's `grenadeText`); the maximum rounded down to a whole grenade.
pub fn grenade_text(count: i32, max: f64) -> String {
    let m = if max.is_finite() { max.floor() as i64 } else { 0 };
    format!("{count}{NBSP}/{NBSP}{m}")
}

/// The no-break space the game puts around `/` in the ammo text (HUD_PARITY.md, read live).
const NBSP: char = '\u{a0}';

/// What play gives the HUD this tick. `None`: no input (the clip is not driven, or hidden; module notes).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HudInputs {
    /// (current, maximum).
    pub health: Option<(f32, f32)>,
    /// (current, maximum); a maximum of 0 is "no shield".
    pub shield: Option<(f32, f32)>,
    pub ammo: Option<Ammo>,
    /// The held weapon's ammo type key (`pistol`, `shotgun`, ...).
    pub weapon_type: Option<String>,
    /// The view's yaw in rotator units (65536 a turn).
    pub view_yaw: Option<i32>,
    /// Lane R2-OPTIONS hook: the HUD scale options as the movie's (horizontal, vertical) scale
    /// (`crate::settings::HudScale::movie_scale`); `None` writes nothing.
    pub scale: Option<(f32, f32)>,
    /// Lane R5-PHASELOCK hook: the action skill's cooldown icon frame and lock bar (`crate::action_skill`); `None`
    /// writes nothing.
    pub action_skill: Option<crate::action_skill::ActionSkillHud>,
    /// Lane R7-POLISH: the grenade pool's (count, maximum); `None` (or a maximum of 0) hides the panel.
    pub grenades: Option<(i32, f64)>,
    /// BL2_MMO fork (decision 2026-12-12-05): the pawn's `ExpLevel`, and how far the controller's experience pool is
    /// through the level (0 to 1); `None` writes nothing.
    pub level: Option<i32>,
    pub xp: Option<f64>,
    /// BL2_MMO fork (decision 2026-12-18-01): the use prompts (primary, secondary; `crate::world::interaction_icon`);
    /// `None` shows the `none` frame.
    pub interaction: [Option<crate::world::interaction_icon::Prompt>; 2],
    /// BL2_MMO fork (decision 2026-12-18-02): the minimap's map movie URL and the map clip's placement
    /// ([`minimap`]); `None` keeps the compass-only rule (the map clip turned by the view).
    pub minimap: Option<(String, minimap::Placement)>,
    /// BL2_MMO fork (decision 2026-12-18-03): the minimap's station and mission icon clips this tick.
    pub minimap_icons: Vec<minimap::IconPlace>,
}

/// The held weapon's ammunition.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ammo {
    pub magazine: i32,
    pub magazine_size: i32,
    pub reserve: i32,
}

/// One write to the movie, as the wrapper's `ow(target, op, a, b)` takes it.
#[derive(Debug, Clone, PartialEq)]
pub struct Call {
    pub target: String,
    /// `set` (a member, `a`, to `b`) or `gotoAndStop` (`a` a frame number or label).
    pub op: &'static str,
    pub a: Ext,
    pub b: Option<Ext>,
}

impl Call {
    fn set(target: &str, member: &str, v: Ext) -> Call {
        Call { target: target.into(), op: "set", a: Ext::String(member.into()), b: Some(v) }
    }
    fn goto(target: &str, frame: Ext) -> Call {
        Call { target: target.into(), op: "gotoAndStop", a: frame, b: None }
    }
    fn play(target: &str, frame: Ext) -> Call {
        Call { target: target.into(), op: "gotoAndPlay", a: frame, b: None }
    }
    /// What the call writes, for the change check: the same key twice is the same clip property.
    fn key(&self) -> String {
        match self.op {
            "set" => format!("{}.{}", self.target, ext_text(&self.a)),
            // Both frame calls set the same thing, the clip's frame (so a stop after a play is sent again).
            "gotoAndStop" | "gotoAndPlay" => format!("{} frame", self.target),
            op => format!("{} {op}", self.target),
        }
    }
    /// The value it writes there.
    fn value(&self) -> String {
        match (self.op, &self.b) {
            ("set", Some(b)) => ext_text(b),
            (op, Some(b)) => format!("{op} {} {}", ext_text(&self.a), ext_text(b)),
            (op, None) => format!("{op} {}", ext_text(&self.a)),
        }
    }
    /// The wrapper call's arguments.
    pub fn args(&self) -> Vec<Ext> {
        let mut v = vec![Ext::String(self.target.clone()), Ext::String(self.op.into()), self.a.clone()];
        if let Some(b) = &self.b {
            v.push(b.clone());
        }
        v
    }
}

fn ext_text(v: &Ext) -> String {
    match v {
        Ext::String(s) => format!("s:{s}"),
        Ext::Number(n) => format!("n:{n}"),
        Ext::Bool(b) => format!("b:{b}"),
        other => format!("{other:?}"),
    }
}

/// A bar's frame: frame 1 full, frame 100 empty (HUD_PARITY.md; observed in the Ruffle bench, UNVERIFIED).
pub fn bar_frame(fill: f64) -> f64 {
    let f = if fill.is_finite() { fill.clamp(0.0, 1.0) } else { 0.0 };
    1.0 + ((1.0 - f) * 99.0).round()
}

/// A pool as the HUD's text shows it: rounded to the nearest integer (HUD_PARITY.md, read live).
pub fn pool_text(v: f32) -> String {
    if v.is_finite() { format!("{}", v.round() as i64) } else { "0".into() }
}

/// The ammo text: `<magazine> / <reserve>` with no-break spaces around the slash (HUD_PARITY.md, read live).
pub fn ammo_text(a: &Ammo) -> String {
    format!("{}{NBSP}/{NBSP}{}", a.magazine, a.reserve)
}

/// Scaleform keeps positions in twips, rounded down (HUD_MINIMAP.md, live reads).
pub fn twip(v: f64) -> f64 {
    (v * 20.0 + 1e-6).floor() / 20.0
}

/// A rotation in degrees brought into [-180, 180) (the game reads -180 at yaw 180).
pub fn wrap180(deg: f64) -> f64 {
    let r = deg.rem_euclid(360.0);
    if r >= 180.0 { r - 360.0 } else { r }
}

/// Rotator units to degrees.
pub fn yaw_degrees(yaw: i32) -> f64 {
    f64::from(yaw) * 360.0 / 65536.0
}

/// The "N" marker's place in the minimap for a view yaw in degrees: north's direction turned by -yaw (screen up is the
/// view direction; AS2 rotation, y down) meets the box edge, plus `NorthMarkerOffset`; twips rounded down.
pub fn north_marker(yaw_deg: f64) -> (f64, f64) {
    let t = (-yaw_deg).to_radians();
    let (c, s) = (t.cos(), t.sin());
    // North is world +X, which is minimap (0, -1) before turning: (0 c + 1 s, 0 s - 1 c).
    let (nx, ny) = (s, -c);
    let fx = if nx.abs() > 1e-12 { BOX_HALF.0 / nx.abs() } else { f64::INFINITY };
    let fy = if ny.abs() > 1e-12 { BOX_HALF.1 / ny.abs() } else { f64::INFINITY };
    let f = fx.min(fy);
    (twip(nx * f + NORTH_OFFSET.0), twip(ny * f + NORTH_OFFSET.1))
}

/// The idle frames for a weapon's ammo type: (crosshair style, idle spread, ammo icon). Only the two types read live
/// (HUD_PARITY.md); others `None`.
pub fn weapon_frames(kind: &str) -> Option<(f64, f64, f64)> {
    match kind {
        "pistol" => Some((3.0, 9.0, 3.0)),
        "shotgun" => Some((7.0, 17.0, 5.0)),
        _ => None,
    }
}

/// The HUD root's frame label for a stage of `w` x `h`: `16_9` or `4_3`, whichever ratio is nearer. The root's labels
/// are `none` (where the script's `Start` puts it), `16_9`, `4_3` and split-screen regions (`16x9_left_on`, ...); the
/// native set-up that picks one (`DoInitialSetupStuff` or the viewport update) was not read, so this choice by the
/// labels' names is a stand-in, UNVERIFIED. Without it the root stays on `none`, which holds no HUD clips.
pub fn root_label(w: u32, h: u32) -> &'static str {
    let r = if h == 0 { 16.0 / 9.0 } else { f64::from(w) / f64::from(h) };
    if (r - 16.0 / 9.0).abs() <= (r - 4.0 / 3.0).abs() { "16_9" } else { "4_3" }
}

/// Clips that otherwise show the movie's placeholder state (a full boss bar) and that play has no input for: hidden
/// rather than shown with made-up values. `bossModule`: no boss or target in play. When the game shows or hides it is
/// native and not read (UNVERIFIED). Lane R7-POLISH: `grenades` left this list; it is fed from the grenade pool
/// ([`plan`]) and hidden only without one, or with a maximum of 0 (the retired host's rule).
pub const HIDDEN_WITHOUT_INPUT: &[&str] = &["bossModule"];

/// Lane R7-POLISH: the grenade panel (HUD_PARITY.md, the retired host's clip names read in its Ruffle bench and live).
pub const GRENADES: &str = "_level1.p1.grenades";

/// The writes for `i`, every one of them (module notes' table); [`HudDriver`] sends only the changed ones.
pub fn plan(i: &HudInputs) -> Vec<Call> {
    let (w, h) = crate::world::movies::STAGE;
    let mut out = vec![Call::goto("_level1", Ext::String(root_label(w, h).into()))];
    if let Some((sx, sy)) = i.scale {
        out.extend(scale_calls(sx, sy)); // Lane R2-OPTIONS hook
    }
    let health = format!("{P1}.health");
    match i.health {
        Some((c, m)) if m > 0.0 => {
            out.push(Call::set(&health, "_visible", Ext::Bool(true)));
            out.push(Call::goto(&health, Ext::Number(bar_frame(f64::from(c) / f64::from(m)))));
            out.push(Call::set(&format!("{health}.health_disp"), "text", Ext::String(pool_text(c))));
        }
        _ => out.push(Call::set(&health, "_visible", Ext::Bool(false))),
    }
    let shield = format!("{P1}.shield");
    match i.shield {
        Some((c, m)) if m > 0.0 => {
            out.push(Call::set(&shield, "_visible", Ext::Bool(true)));
            out.push(Call::goto(&shield, Ext::Number(bar_frame(f64::from(c) / f64::from(m)))));
            out.push(Call::set(&format!("{shield}.shield_disp"), "text", Ext::String(pool_text(c))));
        }
        // No capacity: the movie's `none` label (the retired host's rule; when the game shows it is UNVERIFIED).
        Some(_) => {
            out.push(Call::set(&shield, "_visible", Ext::Bool(true)));
            out.push(Call::goto(&shield, Ext::String("none".into())));
        }
        None => out.push(Call::set(&shield, "_visible", Ext::Bool(false))),
    }
    let bullets = format!("{P1}.bullets");
    match &i.ammo {
        Some(a) if a.magazine_size > 0 => {
            out.push(Call::set(&bullets, "_visible", Ext::Bool(true)));
            out.push(Call::goto(&bullets, Ext::Number(bar_frame(f64::from(a.magazine) / f64::from(a.magazine_size)))));
            out.push(Call::set(&format!("{bullets}.bullet_c"), "text", Ext::String(ammo_text(a))));
        }
        _ => out.push(Call::set(&bullets, "_visible", Ext::Bool(false))),
    }
    if let Some((style, spread, icon)) = i.weapon_type.as_deref().and_then(weapon_frames) {
        out.push(Call::goto(&format!("{P1}.crosshairs.outer"), Ext::Number(style)));
        out.push(Call::goto(&format!("{P1}.crosshairs.outer.weapon"), Ext::Number(spread)));
        out.push(Call::goto(&format!("{bullets}.bullet_icon"), Ext::Number(icon)));
    }
    // Lane R5-PHASELOCK hook: the action skill icon `p1.character.cooldown` on the pool's frame (2 to 100), and the
    // Siren emblem `p1.activeAbility` on its frame 3 with its `bar` on `floor(1 + 99 v)` while a target is held, frame
    // 1 otherwise (ACTION_SKILL_HUD.md: frames read live 2026-10-22; the native is not read, UNVERIFIED).
    if let Some(a) = i.action_skill {
        out.push(Call::goto(&format!("{P1}.character.cooldown"), Ext::Number(a.cooldown_frame)));
        match a.bar {
            Some(v) => {
                out.push(Call::goto(&format!("{P1}.activeAbility"), Ext::Number(3.0)));
                out.push(Call::goto(&format!("{P1}.activeAbility.bar"), Ext::Number((1.0 + 99.0 * v.clamp(0.0, 1.0)).floor())));
            }
            None => out.push(Call::goto(&format!("{P1}.activeAbility"), Ext::Number(1.0))),
        }
    }
    // BL2_MMO fork (decision 2026-12-12-05): the level, zero-padded to two digits (`p1.levelClassMod.level`, read
    // live: HUD_PARITY.md), and the XP bar's frame (`p1.xpbar`).
    if let Some(level) = i.level {
        out.push(Call::set(&format!("{P1}.levelClassMod.level"), "text", Ext::String(format!("{level:02}"))));
    }
    if let Some(x) = i.xp {
        out.push(Call::goto(&format!("{P1}.xpbar"), Ext::Number(xp_frame(x))));
    }
    // Lane R7-POLISH: the grenade panel, `p1.grenades` on the bar frame of count / max (frame 1 full, as the other
    // bars) and `grenades.grenadesDisp` `<count> / <max>`; hidden without a pool or with a maximum of 0 (the retired
    // host's rule, HUD_PARITY.md "Values the host pushes"). The mod's icon (`grenades.protean.payload`: none, standard,
    // transfusion, mirv, bouncing, area, singularity) is not driven: it needs the equipped grenade mod's delivery
    // part, and the save's item serials are not decoded. The native that feeds the panel (`UpdateGrenades`) is not
    // read: UNVERIFIED stand-in.
    match i.grenades {
        Some((c, m)) if m > 0.0 => {
            out.push(Call::set(GRENADES, "_visible", Ext::Bool(true)));
            out.push(Call::goto(GRENADES, Ext::Number(bar_frame(f64::from(c) / m))));
            out.push(Call::set(&format!("{GRENADES}.grenadesDisp"), "text", Ext::String(grenade_text(c, m))));
        }
        _ => out.push(Call::set(GRENADES, "_visible", Ext::Bool(false))),
    }
    for clip in HIDDEN_WITHOUT_INPUT {
        out.push(Call::set(&format!("{P1}.{clip}"), "_visible", Ext::Bool(false)));
    }
    if let Some((url, p)) = &i.minimap {
        // BL2_MMO fork (decision 2026-12-18-02): the map movie, then the map clip under the player.
        let place = format!("{MINIMAP}.mapPlaceholder");
        out.push(Call {
            target: MINIMAP.into(),
            op: "apply",
            a: Ext::String("setMapMovie".into()),
            b: Some(Ext::List(vec![Ext::String(url.clone())])),
        });
        out.push(Call::set(&place, "_x", Ext::Number(twip(p.x))));
        out.push(Call::set(&place, "_y", Ext::Number(twip(p.y))));
        out.push(Call::set(&place, "_xscale", Ext::Number(p.scale)));
        out.push(Call::set(&place, "_yscale", Ext::Number(p.scale)));
        out.push(Call::set(&place, "_rotation", Ext::Number(wrap180(p.rotation))));
        out.push(Call::set(&format!("{MINIMAP}.DirArrow"), "_rotation", Ext::Number(0.0)));
        let (x, y) = north_marker(yaw_degrees(p.north_yaw));
        out.push(Call::set(&format!("{MINIMAP}.north"), "_x", Ext::Number(x)));
        out.push(Call::set(&format!("{MINIMAP}.north"), "_y", Ext::Number(y)));
        for icon in &i.minimap_icons {
            let path = format!("{MINIMAP}.{}", icon.name);
            out.push(Call::set(&path, "_visible", Ext::Bool(icon.visible)));
            if icon.visible {
                out.push(Call::set(&path, "_x", Ext::Number(twip(icon.x))));
                out.push(Call::set(&path, "_y", Ext::Number(twip(icon.y))));
                if let Some(scale) = icon.scale {
                    out.push(Call::set(&path, "_xscale", Ext::Number(scale)));
                    out.push(Call::set(&path, "_yscale", Ext::Number(scale)));
                }
                for (child, shown) in &icon.children {
                    out.push(Call::set(&format!("{path}.{child}"), "_visible", Ext::Bool(*shown)));
                }
            }
        }
    } else if let Some(yaw) = i.view_yaw {
        let deg = yaw_degrees(yaw);
        out.push(Call::set(&format!("{MINIMAP}.mapPlaceholder"), "_rotation", Ext::Number(wrap180(-deg))));
        out.push(Call::set(&format!("{MINIMAP}.DirArrow"), "_rotation", Ext::Number(0.0)));
        let (x, y) = north_marker(deg);
        out.push(Call::set(&format!("{MINIMAP}.north"), "_x", Ext::Number(x)));
        out.push(Call::set(&format!("{MINIMAP}.north"), "_y", Ext::Number(y)));
    }
    // BL2_MMO fork (decision 2026-12-18-01): the use prompts, as the HUD movie's `UpdateInteractionIcon` writes them.
    for (clip, prompt) in [TOOLS, TOOLS_SECONDARY].iter().zip(i.interaction.iter()) {
        match prompt {
            Some(p) => {
                let frame = Ext::String(p.frame.into());
                out.push(if p.play { Call::play(clip, frame) } else { Call::goto(clip, frame) });
                out.push(Call::set(&format!("{clip}.desc"), "htmlText", Ext::String(p.desc.clone())));
                out.push(Call::set(&format!("{clip}.desc"), "_width", Ext::Number(600.0)));
            }
            None => out.push(Call::goto(clip, Ext::String("none".into()))),
        }
    }
    out
}

/// BL2_MMO fork (decision 2026-12-18-01): the primary and secondary use prompts' clips.
pub const TOOLS: &str = "_level1.p1.tools";
pub const TOOLS_SECONDARY: &str = "_level1.p1.toolsSecondary";

/// Sends [`plan`]'s writes that changed since the last ones sent, and counts what it did for the report.
#[derive(Debug, Default)]
pub struct HudDriver {
    /// The last value written to each clip property (by [`Call::key`]).
    sent: BTreeMap<String, String>,
    /// The movie the writes went to (its object's slot and generation); a new movie starts the change check over.
    movie: Option<(u32, u32)>,
    pub counts: DetMap<String, usize>,
    /// The last inputs, for the report line.
    pub last: HudInputs,
    /// The movie found streamed in whole (`tick`).
    complete: Option<(u32, u32)>,
    /// BL2_MMO fork (decision 2026-12-18-02): the minimap set-up of the world (its world info), if it found one.
    minimap: Option<(ObjRef, Option<minimap::Setup>)>,
    /// The movie whose `MyMinimapWidget` was made.
    minimap_widget: Option<(u32, u32)>,
}

impl HudDriver {
    fn count(&mut self, k: impl Into<String>) {
        *self.counts.entry(k.into()).or_default() += 1;
    }

    /// The writes of `plan(inputs)` that change something for `movie`, remembered as sent.
    pub fn changes(&mut self, movie: (u32, u32), inputs: &HudInputs) -> Vec<Call> {
        if self.movie != Some(movie) {
            self.sent.clear();
            self.movie = Some(movie);
        }
        self.last = inputs.clone();
        let mut out = Vec::new();
        for c in plan(inputs) {
            let (k, v) = (c.key(), c.value());
            if self.sent.get(&k) != Some(&v) {
                self.sent.insert(k, v);
                out.push(c);
            }
        }
        out
    }

    /// The report lines (`hud ...`).
    pub fn lines(&self) -> Vec<String> {
        let i = &self.last;
        let f = |v: Option<(f32, f32)>| v.map_or("no input".to_string(), |(c, m)| format!("{c:.1}/{m:.1}"));
        let mut out = vec![format!(
            "hud: movie {}; level {:?}, xp {:?}, health {}, shield {}, ammo {}, weapon type {}, view yaw {}",
            if self.movie.is_some() { "found" } else { "not open" },
            i.level,
            i.xp,
            f(i.health),
            f(i.shield),
            i.ammo.map_or("no input (hidden)".to_string(), |a| format!("{}/{} +{}", a.magazine, a.magazine_size, a.reserve)),
            i.weapon_type.as_deref().unwrap_or("no input (movie's crosshair frames)"),
            i.view_yaw.map_or("no input".to_string(), |y| y.to_string()),
        )];
        out.push(
            "hud not driven (no input in play): the minimap's map movie and icons, the damage direction indicators, \
             XP, level, action skill (static), the grenade mod's icon (no item serials); hidden: the boss bar, and ammo \
             while no weapon is read, grenades while no grenade pool is read"
                .into(),
        );
        for (k, n) in &self.counts {
            out.push(format!("hud {k} x{n}"));
        }
        out
    }
}

/// BL2_MMO fork (decision 2026-12-18-01): set once the HUD movie has streamed in and takes writes; the window then
/// leaves the use prompt to the movie (`crate::world::interaction_icon`) instead of drawing its placeholder.
static MOVIE_SHOWN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether the HUD movie is up and driven (see [`MOVIE_SHOWN`]).
pub fn movie_shown() -> bool {
    MOVIE_SHOWN.load(std::sync::atomic::Ordering::Relaxed)
}

/// The local controller's `myHUD.HUDMovie`: the HUD movie the game's script opened, if any.
pub fn hud_movie(vm: &Vm, controller: ObjRef) -> Option<ObjRef> {
    let hud = object(vm, controller, "myHUD")?;
    object(vm, hud, "HUDMovie")
}

/// Where the chain from the controller to the HUD movie's definition stops, for the report.
fn why_no_movie(vm: &Vm, controller: ObjRef) -> String {
    let Some(hud) = object(vm, controller, "myHUD") else { return "no myHUD".into() };
    let Some(def) = object(vm, hud, "HUDDef") else { return "myHUD.HUDDef None".into() };
    let Some(movie_def) = object(vm, def, "HUDMovieDefinition") else { return "HUDDef.HUDMovieDefinition None".into() };
    let field = |n: &str| -> String {
        let Ok(o) = vm.space.heap.get(movie_def) else { return "not on the heap".into() };
        let Some(p) = vm.space.prop(o.class, n) else { return "not declared".into() };
        match vm.space.read(movie_def, PropAddr::scalar(p)) {
            Ok(v) => format!("{v:?}"),
            Err(e) => format!("unread ({e})"),
        }
    };
    let (class, swf) = (field("SwfMovieClass"), field("SwfMovie"));
    let name = ow_vm::path_name::path_name(vm, movie_def).unwrap_or_else(|_| "?".into());
    let class_name = ow_attr::eval::class_path(&vm.space, movie_def);
    format!("definition {name} ({class_name}): SwfMovieClass {class}, SwfMovie {swf}")
}

fn read(vm: &Vm, o: ObjRef, name: &str) -> Option<Value> {
    let class = vm.space.heap.get(o).ok()?.class;
    let p = vm.space.prop(class, name)?;
    vm.space.read(o, PropAddr::scalar(p)).ok().cloned()
}

fn object(vm: &Vm, o: ObjRef, name: &str) -> Option<ObjRef> {
    match read(vm, o, name)? {
        Value::Object(x) => x,
        _ => None,
    }
}

/// Play's values for the HUD: the pawn's health and shield (`vitals`, read once by the world loop), the controller's
/// view yaw, and the held weapon (none in play yet: module notes).
pub fn inputs(vm: &Vm, controller: ObjRef, pawn: Option<ObjRef>, vitals: Option<&crate::post::screen::Vitals>) -> HudInputs {
    let view_yaw = read(vm, controller, "Rotation").and_then(|r| ow_world::fork_pose::rotation(&r)).map(|(_, y, _)| y);
    // The game's pawn holds no weapon in play, so a weapon of its is only counted (`tick`); the ammo panel is fed from
    // the play mode's own gun (lane R3-AMMO, [`set_play_ammo`]).
    let _ = pawn;
    HudInputs {
        health: vitals.and_then(|v| v.health),
        shield: vitals.and_then(|v| v.shield),
        ammo: play_ammo(), // Lane R3-AMMO hook
        weapon_type: None,
        view_yaw,
        scale: Some(crate::settings::hud_scale().movie_scale()), // Lane R2-OPTIONS hook
        action_skill: crate::action_skill::hud_state(),            // Lane R5-PHASELOCK hook
        grenades: play_grenades(),                                  // Lane R7-POLISH hook
        // A player pawn's level is its `PlayerReplicationInfo.ExpLevel` (`WillowPlayerPawn.GetExpLevel`, NATIVE_RESOURCE_
        // POOL_GAPS.md section 4.1), else the pawn's own `ExpLevel`.
        level: pawn.and_then(|p| {
            let int = |o: ObjRef| match read(vm, o, "ExpLevel")? {
                Value::Int(n) => Some(n),
                _ => None,
            };
            object(vm, p, "PlayerReplicationInfo").and_then(int).or_else(|| int(p))
        }),
        xp: xp_fraction(vm, controller),
        interaction: crate::world::interaction_icon::current(),
        minimap: None, // set by `tick` (it needs the VM mutably)
        minimap_icons: Vec::new(),
    }
}

/// BL2_MMO fork: how far the controller's `ExpPool` is through its level: (current - min) / (max - min), the pool's
/// minimum and maximum being the level's bounds (as the game's experience pool keeps them; the HUD native that reads
/// it is not read, UNVERIFIED). `None` without a pool or with an empty range.
fn xp_fraction(vm: &Vm, controller: ObjRef) -> Option<f64> {
    let reference = read(vm, controller, "ExpPool")?;
    let r = ow_world::pools::read_ref(&vm.space, &reference).ok()?;
    let (_, Some(pool)) = ow_world::pools::resolve(&vm.space, r).ok()? else { return None };
    let f = |n: &str| match read(vm, pool, n)? {
        Value::Float(x) => Some(f64::from(x)),
        Value::Int(x) => Some(f64::from(x)),
        _ => None,
    };
    let (current, min, max) = (f("CurrentValue")?, f("MinValue")?, f("MaxValue")?);
    (max > min).then(|| ((current - min) / (max - min)).clamp(0.0, 1.0))
}

/// BL2_MMO fork: the XP bar's frame for `fraction` (frame N is N% full, read live: decision 2026-09-26-03), 1 to 100.
pub fn xp_frame(fraction: f64) -> f64 {
    (fraction * 100.0).round().clamp(1.0, 100.0)
}

/// Lane R2-OPTIONS hook: the root's writes for a movie scale `(sx, sy)`: `_xscale` / `_yscale` in percent and the
/// position that keeps the stage centre where it is. How the original's native applies the controller's HUD scales
/// to its 3D movie is not read; scaling the flat movie about the centre is the host's stand-in (UNVERIFIED).
pub fn scale_calls(sx: f32, sy: f32) -> Vec<Call> {
    let (w, h) = crate::world::movies::STAGE;
    let (sx, sy) = (f64::from(sx), f64::from(sy));
    vec![
        Call::set("_level1", "_xscale", Ext::Number(sx * 100.0)),
        Call::set("_level1", "_yscale", Ext::Number(sy * 100.0)),
        Call::set("_level1", "_x", Ext::Number(twip(f64::from(w) * (1.0 - sx) / 2.0))),
        Call::set("_level1", "_y", Ext::Number(twip(f64::from(h) * (1.0 - sy) / 2.0))),
    ]
}

/// One world tick of the HUD: finds the movie, works out play's values and sends the changed writes through the movies
/// bridge. Errors from a write are counted, not raised: the HUD never stops the world.
pub fn tick(vm: &mut Vm, controller: Option<ObjRef>, pawn: Option<ObjRef>, vitals: Option<&crate::post::screen::Vitals>) {
    if vm.service::<HudDriver>().is_none() && vm.add_service(HudDriver::default()).is_err() {
        return;
    }
    let Some(driver) = vm.service::<HudDriver>() else { return };
    let Some(controller) = controller else {
        driver.borrow_mut().count("ticks without a local controller");
        return;
    };
    let mut i = inputs(vm, controller, pawn, vitals);
    driver.borrow_mut().last = i.clone();
    let Some(movie) = hud_movie(vm, controller) else {
        let why = why_no_movie(vm, controller);
        driver.borrow_mut().count(format!("ticks without a HUD movie (myHUD.HUDMovie None; {why})"));
        return;
    };
    if let Some(p) = pawn
        && object(vm, p, "Weapon").is_some()
    {
        driver.borrow_mut().count("ticks with a held weapon whose ammo is not read");
    }
    // Writes wait until the movie has streamed in whole: a label on a frame not loaded yet is not found, and the
    // root's `16_9` frame and the clips under it come after its first frames (seen headless: the root stayed on frame
    // 2). Checked once per movie.
    let key = (movie.index(), movie.generation());
    if driver.borrow().complete != Some(key) {
        let get = |vm: &mut Vm, member: &str| -> Option<f64> {
            let args = vec![Ext::String("_level1".into()), Ext::String("get".into()), Ext::String(member.into())];
            match crate::world::movies::call_movie(vm, movie, args) {
                Ok(Some(Ext::Number(n))) => Some(n),
                _ => None,
            }
        };
        let (loaded, total) = (get(vm, "_framesloaded"), get(vm, "_totalframes"));
        match (loaded, total) {
            (Some(l), Some(t)) if t >= 1.0 && l >= t => driver.borrow_mut().complete = Some(key),
            _ => {
                driver.borrow_mut().count("ticks while the HUD movie streams in");
                return;
            }
        }
    }
    MOVIE_SHOWN.store(true, std::sync::atomic::Ordering::Relaxed);
    // The minimap's set-up runs once the movie is up (its definition is read through the HUD).
    i.minimap = minimap_input(vm, &driver, controller, pawn, i.view_yaw);
    let setup = driver.borrow().minimap.as_ref().and_then(|(_, s)| s.clone());
    if i.minimap.is_some()
        && let Some(setup) = setup
        && let Some(p) = pawn
        && let Some(at) = read(vm, p, "Location").and_then(|v| ow_world::fork_pose::vector(&v))
        && let Some(yaw) = i.view_yaw
    {
        // The waypoint slots and the tracker's director icons, rebuilt for the reader (decisions 2026-12-17-01 and
        // 2026-12-18-04), then the icons.
        if let Err(e) = crate::world::waypoint_slots::refresh(vm) {
            driver.borrow_mut().count(format!("waypoint slots not refreshed: {e}"));
        }
        if let Err(e) = crate::world::director_icons::refresh(vm) {
            driver.borrow_mut().count(format!("director icons not refreshed: {e}"));
        }
        let look = minimap::look(vm, controller);
        i.minimap_icons = minimap::icons(vm, &setup, look, Some(controller), [at[0] as f32, at[1] as f32, at[2] as f32], yaw);
    }
    let calls = driver.borrow_mut().changes(key, &i);
    if calls.is_empty() {
        return;
    }
    let mut sent = 0;
    for c in &calls {
        match crate::world::movies::call_movie(vm, movie, c.args()) {
            Ok(Some(_)) => sent += 1,
            Ok(None) => {
                // The movie is not loaded yet (its start waits for the device): try every write again next tick.
                driver.borrow_mut().movie = None;
                driver.borrow_mut().count("ticks before the HUD movie was loaded");
                return;
            }
            Err(e) => driver.borrow_mut().count(format!("write failed: {}", e.to_string().lines().next().unwrap_or_default())),
        }
    }
    driver.borrow_mut().count(format!("writes sent (of {} planned per change)", plan(&i).len()));
    // The minimap's widget and icon pools, once per movie, after the writes: the root's HUD frame (`16_9`), which
    // holds the minimap, is only reached by them.
    if i.minimap.is_some() && driver.borrow().minimap_widget != Some(key) {
        driver.borrow_mut().minimap_widget = Some(key);
        if let Err(e) = minimap::make_widget(vm, movie) {
            driver.borrow_mut().count(format!("minimap widget not made: {e}"));
        }
        if let Err(e) = minimap::make_pools(vm, movie) {
            eprintln!("minimap: icon pools not made: {e}");
            driver.borrow_mut().count(format!("minimap icon pools not made: {e}"));
        }
        // Icon writes planned before the pools existed went nowhere: send those again next tick (not the rest: a
        // second `setMapMovie` would load the map again).
        driver.borrow_mut().sent.retain(|k, _| {
            !minimap::POOLS.iter().any(|(_, prefix, _)| k.starts_with(&format!("{MINIMAP}.{prefix}")))
        });
    }
    let _ = sent;
    // Read back what the movie shows after the writes: the root's frame and whether `p1` is there (a check that the
    // writes reached clips that exist, not a comparison with the game).
    let get = |vm: &mut Vm, target: &str, member: &str| -> String {
        let args = vec![Ext::String(target.into()), Ext::String("get".into()), Ext::String(member.into())];
        match crate::world::movies::call_movie(vm, movie, args) {
            Ok(Some(v)) => ext_text(&v),
            _ => "none".into(),
        }
    };
    let line = format!(
        "read back: root frame {}, p1 {}, health frame {}, health text {}, grenades visible {} frame {} text {}",
        get(vm, "_level1", "_currentframe"),
        get(vm, P1, "_name"),
        get(vm, &format!("{P1}.health"), "_currentframe"),
        get(vm, &format!("{P1}.health.health_disp"), "text"),
        get(vm, GRENADES, "_visible"),
        get(vm, GRENADES, "_currentframe"),
        get(vm, &format!("{GRENADES}.grenadesDisp"), "text"),
    );
    driver.borrow_mut().count(line);
}

// ---------------------------------------------------------------------------------------------- natives

/// `WillowHUDGFxMovie` natives the HUD's script reaches in play, bound as counted no-ops (their bodies were not read).
/// Set-up: `InitFromDefinition` (the native override of the 3D movie's, which the movies service draws flat),
/// `DoInitialSetupStuff`, `InitCachedValues`, `UpdateCachedViewportInfo`, `UpdateCachedPlayerInfo`. The value pushes
/// (`UpdateHealth`, `UpdateShield`, `UpdateAmmo`, ...): their clip writes are [`plan`]'s stand-in, driven every world
/// tick from play's values, so a script call of one adds nothing. Only void natives are bound; any other is left to
/// meet the unbound-native refusal.
pub const NOOP_NATIVES: &[&str] = &[
    "InitFromDefinition",
    "DoInitialSetupStuff",
    "InitCachedValues",
    "UpdateCachedViewportInfo",
    "UpdateCachedPlayerInfo",
    "UpdateHealth",
    "UpdateShield",
    "UpdateAmmo",
    "UpdateGrenades",
    "UpdateXP",
    "UpdateLevel",
];

/// Binds [`NOOP_NATIVES`] (keep-existing; void ones only), each call counted in the [`HudDriver`] report.
pub fn register(vm: &mut Vm) -> Result<(), ow_vm::error::VmError> {
    if vm.service::<HudDriver>().is_none() {
        vm.add_service(HudDriver::default())?;
    }
    for name in NOOP_NATIVES {
        let path = format!("WillowGame.WillowHUDGFxMovie.{name}");
        let Ok(id) = vm.find_function(&path) else { continue };
        let Some(decl) = vm.function(id) else { continue };
        if decl.result.is_some() || decl.params.iter().any(|p| p.is_out()) {
            continue;
        }
        let what = format!("native {name} (not read; counted no-op)");
        ow_combat::hit::bind_fn(vm, &path, move |c| {
            if let Some(d) = c.vm.service::<HudDriver>()
                && let Ok(mut d) = d.try_borrow_mut()
            {
                d.count(what.clone());
            }
            Ok(Value::None)
        })?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------- movie layers

const LAYER_SHADER: &str = r"
@group(0) @binding(0) var tex: texture_2d<f32>;
@group(0) @binding(1) var samp: sampler;
struct Out { @builtin(position) pos: vec4<f32>, @location(0) uv: vec2<f32> };
@vertex fn vs(@builtin(vertex_index) i: u32) -> Out {
    let xy = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    var o: Out;
    o.pos = vec4<f32>(xy * 2.0 - 1.0, 0.0, 1.0);
    o.uv = vec2<f32>(xy.x, 1.0 - xy.y);
    return o;
}
@fragment fn fs(o: Out) -> @location(0) vec4<f32> {
    return textureSample(tex, samp, o.uv);
}
";

/// Lays several movies' frames (the HUD under the menus and the scope) into one texture, in the movies' order,
/// premultiplied alpha, as the game draws its movies one over the other (which movie draws over which is the movies'
/// start order here; the game's own priority rule is not read, UNVERIFIED). Runs only when a movie was rasterised.
pub struct Layers {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    /// The output when the run has no window texture (headless screenshots).
    own: Option<wgpu::Texture>,
}

impl std::fmt::Debug for Layers {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Layers").finish_non_exhaustive()
    }
}

impl Layers {
    /// The pass for `Rgba8Unorm` outputs (the movies' texture format) on `device`.
    pub fn new(device: &wgpu::Device) -> Layers {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ui movie layers"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ui movie layers"),
            source: wgpu::ShaderSource::Wgsl(LAYER_SHADER.into()),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ui movie layers"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("ui movie layers"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });
        Layers { pipeline, layout, sampler, own: None }
    }

    /// The texture the layers go into: `shared` (the window's) or, without one, this pass's own of `size`.
    pub fn output(&mut self, device: &wgpu::Device, shared: Option<&wgpu::Texture>, size: (u32, u32)) -> wgpu::Texture {
        if let Some(t) = shared {
            return t.clone();
        }
        self.own
            .get_or_insert_with(|| {
                device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("ui movie layers (headless)"),
                    size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::TEXTURE_BINDING
                        | wgpu::TextureUsages::COPY_SRC
                        | wgpu::TextureUsages::COPY_DST,
                    view_formats: &[],
                })
            })
            .clone()
    }

    /// The headless output, once made.
    pub fn own_output(&self) -> Option<wgpu::Texture> {
        self.own.clone()
    }

    /// Clears `out` to transparent and draws `layers` over it in order, one submit.
    pub fn draw(&self, device: &wgpu::Device, queue: &wgpu::Queue, out: &wgpu::Texture, layers: &[wgpu::Texture]) {
        let view = out.create_view(&wgpu::TextureViewDescriptor::default());
        let binds: Vec<wgpu::BindGroup> = layers
            .iter()
            .map(|t| {
                let v = t.create_view(&wgpu::TextureViewDescriptor::default());
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("ui movie layer"),
                    layout: &self.layout,
                    entries: &[
                        wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&v) },
                        wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                    ],
                })
            })
            .collect();
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("ui movie layers") });
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("ui movie layers"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.pipeline);
            for b in &binds {
                pass.set_bind_group(0, b, &[]);
                pass.draw(0..3, 0..1);
            }
        }
        queue.submit([enc.finish()]);
    }
}

// ---------------------------------------------------------------------------------------------- screenshots

/// The window's movies device and texture (set by `crate::movie_overlay`), for the play screenshots.
static WINDOW_GPU: std::sync::Mutex<Option<crate::world::movies::MovieGpu>> = std::sync::Mutex::new(None);

/// Keeps the window's movies device and texture for [`composite_window_movie`].
pub fn set_window_gpu(gpu: crate::world::movies::MovieGpu) {
    if let Ok(mut g) = WINDOW_GPU.lock() {
        *g = Some(gpu);
    }
}

/// Paints the movies' texture (the HUD, or the menu on top) over a play screenshot's `rgba` (`width` x `height`, sRGB),
/// as the window's overlay draws it: stretched over the frame, premultiplied alpha. False when no movie is shown or
/// the texture cannot be read. A screenshot-only read-back, never per frame.
pub fn composite_window_movie(rgba: &mut [u8], width: u32, height: u32) -> bool {
    if !crate::world::movies::visible() {
        return false;
    }
    let Some(gpu) = WINDOW_GPU.lock().ok().and_then(|g| g.clone()) else { return false };
    let Some(texture) = gpu.output.as_ref() else { return false };
    let Some(src) = crate::world::movies::read_back(&gpu.descriptors, texture) else { return false };
    let (sw, sh) = crate::world::movies::STAGE;
    composite(rgba, width, height, &src, sw, sh);
    true
}

/// `src` (premultiplied sRGB, `sw` x `sh`) over `dst` (sRGB, `w` x `h`), sampled nearest when the sizes differ.
pub fn composite(dst: &mut [u8], w: u32, h: u32, src: &[u8], sw: u32, sh: u32) {
    if w == 0 || h == 0 || sw == 0 || sh == 0 {
        return;
    }
    for y in 0..h {
        let sy = (u64::from(y) * u64::from(sh) / u64::from(h)) as usize;
        for x in 0..w {
            let sx = (u64::from(x) * u64::from(sw) / u64::from(w)) as usize;
            let s = (sy * sw as usize + sx) * 4;
            let d = (y as usize * w as usize + x as usize) * 4;
            let (Some(sp), Some(dp)) = (src.get(s..s + 4), dst.get_mut(d..d + 4)) else { continue };
            let a = u32::from(sp[3]);
            if a == 0 {
                continue;
            }
            for k in 0..3 {
                let v = u32::from(sp[k]) + u32::from(dp[k]) * (255 - a) / 255;
                dp[k] = v.min(255) as u8;
            }
            dp[3] = (a + u32::from(dp[3]) * (255 - a) / 255).min(255) as u8;
        }
    }
}

pub mod minimap;

/// BL2_MMO fork (decision 2026-12-18-02): the minimap's set-up, worked out once per world (the world info keys it),
/// and this tick's placement for the pawn's location and the view yaw.
fn minimap_input(
    vm: &mut Vm,
    driver: &std::rc::Rc<std::cell::RefCell<HudDriver>>,
    controller: ObjRef,
    pawn: Option<ObjRef>,
    yaw: Option<i32>,
) -> Option<(String, minimap::Placement)> {
    let world = vm.service::<ow_world::actors::Actors>().and_then(|a| a.try_borrow().ok()?.world_info());
    let world = world?;
    // A world whose set-up failed is tried again each tick (the map info's volume can be set after the HUD is up);
    // each distinct outcome is logged once.
    let known = driver.borrow().minimap.as_ref().is_some_and(|(w, s)| *w == world && s.is_some());
    if !known {
        let setup = minimap::setup(vm, controller);
        let mut d = driver.borrow_mut();
        let line = match &setup {
            Ok(s) => format!(
                "minimap: map movie {}, {} uu per pixel, radius {}, origin {:?}, yaw offset {}",
                s.url, s.units_per_pixel, s.world_radius, s.origin, s.map_yaw_offset
            ),
            Err(e) => format!("minimap: no map ({e})"),
        };
        if !d.counts.contains_key(&line) {
            eprintln!("{line}");
        }
        d.count(line);
        d.minimap = Some((world, setup.ok()));
    }
    let setup = driver.borrow().minimap.as_ref().and_then(|(_, s)| s.clone())?;
    let at = pawn.and_then(|p| read(vm, p, "Location")).and_then(|v| ow_world::fork_pose::vector(&v))?;
    let at = [at[0] as f32, at[1] as f32, at[2] as f32];
    Some((setup.url.clone(), minimap::place(&setup, at, yaw?)))
}

#[cfg(test)]
mod tests;
