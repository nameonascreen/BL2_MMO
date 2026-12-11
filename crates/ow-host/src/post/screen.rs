//! Owner: lane V5-SCREENFX (BL2_MMO fork, visual parity plan). Screen overlays: what the game puts over the view
//! when the player is hurt, down (Fight For Your Life), low on health, without a shield or under an elemental status,
//! read from the packages, and drawn in play where the input exists.
//!
//! AI-assisted (Claude Code). Written from the packages as the repo's readers decode them (the class layouts of
//! `WillowGame.upk` and the definitions of the install), from our own disassembly of the few script bodies named
//! below (`research/script_disasm.py`, read locally; nothing of it copied) and from public UE3 behaviour, labelled
//! UNVERIFIED where relied on. No bl-sdk live read and no REA decode were available to this lane (neither is
//! installed on this machine), and nothing here was seen in the running game. Decision:
//! `docs/decisions/2026-12/2026-12-08-*-screen-overlays-*`.
//!
//! **How the game draws them** (2026-12-08, `ow-host --screen-census` on this machine's copy of the install):
//! - **Screen particles.** `WillowPlayerController.ShowScreenParticle(InitParams)` spawns a particle system in front
//!   of the camera (`IScreenParticle.ScreenParticleInitParams`: `Template`, `ParticleDepth`, `ContentDims`,
//!   `ScalingMode`, `StopParamsOT`, `bOnlyOwnerSee`); `HideScreenParticle` stops it. The elemental statuses carry one
//!   each (`StatusEffectDefinition.ScreenParticleInit`): of 9 status definitions, 7 name a template (fire, corrosive,
//!   shock, slag, and three level ones: lava, ooze, ice water), each with depth 20, content 16 x 9 and the same
//!   scaling mode, and a stop parameter over 2 s (an alpha or spawn fade, or a 15-unit slide down). The 172
//!   `Behavior_ScreenParticle` objects (enemy melee swipes, bites, blood; skills; drinks; level events) use the same
//!   path: they are the game's "damage" screen effects.
//! - **Fight For Your Life.** Every player class names `GD_PlayerShared.injured.PlayerInjuredDefinition`. Its
//!   `InjuredScreenFadePartSys` is a screen particle (`ClearInjuredScreenFadeParticle` hides it by the pawn's
//!   `InjuredScreenFadeParticleTag`), and its `InjuredBehaviors` hold one `Behavior_PostProcessOverlay`, whose
//!   script adds its `OverlayParameters` to the controller's overlay list (`AddPostProcessOverlay`, then
//!   `SetupPostProcessOverlay`). The overlay is a whole `PostProcessSettings` (`DestPostProcessOverlay`) with its
//!   `bOverride_*` flags, faded in over `Min/MaxTransitionInDuration` (1 s), held (`...HoldDuration` -1: until
//!   cleared) and faded out over `...OutDuration` (0 s). How the native `UpdatePlayerPostProcessOverlay` blends it
//!   over the level's settings is not read: **UNVERIFIED**.
//! - **Low health.** Each class sets `LowHealthPercent` 0.3; its `OnLowHealth` and `OnLowHealthRecover` behaviour
//!   lists are empty in all four classes, so no screen effect hangs on low health in the data.
//! - **No shield.** The script has a "lost shield" path (`Behavior_PostProcessChain_LostShield` asks the controller
//!   to `BeginLostShield`: a material effect of a player post-process chain gets an instance whose health parameter
//!   is set to health / max health on a timer), but the install holds no object of that class (nor of
//!   `Behavior_PostProcessChain`): nothing to draw.
//! - **Damage direction.** `WillowPlayerController.AddHUDDamageIndicator` sums the hit directions for the HUD movie
//!   (`HUDDefinition`: 3 indicators, 0.5 s); that is the HUD's (Flash) and is not drawn here.
//!
//! **What the host draws** ([`ScreenFx`], fed each frame by [`Vitals`] read from the game's player pawn after each
//! world tick, `crate::world`): the injured overlay over the post chain's resolved settings ([`apply_overlay`], the
//! chain's `overlay` hook), so bloom, depth of field and the grade draw with it; and the injured and status screen
//! particles, spawned into the scene's particle world (lane V4-PSYSSIM) and placed in front of the camera each frame
//! ([`screen_affine`]). Nothing is drawn while the player is healthy and unaffected: the chain's overlay is `None`
//! and no system is spawned.
//!
//! **What has no input yet** (reported by [`ScreenFx::census`], not faked): enemy melee and other
//! `Behavior_ScreenParticle` events (no enemy attacks in play), the HUD's damage direction, and the stop parameters
//! over time (the particle reader evaluates a particle parameter at its constant, so a stop deactivates the system
//! and its live particles finish their lives instead of fading by the parameter).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use ow_assets::particles::ParticleSystemDef;
use ow_assets::placement::Affine;
use ow_core::ObjectPath;
use ow_defs::DefStore;
use ow_object::heap::{ObjectSpace, Origin};
use ow_object::ids::{ObjRef, PropAddr};
use ow_object::value::Value;

use crate::post::chain::{Field, Settings, field_of, settings_of};

// ---------------------------------------------------------------------------------------------- definitions

/// One screen particle's init parameters (`IScreenParticle.ScreenParticleInitParams`), as read.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ScreenParticle {
    /// The particle system's path; `None` where the definition names none.
    pub template: Option<String>,
    /// uu in front of the camera.
    pub depth: f32,
    /// The content's authored width and height (uu at `depth`).
    pub dims: [f32; 2],
    /// `ScalingMode` (value and enum name).
    pub scaling: (u8, Option<String>),
    /// `StopParamsOT`, as text (not applied: module documentation).
    pub stop: String,
}

impl ScreenParticle {
    fn of(s: &Settings) -> ScreenParticle {
        let dims = s.floats("ContentDims", ["X", "Y"]).unwrap_or([0.0; 2]);
        ScreenParticle {
            template: s.text("Template").filter(|t| *t != "None").map(String::from),
            depth: s.float("ParticleDepth").unwrap_or(0.0),
            dims,
            scaling: match s.get("ScalingMode") {
                Some(Field::Byte(b, n)) => (*b, n.clone()),
                _ => (0, None),
            },
            stop: s.get("StopParamsOT").map(|f| Settings { fields: vec![("StopParamsOT".into(), f.clone())] }.show_all()).unwrap_or_default(),
        }
    }
}

/// A post-process overlay (`IUpdatePostProcessOverride.PostProcessOverlay`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Overlay {
    /// The behaviour object it was read from.
    pub path: String,
    /// `DestPostProcessOverlay`, field by field.
    pub settings: Settings,
    /// `Min/MaxTransitionInDuration`, `...HoldDuration`, `...OutDuration` (s).
    pub fade_in: [f32; 2],
    pub hold: [f32; 2],
    pub fade_out: [f32; 2],
}

/// An injured definition's screen effects.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct InjuredScreen {
    pub path: String,
    /// `InjuredScreenFadePartSys`.
    pub particle: Option<String>,
    /// The `Behavior_PostProcessOverlay` objects of `InjuredBehaviors`, in order.
    pub overlays: Vec<Overlay>,
}

/// A player class's low-health fields.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PlayerClassScreen {
    pub path: String,
    pub injured: Option<String>,
    pub low_health_percent: Option<f32>,
    pub on_low_health: usize,
    pub on_low_health_recover: usize,
}

/// Everything the overlays read from the packages ([`ScreenDefs::read`]).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ScreenDefs {
    /// Status definition path to its screen particle.
    pub statuses: BTreeMap<String, ScreenParticle>,
    pub injured: BTreeMap<String, InjuredScreen>,
    pub classes: Vec<PlayerClassScreen>,
    /// Objects counted by class: the screen-particle, overlay and lost-shield behaviours, HUD definitions.
    pub counts: Vec<(String, usize)>,
    /// The HUD's damage indicators: (`MaxDamageIndicators`, `DamageIndicatorLifetime`).
    pub hud_indicators: Option<(i32, f32)>,
    /// What did not read, and why.
    pub notes: Vec<String>,
    /// Where the definitions were looked for.
    pub scan: Option<Scan>,
}

/// The classes counted for the census ([`ScreenDefs::counts`]).
pub const COUNTED: &[&str] = &[
    "WillowGame.Behavior_ScreenParticle",
    "WillowGame.Behavior_PostProcessOverlay",
    "WillowGame.Behavior_PostProcessChain",
    "WillowGame.Behavior_PostProcessChain_LostShield",
    "WillowGame.Behavior_VoGScreenParticle",
];

/// Where [`ScreenDefs::read`] looks for definitions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scan {
    /// Every package of the install (`DefStore::exports_of_class`: one read of every package's tables, held as an
    /// index; the census and captures, whose stores are their own).
    Install,
    /// The packages the store has loaded, after loading `Startup` (the package the game always holds, where the
    /// player classes, the injured definitions and the elemental status definitions are): play, where a whole-install
    /// index next to the loaded map does not fit this machine's memory. Definitions only in other maps' packages
    /// (their level hazards) are not seen.
    Loaded,
}

/// The paths of the exports of class `class_path` (`Package.Class`) that `scan` covers, in order, each once.
fn paths_of_class(defs: &mut DefStore, class_path: &str, scan: Scan, notes: &mut Vec<String>) -> Vec<String> {
    match scan {
        Scan::Install => match defs.exports_of_class(class_path) {
            Ok(v) => v.iter().map(|p| p.as_str().to_string()).collect(),
            Err(e) => {
                notes.push(format!("{class_path}: {e}"));
                Vec::new()
            }
        },
        Scan::Loaded => {
            let short = class_path.rsplit('.').next().unwrap_or(class_path);
            let store = defs.packages();
            let mut seen = BTreeSet::new();
            let mut out = Vec::new();
            for id in 0..store.loaded_count() {
                let pkg = store.get(id as ow_package::package::PackageId);
                for i in 1..=pkg.exports.len() as i32 {
                    let Ok(e) = pkg.object(i) else { continue };
                    // The class reference's own name is its path's last part (load speed: no path is built for the
                    // other exports).
                    if e.class == 0 || !pkg.object(e.class).is_ok_and(|c| c.name.eq_ignore_ascii_case(short)) {
                        continue;
                    }
                    if let Ok(p) = pkg.path_of(i)
                        && !p.contains("Default__")
                        && seen.insert(p.to_ascii_lowercase())
                    {
                        out.push(p);
                    }
                }
            }
            out
        }
    }
}

impl ScreenDefs {
    /// Reads the status definitions, player classes, their injured definitions and the counts over what `scan`
    /// covers.
    pub fn read(defs: &mut DefStore, space: &mut ObjectSpace, scan: Scan) -> ScreenDefs {
        let mut out = ScreenDefs::default();
        let find = |defs: &mut DefStore, space: &mut ObjectSpace, path: &str, notes: &mut Vec<String>| -> Option<ObjRef> {
            let p = ObjectPath::parse(path).ok()?;
            match defs.find(space, &p) {
                Ok(Some(o)) => match defs.ensure_loaded(space, o) {
                    Ok(()) => Some(o),
                    Err(e) => {
                        notes.push(format!("{path}: {e}"));
                        None
                    }
                },
                Ok(None) => {
                    notes.push(format!("{path}: not found"));
                    None
                }
                Err(e) => {
                    notes.push(format!("{path}: {e}"));
                    None
                }
            }
        };
        if scan == Scan::Loaded {
            let (_, store) = defs.code_mut();
            match ow_core::PackageName::parse("Startup").map_err(|e| format!("{e:?}")).and_then(|n| store.load(&n).map_err(|e| e.to_string())) {
                Ok(_) => {}
                Err(e) => out.notes.push(format!("Startup: {e}")),
            }
        }
        out.scan = Some(scan);
        let of_class = |defs: &mut DefStore, class: &str, notes: &mut Vec<String>| paths_of_class(defs, class, scan, notes);
        for path in of_class(defs, "WillowGame.StatusEffectDefinition", &mut out.notes) {
            let Some(o) = find(defs, space, &path, &mut out.notes) else { continue };
            match crate::scene::read(space, o, "ScreenParticleInit") {
                Ok(Some(v)) => {
                    let s = settings_of(defs, space, v);
                    out.statuses.insert(path, ScreenParticle::of(&s));
                }
                Ok(None) => out.notes.push(format!("{path}: no ScreenParticleInit")),
                Err(e) => out.notes.push(format!("{path}: {e}")),
            }
        }
        for path in of_class(defs, "WillowGame.PlayerClassDefinition", &mut out.notes) {
            let Some(o) = find(defs, space, &path, &mut out.notes) else { continue };
            let count = |name: &str| match crate::scene::read(space, o, name) {
                Ok(Some(Value::Array(a))) => a.len(),
                _ => 0,
            };
            let class = PlayerClassScreen {
                injured: match field_of(defs, space, o, "CharacterInjuredDefinition") {
                    Some(Field::Text(t)) if t != "None" => Some(t),
                    _ => None,
                },
                low_health_percent: match field_of(defs, space, o, "LowHealthPercent") {
                    Some(Field::Float(f)) => Some(f),
                    _ => None,
                },
                on_low_health: count("OnLowHealth"),
                on_low_health_recover: count("OnLowHealthRecover"),
                path,
            };
            out.classes.push(class);
        }
        let injured: BTreeSet<String> = out.classes.iter().filter_map(|c| c.injured.clone()).collect();
        for path in injured {
            let Some(o) = find(defs, space, &path, &mut out.notes) else { continue };
            let particle = match field_of(defs, space, o, "InjuredScreenFadePartSys") {
                Some(Field::Text(t)) if t != "None" => Some(t),
                _ => None,
            };
            let behaviours = crate::scene::read_objects(space, o, "InjuredBehaviors").unwrap_or_default();
            let mut overlays = Vec::new();
            for b in behaviours.into_iter().flatten() {
                if defs.ensure_loaded(space, b).is_err() {
                    continue;
                }
                let Ok(Some(v)) = crate::scene::read(space, b, "OverlayParameters") else { continue };
                let p = settings_of(defs, space, v);
                let pair = |a: &str, b: &str| [p.float(a).unwrap_or(0.0), p.float(b).unwrap_or(0.0)];
                let bpath = object_path(defs, space, b);
                overlays.push(Overlay {
                    path: bpath,
                    settings: match p.get("DestPostProcessOverlay") {
                        Some(Field::Struct(s)) => s.clone(),
                        _ => Settings::default(),
                    },
                    fade_in: pair("MinTransitionInDuration", "MaxTransitionInDuration"),
                    hold: pair("MinTransitionHoldDuration", "MaxTransitionHoldDuration"),
                    fade_out: pair("MinTransitionOutDuration", "MaxTransitionOutDuration"),
                });
            }
            out.injured.insert(path.clone(), InjuredScreen { path, particle, overlays });
        }
        for class in COUNTED {
            let n = of_class(defs, class, &mut out.notes).len();
            out.counts.push((class.to_string(), n));
        }
        if let Some(hud) = of_class(defs, "WillowGame.HUDDefinition", &mut out.notes).first()
            && let Some(o) = find(defs, space, hud, &mut out.notes)
        {
            out.hud_indicators = match (field_of(defs, space, o, "MaxDamageIndicators"), field_of(defs, space, o, "DamageIndicatorLifetime")) {
                (Some(Field::Int(n)), Some(Field::Float(t))) => Some((n, t)),
                _ => None,
            };
        }
        out
    }

    /// The particle systems the overlays draw.
    pub fn templates(&self) -> BTreeSet<String> {
        let mut out: BTreeSet<String> = self.statuses.values().filter_map(|s| s.template.clone()).collect();
        out.extend(self.injured.values().filter_map(|i| i.particle.clone()));
        out
    }

    /// The injured definition of player class `class` (its path), else of the first class read.
    pub fn injured_for(&self, class: Option<&str>) -> Option<&InjuredScreen> {
        let pick = class
            .and_then(|c| self.classes.iter().find(|x| x.path.eq_ignore_ascii_case(c)))
            .or_else(|| self.classes.first())?;
        self.injured.get(pick.injured.as_deref()?)
    }

    /// The census, one line each.
    pub fn census(&self) -> Vec<String> {
        let mut lines = Vec::new();
        let drawn = self.statuses.values().filter(|s| s.template.is_some()).count();
        lines.push(format!(
            "screen fx ({:?}): {} status definitions, {drawn} with a screen particle; {} player classes; {} injured definitions",
            self.scan,
            self.statuses.len(),
            self.classes.len(),
            self.injured.len()
        ));
        for (path, s) in &self.statuses {
            lines.push(format!(
                "screen fx status {path}: {} depth {} content {}x{} scaling {}({}) stop {}",
                s.template.as_deref().unwrap_or("no template"),
                s.depth,
                s.dims[0],
                s.dims[1],
                s.scaling.1.as_deref().unwrap_or("?"),
                s.scaling.0,
                s.stop
            ));
        }
        for c in &self.classes {
            lines.push(format!(
                "screen fx class {}: injured {}, LowHealthPercent {:?}, OnLowHealth {} behaviours, OnLowHealthRecover {}",
                c.path,
                c.injured.as_deref().unwrap_or("none"),
                c.low_health_percent,
                c.on_low_health,
                c.on_low_health_recover
            ));
        }
        for i in self.injured.values() {
            lines.push(format!(
                "screen fx injured {}: screen particle {}, {} overlays",
                i.path,
                i.particle.as_deref().unwrap_or("none"),
                i.overlays.len()
            ));
            for o in &i.overlays {
                let overridden: Vec<&str> = o
                    .settings
                    .fields
                    .iter()
                    .filter(|(n, f)| n.starts_with("bOverride_") && matches!(f, Field::Bool(true)))
                    .map(|(n, _)| &n["bOverride_".len()..])
                    .collect();
                lines.push(format!(
                    "screen fx overlay {}: in {:?} s, hold {:?} s, out {:?} s; {} fields overridden: {}",
                    o.path,
                    o.fade_in,
                    o.hold,
                    o.fade_out,
                    overridden.len(),
                    overridden.join(" ")
                ));
            }
        }
        lines.push(format!(
            "screen fx counts: {}",
            self.counts.iter().map(|(c, n)| format!("{} {n}", c.rsplit('.').next().unwrap_or(c))).collect::<Vec<_>>().join(", ")
        ));
        lines.push(format!(
            "screen fx hud damage indicators (HUD movie, not drawn here): {}",
            self.hud_indicators.map_or("not read".into(), |(n, t)| format!("{n} at most, {t} s each"))
        ));
        for n in self.notes.iter().take(10) {
            lines.push(format!("screen fx note: {n}"));
        }
        lines
    }
}

fn object_path(defs: &DefStore, space: &ObjectSpace, o: ObjRef) -> String {
    if let Some(p) = defs.handle_path(o) {
        return p;
    }
    match space.heap.get(o).map(|x| x.origin) {
        Ok(Origin::Export { package, index } | Origin::Resource { package, index }) => {
            ow_defs::identity::full_path(defs.packages().get(package), index).unwrap_or_else(|_| format!("export {index}"))
        }
        Ok(Origin::Default { class }) => format!("Default__{}", space.classes.layout(class).path()),
        _ => "a run-time object".into(),
    }
}

// ---------------------------------------------------------------------------------------------- the overlay

/// The settings field a `bOverride_X` flag governs: `X` where the struct has it, else `bX` (`bOverride_EnableBloom`
/// governs `bEnableBloom`). Public UE3 naming, UNVERIFIED for BL2's native blend.
pub fn overridden_field<'a>(overlay: &'a Settings, flag: &str) -> Option<&'a str> {
    let x = flag.strip_prefix("bOverride_")?;
    overlay
        .fields
        .iter()
        .map(|(n, _)| n.as_str())
        .find(|n| n.eq_ignore_ascii_case(x))
        .or_else(|| overlay.fields.iter().map(|(n, _)| n.as_str()).find(|n| n.len() == x.len() + 1 && n[1..].eq_ignore_ascii_case(x) && n.starts_with('b')))
}

/// `base` with every field `overlay` overrides (its `bOverride_*` flags true) moved toward the overlay's value by
/// `weight` (0..=1): floats and colours linearly, bools, bytes and references taking the overlay's at any weight above
/// 0 (the chain's own blend does the same for them). Fields not overridden keep `base`'s. UNVERIFIED: the game's
/// native overlay blend is not read.
pub fn apply_overlay(base: &Settings, overlay: &Settings, weight: f32) -> Settings {
    let w = weight.clamp(0.0, 1.0);
    let mut out = base.clone();
    if w <= 0.0 {
        return out;
    }
    for (flag, on) in &overlay.fields {
        if !matches!(on, Field::Bool(true)) {
            continue;
        }
        let Some(field) = overridden_field(overlay, flag) else { continue };
        let Some(target) = overlay.get(field) else { continue };
        match out.fields.iter_mut().find(|(n, _)| n.eq_ignore_ascii_case(field)) {
            Some((_, value)) => *value = value.lerp(target, w),
            None => out.fields.push((field.to_string(), target.clone())),
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------- the player's state

/// What the overlays read from the game's player pawn after a world tick.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Vitals {
    /// (current, maximum).
    pub health: Option<(f32, f32)>,
    pub shield: Option<(f32, f32)>,
    /// The pawn is down (Fight For Your Life): its `InjuredState` past `INJURED_Not` ([`injured_stage`]).
    pub injured: bool,
    /// The definitions of the pawn's active status effects (`StatusEffectComp.ActiveStatusEffects`), by path.
    pub statuses: Vec<String>,
    /// The player controller's `PlayerClass` definition, when known.
    pub class: Option<String>,
}

/// Reads [`Vitals`] from `pawn` (the local player's): health and shield by the combat crate's getters, `InjuredState`,
/// and the status effect component's active effects. A field that does not read stays empty.
pub fn read_vitals(vm: &ow_vm::api::Vm, pawn: ObjRef, class: Option<String>) -> Vitals {
    let space = &vm.space;
    let read = |o: ObjRef, n: &str| -> Option<Value> {
        let c = space.heap.get(o).ok()?.class;
        let p = space.prop(c, n)?;
        space.read(o, PropAddr::scalar(p)).ok().cloned()
    };
    // `WillowPawn.InjuredState` (enum `EInjuredStage`: INJURED_Not, INJURED_Injured, INJURED_Targeted,
    // INJURED_MostlyDead in the installed layout): down for any stage but the first. Read by its enum value names.
    let stage = (|| {
        let c = space.heap.get(pawn).ok()?.class;
        let p = space.prop(c, "InjuredState")?;
        let Value::Byte(b) = space.read(pawn, PropAddr::scalar(p)).ok()? else { return None };
        let name = match space.classes.decl(p).map(|d| &d.kind) {
            Some(ow_object::layout::PropKind::Byte { enum_: Some(e) }) => space
                .classes
                .enum_layout(*e)
                .and_then(|l| l.values().get(usize::from(*b)).map(|n| space.names.text(*n).into_owned())),
            _ => None,
        };
        Some((*b, name))
    })();
    let injured = injured_stage(stage.as_ref().and_then(|(_, n)| n.as_deref()));
    let mut statuses = Vec::new();
    if let Some(Value::Object(Some(comp))) = read(pawn, "StatusEffectComp")
        && let Some(Value::Array(active)) = read(comp, "ActiveStatusEffects")
    {
        for entry in active.iter() {
            if let Some(Value::Object(Some(d))) = crate::scene::struct_field(space, entry, "StatusEffectDefinition")
                && let Ok(p) = ow_vm::path_name::path_name(vm, *d)
                && !statuses.contains(&p)
            {
                statuses.push(p);
            }
        }
    }
    Vitals {
        health: ow_combat::links5_13_14::victim_health_off(vm, pawn).ok(),
        shield: ow_combat::bcyl_tail::shield(vm, pawn).ok(),
        injured,
        statuses,
        class,
    }
}

/// Whether an `EInjuredStage` value name means down: any stage but `INJURED_Not` (and not the `_MAX` sentinel); an
/// unnamed value is not read as down.
pub fn injured_stage(name: Option<&str>) -> bool {
    name.is_some_and(|n| n.starts_with("INJURED_") && n != "INJURED_Not" && n != "INJURED_MAX")
}

/// The overlays' state machine, pure (tests drive it with invented vitals).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ScreenState {
    /// Seconds since the player went down (`None`: not down).
    pub injured_for: Option<f32>,
    /// The statuses whose screen particle is shown.
    pub statuses: BTreeSet<String>,
}

/// What changed in one [`ScreenState::update`].
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Changes {
    pub went_down: bool,
    pub got_up: bool,
    pub status_started: Vec<String>,
    pub status_ended: Vec<String>,
}

impl ScreenState {
    pub fn update(&mut self, v: &Vitals, dt: f32) -> Changes {
        let mut c = Changes::default();
        match (self.injured_for, v.injured) {
            (None, true) => {
                self.injured_for = Some(0.0);
                c.went_down = true;
            }
            (Some(t), true) => self.injured_for = Some(t + dt.max(0.0)),
            (Some(_), false) => {
                self.injured_for = None;
                c.got_up = true;
            }
            (None, false) => {}
        }
        let now: BTreeSet<String> = v.statuses.iter().cloned().collect();
        c.status_started = now.difference(&self.statuses).cloned().collect();
        c.status_ended = self.statuses.difference(&now).cloned().collect();
        self.statuses = now;
        c
    }

    /// The overlay's weight: 0 when not down, rising linearly to 1 over the fade-in (`Min...InDuration`; the two
    /// read equal in the install), held while down (a hold of -1 means until cleared). The fade-out (0 s in the
    /// install) is instant. Linear is a host choice, UNVERIFIED.
    pub fn overlay_weight(&self, overlay: &Overlay) -> f32 {
        let Some(t) = self.injured_for else { return 0.0 };
        let fade = overlay.fade_in[0].max(0.0);
        if fade <= 0.0 { 1.0 } else { (t / fade).min(1.0) }
    }
}

// ---------------------------------------------------------------------------------------------- placement

/// The screen particle's world transform for a camera at `eye` turned by `rotation`, `vertical_fov_deg` and `aspect`
/// (width / height): origin `depth` uu ahead of the eye, axes the camera's (forward, right, up), scaled so the
/// content's authored width spans the view's width at that depth. That reading of `ContentDims` and `ScalingMode` is
/// a host reading of the field names, UNVERIFIED.
pub fn screen_affine(eye: [f32; 3], rotation: ow_core::units::Rotator, vertical_fov_deg: f32, aspect: f32, p: &ScreenParticle) -> Affine {
    let axes = ow_assets::placement::rotator_axes(rotation);
    let half_v = f64::from(vertical_fov_deg).to_radians() / 2.0;
    let half_w = f64::from(p.depth) * ow_core::num::tan_f64(half_v) * f64::from(aspect);
    let scale = if p.dims[0] > 0.0 { 2.0 * half_w / f64::from(p.dims[0]) } else { 1.0 };
    let d = f64::from(p.depth);
    let translation = [0, 1, 2].map(|k| f64::from(eye[k]) + axes[0][k] * d);
    Affine { rows: axes.map(|r| r.map(|x| x * scale)), translation }
}

// ---------------------------------------------------------------------------------------------- the runtime

/// One screen particle system alive in the particle world.
#[derive(Debug, Clone, PartialEq)]
struct Live {
    /// The status definition, or [`INJURED`].
    key: String,
    index: usize,
    params: ScreenParticle,
    stopped: bool,
}

/// The [`Live::key`] of the injured screen particle.
const INJURED: &str = "injured";

/// What [`ScreenFx`] counted, for the census line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ScreenCounts {
    pub frames: u64,
    pub overlay_frames: u64,
    pub spawned: u64,
    pub stopped: u64,
    /// Starts with no template read (or no particle world to draw into).
    pub not_drawn: u64,
}

/// The overlays at run time (module documentation).
pub struct ScreenFx {
    pub defs: ScreenDefs,
    templates: BTreeMap<String, Arc<ParticleSystemDef>>,
    pub refused: Vec<String>,
    /// Templates none of whose emitter materials draw a texture the particle looks read (a stripped graph that
    /// works on the scene's colour, say), with why: not spawned, since a flat sprite over the whole view would not be
    /// what the game draws.
    pub undrawable: BTreeMap<String, String>,
    pub state: ScreenState,
    live: Vec<Live>,
    pub counts: ScreenCounts,
}

impl ScreenFx {
    pub fn new(defs: ScreenDefs, templates: BTreeMap<String, Arc<ParticleSystemDef>>, refused: Vec<String>) -> ScreenFx {
        ScreenFx {
            defs,
            templates,
            refused,
            undrawable: BTreeMap::new(),
            state: ScreenState::default(),
            live: Vec::new(),
            counts: ScreenCounts::default(),
        }
    }

    /// Forgets the live systems (a capture view truncates the particle world after each view).
    pub fn reset(&mut self) {
        self.state = ScreenState::default();
        self.live.clear();
    }

    fn start(&mut self, key: &str, params: Option<ScreenParticle>, world: Option<&mut crate::particles::sim::ParticleWorld>) {
        let def = params
            .as_ref()
            .and_then(|p| p.template.as_ref())
            .filter(|t| !self.undrawable.contains_key(*t))
            .and_then(|t| self.templates.get(t));
        match (def, world, params) {
            (Some(def), Some(world), Some(params)) => {
                let index = world.spawn(def, Affine::IDENTITY, &format!("screen fx {key}"));
                self.live.push(Live { key: key.to_string(), index, params, stopped: false });
                self.counts.spawned += 1;
            }
            _ => self.counts.not_drawn += 1,
        }
    }

    fn stop(&mut self, key: &str, world: Option<&mut crate::particles::sim::ParticleWorld>) {
        let Some(world) = world else { return };
        for l in self.live.iter_mut().filter(|l| l.key == key && !l.stopped) {
            world.deactivate(l.index);
            l.stopped = true;
            self.counts.stopped += 1;
        }
    }

    /// One frame: follows `vitals` (none: nothing changes), spawns, stops and places the screen particles in `world`
    /// for the camera, and returns the post-process overlay and its weight for the chain (`None`: none this frame).
    #[allow(clippy::too_many_arguments)]
    pub fn frame(
        &mut self,
        vitals: Option<&Vitals>,
        dt: f32,
        eye: [f32; 3],
        rotation: ow_core::units::Rotator,
        vertical_fov_deg: f32,
        aspect: f32,
        mut world: Option<&mut crate::particles::sim::ParticleWorld>,
    ) -> Option<(Settings, f32)> {
        let _p = crate::profile::scope("screen fx");
        self.counts.frames += 1;
        let class = vitals.and_then(|v| v.class.clone());
        if let Some(v) = vitals {
            let c = self.state.update(v, dt);
            let injured_particle = self.defs.injured_for(class.as_deref()).and_then(|i| i.particle.clone());
            if c.went_down {
                // The injured particle's init parameters other than its template are not in the definition: the
                // status effects' depth, content and scaling are used (UNVERIFIED).
                let base = self.defs.statuses.values().find(|s| s.template.is_some()).cloned().unwrap_or_default();
                let params = injured_particle.map(|t| ScreenParticle { template: Some(t), ..base });
                self.start(INJURED, params, world.as_deref_mut());
            }
            if c.got_up {
                self.stop(INJURED, world.as_deref_mut());
            }
            for s in &c.status_started {
                let params = self.defs.statuses.get(s).cloned();
                self.start(s, params, world.as_deref_mut());
            }
            for s in &c.status_ended {
                self.stop(s, world.as_deref_mut());
            }
        }
        if let Some(world) = world {
            // Drop the systems that finished after a stop; place the others at the camera.
            self.live.retain(|l| {
                !(l.stopped
                    && world.systems.get(l.index).is_none_or(|s| s.emitters.iter().all(|e| e.finished() && e.particles.is_empty())))
            });
            for l in &self.live {
                if let Some(s) = world.systems.get_mut(l.index) {
                    s.at.affine = screen_affine(eye, rotation, vertical_fov_deg, aspect, &l.params);
                }
            }
        }
        let overlay = self.defs.injured_for(class.as_deref()).and_then(|i| i.overlays.first())?;
        let w = self.state.overlay_weight(overlay);
        (w > 0.0).then(|| {
            self.counts.overlay_frames += 1;
            (overlay.settings.clone(), w)
        })
    }

    /// A capture's warm-up: steps only this module's live systems by `step` until `seconds` have passed (as
    /// `ParticleWorld::step` steps a system), and counts the time as spent down, so a capture shows the settled look.
    pub fn warm(&mut self, world: &mut crate::particles::sim::ParticleWorld, seconds: f64, step: f64) {
        if step <= 0.0 {
            return;
        }
        let n = (seconds / step).round() as u64;
        for l in &self.live {
            let Some(s) = world.systems.get_mut(l.index) else { continue };
            for _ in 0..n {
                let at = s.at;
                for e in &mut s.emitters {
                    if !(e.finished() && e.program.kill_on_completed) {
                        e.step(step as f32, &at);
                    }
                }
                crate::particles::types::after_system_step(s, step as f32, |e| e.emitter_time.max(0.0));
            }
        }
        if let Some(t) = &mut self.state.injured_for {
            *t += seconds as f32;
        }
    }

    /// The definitions' census, then what was drawn.
    pub fn census(&self) -> Vec<String> {
        let mut lines = self.defs.census();
        lines.push(format!(
            "screen fx templates: {} read, {} refused{}",
            self.templates.len(),
            self.refused.len(),
            self.refused.first().map(|r| format!(" (first: {r})")).unwrap_or_default()
        ));
        for (t, why) in &self.undrawable {
            lines.push(format!("screen fx template not drawn: {t}: {why}"));
        }
        lines.push(
            "screen fx not drawn (no input in play): enemy melee and other Behavior_ScreenParticle events, the HUD's \
             damage direction, low health (no behaviour in the data), lost shield (no behaviour in the data); stop \
             parameters over time not applied"
                .into(),
        );
        lines
    }

    /// One line of what ran.
    pub fn frame_line(&self) -> String {
        let c = &self.counts;
        format!(
            "screen fx: {} frames, overlay on {}; screen particles spawned {}, stopped {}, not drawn {}; {} alive; down {:?} s, statuses {:?}",
            c.frames,
            c.overlay_frames,
            c.spawned,
            c.stopped,
            c.not_drawn,
            self.live.len(),
            self.state.injured_for,
            self.state.statuses
        )
    }
}

/// Lane V5-SCREENFX: reads the definitions and their particle systems (a store of the caller's for the definitions,
/// one of `read_templates`'s own for the systems) and picks the systems' looks into `looks`.
pub fn load(
    cooked: &std::path::Path,
    defs: &mut DefStore,
    space: &mut ObjectSpace,
    scene: &crate::scene::Scene,
    looks: Option<&mut crate::particles::render::LookSet>,
    scan: Scan,
) -> ScreenFx {
    let read = ScreenDefs::read(defs, space, scan);
    let (templates, refused) = crate::particles::combat::read_templates(cooked, &read.templates());
    let mut undrawable = BTreeMap::new();
    if let Some(looks) = looks {
        crate::particles::combat::choose_looks(&templates, looks, defs, space, scene);
        for (path, def) in &templates {
            let materials: Vec<String> = def
                .emitters
                .iter()
                .filter_map(|e| e.lods.first().and_then(|l| l.required.as_ref()).and_then(|m| m.fields.object("Material")))
                .map(|m| m.path.clone())
                .collect();
            if let Some(why) = undrawable_reason(&materials, &|m| looks.looks.get(m).map(|l| l.texture.is_some() && l.outcome.is_ok())) {
                undrawable.insert(path.clone(), why);
            }
        }
    }
    let mut fx = ScreenFx::new(read, templates, refused);
    fx.undrawable = undrawable;
    fx
}

/// Why a screen particle whose emitters draw `materials` is not drawn: `None` when one of them has a textured look
/// (`textured` answers per material: `None` when no look was chosen for it).
pub fn undrawable_reason(materials: &[String], textured: &dyn Fn(&str) -> Option<bool>) -> Option<String> {
    if materials.iter().any(|m| textured(m) == Some(true)) {
        return None;
    }
    Some(if materials.is_empty() {
        "no emitter names a material".to_string()
    } else {
        format!("its materials ({}) draw no texture the particle looks read", materials.join(", "))
    })
}

/// `OW_CAPTURE_SCREEN` for captures: a comma list of `injured` and `status:NAME` (a status definition whose path ends
/// with NAME). The vitals it forces are a capture's stand-in, labelled as such; play reads the game's.
pub fn capture_vitals(spec: &str, defs: &ScreenDefs) -> Result<Vitals, String> {
    let mut v = Vitals::default();
    for item in spec.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        if item.eq_ignore_ascii_case("injured") {
            v.injured = true;
        } else if let Some(name) = item.strip_prefix("status:") {
            let found = defs
                .statuses
                .keys()
                .find(|p| p.to_ascii_lowercase().ends_with(&name.to_ascii_lowercase()))
                .ok_or_else(|| format!("OW_CAPTURE_SCREEN: no status definition ends with {name:?}"))?;
            v.statuses.push(found.clone());
        } else {
            return Err(format!("OW_CAPTURE_SCREEN: {item:?} is not injured or status:NAME"));
        }
    }
    Ok(v)
}

#[cfg(test)]
mod tests;

// ---------------------------------------------------------------------------------------------- census command

/// The class census: every export of these classes over the install (`DefStore::exports_of_class`).
pub const CENSUS_CLASSES: &[&str] = &[
    "WillowGame.StatusEffectDefinition",
    "WillowGame.InjuredDefinition",
    "WillowGame.PlayerClassDefinition",
    "WillowGame.HUDDefinition",
    "WillowGame.Behavior_PostProcessOverlay",
    "WillowGame.Behavior_ScreenParticle",
    "WillowGame.Behavior_VoGScreenParticle",
    "WillowGame.Behavior_PostProcessChain",
    "WillowGame.Behavior_PostProcessChain_LostShield",
    "Engine.MaterialEffect",
    "Engine.PostProcessChain",
];

/// `--screen-census` arguments.
#[derive(Debug, Clone, PartialEq)]
pub struct CensusArgs {
    pub game: std::path::PathBuf,
    /// Extra object paths to dump whole.
    pub objects: Vec<String>,
}

pub fn parse_args(args: &[std::ffi::OsString]) -> Result<CensusArgs, String> {
    let (mut game, mut objects, mut on) = (None, Vec::new(), false);
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let text = arg.to_str().ok_or_else(|| format!("unknown argument {}", arg.to_string_lossy()))?;
        match text {
            "--game" => {
                let v = it.next().and_then(|v| v.to_str()).ok_or("--game needs a folder")?;
                if game.replace(std::path::PathBuf::from(v)).is_some() {
                    return Err("--game given twice".into());
                }
            }
            "--screen-census" => on = true,
            flag if flag.starts_with("--") => return Err(format!("--screen-census takes --game and object paths, not {flag}")),
            o if on => objects.push(o.to_string()),
            other => return Err(format!("unknown argument {other}")),
        }
    }
    Ok(CensusArgs { game: game.ok_or("--game is required")?, objects })
}

struct Dumper<'a> {
    defs: &'a mut DefStore,
    space: &'a mut ObjectSpace,
    seen: BTreeSet<ObjRef>,
    lines: Vec<String>,
}

impl Dumper<'_> {
    fn path(&self, o: ObjRef) -> String {
        if let Some(p) = self.defs.handle_path(o) {
            return p;
        }
        match self.space.heap.get(o).map(|x| x.origin) {
            Ok(Origin::Export { package, index } | Origin::Resource { package, index }) => {
                ow_defs::identity::full_path(self.defs.packages().get(package), index).unwrap_or_else(|_| format!("export {index}"))
            }
            Ok(Origin::Default { class }) => format!("Default__{}", self.space.classes.layout(class).path()),
            _ => "a run-time object".into(),
        }
    }

    fn class(&self, o: ObjRef) -> String {
        self.space.heap.get(o).map(|h| self.space.classes.layout(h.class).path().to_string()).unwrap_or_default()
    }

    fn show(&self, v: &Value, depth: usize, follow: &mut Vec<ObjRef>) -> String {
        match v {
            Value::Bool(b) => b.to_string(),
            Value::Int(i) => i.to_string(),
            Value::Float(f) => format!("{f}"),
            Value::Byte(b) => b.to_string(),
            Value::Name(n) => self.space.names.text(*n).into_owned(),
            Value::Str(s) => format!("{:?}", s.to_string()),
            Value::Object(None) | Value::Interface(None) | Value::Class(None) => "None".into(),
            Value::Object(Some(o)) | Value::Interface(Some(o)) => {
                follow.push(*o);
                format!("<{} {}>", self.class(*o).rsplit('.').next().unwrap_or(""), self.path(*o))
            }
            Value::Class(Some(c)) => self.space.classes.layout(*c).path().to_string(),
            Value::Array(items) => {
                let shown: Vec<String> = items.iter().take(16).map(|x| self.show(x, depth + 1, follow)).collect();
                format!("[{} items: {}]", items.len(), shown.join(", "))
            }
            Value::Struct(_) if depth < 6 => {
                let Some(sv) = v.as_struct() else { return "a struct".into() };
                let Some(layout) = self.space.classes.struct_layout(sv.ty) else { return "a struct".into() };
                let mut parts = Vec::new();
                for (at, decl) in layout.fields() {
                    let Some(f) = sv.fields.get(at as usize) else { continue };
                    parts.push(format!("{}={}", self.space.names.text(decl.name), self.show(f, depth + 1, follow)));
                }
                format!("{{{}}}", parts.join(" "))
            }
            other => other.kind_name().to_string(),
        }
    }

    /// Dumps `o`: `only` its named properties, or every property declared below `Core.Object`; follows referenced
    /// objects to `depth`.
    fn dump(&mut self, o: ObjRef, only: Option<&[&str]>, depth: usize) {
        if !self.seen.insert(o) || self.seen.len() > 3000 {
            return;
        }
        if let Err(e) = self.defs.ensure_loaded(self.space, o) {
            self.lines.push(format!("{}: not loaded ({e})", self.path(o)));
            return;
        }
        let class = match self.space.heap.get(o) {
            Ok(h) => h.class,
            Err(e) => {
                self.lines.push(format!("{}: {e}", self.path(o)));
                return;
            }
        };
        let head = format!("{} [{}]", self.path(o), self.class(o));
        let props = self.space.classes.props(class).map(|p| p.into_iter().map(|(id, d)| (id, d.name, d.array_dim)).collect::<Vec<_>>());
        let Ok(props) = props else {
            self.lines.push(format!("{head}: no layout"));
            return;
        };
        let object_class = self.space.classes.layout(class).path().to_string();
        let mut follow = Vec::new();
        let mut out = Vec::new();
        for (id, name, dim) in props {
            let n = self.space.names.text(name).into_owned();
            if let Some(only) = only {
                if !only.iter().any(|x| x.eq_ignore_ascii_case(&n)) {
                    continue;
                }
            } else if self.space.classes.layout(id.declared_in).path().as_str() == "Core.Object" {
                continue;
            }
            for k in 0..u32::try_from(dim.max(1)).unwrap_or(1) {
                let Ok(v) = self.space.read(o, PropAddr::element(id, k)).cloned() else { continue };
                if only.is_none() && is_empty(&v) {
                    continue;
                }
                out.push(format!("{n}{}={}", if dim > 1 { format!("[{k}]") } else { String::new() }, self.show(&v, 0, &mut follow)));
            }
        }
        self.lines.push(format!("{head}: {}", out.join("; ")));
        if depth == 0 {
            return;
        }
        for f in follow {
            let c = self.class(f);
            // Particle systems' emitters and the packages' classes are not followed; their own lines name them.
            if object_class.ends_with("ParticleSystem") || c.ends_with("Class") || c.ends_with("Package") {
                continue;
            }
            self.dump(f, None, depth - 1);
        }
    }
}

fn is_empty(v: &Value) -> bool {
    match v {
        Value::Bool(b) => !b,
        Value::Int(i) => *i == 0,
        Value::Float(f) => *f == 0.0,
        Value::Byte(b) => *b == 0,
        Value::Object(None) | Value::Interface(None) | Value::Class(None) => true,
        Value::Array(a) => a.is_empty(),
        _ => false,
    }
}

/// `--screen-census`.
pub fn run(args: &CensusArgs) -> std::process::ExitCode {
    match census(args) {
        Ok(lines) => {
            lines.iter().for_each(|l| println!("screen census: {l}"));
            std::process::ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("ow-host --screen-census: {e}");
            std::process::ExitCode::from(1)
        }
    }
}

fn census(args: &CensusArgs) -> Result<Vec<String>, String> {
    use ow_core::ParityMode;
    use ow_defs::identity::IdentityPolicy;
    let install = crate::find_install(&args.game).map_err(|e| e.to_string())?;
    let mut defs = DefStore::open(install.cooked.clone(), IdentityPolicy::FirstInScanOrder, ParityMode::Off).map_err(|e| e.to_string())?;
    let mut space = ObjectSpace::new();
    let mut lines = Vec::new();
    let mut roots: Vec<(String, usize)> = Vec::new();
    for class in CENSUS_CLASSES {
        let paths = defs.exports_of_class(class).map_err(|e| e.to_string())?;
        lines.push(format!(
            "class {class}: {} exports: {}",
            paths.len(),
            paths.iter().take(40).map(|p| p.as_str().to_string()).collect::<Vec<_>>().join(", ")
        ));
        if !class.ends_with("PostProcessChain") {
            // How far each root's references are followed: the injured definition's behaviours and the status effects'
            // screen particles; the rest print their own values only.
            let depth = match *class {
                "WillowGame.InjuredDefinition" | "WillowGame.Behavior_PostProcessChain_LostShield" => 2,
                "WillowGame.Behavior_PostProcessChain" => 2,
                "WillowGame.StatusEffectDefinition" | "WillowGame.Behavior_ScreenParticle" => 1,
                _ => 0,
            };
            roots.extend(paths.iter().map(|p| (p.as_str().to_string(), depth)));
        }
    }
    const CONTROLLER: &[&str] = &[
        "LostShieldMaterialInstanceConstant",
        "LostShieldHealthParamName",
        "PostProcessDurationMultiplier",
        "HoldingCellScreenParticleModifiers",
        "PostProcessOverlayList",
        "PostProcessChainRecords",
    ];
    const PAWN: &[&str] = &[
        "InjuredScreenFadeMatParamName",
        "InjuredScreenFadeMaterialInterface",
        "InjuredScreenFadeScreenParticleModifiers",
        "InjuredScreenFadeParticleTag",
        "SavedPostProcessDurationMultiplier",
        "bLowHealth",
        "ShieldColor",
    ];
    let mut d = Dumper { defs: &mut defs, space: &mut space, seen: BTreeSet::new(), lines: Vec::new() };
    for (class, only) in [("WillowGame.WillowPlayerController", CONTROLLER), ("WillowGame.WillowPlayerPawn", PAWN)] {
        match d.defs.class_default(d.space, class) {
            Ok(o) => d.dump(o, Some(only), 2),
            Err(e) => d.lines.push(format!("{class} default: {e}")),
        }
    }
    for o in &args.objects {
        roots.push((o.clone(), 1));
    }
    roots.sort_by_key(|(_, depth)| std::cmp::Reverse(*depth));
    for (path, depth) in roots {
        let Ok(p) = ObjectPath::parse(&path) else { continue };
        match d.defs.find(d.space, &p) {
            Ok(Some(o)) => d.dump(o, None, depth),
            Ok(None) => d.lines.push(format!("{path}: not found")),
            Err(e) => d.lines.push(format!("{path}: {e}")),
        }
    }
    lines.append(&mut d.lines);
    Ok(lines)
}
