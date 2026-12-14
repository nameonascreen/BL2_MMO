//! Owner: lane V1-ANIM (BL2_MMO fork, visual parity plan). Animated materials: what in the packages changes a
//! material's look over time, evaluated at the renderer's clock and written into the material uniforms each frame
//! (no pipeline or bind group is rebuilt).
//!
//! AI-assisted (Claude Code). Written from the packages as the repo's readers decode them (`ow-package --exports`,
//! `--properties` with an array schema, the definition store), the script disassembler's reading of two script
//! functions (own words below) and the host's own renderer API; not from any listing or shader dump. No bl-sdk live
//! read and no REA decode were available to this lane (neither is installed here). Decision:
//! `docs/decisions/2026-12/2026-12-07-03-animated-materials-the-day-night-matinee-s-material-tracks.md`.
//!
//! **Three sources were looked for.**
//!
//! 1. **Graph expressions** (`MaterialExpressionPanner`, `Rotator`, `Time`, `Sine`, `Cosine`). None survives in any
//!    cooked material of the base game: an export census of all 563 `CookedPCConsole` packages finds these classes
//!    only as class definitions in `Engine.u`, and no instance in any material (the cooker keeps parameter
//!    expressions only; lane V1-PARAMS saw the same below the `StaticSwitchParameter`s). [`ExpressionCensus`] counts
//!    the scene's materials' surviving expression classes again at run time. Pan and speed **parameter names**
//!    survive ([`is_motion_name`]); with the graph stripped, a name says neither the axis nor what the value
//!    multiplies, so none is applied: they are counted and listed ([`NameCensus`]). No speed is invented.
//! 2. **`MaterialInstanceTimeVarying`** ([`read_time_varying`]): each instance of a scene material's chain whose class
//!    derives from it, its `ScalarParameterValues` / `VectorParameterValues` entries with a `ParameterValueCurve`
//!    (`InterpCurveFloat` / `InterpCurveVector` points), `bLoop`, `CycleTime`, `bNormalizeTime`, `OffsetTime`,
//!    `bAutoActivate`, and the instance's `bAutoActivateAll`. Evaluation ([`Clock::input`]): the time since the map
//!    started plus `OffsetTime`, wrapped by `CycleTime` when `bLoop`, divided by `CycleTime` when `bNormalizeTime`.
//!    That rule is public UE3 behaviour as this lane understands it, UNVERIFIED for BL2. On Sanctuary no scene
//!    material's chain holds one (the 18 in Sanctuary's packages are weapon-impact decals spawned in play).
//! 3. **Matinee material tracks** ([`read_matinee`]): every `InterpTrackFloatMaterialParam` and
//!    `InterpTrackVectorMaterialParam` of the loaded levels, the Matinee op (`SeqAct_Interp` or a subclass) whose
//!    `Data` variable names its `InterpData`, and how that op is started:
//!    - **Started at load**: a level-load event (`SeqEvent_LevelLoaded` / `SeqEvent_LevelStartup`) links its
//!      "Loaded and Visible" or "Beginning of Level" output to the op's input 0 (Play).
//!    - **Its start position**: `ForceStartPosition` when `bForceStartPos` (the instance's tag, else the class
//!      default); a `ForceStartPosition` *variable link* to a `WillowGame.WillowSeqVar_TimeOfDay` is read as
//!      `WillowGameReplicationInfo.TimeOfDay` (by the variable's name and `ObjName` "Time Of Day"; its value is native).
//!    - **Its rate**: `PlayRate`; a `PlayRate` variable link to a `WillowGame.WillowSeqVar_DayNightCycleRate` is read
//!      as `GlobalsDefinition.DayNightCycleRate` of `GD_Globals.General.Globals` (`WillowGameReplicationInfo`'s
//!      `PostBeginPlay` script sets the replication info's day-night rate base value from that globals property).
//!    - **Its length and looping**: `InterpData.InterpLength` and the op's `bLooping` (tags, else class defaults).
//!    - **Ops driven by the started op's event track** (a "gate"): an `InterpTrackEvent` key fires the started op's
//!      output named like the key; where that output links another Matinee op's input 0 (Play) the op plays from the
//!      key on, and input 3 (Pause) or 2 (Stop) leave it not applied. At a position of the started op, the state is
//!      the last key at or before it, wrapping round the loop. The op then plays from the map's start at its own rate.
//!
//!    **What Sanctuary shows** (`Sanctuary_Light`, read with `ow-package --properties` and an array schema):
//!    `WillowSeqAct_DayNightCycle_0` ("Day/Night Cycle Matinee"; class defaults `bLooping` and `bForceStartPos` true)
//!    plays `InterpData_2` (length 200). Its `ForceStartPosition` link names `WillowSeqVar_TimeOfDay_0` and its
//!    `PlayRate` link `WillowSeqVar_DayNightCycleRate_0`. Two level-load events play it at load, each with a mission
//!    enable condition on `GD_Episode02.M_Ep2a_MoreGuns`: "Play if Barge has been completed" (objectives done or
//!    complete) links its Play input directly; "Play if Barge has not been completed" (not started) reaches it
//!    through `SeqAct_SetFloat_0` (value 1.49, its `Target` links nothing), a path this reader does not follow and
//!    that gives the same start. While that mission is active only its remote event `Ep2a_ReleaseTimeOfDay` plays it.
//!    `WillowGameReplicationInfo.TimeOfDay` has no serialized default (0), and no script function writes it (a scan of
//!    every decoded function of `WillowGame.u`, `GearboxFramework.u` and `Engine.u`), so the start position read here
//!    is **0**. `GD_Globals.General.Globals` keeps `DayNightCycleRate` 0.1 (a 2000 s day) and `DawnTime` 103,
//!    `DuskTime` 21; the Matinee's own event track fires `LightsOn` at 7.6 and `LightsOff` at 106, so position 0 is
//!    day by both. `LightsOn` / `LightsOff` play or pause four building-light Matinees (`SeqAct_Interp_2`..`_5`, each a
//!    one-key `BuildingLights` vector); the level's interactive object `IO_TimeOfDayQuerry` fires custom events
//!    `ItIsDayTime` / `ItIsNightTime` with the same links at load. **UNVERIFIED**: that the native time of day starts
//!    at 0 in a fresh session (native code may set it, and a joined session takes the host's), that the native op
//!    advances by `PlayRate` per second as stock UE3 does, and every stock UE3 rule above.
//!
//! **What is applied** ([`PlanAnimated`], each frame from the renderer's clock):
//! - the sky dome's `Time_of_Day` (strip column, `/ 256`), `sky_brightness`, `p_CouldBrightness` and
//!   `cloud_cap_opacity` into the uniform's sky `vec4` (lane V2-SKY's inputs);
//! - a sky layer's `p_EnableAurara` into its tint as [`crate::sky::layer_weight`] does;
//! - a parameter that gives a slot's tint (lane V1-PARAMS: [`super::params::Use::Graph`] or `Name`) as the ratio of
//!   the driven value to the chain's static value, per channel (the tint is a product of its terms);
//! - a parameter that gives a slot's emissive colour (lane V1-EMISSIVE: the `EmissiveColor` vector parameter, or a
//!   colour or strength name of a texture source) the same way, over the uploaded emissive values.
//!
//! A driven parameter with no host field (the moon's, the water's fog colour, `Sun_spot_brightness`,
//! `BuildingLights`, ...) is counted with its name and not drawn. A track drives a placed material only where the
//! slot's material is its `TargetMaterial` (stock UE3 gives the matching components an instance of that material;
//! UNVERIFIED for BL2). Captures stay deterministic: the clock is the capture's fixed frame step.
//!
//! Status: UNVERIFIED as the game's look ("the host drew this").

use std::collections::BTreeMap;

use ow_core::{ObjectPath, OrderedMap};
use ow_defs::DefStore;
use ow_object::heap::ObjectSpace;
use ow_object::ids::ObjRef;
use ow_object::prefix::PropertyPrefix;
use ow_object::value::Value;
use ow_package::package::Package;
use ow_package::props::{self, PropEntry, PropValue};
use ow_package::schema::SchemaTyper;

use crate::draw::MaterialSlot;
use crate::material::MaterialLibrary;
use crate::scene::{self, Scene};
use crate::world::matinee::track::{Curve, Key, Mode};

/// The Matinee op class and the day-night op class (a subclass in `WillowGame`).
pub const MATINEE_OP: &str = "Engine.SeqAct_Interp";
pub const DAY_NIGHT_OP: &str = "WillowGame.WillowSeqAct_DayNightCycle";
/// BL2_MMO fork (decision 2026-12-14-02): the event key name at which a day-night Matinee pauses itself.
pub const PAUSE_EVENT: &str = "Pause";
/// The variable classes whose value is the replication info's time of day and day-night rate.
pub const TIME_OF_DAY_VAR: &str = "WillowGame.WillowSeqVar_TimeOfDay";
pub const DAY_NIGHT_RATE_VAR: &str = "WillowGame.WillowSeqVar_DayNightCycleRate";
/// Where those values come from.
pub const REPLICATION_INFO: &str = "WillowGame.WillowGameReplicationInfo";
pub const GLOBALS: &str = "GD_Globals.General.Globals";
/// The material-parameter track classes.
pub const FLOAT_TRACK: &str = "Engine.InterpTrackFloatMaterialParam";
pub const VECTOR_TRACK: &str = "Engine.InterpTrackVectorMaterialParam";
pub const EVENT_TRACK: &str = "Engine.InterpTrackEvent";
pub const INTERP_DATA: &str = "Engine.InterpData";
/// The level-load events and the outputs that fire at load (as `crate::world::kismet` fires them).
pub const LOAD_EVENTS: [&str; 2] = crate::world::matinee::LOAD_EVENTS;
pub const LOAD_OUTPUTS: [&str; 2] = crate::world::kismet::LOAD_OUTPUTS;
/// The time-varying instance class.
pub const TIME_VARYING: &str = "Engine.MaterialInstanceTimeVarying";
/// Matinee op inputs (the ops' `InputLinks` read "Play", "Reverse", "Stop", "Pause", "Change Dir", "Last Frame").
pub const INPUT_PLAY: i32 = 0;
pub const INPUT_STOP: i32 = 2;
pub const INPUT_PAUSE: i32 = 3;
/// How many parents a chain may have.
const MAX_CHAIN: usize = 32;

/// Sky `vec4` offsets in the material uniform (render.rs `material_bytes`: colour 0, params 16, sky 32).
const SKY_OFFSET: usize = 32;

// ---------------------------------------------------------------------------------------------------- the clock

/// How a driver's curve input follows the renderer's clock `t` (seconds since the view or play started).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Clock {
    /// The input at `t` 0.
    pub start: f32,
    /// Input units per second.
    pub rate: f32,
    /// The loop length (a Matinee's `InterpLength`, a time-varying entry's `CycleTime`); 0 for none.
    pub length: f32,
    pub looping: bool,
    /// Divide the wrapped input by `length` (a time-varying entry's `bNormalizeTime`).
    pub normalize: bool,
    /// BL2_MMO fork (decision 2026-12-14-02): the position where the op pauses itself, a day-night Matinee's own
    /// event key named `Pause` ([`PAUSE_EVENT`]); the input stops there the first time the clock reaches it.
    pub pause_at: Option<f32>,
}

impl Clock {
    /// The curve input at `t` (module documentation): `start + rate t`, wrapped into the loop when looping, held at
    /// the ends otherwise (a non-looping Matinee stops at its end), then normalized when asked.
    pub fn input(&self, t: f64) -> f32 {
        let mut raw = f64::from(self.start) + f64::from(self.rate) * t;
        let length = f64::from(self.length);
        if let Some(at) = self.pause_at.map(f64::from)
            && self.rate > 0.0
        {
            // The first time the playing position reaches the key: at it, or one loop later when it starts past it.
            let start = f64::from(self.start);
            let first = if at >= start || !(self.looping && length > 0.0) { at } else { at + length * ((start - at) / length).ceil() };
            if first >= start {
                raw = raw.min(first);
            }
        }
        let p = if length > 0.0 && self.looping {
            raw.rem_euclid(length)
        } else if length > 0.0 {
            raw.clamp(0.0, length)
        } else {
            raw.max(0.0)
        };
        let p = if self.normalize && length > 0.0 { p / length } else { p };
        p as f32
    }
}

/// A Matinee op whose playing state follows another op's event keys (module documentation, "gate").
#[derive(Debug, Clone, PartialEq)]
pub struct Gate {
    /// The started op's clock.
    pub master: Clock,
    /// Its event keys that link this op: time, and whether the key plays it (else pauses or stops it).
    pub keys: Vec<(f32, bool)>,
    /// The started op's path, for the census.
    pub by: String,
}

impl Gate {
    /// Whether the gated op is playing at `t`: the last key at or before the master's position, wrapping round its
    /// loop (no key at all: not playing).
    pub fn playing(&self, t: f64) -> bool {
        let p = self.master.input(t);
        let mut keys = self.keys.clone();
        keys.sort_by(|a, b| a.0.total_cmp(&b.0));
        keys.iter().rev().find(|(k, _)| *k <= p).or_else(|| if self.master.looping { keys.last() } else { None }).is_some_and(|k| k.1)
    }
}

// ---------------------------------------------------------------------------------------------------- drivers

/// Where a driver comes from.
#[derive(Debug, Clone, PartialEq)]
pub enum Source {
    /// A Matinee material track: its level, the track's path and the op that plays it.
    Matinee { level: String, track: String, op: String },
    /// A `MaterialInstanceTimeVarying` entry of the chain: the instance's path.
    TimeVarying { instance: String },
}

impl Source {
    pub fn label(&self) -> &'static str {
        match self {
            Source::Matinee { .. } => "Matinee material track",
            Source::TimeVarying { .. } => "MaterialInstanceTimeVarying curve",
        }
    }
}

/// One parameter driven over time.
#[derive(Debug, Clone, PartialEq)]
pub struct Driver {
    pub source: Source,
    pub parameter: String,
    /// A vector curve (values in X, Y, Z) or a float curve (in X).
    pub vector: bool,
    pub curve: Curve,
    pub clock: Clock,
    pub gate: Option<Gate>,
}

impl Driver {
    /// The value at `t`, `None` while a gate holds the op not playing.
    pub fn value(&self, t: f64) -> Option<[f32; 3]> {
        if self.gate.as_ref().is_some_and(|g| !g.playing(t)) {
            return None;
        }
        Some(self.curve.eval(self.clock.input(t)))
    }
}

/// A scene material's drivers.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MaterialAnimation {
    pub drivers: Vec<Driver>,
}

// ---------------------------------------------------------------------------------------------------- census

/// The scene materials' surviving expression classes that animate (all expression classes counted).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ExpressionCensus {
    pub animating: BTreeMap<String, usize>,
    pub expressions: usize,
    pub materials: usize,
}

/// Expression classes that animate a graph (leaf names).
pub const ANIMATING_EXPRESSIONS: &[&str] = &[
    "MaterialExpressionPanner",
    "MaterialExpressionRotator",
    "MaterialExpressionTime",
    "MaterialExpressionRealTime",
    "MaterialExpressionSine",
    "MaterialExpressionCosine",
    "MaterialExpressionFlipBookSample",
];

/// Whether a parameter name reads as a motion setting (pan, scroll, speed, rotation, flow): census only.
pub fn is_motion_name(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    ["pan", "scroll", "speed", "rotat", "flow", "uvmove", "uv_move"].iter().any(|k| n.contains(k))
        && !n.contains("panel")
}

/// Motion-named scalars of the scene's chains: name, chains, distinct values (by `{:.4}`), and chains drawn by a slot.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct NameCensus {
    pub names: BTreeMap<String, (usize, BTreeMap<String, usize>)>,
}

/// What [`AnimatedInputs::read`] found.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AnimatedInputs {
    /// Each driven scene material's drivers, by material path.
    pub materials: OrderedMap<String, MaterialAnimation>,
    pub expressions: ExpressionCensus,
    pub names: NameCensus,
    /// The Matinee evidence: ops, starts, gates and tracks, as lines; and the reasons tracks were not used.
    pub matinee: Vec<String>,
    pub refused: Vec<String>,
    /// Time-varying instances in the scene's chains, and entries not driven (with why).
    pub time_varying: usize,
    pub time_varying_skipped: Vec<String>,
}

impl AnimatedInputs {
    /// Reads every source for `scene`'s materials (`library` read before, from the same store and space).
    pub fn read(defs: &mut DefStore, space: &mut ObjectSpace, scene: &Scene, library: &MaterialLibrary) -> AnimatedInputs {
        let mut out = AnimatedInputs::default();
        // 1. Expressions and names.
        for (path, info) in library.materials.iter() {
            out.expressions.materials += 1;
            out.expressions.expressions += info.expression_classes.len();
            for c in &info.expression_classes {
                let leaf = c.rsplit('.').next().unwrap_or(c);
                if ANIMATING_EXPRESSIONS.contains(&leaf) {
                    *out.expressions.animating.entry(leaf.to_string()).or_default() += 1;
                }
            }
            for (name, value) in &info.scalars {
                if is_motion_name(name) {
                    let entry = out.names.names.entry(name.clone()).or_default();
                    entry.0 += 1;
                    *entry.1.entry(format!("{value:.4}")).or_default() += 1;
                }
            }
            let _ = path;
        }
        // 2. Time-varying instances.
        for path in library.materials.keys() {
            match read_time_varying(defs, space, path) {
                Ok((drivers, found, skipped)) => {
                    out.time_varying += found;
                    out.time_varying_skipped.extend(skipped.into_iter().map(|s| format!("{path}: {s}")));
                    if !drivers.is_empty() {
                        add_drivers(&mut out.materials, path, drivers);
                    }
                }
                Err(e) => out.time_varying_skipped.push(format!("{path}: chain not read: {e}")),
            }
        }
        // 3. Matinee material tracks.
        let mut matinee = read_matinee(defs, space, scene);
        out.matinee.append(&mut matinee.lines);
        out.refused.append(&mut matinee.refused);
        for (target, driver) in matinee.drivers {
            if library.materials.contains_key(target.as_str()) {
                add_drivers(&mut out.materials, &target, vec![driver]);
            } else {
                out.refused.push(format!(
                    "{} of {} targets {target}, which no scene placement draws",
                    driver.parameter,
                    match &driver.source {
                        Source::Matinee { track, .. } => track.as_str(),
                        Source::TimeVarying { instance } => instance.as_str(),
                    }
                ));
            }
        }
        out
    }

    /// The census lines (prefix-free).
    pub fn census(&self) -> Vec<String> {
        let mut lines = Vec::new();
        let animating: Vec<String> = self.expressions.animating.iter().map(|(c, n)| format!("{c} x{n}")).collect();
        lines.push(format!(
            "animated expressions: {} materials, {} surviving expressions, animating classes [{}] (none applied: no graph \
             survives to wire them)",
            self.expressions.materials,
            self.expressions.expressions,
            animating.join(", ")
        ));
        let names: Vec<String> = self
            .names
            .names
            .iter()
            .map(|(n, (c, v))| {
                let values: Vec<String> = v.iter().map(|(v, k)| format!("{v} x{k}")).collect();
                format!("{n} in {c} chains ({})", values.join(", "))
            })
            .collect();
        lines.push(format!(
            "animated names: {} motion-named scalars, not applied (UNVERIFIED names; the axis and the wiring are \
             stripped): [{}]",
            self.names.names.len(),
            names.join("; ")
        ));
        lines.push(format!(
            "animated time-varying: {} MaterialInstanceTimeVarying instances in the scene's chains, {} entries not driven{}",
            self.time_varying,
            self.time_varying_skipped.len(),
            self.time_varying_skipped.first().map_or(String::new(), |s| format!(" (first: {s})"))
        ));
        lines.extend(self.matinee.iter().map(|l| format!("animated matinee: {l}")));
        for r in &self.refused {
            lines.push(format!("animated refused: {r}"));
        }
        let mut by: BTreeMap<&str, usize> = BTreeMap::new();
        for a in self.materials.values() {
            for d in &a.drivers {
                *by.entry(d.source.label()).or_default() += 1;
            }
        }
        let by: Vec<String> = by.iter().map(|(k, v)| format!("{k} x{v}")).collect();
        lines.push(format!(
            "animated materials: {} driven, drivers by source [{}]",
            self.materials.len(),
            by.join(", ")
        ));
        lines
    }
}

fn add_drivers(map: &mut OrderedMap<String, MaterialAnimation>, path: &str, drivers: Vec<Driver>) {
    match map.get_mut(path) {
        Some(a) => a.drivers.extend(drivers),
        None => {
            map.insert(path.to_string(), MaterialAnimation { drivers });
        }
    }
}

// ---------------------------------------------------------------------------------------------------- curves

/// A curve key's interpolation mode by its `EInterpCurveMode` name (`crate::world::matinee::track`'s rule).
pub fn mode_of(name: &str) -> Result<Mode, String> {
    match name {
        "CIM_Linear" => Ok(Mode::Linear),
        "CIM_Constant" => Ok(Mode::Constant),
        "CIM_CurveAuto" | "CIM_CurveUser" | "CIM_CurveBreak" | "CIM_CurveAutoClamped" => Ok(Mode::Curve),
        other => Err(format!("InterpMode {other} is not one of the six modes")),
    }
}

fn entry<'a>(fields: &'a [PropEntry], name: &str) -> Option<&'a PropValue> {
    fields.iter().find(|e| e.name == name).map(|e| &e.value)
}

/// A float or vector from a package value (a vector struct's X, Y, Z; a float in X).
fn prop_vec3(v: Option<&PropValue>) -> Option<[f32; 3]> {
    match v? {
        PropValue::Float(f) => Some([*f, 0.0, 0.0]),
        PropValue::Struct { fields, .. } => {
            let mut out = [0f32; 3];
            for (slot, axis) in out.iter_mut().zip(["X", "Y", "Z"]) {
                *slot = match entry(fields, axis)? {
                    PropValue::Float(f) => *f,
                    _ => return None,
                };
            }
            Some(out)
        }
        _ => None,
    }
}

/// An `InterpCurveFloat` / `InterpCurveVector` struct read from a package's tag stream: its `Points` (each `InVal`,
/// `OutVal`, `ArriveTangent`, `LeaveTangent`, `InterpMode`; an absent tangent is 0, an absent mode refuses the
/// curve) and `InterpMethod`. Keys out of time order refuse the curve.
pub fn curve_from_props(fields: &[PropEntry]) -> Result<Curve, String> {
    let mut keys = Vec::new();
    if let Some(points) = entry(fields, "Points") {
        let PropValue::Array(points) = points else { return Err("Points is not a typed array".into()) };
        for p in points {
            let PropValue::Struct { fields, .. } = p else { return Err("a point is not a struct".into()) };
            let time = match entry(fields, "InVal") {
                Some(PropValue::Float(f)) => *f,
                None => 0.0,
                _ => return Err("a key's InVal is not a float".into()),
            };
            let value = prop_vec3(entry(fields, "OutVal")).ok_or("a key's OutVal is not a float or vector")?;
            let tangent = |n: &str| match entry(fields, n) {
                None => Ok([0.0; 3]),
                v => prop_vec3(v).ok_or(format!("a key's {n} is not a float or vector")),
            };
            let mode = match entry(fields, "InterpMode") {
                Some(PropValue::Enum(m)) => mode_of(m)?,
                Some(_) => return Err("a key's InterpMode is not an enum".into()),
                None => return Err("a key names no InterpMode".into()),
            };
            keys.push(Key { time, value, arrive: tangent("ArriveTangent")?, leave: tangent("LeaveTangent")?, mode });
        }
    }
    if keys.windows(2).any(|w| w[1].time < w[0].time) {
        return Err("the keys are not in time order".into());
    }
    let broken = matches!(entry(fields, "InterpMethod"), Some(PropValue::Enum(m)) if m == "IMT_UseBrokenTangentEval");
    Ok(Curve { keys, broken })
}

/// The same from a loaded struct value of the object space.
pub fn curve_from_value(space: &ObjectSpace, v: &Value) -> Result<Curve, String> {
    let vec3 = |v: Option<&Value>| -> Option<[f32; 3]> {
        match v? {
            Value::Float(f) => Some([*f, 0.0, 0.0]),
            v => {
                let mut out = [0f32; 3];
                for (slot, axis) in out.iter_mut().zip(["X", "Y", "Z"]) {
                    *slot = match scene::struct_field(space, v, axis)? {
                        Value::Float(f) => *f,
                        _ => return None,
                    };
                }
                Some(out)
            }
        }
    };
    let mut keys = Vec::new();
    if let Some(Value::Array(points)) = scene::struct_field(space, v, "Points") {
        for p in points.iter() {
            let time = match scene::struct_field(space, p, "InVal") {
                Some(Value::Float(f)) => *f,
                _ => return Err("a key's InVal is not a float".into()),
            };
            let value = vec3(scene::struct_field(space, p, "OutVal")).ok_or("a key's OutVal is not a float or vector")?;
            let arrive = vec3(scene::struct_field(space, p, "ArriveTangent")).unwrap_or([0.0; 3]);
            let leave = vec3(scene::struct_field(space, p, "LeaveTangent")).unwrap_or([0.0; 3]);
            let mode = mode_of(&struct_enum(space, p, "InterpMode").ok_or("a key's InterpMode is not an enum byte")?)?;
            keys.push(Key { time, value, arrive, leave, mode });
        }
    }
    if keys.windows(2).any(|w| w[1].time < w[0].time) {
        return Err("the keys are not in time order".into());
    }
    let broken = struct_enum(space, v, "InterpMethod").as_deref() == Some("IMT_UseBrokenTangentEval");
    Ok(Curve { keys, broken })
}

/// Struct field `name` of `v` as the name its byte enum gives it.
fn struct_enum(space: &ObjectSpace, v: &Value, name: &str) -> Option<String> {
    let s = v.as_struct()?;
    let layout = space.classes.struct_layout(s.ty)?;
    let (at, decl) = layout.field(space.names.find(name)?)?;
    let ow_object::layout::PropKind::Byte { enum_: Some(e) } = decl.kind else { return None };
    let Value::Byte(b) = s.fields.get(usize::try_from(at).ok()?)? else { return None };
    space.classes.enum_layout(e)?.values().get(usize::from(*b)).map(|n| space.names.text(*n).into_owned())
}

// ---------------------------------------------------------------------------------------------------- time varying

/// The time-varying drivers of the chain of material `path`: each `MaterialInstanceTimeVarying` link's entries with
/// curve points, the nearest link winning a name. Returns the drivers, how many such instances the chain holds, and
/// the entries not driven with why.
#[allow(clippy::type_complexity)]
pub fn read_time_varying(
    defs: &mut DefStore,
    space: &mut ObjectSpace,
    path: &str,
) -> Result<(Vec<Driver>, usize, Vec<String>), String> {
    let Ok(tv) = defs.class_id(space, TIME_VARYING) else { return Ok((Vec::new(), 0, Vec::new())) };
    let object = ObjectPath::parse(path).map_err(|e| e.to_string())?;
    let mut cursor = defs.find(space, &object).map_err(|e| e.to_string())?;
    let (mut drivers, mut found, mut skipped) = (Vec::<Driver>::new(), 0usize, Vec::new());
    for _ in 0..MAX_CHAIN {
        let Some(m) = cursor else { break };
        defs.ensure_loaded(space, m).map_err(|e| e.to_string())?;
        let class = space.heap.get(m).map_err(|e| e.to_string())?.class;
        if space.classes.is_child_of(class, tv) {
            found += 1;
            let instance = defs.handle_path(m).unwrap_or_else(|| path.to_string());
            let all = matches!(scene::read(space, m, "bAutoActivateAll"), Ok(Some(Value::Bool(true))));
            for (property, vector) in [("ScalarParameterValues", false), ("VectorParameterValues", true)] {
                let items = match scene::read(space, m, property)? {
                    Some(Value::Array(items)) => items.clone(),
                    _ => continue,
                };
                for item in items.iter() {
                    let Some(name) = (match scene::struct_field(space, item, "ParameterName") {
                        Some(Value::Name(n)) => scene::parameter_name(&space.names.text(*n)),
                        _ => None,
                    }) else {
                        continue;
                    };
                    if drivers.iter().any(|d| d.parameter.eq_ignore_ascii_case(&name)) {
                        continue;
                    }
                    let Some(curve_value) = scene::struct_field(space, item, "ParameterValueCurve") else {
                        skipped.push(format!("{name}: no ParameterValueCurve"));
                        continue;
                    };
                    let curve = match curve_from_value(space, curve_value) {
                        Ok(c) if !c.keys.is_empty() => c,
                        Ok(_) => {
                            skipped.push(format!("{name}: an empty curve (the static value stays)"));
                            continue;
                        }
                        Err(e) => {
                            skipped.push(format!("{name}: {e}"));
                            continue;
                        }
                    };
                    let flag = |n: &str| matches!(scene::struct_field(space, item, n), Some(Value::Bool(true)));
                    let float = |n: &str| match scene::struct_field(space, item, n) {
                        Some(Value::Float(f)) if f.is_finite() => *f,
                        _ => 0.0,
                    };
                    if !(all || flag("bAutoActivate")) {
                        skipped.push(format!("{name}: not auto-activated (a script or Kismet activates it)"));
                        continue;
                    }
                    let length = float("CycleTime");
                    drivers.push(Driver {
                        source: Source::TimeVarying { instance: instance.clone() },
                        parameter: name,
                        vector,
                        curve,
                        clock: Clock {
                            start: float("OffsetTime"),
                            rate: 1.0,
                            length,
                            looping: flag("bLoop") && length > 0.0,
                            normalize: flag("bNormalizeTime") && length > 0.0,
                            pause_at: None,
                        },
                        gate: None,
                    });
                }
            }
        }
        cursor = scene::read_object(space, m, "Parent").ok().flatten();
        if scene::read(space, m, "Expressions").ok().flatten().is_some() {
            break;
        }
    }
    Ok((drivers, found, skipped))
}

// ---------------------------------------------------------------------------------------------------- matinee

/// What [`read_matinee`] found: drivers by target material path, evidence lines, refusals.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MatineeRead {
    pub drivers: Vec<(String, Driver)>,
    pub lines: Vec<String>,
    pub refused: Vec<String>,
    /// Lane V3-DYNLIGHTS hook: every Matinee op of every level with its clock, how it plays and its variable links,
    /// so the light and fog property tracks (`crate::lighting::dynamic`) follow the same clocks and gates.
    pub ops: Vec<OpClock>,
}

/// Lane V3-DYNLIGHTS hook: one Matinee op as [`read_matinee`] resolved it.
#[derive(Debug, Clone, PartialEq)]
pub struct OpClock {
    pub level: String,
    /// The level's package id (`crate::scene::SceneLevel::package`), the op's export and its `InterpData` export.
    pub package: u32,
    pub index: i32,
    pub path: String,
    pub data: Option<i32>,
    /// The clock a started op plays at; a gated op's clock starts at 0 (as its material drivers').
    pub clock: Clock,
    /// Started at load by a level-load event.
    pub started: bool,
    pub gate: Option<Gate>,
    /// `VariableLinks`: each link's `LinkDesc` and the variable exports it names.
    pub links: Vec<(String, Vec<i32>)>,
}

/// One Matinee op of a level.
#[derive(Debug, Clone, PartialEq, Default)]
struct Op {
    index: i32,
    path: String,
    data: Option<i32>,
    clock: Clock,
    started: Vec<String>,
    /// Output name to linked (op, input).
    outputs: Vec<(String, Vec<(i32, i32)>)>,
    /// How start and rate were read, for the census.
    notes: Vec<String>,
    /// Lane V3-DYNLIGHTS hook: `VariableLinks` as (`LinkDesc`, variables).
    links: Vec<(String, Vec<i32>)>,
    /// BL2_MMO fork (decision 2026-12-14-02): a `WillowSeqAct_DayNightCycle`.
    day_night: bool,
}

impl Default for Clock {
    fn default() -> Self {
        Clock { start: 0.0, rate: 1.0, length: 0.0, looping: false, normalize: false, pause_at: None }
    }
}

/// The array schema the walk needs (UE3 layouts as the packages' tags show them; each element is checked against
/// its tags and the export consumed exactly, or the object is refused).
const SCHEMA: &str = "OutputLinks=StructProperty:SeqOpOutputLink\nVariableLinks=StructProperty:SeqVarLink\n\
Links=StructProperty:SeqOpOutputInputLink\nLinkedVariables=ObjectProperty\nEventTrack=StructProperty:EventTrackKey\n\
Materials=StructProperty:MaterialReferenceList\nPoints=StructProperty:InterpCurvePointFloat\n";
const VECTOR_SCHEMA: &str = "Materials=StructProperty:MaterialReferenceList\nPoints=StructProperty:InterpCurvePointVector\n";

fn typer(text: &str) -> Option<SchemaTyper> {
    let mut t = SchemaTyper::new_empty();
    t.add_text(text).ok().map(|_| t)
}

fn class_of(pkg: &Package, index: i32) -> Option<String> {
    let o = pkg.object(index).ok()?;
    (o.class != 0).then(|| pkg.path_of(o.class).ok()).flatten()
}

/// A class default property of `class`, read through the store (`None` where the class or property is unknown).
fn class_default<T>(defs: &mut DefStore, space: &mut ObjectSpace, class: &str, read: impl FnOnce(&ObjectSpace, ObjRef) -> Option<T>) -> Option<T> {
    defs.with_class_default(space, class, read).ok().flatten()
}

fn default_float(defs: &mut DefStore, space: &mut ObjectSpace, class: &str, name: &str) -> Option<f32> {
    class_default(defs, space, class, |s, o| match scene::read(s, o, name) {
        Ok(Some(Value::Float(f))) => Some(*f),
        _ => None,
    })
}

fn default_bool(defs: &mut DefStore, space: &mut ObjectSpace, class: &str, name: &str) -> Option<bool> {
    class_default(defs, space, class, |s, o| match scene::read(s, o, name) {
        Ok(Some(Value::Bool(b))) => Some(*b),
        _ => None,
    })
}

/// Every Matinee material track of `scene`'s levels with the op that plays it and how (module documentation).
pub fn read_matinee(defs: &mut DefStore, space: &mut ObjectSpace, scene: &Scene) -> MatineeRead {
    let mut out = MatineeRead::default();
    let (Some(typer), Some(vector_typer)) = (typer(SCHEMA), typer(VECTOR_SCHEMA)) else {
        out.refused.push("the walk's array schema did not parse".into());
        return out;
    };
    // The replication info's time of day and the globals' rate (module documentation).
    let time_of_day = default_float(defs, space, REPLICATION_INFO, "TimeOfDay");
    let rate = ObjectPath::parse(GLOBALS).ok().and_then(|p| defs.find(space, &p).ok().flatten()).and_then(|g| {
        defs.ensure_loaded(space, g).ok()?;
        scene::read_float(space, g, "DayNightCycleRate").ok()
    });
    let interp_length = default_float(defs, space, INTERP_DATA, "InterpLength");
    let start = PropertyPrefix::Ordinary.bytes();
    // BL2_MMO fork: the two op classes' defaults the op loop falls back to, read once before it, so the loop borrows
    // each level's package instead of copying it (a level package is tens of megabytes; the copy cost seconds and
    // memory). The values are the same class defaults the loop read before.
    let mut op_defaults: BTreeMap<(&str, &str), (Option<bool>, Option<f32>)> = BTreeMap::new();
    // Only when some level holds an op (the defaults' reads are not free; most scenes a store reads have none).
    let any_op = scene.levels.iter().any(|level| {
        let pkg = defs.packages().get(level.package);
        let count = i32::try_from(pkg.exports.len()).unwrap_or(i32::MAX);
        (1..=count).any(|i| class_of(pkg, i).is_some_and(|c| c == MATINEE_OP || c == DAY_NIGHT_OP))
    });
    for class in if any_op { &[MATINEE_OP, DAY_NIGHT_OP][..] } else { &[][..] } {
        for name in ["bLooping", "bForceStartPos"] {
            op_defaults.insert((class, name), (default_bool(defs, space, class, name), None));
        }
        for name in ["ForceStartPosition", "PlayRate"] {
            op_defaults.insert((class, name), (None, default_float(defs, space, class, name)));
        }
    }
    let defs: &DefStore = defs;
    for level in &scene.levels {
        let pkg = defs.packages().get(level.package);
        let count = i32::try_from(pkg.exports.len()).unwrap_or(i32::MAX);
        let classes: Vec<(i32, String)> = (1..=count).filter_map(|i| class_of(&pkg, i).map(|c| (i, c))).collect();
        let is_op = |c: &str| c == MATINEE_OP || c == DAY_NIGHT_OP;
        if !classes.iter().any(|(_, c)| is_op(c) || c == FLOAT_TRACK || c == VECTOR_TRACK) {
            continue;
        }
        let tagged = |i: i32, t: &SchemaTyper| props::read_tagged(&pkg, i, start, t);
        // Ops.
        let mut ops: Vec<Op> = Vec::new();
        for (index, class) in classes.iter().filter(|(_, c)| is_op(c)) {
            let path = pkg.path_of(*index).unwrap_or_default();
            let fields = match tagged(*index, &typer) {
                Ok(t) => t.entries,
                Err(e) => {
                    out.refused.push(format!("{}:{path}: {e}", level.name));
                    continue;
                }
            };
            let mut op = Op { index: *index, path: path.clone(), ..Op::default() };
            let flag = |name: &str| match entry(&fields, name) {
                Some(PropValue::Bool(b)) => *b,
                _ => op_defaults.get(&(class.as_str(), name)).and_then(|d| d.0).unwrap_or(false),
            };
            let looping = flag("bLooping");
            let force = flag("bForceStartPos");
            let float = |name: &str, fallback: f32| match entry(&fields, name) {
                Some(PropValue::Float(f)) => *f,
                _ => op_defaults.get(&(class.as_str(), name)).and_then(|d| d.1).unwrap_or(fallback),
            };
            let mut start_pos = if force { float("ForceStartPosition", 0.0) } else { 0.0 };
            let mut play_rate = float("PlayRate", 1.0);
            if let Some(PropValue::Array(links)) = entry(&fields, "VariableLinks") {
                for link in links {
                    let PropValue::Struct { fields: l, .. } = link else { continue };
                    let desc = match entry(l, "LinkDesc") {
                        Some(PropValue::Str(s)) => s.as_str(),
                        _ => "",
                    };
                    let vars: Vec<i32> = match entry(l, "LinkedVariables") {
                        Some(PropValue::Array(v)) => v.iter().filter_map(|x| if let PropValue::Object(r) = x { Some(*r) } else { None }).filter(|r| *r != 0).collect(),
                        _ => Vec::new(),
                    };
                    op.links.push((desc.to_string(), vars.clone())); // Lane V3-DYNLIGHTS hook
                    for var in vars {
                        let var_class = class_of(&pkg, var).unwrap_or_default();
                        match (desc, var_class.as_str()) {
                            ("Data", INTERP_DATA) => op.data = Some(var),
                            ("ForceStartPosition", TIME_OF_DAY_VAR) if force => match time_of_day {
                                Some(v) => {
                                    start_pos = v;
                                    op.notes.push(format!("start {v} from {REPLICATION_INFO}.TimeOfDay (class default; native value UNVERIFIED)"));
                                }
                                None => op.notes.push("the time of day's class default did not read; start 0".into()),
                            },
                            ("PlayRate", DAY_NIGHT_RATE_VAR) => match rate {
                                Some(v) => {
                                    play_rate = v;
                                    op.notes.push(format!("rate {v} from {GLOBALS}.DayNightCycleRate"));
                                }
                                None => op.notes.push("the globals' DayNightCycleRate did not read; rate as the op's".into()),
                            },
                            ("ForceStartPosition" | "PlayRate", other) => {
                                op.notes.push(format!("{desc} linked to a {other}, whose value is not read; the op's own value kept"))
                            }
                            _ => {}
                        }
                    }
                }
            }
            if let Some(PropValue::Array(links)) = entry(&fields, "OutputLinks") {
                op.outputs = output_links(links);
            }
            let length = op
                .data
                .and_then(|d| tagged(d, &typer).ok())
                .and_then(|t| match entry(&t.entries, "InterpLength") {
                    Some(PropValue::Float(f)) => Some(*f),
                    _ => None,
                })
                .or(interp_length)
                .unwrap_or(0.0);
            op.clock = Clock { start: start_pos, rate: play_rate, length, looping, normalize: false, pause_at: None };
            op.day_night = class == DAY_NIGHT_OP;
            ops.push(op);
        }
        // Level-load events that play an op.
        let mut custom: Vec<(String, Vec<(i32, i32)>)> = Vec::new();
        for (index, class) in &classes {
            let load = LOAD_EVENTS.contains(&class.as_str());
            if !load && !class.contains("SeqEvent") {
                continue;
            }
            let Ok(t) = tagged(*index, &typer) else { continue };
            let Some(PropValue::Array(links)) = entry(&t.entries, "OutputLinks") else { continue };
            let condition = matches!(entry(&t.entries, "CustomEnableCondition"), Some(PropValue::Object(r)) if *r != 0);
            let comment = match entry(&t.entries, "ObjComment") {
                Some(PropValue::Str(s)) => format!(" \"{s}\""),
                _ => String::new(),
            };
            let name = pkg.object(*index).ok().and_then(|_| pkg.path_of(*index).ok()).unwrap_or_default();
            let leaf = name.rsplit('.').next().unwrap_or(&name).to_string();
            for (desc, targets) in output_links(links) {
                if load && !LOAD_OUTPUTS.contains(&desc.as_str()) {
                    continue;
                }
                if !load {
                    if !targets.is_empty() {
                        let label = match entry(&t.entries, "EventName") {
                            Some(PropValue::Str(s)) | Some(PropValue::Name(s)) => s.clone(),
                            _ => leaf.clone(),
                        };
                        custom.push((label, targets.clone()));
                    }
                    continue;
                }
                for (op_index, input) in targets {
                    if let Some(op) = ops.iter_mut().find(|o| o.index == op_index && input == INPUT_PLAY) {
                        op.started.push(format!(
                            "{leaf}{comment} \"{desc}\"{}",
                            if condition { " (with a custom enable condition)" } else { "" }
                        ));
                    }
                }
            }
        }
        // Event tracks by InterpData: (time, event name).
        let mut events: BTreeMap<i32, Vec<(f32, String)>> = BTreeMap::new();
        for (index, _) in classes.iter().filter(|(_, c)| c == EVENT_TRACK) {
            let Some(data) = pkg.object(*index).ok().and_then(|o| pkg.object(o.outer).ok()).map(|g| g.outer) else { continue };
            let Ok(t) = tagged(*index, &typer) else { continue };
            if let Some(PropValue::Array(keys)) = entry(&t.entries, "EventTrack") {
                for k in keys {
                    let PropValue::Struct { fields, .. } = k else { continue };
                    if let (Some(PropValue::Float(time)), Some(PropValue::Name(name))) = (entry(fields, "Time"), entry(fields, "EventName")) {
                        events.entry(data).or_default().push((*time, name.clone()));
                    }
                }
            }
        }
        // BL2_MMO fork (decision 2026-12-14-02): a day-night Matinee pauses itself at its own event key named
        // `Pause` (UNVERIFIED as native behaviour: the key sits 0.29 s into the day-night template of every level and
        // of the menu map with its `Pause` output linked to nothing, and the executable holds the name; the original's
        // menu shows the sky at that position).
        for op in ops.iter_mut().filter(|o| o.day_night) {
            let pause = op.data.and_then(|d| events.get(&d)).and_then(|keys| {
                keys.iter().filter(|(_, n)| n.eq_ignore_ascii_case(PAUSE_EVENT)).map(|(t, _)| *t).min_by(|a, b| a.total_cmp(b))
            });
            if let Some(at) = pause {
                op.clock.pause_at = Some(at);
                op.notes.push(format!("pauses itself at its {PAUSE_EVENT} event key, {at}"));
            }
        }
        // Gates: ops played or paused by a started op's event outputs.
        let started: Vec<Op> = ops.iter().filter(|o| !o.started.is_empty()).cloned().collect();
        let mut gates: BTreeMap<i32, Gate> = BTreeMap::new();
        for master in &started {
            let Some(keys) = master.data.and_then(|d| events.get(&d)) else { continue };
            for (time, name) in keys {
                for (desc, targets) in &master.outputs {
                    if desc != name {
                        continue;
                    }
                    for (op_index, input) in targets {
                        if !ops.iter().any(|o| o.index == *op_index) {
                            continue;
                        }
                        let plays = match *input {
                            INPUT_PLAY => true,
                            INPUT_PAUSE | INPUT_STOP => false,
                            other => {
                                out.refused.push(format!(
                                    "{}: event {name} links input {other} of op {op_index}, which is not applied",
                                    master.path
                                ));
                                continue;
                            }
                        };
                        gates
                            .entry(*op_index)
                            .or_insert_with(|| Gate { master: master.clock, keys: Vec::new(), by: master.path.clone() })
                            .keys
                            .push((*time, plays));
                    }
                }
            }
        }
        // Lane V3-DYNLIGHTS hook: every op's clock, start and gate, for the light and fog property tracks.
        for op in &ops {
            let gate = gates.get(&op.index).cloned();
            out.ops.push(OpClock {
                level: level.name.clone(),
                package: level.package,
                index: op.index,
                path: op.path.clone(),
                data: op.data,
                clock: if gate.is_some() && op.started.is_empty() { Clock { start: 0.0, ..op.clock } } else { op.clock },
                started: !op.started.is_empty(),
                gate: if op.started.is_empty() { gate } else { None },
                links: op.links.clone(),
            });
        }
        // Only the ops whose InterpData holds a material track are listed; the rest are counted.
        let track_data: Vec<i32> = classes
            .iter()
            .filter(|(_, c)| c == FLOAT_TRACK || c == VECTOR_TRACK)
            .filter_map(|(i, _)| pkg.object(*i).ok().and_then(|o| pkg.object(o.outer).ok()).map(|g| g.outer))
            .collect();
        let others = ops.iter().filter(|o| !o.data.is_some_and(|d| track_data.contains(&d))).count();
        if others > 0 {
            out.lines.push(format!("{}: {others} Matinee ops drive no material track (not listed)", level.name));
        }
        for op in ops.iter().filter(|o| o.data.is_some_and(|d| track_data.contains(&d))) {
            let leaf = op.path.rsplit('.').next().unwrap_or(&op.path);
            let state = if !op.started.is_empty() {
                format!("started at load by [{}]", op.started.join("; "))
            } else if let Some(g) = gates.get(&op.index) {
                let keys: Vec<String> = g.keys.iter().map(|(t, p)| format!("{t}:{}", if *p { "play" } else { "pause" })).collect();
                format!("gated by {}'s event keys [{}]", g.by.rsplit('.').next().unwrap_or(&g.by), keys.join(", "))
            } else {
                "not started at load by any level-load event or gate; not applied".into()
            };
            out.lines.push(format!(
                "{}:{leaf}: data {}, clock start {} rate {} length {} looping {}; {state}{}",
                level.name,
                op.data.and_then(|d| pkg.path_of(d).ok()).map_or("none".into(), |p| p.rsplit('.').next().unwrap_or(&p).to_string()),
                op.clock.start,
                op.clock.rate,
                op.clock.length,
                op.clock.looping,
                if op.notes.is_empty() { String::new() } else { format!("; {}", op.notes.join("; ")) }
            ));
        }
        // Corroboration: other events whose links match a gate's play or pause set.
        for (label, targets) in &custom {
            let gated: Vec<&(i32, i32)> = targets.iter().filter(|(o, _)| gates.contains_key(o)).collect();
            if !gated.is_empty() {
                let plays: Vec<String> = gated.iter().map(|(o, i)| format!("{}:{i}", ops.iter().find(|x| x.index == *o).map_or("?", |x| x.path.rsplit('.').next().unwrap_or("?")))).collect();
                out.lines.push(format!("{}: event {label} also links gated ops [{}]", level.name, plays.join(", ")));
            }
        }
        // Tracks.
        for (index, class) in classes.iter().filter(|(_, c)| c == FLOAT_TRACK || c == VECTOR_TRACK) {
            let vector = class == VECTOR_TRACK;
            let path = pkg.path_of(*index).unwrap_or_default();
            let t = match tagged(*index, if vector { &vector_typer } else { &typer }) {
                Ok(t) => t,
                Err(e) => {
                    out.refused.push(format!("{}:{path}: {e}", level.name));
                    continue;
                }
            };
            let parameter = match entry(&t.entries, "ParamName") {
                Some(PropValue::Name(n)) => n.clone(),
                _ => {
                    out.refused.push(format!("{}:{path}: no ParamName", level.name));
                    continue;
                }
            };
            let curve = match entry(&t.entries, if vector { "VectorTrack" } else { "FloatTrack" }) {
                Some(PropValue::Struct { fields, .. }) => curve_from_props(fields),
                _ => Ok(Curve::default()),
            };
            let curve = match curve {
                Ok(c) if !c.keys.is_empty() => c,
                Ok(_) => {
                    out.refused.push(format!("{}:{path}: {parameter} has no keys", level.name));
                    continue;
                }
                Err(e) => {
                    out.refused.push(format!("{}:{path}: {parameter}: {e}", level.name));
                    continue;
                }
            };
            let data = pkg.object(*index).ok().and_then(|o| pkg.object(o.outer).ok()).map(|g| g.outer);
            let Some(op) = ops.iter().find(|o| o.data.is_some() && o.data == data) else {
                out.refused.push(format!("{}:{path}: {parameter}: no Matinee op plays its InterpData", level.name));
                continue;
            };
            let gate = gates.get(&op.index).cloned();
            if op.started.is_empty() && gate.is_none() {
                out.refused.push(format!(
                    "{}:{path}: {parameter}: its op {} is not started at load",
                    level.name,
                    op.path.rsplit('.').next().unwrap_or(&op.path)
                ));
                continue;
            }
            let targets: Vec<String> = match entry(&t.entries, "Materials") {
                Some(PropValue::Array(items)) => items
                    .iter()
                    .filter_map(|m| match m {
                        PropValue::Struct { fields, .. } => match entry(fields, "TargetMaterial") {
                            Some(PropValue::Object(r)) if *r != 0 => pkg.path_of(*r).ok(),
                            _ => None,
                        },
                        _ => None,
                    })
                    .collect(),
                _ => Vec::new(),
            };
            for target in targets {
                out.drivers.push((
                    target,
                    Driver {
                        source: Source::Matinee { level: level.name.clone(), track: path.clone(), op: op.path.clone() },
                        parameter: parameter.clone(),
                        vector,
                        curve: curve.clone(),
                        clock: if gate.is_some() { Clock { start: 0.0, ..op.clock } } else { op.clock },
                        gate: gate.clone(),
                    },
                ));
            }
        }
    }
    out
}

/// `(LinkDesc, [(LinkedOp, InputLinkIdx)])` of each `OutputLinks` entry. Lane V3-DYNLIGHTS hook: public, for the
/// Kismet light toggles (`crate::lighting::dynamic`).
pub fn output_links(links: &[PropValue]) -> Vec<(String, Vec<(i32, i32)>)> {
    let mut out = Vec::new();
    for link in links {
        let PropValue::Struct { fields, .. } = link else { continue };
        let desc = match entry(fields, "LinkDesc") {
            Some(PropValue::Str(s)) => s.clone(),
            _ => String::new(),
        };
        let mut targets = Vec::new();
        if let Some(PropValue::Array(items)) = entry(fields, "Links") {
            for item in items {
                let PropValue::Struct { fields, .. } = item else { continue };
                if let Some(PropValue::Object(op)) = entry(fields, "LinkedOp")
                    && *op != 0
                {
                    let input = match entry(fields, "InputLinkIdx") {
                        Some(PropValue::Int(i)) => *i,
                        _ => 0,
                    };
                    targets.push((*op, input));
                }
            }
        }
        out.push((desc, targets));
    }
    out
}

// ---------------------------------------------------------------------------------------------------- the plan

/// A uniform field a driver writes.
#[derive(Debug, Clone, PartialEq)]
pub enum Target {
    /// The sky `vec4`'s component `0..4`: strip column (`Time_of_Day / 256`), sky brightness, cloud brightness, cloud
    /// cap opacity.
    Sky(usize),
    /// The tint: the slot's parameter tint times the value clamped to 0..1 (a sky layer's enable weight).
    LayerWeight { tint: [f32; 3] },
    /// The tint, scaled per channel by the value over `at` (the chain's static value of the parameter).
    TintRatio { tint: [f32; 3], at: [f32; 3] },
    /// The emissive colour, scaled per channel by the value over `at` (or by the scalar's ratio on all channels).
    EmissiveRatio { at: [f32; 3], scalar: bool },
}

/// The sky parameters the dome's uniform carries, by name (folded), with their component.
pub const SKY_PARAMETERS: &[(&str, usize)] = &[("time_of_day", 0), ("sky_brightness", 1), ("p_couldbrightness", 2), ("cloud_cap_opacity", 3)];

/// One slot's drivers and the fields they write.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SlotAnimation {
    pub writes: Vec<(Driver, Target)>,
    /// Drivers of the slot's material with no field here: parameter and why.
    pub unused: Vec<(String, String)>,
}

/// Lane V1-ANIM's part of the draw plan: each slot's animation, aligned with `DrawPlan::slots`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PlanAnimated {
    pub slots: Vec<Option<SlotAnimation>>,
}

impl PlanAnimated {
    /// Each slot's drivers mapped to the uniform fields they write (module documentation, "What is applied").
    pub fn build(library: Option<&MaterialLibrary>, slots: &[MaterialSlot], emissive: &super::emissive::PlanEmissive) -> PlanAnimated {
        let Some(library) = library else { return PlanAnimated { slots: vec![None; slots.len()] } };
        let mut out = PlanAnimated::default();
        for (index, slot) in slots.iter().enumerate() {
            let Some(animation) = library.animated.materials.get(slot.path.as_str()) else {
                out.slots.push(None);
                continue;
            };
            let mut s = SlotAnimation::default();
            let info = library.materials.get(slot.path.as_str());
            let chain = library.params.materials.get(slot.path.as_str());
            let base_tint = library.params.tint(&slot.path);
            for d in &animation.drivers {
                let folded = d.parameter.to_lowercase();
                let sky = SKY_PARAMETERS.iter().find(|(n, _)| *n == folded).map(|&(_, c)| c);
                let target = if let (Some(c), Some(_)) = (sky, &slot.sky) {
                    Some(Target::Sky(c))
                } else if folded == crate::sky::AURORA_ENABLE.to_lowercase()
                    && info.and_then(crate::sky::layer_weight).is_some()
                {
                    Some(Target::LayerWeight { tint: base_tint })
                } else if let Some(c) = chain.filter(|c| {
                    c.uses.iter().any(|(n, u)| n.eq_ignore_ascii_case(&folded) && matches!(u, super::params::Use::Graph | super::params::Use::Name))
                }) {
                    let at = if d.vector {
                        c.vector(&folded).map(|v| [v[0], v[1], v[2]])
                    } else {
                        info.and_then(|i| i.scalar(&folded)).map(|v| [v; 3])
                    };
                    at.map(|at| Target::TintRatio { tint: slot.tint, at })
                } else {
                    emissive_target(emissive.slots.get(index).map(|e| &e.source), &folded, d.vector, info, chain)
                };
                match target {
                    Some(t) => s.writes.push((d.clone(), t)),
                    None => s.unused.push((d.parameter.clone(), unused_reason(&folded, slot))),
                }
            }
            out.slots.push(Some(s));
        }
        out
    }

    /// The `(slot, offset, bytes)` writes at time `t`; `emissive(slot)` gives a slot's uploaded emissive `vec4`s.
    pub fn writes_at(&self, t: f64, emissive: &dyn Fn(usize) -> [f32; 8]) -> Vec<(usize, usize, Vec<u8>)> {
        let mut out = Vec::new();
        for (slot, s) in self.slots.iter().enumerate() {
            let Some(s) = s else { continue };
            let mut sky: [Option<f32>; 4] = [None; 4];
            let mut tint: Option<[f32; 3]> = None;
            let mut emissive_scale: Option<[f32; 3]> = None;
            for (d, target) in &s.writes {
                let Some(v) = d.value(t) else { continue };
                match target {
                    Target::Sky(c) => {
                        sky[*c] = Some(if *c == 0 { v[0] / super::SKY_TIME_AXIS } else { v[0] });
                    }
                    Target::LayerWeight { tint: base } => {
                        let w = v[0].clamp(0.0, 1.0);
                        tint = Some(tint.unwrap_or(*base).map(|c| c * w));
                    }
                    Target::TintRatio { tint: base, at } => {
                        let current = tint.unwrap_or(*base);
                        let value = if d.vector { v } else { [v[0]; 3] };
                        tint = Some(std::array::from_fn(|i| if at[i] != 0.0 { current[i] * value[i] / at[i] } else { current[i] }));
                    }
                    Target::EmissiveRatio { at, scalar } => {
                        let current = emissive_scale.unwrap_or([1.0; 3]);
                        let value = if *scalar { [v[0]; 3] } else { v };
                        emissive_scale = Some(std::array::from_fn(|i| if at[i] != 0.0 { current[i] * value[i] / at[i] } else { current[i] }));
                    }
                }
            }
            for (c, v) in sky.iter().enumerate() {
                if let Some(v) = v {
                    out.push((slot, SKY_OFFSET + 4 * c, v.to_le_bytes().to_vec()));
                }
            }
            if let Some(t) = tint {
                let bytes: Vec<u8> = [t[0], t[1], t[2], 1.0].iter().flat_map(|f| f.to_le_bytes()).collect();
                out.push((slot, super::params::TINT_OFFSET, bytes));
            }
            if let Some(scale) = emissive_scale {
                let base = emissive(slot);
                let rgb: Vec<u8> = (0..3).flat_map(|i| (base[i] * scale[i]).to_le_bytes()).collect();
                out.push((slot, super::emissive::EMISSIVE_OFFSET, rgb));
            }
        }
        out
    }

    /// Slots with at least one write.
    pub fn animated_slots(&self) -> usize {
        self.slots.iter().flatten().filter(|s| !s.writes.is_empty()).count()
    }

    /// Census lines: the slots' drivers and targets, and the unused drivers by parameter.
    pub fn census(&self, slots: &[MaterialSlot]) -> Vec<String> {
        let mut lines = Vec::new();
        let mut unused: BTreeMap<(String, String), usize> = BTreeMap::new();
        for (i, s) in self.slots.iter().enumerate() {
            let Some(s) = s else { continue };
            let path = slots.get(i).map_or("?", |s| s.path.as_str());
            for (d, t) in &s.writes {
                lines.push(format!("animated slot {i} {path}: {} drives {:?} ({})", d.parameter, t, d.source.label()));
            }
            for (p, why) in &s.unused {
                *unused.entry((p.clone(), why.clone())).or_default() += 1;
            }
        }
        for ((p, why), n) in unused {
            lines.push(format!("animated not drawn: {p} on {n} slots: {why}"));
        }
        lines.push(format!(
            "animated plan: {} slots with drivers, {} with a uniform write",
            self.slots.iter().flatten().count(),
            self.animated_slots()
        ));
        lines
    }

    /// One line per view: each driven value at time `t`.
    pub fn view_line(&self, t: f64, slots: &[MaterialSlot]) -> String {
        let mut seen: BTreeMap<String, String> = BTreeMap::new();
        for (i, s) in self.slots.iter().enumerate() {
            let Some(s) = s else { continue };
            let path = slots.get(i).map_or("?", |s| s.path.as_str());
            let leaf = path.rsplit('.').next().unwrap_or(path);
            for (d, _) in &s.writes {
                let value = match d.value(t) {
                    Some(v) if d.vector => format!("[{:.3}, {:.3}, {:.3}]", v[0], v[1], v[2]),
                    Some(v) => format!("{:.3}", v[0]),
                    None => "not playing".into(),
                };
                seen.insert(format!("{leaf}.{}", d.parameter), format!("{value} at input {:.4}", d.clock.input(t)));
            }
        }
        let items: Vec<String> = seen.iter().map(|(k, v)| format!("{k}={v}")).collect();
        format!("t {t:.4} s: [{}]", items.join(", "))
    }
}

/// The renderer's side: the plan and each slot's material uniform buffer (aligned with the plan's slots).
#[derive(Default)]
pub struct AnimatedGpu {
    pub plan: PlanAnimated,
    buffers: Vec<wgpu::Buffer>,
    /// Writes issued by the last frame.
    pub last_writes: usize,
}

impl AnimatedGpu {
    pub fn new(plan: PlanAnimated, buffers: Vec<wgpu::Buffer>) -> AnimatedGpu {
        AnimatedGpu { plan, buffers, last_writes: 0 }
    }

    /// Writes the driven values at time `t` into the slots' uniforms; `emissive(slot)` gives a slot's uploaded
    /// emissive `vec4`s. A slot with no buffer (none uploaded) is skipped.
    pub fn write(&mut self, queue: &wgpu::Queue, t: f64, emissive: &dyn Fn(usize) -> [f32; 8]) {
        self.last_writes = 0;
        for (slot, offset, bytes) in self.plan.writes_at(t, emissive) {
            if let Some(buffer) = self.buffers.get(slot) {
                queue.write_buffer(buffer, offset as u64, &bytes);
                self.last_writes += 1;
            }
        }
    }
}

/// The emissive target of a driven parameter, from the slot's emissive source (lane V1-EMISSIVE's names).
fn emissive_target(
    source: Option<&super::emissive::EmissiveSource>,
    folded: &str,
    vector: bool,
    info: Option<&super::MaterialInfo>,
    chain: Option<&super::params::ChainParams>,
) -> Option<Target> {
    use super::emissive::{EMISSIVE_COLOURS, EMISSIVE_SCALARS, EmissiveSource};
    match source? {
        EmissiveSource::Vector(name, c) if vector && name.eq_ignore_ascii_case(folded) => Some(Target::EmissiveRatio { at: *c, scalar: false }),
        EmissiveSource::Texture { .. } if vector && EMISSIVE_COLOURS.contains(&folded) => {
            chain?.vector(folded).map(|v| Target::EmissiveRatio { at: [v[0], v[1], v[2]], scalar: false })
        }
        EmissiveSource::Texture { .. } if !vector && EMISSIVE_SCALARS.contains(&folded) => {
            info?.scalar(folded).map(|v| Target::EmissiveRatio { at: [v; 3], scalar: true })
        }
        _ => None,
    }
}

fn unused_reason(folded: &str, slot: &MaterialSlot) -> String {
    if SKY_PARAMETERS.iter().any(|(n, _)| *n == folded) && slot.sky.is_none() {
        "a sky parameter on a slot the host does not draw as the dome".into()
    } else {
        "no host uniform field reads this parameter (its graph is stripped and no lane maps the name)".into()
    }
}

#[cfg(test)]
mod tests;
