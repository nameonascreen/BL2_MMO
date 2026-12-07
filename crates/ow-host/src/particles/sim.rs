//! Owner: lane V4-PSYSSIM (BL2_MMO fork, visual parity plan). The CPU simulation of sprite emitters at LOD 0: each
//! emitter's LOD 0 compiled once into an [`EmitterProgram`] (the modules this lane implements, in the template's
//! order; every other module counted and skipped, never guessed), and a [`ParticleWorld`] of spawned systems stepped
//! by a caller's clock with a seeded random stream, so the same steps give the same particles.
//!
//! AI-assisted (Claude Code). Written from the particle model of lane V4-PSYSREAD (`ow_assets::particles`) and from
//! UE3's public particle behaviour as this lane understands it; no listing, decompiler output or third-party code was
//! used. **Every rule here is UNVERIFIED against the running game** (no bl-sdk live read and no REA were available:
//! neither is installed here). Decision: `docs/decisions/2026-12/*-particle-simulation-and-sprites*`.
//!
//! **One step** ([`EmitterInstance::step`], public UE3 order): kill particles whose relative time reached 1; reset
//! each particle's velocity, size, rotation rate and colour to their base values and advance its relative time by
//! `dt / lifetime`; run every update module in order; move each particle by its velocity and turn it by its rotation
//! rate; then spawn (rate and bursts), running every spawn module in order, each new particle moved on by the part of
//! the step it has already lived.
//!
//! **Emitter clock**: `EmitterDelay` (once with `bDelayFirstLoopOnly`), then `EmitterDuration` seconds (a random
//! duration between `EmitterDurationLow` and it with `bEmitterDurationUseRange`), repeated `EmitterLoops` times (0:
//! for ever). The spawn rate is the spawn module's `Rate x RateScale` at the emitter time; bursts are the spawn
//! module's `BurstList` (a burst fires once a loop when the emitter time passes `Time x duration`; `CountLow >= 0`
//! draws a count between it and `Count`). BL2's `ParticleModuleRequired` keeps a `BurstList` too: with
//! `ConvertedModules` set (every Sanctuary emitter) it is read as the pre-conversion copy and not fired, the spawn
//! module's list winning (counted; UNVERIFIED which list BL2's runtime fires).
//!
//! **Spaces**: with `bUseLocalSpace` particles live in the component's space and are drawn through its transform;
//! otherwise they spawn at the component's world location with module offsets turned by its transform.
//!
//! **Modules implemented** ([`IMPLEMENTED`]): Lifetime, Size, Velocity, Color, ColorOverLife, ColorScaleOverLife,
//! Rotation, RotationRate, RotationRateMultiplyLife, SizeMultiplyLife, SizeScale, SizeScaleByTime, Acceleration,
//! AccelerationOverLifetime, VelocityOverLifetime, Location, LocationPrimitiveSphere, LocationPrimitiveCylinder,
//! SubUV, KillHeight, OrientationAxisLock (read into the program for the renderer), and VelocityInheritParent and
//! SourceMovement, which add the owner's velocity or movement: zero for the placed, static emitters this lane spawns
//! (counted as implemented-for-a-static-owner).

use std::collections::BTreeMap;
use std::sync::Arc;

use ow_assets::particles::{EmitterDef, LodDef, ModuleDef, ParticleSystemDef, RawDistribution, Value, distribution};
use ow_assets::placement::Affine;

/// Module classes this lane simulates (the `ParticleModule` prefix left off).
pub const IMPLEMENTED: &[&str] = &[
    "Required",
    "Spawn",
    "Lifetime",
    "Size",
    "Velocity",
    "Color",
    "ColorOverLife",
    "ColorScaleOverLife",
    "Rotation",
    "RotationRate",
    "RotationRateMultiplyLife",
    "SizeMultiplyLife",
    "SizeScale",
    "SizeScaleByTime",
    "Acceleration",
    "AccelerationOverLifetime",
    "VelocityOverLifetime",
    "Location",
    "LocationPrimitiveSphere",
    "LocationPrimitiveCylinder",
    "SubUV",
    "KillHeight",
    "OrientationAxisLock",
    "VelocityInheritParent",
    "SourceMovement",
];

/// Particles one emitter may hold; a spawn past it is dropped and counted (a host limit, not the game's).
pub const MAX_PARTICLES: usize = 4000;

/// A distribution with a value (one whose table and object both give nothing is not kept).
#[derive(Debug, Clone, PartialEq)]
pub struct Dist(pub RawDistribution);

impl Dist {
    fn of(m: &ModuleDef, name: &str) -> Option<Dist> {
        let d = m.distribution(name)?;
        (d.source() != distribution::Source::Nothing).then(|| Dist(d.clone()))
    }
    /// The value at `t` with three random fractions from `rng`.
    pub fn eval(&self, t: f32, rng: &mut Rng) -> [f32; 3] {
        let r = [rng.next(), rng.next(), rng.next()];
        self.0.eval(t, r).unwrap_or([0.0; 3])
    }
    pub fn eval1(&self, t: f32, rng: &mut Rng) -> f32 {
        self.eval(t, rng)[0]
    }
    /// A value with no random part (curves over life evaluated each step); a random kind takes its midpoint.
    pub fn fixed(&self, t: f32) -> [f32; 3] {
        self.0.eval(t, [0.5; 3]).unwrap_or([0.0; 3])
    }
}

/// A deterministic random stream (`ow_assets::particles::distribution::seeded_random`, the host's own).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rng {
    pub seed: u32,
    pub counter: u32,
}

impl Rng {
    pub fn new(seed: u32) -> Rng {
        Rng { seed, counter: 0 }
    }
    pub fn next(&mut self) -> f32 {
        self.counter = self.counter.wrapping_add(1);
        distribution::seeded_random(self.seed, self.counter)
    }
}

/// How a sprite faces (`ScreenAlignment`, then an `OrientationAxisLock` module).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Facing {
    /// `PSA_Square` (the default): camera-facing, the size's X both ways.
    Square,
    /// `PSA_Rectangle`: camera-facing, X across and Y up.
    Rectangle,
    /// `PSA_Velocity`: Y along the screen-projected velocity, X across.
    Velocity,
    /// An axis lock: the sprite's plane faces the component axis (0 X, 1 Y, 2 Z), negated when the flag says so.
    Axis { axis: usize, negative: bool },
}

/// `InterpolationMethod`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubUvMethod {
    None,
    Linear,
    LinearBlend,
    Random,
    RandomBlend,
}

/// `SortMode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortMode {
    None,
    /// `PSORTMODE_ViewProjDepth` and `PSORTMODE_DistanceToView`: farthest first.
    BackToFront,
    OldestFirst,
    NewestFirst,
}

/// One burst.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Burst {
    pub count: i32,
    pub count_low: i32,
    /// A fraction of the emitter's duration.
    pub time: f32,
}

/// One implemented module, with its values.
#[derive(Debug, Clone, PartialEq)]
pub enum Module {
    Lifetime(Dist),
    Size(Dist),
    Velocity { start: Option<Dist>, radial: Option<Dist>, world: bool, owner_scale: bool },
    Color { colour: Option<Dist>, alpha: Option<Dist>, clamp: bool },
    ColorOverLife { colour: Option<Dist>, alpha: Option<Dist>, clamp: bool },
    ColorScaleOverLife { colour: Option<Dist>, alpha: Option<Dist>, emitter_time: bool },
    Rotation(Dist),
    RotationRate(Dist),
    RotationRateMultiplyLife(Dist),
    SizeMultiplyLife { by: Dist, axes: [bool; 3] },
    SizeScale { by: Dist, axes: [bool; 3] },
    SizeScaleByTime { by: Dist, axes: [bool; 3] },
    Acceleration { by: Dist, world: bool },
    AccelerationOverLifetime { by: Dist, world: bool },
    VelocityOverLifetime { by: Dist, absolute: bool, world: bool },
    Location(Dist),
    Sphere { start: Option<Dist>, radius: Option<Dist>, velocity: bool, velocity_scale: Option<Dist>, surface: bool, signs: [[bool; 2]; 3] },
    Cylinder {
        start: Option<Dist>,
        radius: Option<Dist>,
        height: Option<Dist>,
        axis: usize,
        velocity: bool,
        radial_velocity: bool,
        velocity_scale: Option<Dist>,
        surface: bool,
        signs: [[bool; 2]; 3],
    },
    SubUv(Dist),
    KillHeight { height: f32, floor: bool, absolute: bool },
    /// VelocityInheritParent / SourceMovement: the owner's motion, zero for a static owner.
    StaticOwner,
    /// Lane V4-PSYSTYPES hook: a type-specific module (mesh rotation; `types::TypedModule`).
    Typed(super::types::TypedModule),
}

/// One emitter's LOD 0, compiled.
#[derive(Debug, Clone, PartialEq)]
pub struct EmitterProgram {
    pub name: String,
    pub material: Option<String>,
    pub duration: f32,
    pub duration_low: Option<f32>,
    pub recalc_duration: bool,
    pub loops: i32,
    pub delay: f32,
    pub delay_low: Option<f32>,
    pub delay_first_loop_only: bool,
    pub kill_on_completed: bool,
    pub rate: Option<Dist>,
    pub rate_scale: Option<Dist>,
    pub bursts: Vec<Burst>,
    pub local_space: bool,
    pub facing: Facing,
    pub sub_images: [u32; 2],
    pub sub_uv: SubUvMethod,
    pub random_image_time: f32,
    pub sort: SortMode,
    pub max_draw: Option<u32>,
    pub modules: Vec<Module>,
    /// Lane V4-PSYSTYPES hook: mesh, beam or trail type data (`types::TypeData`; default: a sprite emitter).
    pub types: super::types::TypeData,
}

/// Why an emitter is not simulated.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Skip {
    CookedOut,
    NoLod,
    LodDisabled,
    /// A type-data module not simulated, with why (lane V4-PSYSTYPES: `types::compile`).
    TypeData(String),
    NoRequired,
    NoSpawn,
}

impl Skip {
    pub fn label(&self) -> String {
        match self {
            Skip::CookedOut => "cooked out".into(),
            Skip::NoLod => "no LOD level".into(),
            Skip::LodDisabled => "LOD 0 disabled".into(),
            Skip::TypeData(c) => format!("type data {c} (lane V4-PSYSTYPES)"),
            Skip::NoRequired => "no required module".into(),
            Skip::NoSpawn => "no spawn module".into(),
        }
    }
}

/// What compiling counted: module classes implemented and skipped, disabled modules, burst lists.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CompileCensus {
    pub implemented: BTreeMap<String, usize>,
    pub skipped: BTreeMap<String, usize>,
    pub disabled: usize,
    /// Emitters with a `ParticleModuleRequired.BurstList` not fired because the spawn module's list wins.
    pub required_bursts_superseded: usize,
    /// Emitters whose bursts come from the required module (no `ConvertedModules`).
    pub required_bursts_used: usize,
    /// Implemented module properties whose distribution gave no value, by `Class.Property`.
    pub empty_distributions: BTreeMap<String, usize>,
}

impl CompileCensus {
    pub fn add(&mut self, other: &CompileCensus) {
        for (k, v) in &other.implemented {
            *self.implemented.entry(k.clone()).or_default() += v;
        }
        for (k, v) in &other.skipped {
            *self.skipped.entry(k.clone()).or_default() += v;
        }
        for (k, v) in &other.empty_distributions {
            *self.empty_distributions.entry(k.clone()).or_default() += v;
        }
        self.disabled += other.disabled;
        self.required_bursts_superseded += other.required_bursts_superseded;
        self.required_bursts_used += other.required_bursts_used;
    }
}

fn enabled(m: &ModuleDef) -> bool {
    m.fields.bool("bEnabled").unwrap_or(true)
}

fn flag(m: &ModuleDef, name: &str, default: bool) -> bool {
    m.fields.bool(name).unwrap_or(default)
}

fn bursts(m: &ModuleDef) -> Vec<Burst> {
    let Some(Value::Array(items)) = m.fields.get("BurstList") else { return Vec::new() };
    items
        .iter()
        .filter_map(Value::as_fields)
        .map(|f| Burst {
            count: f.i32("Count").unwrap_or(0),
            count_low: f.i32("CountLow").unwrap_or(-1),
            time: f.f32("Time").unwrap_or(0.0),
        })
        .filter(|b| b.count > 0 || b.count_low > 0)
        .collect()
}

/// `Positive_X .. Negative_Z` as `[[positive, negative]; 3]` (absent: true, the class defaults as UE3 ships them;
/// UNVERIFIED for BL2's defaults).
fn signs(m: &ModuleDef) -> [[bool; 2]; 3] {
    ["X", "Y", "Z"].map(|a| [flag(m, &format!("Positive_{a}"), true), flag(m, &format!("Negative_{a}"), true)])
}

fn axes(m: &ModuleDef, names: [&str; 3], default: bool) -> [bool; 3] {
    names.map(|n| flag(m, n, default))
}

impl EmitterProgram {
    /// Compiles emitter `e`'s LOD 0, counting into `census`.
    pub fn compile(e: &EmitterDef, census: &mut CompileCensus) -> Result<EmitterProgram, Skip> {
        if e.cooked_out {
            return Err(Skip::CookedOut);
        }
        let lod: &LodDef = e.lods.first().ok_or(Skip::NoLod)?;
        if !lod.enabled {
            return Err(Skip::LodDisabled);
        }
        // Lane V4-PSYSTYPES hook: mesh, beam and trail type data compiled (`types::compile`), or skipped with why.
        let types = super::types::compile(lod, census)?;
        let req = lod.required.as_ref().ok_or(Skip::NoRequired)?;
        let spawn = lod.spawn.as_ref().ok_or(Skip::NoSpawn)?;
        let f = &req.fields;
        let text = |n: &str| f.text(n).unwrap_or("");
        let facing = match text("ScreenAlignment") {
            "PSA_Rectangle" => Facing::Rectangle,
            "PSA_Velocity" => Facing::Velocity,
            _ => Facing::Square,
        };
        let sub_uv = match text("InterpolationMethod") {
            "PSUVIM_Linear" => SubUvMethod::Linear,
            "PSUVIM_Linear_Blend" => SubUvMethod::LinearBlend,
            "PSUVIM_Random" => SubUvMethod::Random,
            "PSUVIM_Random_Blend" => SubUvMethod::RandomBlend,
            _ => SubUvMethod::None,
        };
        let sort = match text("SortMode") {
            "PSORTMODE_ViewProjDepth" | "PSORTMODE_DistanceToView" => SortMode::BackToFront,
            "PSORTMODE_Age_OldestFirst" => SortMode::OldestFirst,
            "PSORTMODE_Age_NewestFirst" => SortMode::NewestFirst,
            _ => SortMode::None,
        };
        let converted = e.fields.bool("ConvertedModules").unwrap_or(false);
        let required_bursts = bursts(req);
        let spawn_bursts = if flag(spawn, "bProcessBurstList", true) { bursts(spawn) } else { Vec::new() };
        let burst_list = if converted {
            if !required_bursts.is_empty() {
                census.required_bursts_superseded += 1;
            }
            spawn_bursts
        } else {
            if !required_bursts.is_empty() {
                census.required_bursts_used += 1;
            }
            [required_bursts, spawn_bursts].concat()
        };
        let mut p = EmitterProgram {
            name: e.name.clone(),
            material: f.object("Material").map(|o| o.path.clone()),
            duration: f.f32("EmitterDuration").unwrap_or(1.0).max(0.0),
            duration_low: flag(req, "bEmitterDurationUseRange", false).then(|| f.f32("EmitterDurationLow").unwrap_or(0.0)),
            recalc_duration: flag(req, "bDurationRecalcEachLoop", false),
            loops: f.i32("EmitterLoops").unwrap_or(0),
            delay: f.f32("EmitterDelay").unwrap_or(0.0).max(0.0),
            delay_low: flag(req, "bEmitterDelayUseRange", false).then(|| f.f32("EmitterDelayLow").unwrap_or(0.0)),
            delay_first_loop_only: flag(req, "bDelayFirstLoopOnly", false),
            kill_on_completed: flag(req, "bKillOnCompleted", false),
            rate: if flag(spawn, "bProcessSpawnRate", true) { Dist::of(spawn, "Rate") } else { None },
            rate_scale: Dist::of(spawn, "RateScale"),
            bursts: burst_list,
            local_space: flag(req, "bUseLocalSpace", false),
            facing,
            sub_images: [
                f.i32("SubImages_Horizontal").unwrap_or(1).max(1) as u32,
                f.i32("SubImages_Vertical").unwrap_or(1).max(1) as u32,
            ],
            sub_uv,
            random_image_time: f.f32("RandomImageTime").unwrap_or(1.0),
            sort,
            max_draw: flag(req, "bUseMaxDrawCount", false).then(|| f.i32("MaxDrawCount").unwrap_or(500).max(0) as u32),
            modules: Vec::new(),
            types,
        };
        *census.implemented.entry("Required".into()).or_default() += 1;
        *census.implemented.entry("Spawn".into()).or_default() += 1;
        for m in &lod.modules {
            if !enabled(m) {
                census.disabled += 1;
                continue;
            }
            let class = m.short_class().to_string();
            match compile_module(m, &mut p, census) {
                Some(Some(module)) => {
                    p.modules.push(module);
                    *census.implemented.entry(class).or_default() += 1;
                }
                Some(None) => *census.implemented.entry(class).or_default() += 1,
                None => *census.skipped.entry(class).or_default() += 1,
            }
        }
        super::types::finish(&mut p); // Lane V4-PSYSTYPES hook
        Ok(p)
    }
}

/// `Some(Some(m))`: simulated; `Some(None)`: implemented with nothing to run (read into the program); `None`: skipped.
fn compile_module(m: &ModuleDef, p: &mut EmitterProgram, census: &mut CompileCensus) -> Option<Option<Module>> {
    let class = m.short_class().to_string();
    let mut need = |name: &str| -> Option<Dist> {
        let d = Dist::of(m, name);
        if d.is_none() {
            *census.empty_distributions.entry(format!("{class}.{name}")).or_default() += 1;
        }
        d
    };
    let module = match m.short_class() {
        "Lifetime" => Module::Lifetime(need("Lifetime")?),
        "Size" => Module::Size(need("StartSize")?),
        "Velocity" => Module::Velocity {
            start: Dist::of(m, "StartVelocity"),
            radial: Dist::of(m, "StartVelocityRadial"),
            world: flag(m, "bInWorldSpace", false),
            owner_scale: flag(m, "bApplyOwnerScale", false),
        },
        "Color" => Module::Color { colour: Dist::of(m, "StartColor"), alpha: Dist::of(m, "StartAlpha"), clamp: flag(m, "bClampAlpha", true) },
        "ColorOverLife" => Module::ColorOverLife {
            colour: Dist::of(m, "ColorOverLife"),
            alpha: Dist::of(m, "AlphaOverLife"),
            clamp: flag(m, "bClampAlpha", true),
        },
        "ColorScaleOverLife" => Module::ColorScaleOverLife {
            colour: Dist::of(m, "ColorScaleOverLife"),
            alpha: Dist::of(m, "AlphaScaleOverLife"),
            emitter_time: flag(m, "bEmitterTime", false),
        },
        "Rotation" => Module::Rotation(need("StartRotation")?),
        "RotationRate" => Module::RotationRate(need("StartRotationRate")?),
        "RotationRateMultiplyLife" => Module::RotationRateMultiplyLife(need("LifeMultiplier")?),
        "SizeMultiplyLife" => Module::SizeMultiplyLife {
            by: need("LifeMultiplier")?,
            axes: axes(m, ["MultiplyX", "MultiplyY", "MultiplyZ"], true),
        },
        "SizeScale" => Module::SizeScale { by: need("SizeScale")?, axes: axes(m, ["EnableX", "EnableY", "EnableZ"], false) },
        "SizeScaleByTime" => Module::SizeScaleByTime {
            by: need("SizeScaleByTime")?,
            axes: axes(m, ["bEnableX", "bEnableY", "bEnableZ"], false),
        },
        "Acceleration" => Module::Acceleration { by: need("Acceleration")?, world: flag(m, "bAlwaysInWorldSpace", false) },
        "AccelerationOverLifetime" => {
            Module::AccelerationOverLifetime { by: need("AccelOverLife")?, world: flag(m, "bAlwaysInWorldSpace", false) }
        }
        "VelocityOverLifetime" => Module::VelocityOverLifetime {
            by: need("VelOverLife")?,
            absolute: flag(m, "bAbsolute", false),
            world: flag(m, "bInWorldSpace", false),
        },
        "Location" => Module::Location(need("StartLocation")?),
        "LocationPrimitiveSphere" => Module::Sphere {
            start: Dist::of(m, "StartLocation"),
            radius: Dist::of(m, "StartRadius"),
            velocity: flag(m, "Velocity", false),
            velocity_scale: Dist::of(m, "VelocityScale"),
            surface: flag(m, "SurfaceOnly", false),
            signs: signs(m),
        },
        "LocationPrimitiveCylinder" => Module::Cylinder {
            start: Dist::of(m, "StartLocation"),
            radius: Dist::of(m, "StartRadius"),
            height: Dist::of(m, "StartHeight"),
            axis: match m.fields.text("HeightAxis").unwrap_or("") {
                "PMLPC_HEIGHTAXIS_X" => 0,
                "PMLPC_HEIGHTAXIS_Y" => 1,
                _ => 2,
            },
            velocity: flag(m, "Velocity", false),
            radial_velocity: flag(m, "RadialVelocity", true),
            velocity_scale: Dist::of(m, "VelocityScale"),
            surface: flag(m, "SurfaceOnly", false),
            signs: signs(m),
        },
        "SubUV" => Module::SubUv(need("SubImageIndex")?),
        "KillHeight" => Module::KillHeight {
            height: m.distribution("Height").and_then(|d| d.eval(0.0, [0.5; 3])).map_or(0.0, |v| v[0]),
            floor: flag(m, "bFloor", false),
            absolute: flag(m, "bAbsolute", false),
        },
        "OrientationAxisLock" => {
            let (axis, negative) = match m.fields.text("LockAxisFlags").unwrap_or("") {
                "EPAL_X" => (0, false),
                "EPAL_Y" => (1, false),
                "EPAL_Z" => (2, false),
                "EPAL_NEGATIVE_X" => (0, true),
                "EPAL_NEGATIVE_Y" => (1, true),
                "EPAL_NEGATIVE_Z" => (2, true),
                // EPAL_NONE or a rotate-about-axis lock: no fixed plane (the rotate locks do not occur in the census).
                _ => return Some(None),
            };
            p.facing = Facing::Axis { axis, negative };
            return Some(None);
        }
        "VelocityInheritParent" | "SourceMovement" => Module::StaticOwner,
        // Lane V4-PSYSTYPES hook: mesh, beam and trail modules.
        _ => return super::types::compile_module(m, p),
    };
    Some(Some(module))
}

/// One particle. Positions in the emitter's space (the component's when local, else world), uu.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Particle {
    pub location: [f32; 3],
    pub velocity: [f32; 3],
    pub base_velocity: [f32; 3],
    pub size: [f32; 3],
    pub base_size: [f32; 3],
    /// Radians.
    pub rotation: f32,
    pub rotation_rate: f32,
    pub base_rotation_rate: f32,
    pub colour: [f32; 4],
    pub base_colour: [f32; 4],
    pub relative_time: f32,
    pub one_over_life: f32,
    /// Seconds lived.
    pub age: f32,
    pub acceleration: [f32; 3],
    /// The sub-UV image (fractional between two images for the blend modes).
    pub image: f32,
    /// Relative time of the last random image change.
    pub image_time: f32,
    /// Lane V4-PSYSTYPES hook: mesh rotation, beam seed, spawn id, trail (`types::ParticleTyped`).
    pub typed: super::types::ParticleTyped,
}

fn add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn scale(a: [f32; 3], s: f32) -> [f32; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn length(a: [f32; 3]) -> f32 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}
fn normalized(a: [f32; 3]) -> [f32; 3] {
    let l = length(a);
    if l > 1e-6 { scale(a, 1.0 / l) } else { [0.0; 3] }
}

/// A spawned system's placement: its world transform (scale, rotation, translation).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    pub affine: Affine,
}

impl Placement {
    pub fn origin(&self) -> [f32; 3] {
        self.affine.translation.map(|v| v as f32)
    }
    /// A direction through the rotation and scale.
    pub fn direction(&self, v: [f32; 3]) -> [f32; 3] {
        self.affine.direction(v.map(f64::from)).map(|x| x as f32)
    }
    /// A direction through the rotation only.
    pub fn rotate(&self, v: [f32; 3]) -> [f32; 3] {
        let s = self.scale();
        let d = self.affine.direction([
            f64::from(v[0]) / f64::from(if s[0] != 0.0 { s[0] } else { 1.0 }),
            f64::from(v[1]) / f64::from(if s[1] != 0.0 { s[1] } else { 1.0 }),
            f64::from(v[2]) / f64::from(if s[2] != 0.0 { s[2] } else { 1.0 }),
        ]);
        d.map(|x| x as f32)
    }
    /// A world direction into the component's space (rotation only).
    pub fn unrotate(&self, v: [f32; 3]) -> [f32; 3] {
        let rows = self.affine.rows;
        let s = self.scale();
        [0, 1, 2].map(|i| {
            let r = rows[i];
            let d = r[0] * f64::from(v[0]) + r[1] * f64::from(v[1]) + r[2] * f64::from(v[2]);
            (d / f64::from(if s[i] != 0.0 { s[i] } else { 1.0 })) as f32
        })
    }
    /// The length of each axis row: the per-axis scale.
    pub fn scale(&self) -> [f32; 3] {
        self.affine.rows.map(|r| (r[0] * r[0] + r[1] * r[1] + r[2] * r[2]).sqrt() as f32)
    }
    /// A point in the emitter's space to world.
    pub fn point(&self, p: [f32; 3]) -> [f32; 3] {
        self.affine.point(p.map(f64::from)).map(|x| x as f32)
    }
}

/// What a step counted.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StepCounts {
    pub spawned: usize,
    pub killed: usize,
    pub capped: usize,
}

/// One emitter's live state.
#[derive(Debug, Clone)]
pub struct EmitterInstance {
    pub program: Arc<EmitterProgram>,
    pub particles: Vec<Particle>,
    pub rng: Rng,
    /// Seconds since activation.
    pub seconds: f32,
    pub loop_index: i32,
    pub loop_start: f32,
    pub duration: f32,
    pub delay: f32,
    /// The emitter time in the current loop (seconds after the delay).
    pub emitter_time: f32,
    pub leftover: f32,
    pub fired: Vec<bool>,
    /// The loops are done: nothing more spawns.
    pub completed: bool,
    pub counts: StepCounts,
    /// Lane V4-PSYSTYPES hook: spawn ids and trail sources (`types::InstanceTyped`).
    pub typed: super::types::InstanceTyped,
}

impl EmitterInstance {
    pub fn new(program: Arc<EmitterProgram>, seed: u32) -> EmitterInstance {
        let mut rng = Rng::new(seed);
        let duration = pick_range(program.duration, program.duration_low, &mut rng);
        let delay = pick_range(program.delay, program.delay_low, &mut rng);
        let fired = vec![false; program.bursts.len()];
        EmitterInstance {
            program,
            particles: Vec::new(),
            rng,
            seconds: 0.0,
            loop_index: 0,
            loop_start: 0.0,
            duration,
            delay,
            emitter_time: -delay,
            leftover: 0.0,
            fired,
            completed: false,
            counts: StepCounts::default(),
            typed: Default::default(),
        }
    }

    /// Whether the emitter has finished: its loops are done and no particle is left.
    pub fn finished(&self) -> bool {
        self.completed && self.particles.is_empty()
    }

    fn advance_clock(&mut self, dt: f32) {
        self.seconds += dt;
        let p = Arc::clone(&self.program);
        if self.duration > 0.0 {
            while !self.completed && self.seconds - self.loop_start >= self.delay + self.duration {
                self.loop_start += self.delay + self.duration;
                self.loop_index += 1;
                self.fired.iter_mut().for_each(|f| *f = false);
                if p.loops > 0 && self.loop_index >= p.loops {
                    self.completed = true;
                }
                if p.recalc_duration {
                    self.duration = pick_range(p.duration, p.duration_low, &mut self.rng);
                }
                if p.delay_first_loop_only {
                    self.delay = 0.0;
                }
            }
        }
        self.emitter_time = self.seconds - self.loop_start - self.delay;
    }

    /// One step of `dt` seconds (module documentation), the system at `at`.
    pub fn step(&mut self, dt: f32, at: &Placement) {
        let program = Arc::clone(&self.program);
        let mut counts = StepCounts::default();
        // Kill.
        let before = self.particles.len();
        self.particles.retain(|q| q.relative_time < 1.0);
        counts.killed += before - self.particles.len();
        // Reset and age.
        for q in &mut self.particles {
            q.velocity = q.base_velocity;
            q.size = q.base_size;
            q.rotation_rate = q.base_rotation_rate;
            q.colour = q.base_colour;
            q.relative_time += q.one_over_life * dt;
            q.age += dt;
        }
        self.advance_clock(dt);
        let et = self.emitter_time.max(0.0);
        // Update modules.
        let mut kill = vec![false; self.particles.len()];
        for m in &program.modules {
            for (i, q) in self.particles.iter_mut().enumerate() {
                if update(m, q, dt, et, &program, at, &mut self.rng) {
                    kill[i] = true;
                }
            }
        }
        if kill.iter().any(|k| *k) {
            let mut i = 0;
            self.particles.retain(|_| {
                i += 1;
                !kill[i - 1]
            });
            counts.killed += kill.iter().filter(|k| **k).count();
        }
        // Sub-UV images (after the modules: the SubUV module wrote a linear index; random modes pick here).
        for q in &mut self.particles {
            random_image(q, &program, &mut self.rng);
        }
        // Move.
        for q in &mut self.particles {
            q.location = add(q.location, scale(q.velocity, dt));
            q.rotation += q.rotation_rate * dt;
        }
        // Spawn.
        if !self.completed && self.emitter_time >= 0.0 {
            let mut ages: Vec<f32> = Vec::new();
            let rate = program.rate.as_ref().map_or(0.0, |d| d.eval1(et, &mut self.rng))
                * program.rate_scale.as_ref().map_or(1.0, |d| d.eval1(et, &mut self.rng));
            if rate > 0.0 {
                let total = rate * dt + self.leftover;
                let n = total.floor().max(0.0) as usize;
                let old = self.leftover;
                self.leftover = total - n as f32;
                for k in 0..n {
                    let age = (dt - (k as f32 + 1.0 - old) / rate).clamp(0.0, dt);
                    ages.push(age);
                }
            }
            let fraction = if self.duration > 0.0 { self.emitter_time / self.duration } else { 0.0 };
            for (b, fired) in program.bursts.iter().zip(self.fired.iter_mut()) {
                if !*fired && fraction >= b.time {
                    *fired = true;
                    let count = if b.count_low >= 0 {
                        b.count_low + ((b.count - b.count_low) as f32 * self.rng.next()).round() as i32
                    } else {
                        b.count
                    };
                    ages.extend(std::iter::repeat_n(0.0, count.max(0) as usize));
                }
            }
            for age in ages {
                if self.particles.len() >= MAX_PARTICLES {
                    counts.capped += 1;
                    continue;
                }
                let mut q = spawn(&program, et, age, at, &mut self.rng);
                super::types::on_spawn(&program, &mut q, &mut self.typed, &mut self.rng); // Lane V4-PSYSTYPES hook
                self.particles.push(q);
                counts.spawned += 1;
            }
        }
        self.counts.spawned += counts.spawned;
        self.counts.killed += counts.killed;
        self.counts.capped += counts.capped;
    }
}

fn pick_range(high: f32, low: Option<f32>, rng: &mut Rng) -> f32 {
    match low {
        Some(low) => low + (high - low) * rng.next(),
        None => high,
    }
}

fn total_images(p: &EmitterProgram) -> u32 {
    p.sub_images[0] * p.sub_images[1]
}

fn random_image(q: &mut Particle, p: &EmitterProgram, rng: &mut Rng) {
    if !matches!(p.sub_uv, SubUvMethod::Random | SubUvMethod::RandomBlend) || total_images(p) <= 1 {
        return;
    }
    let due = p.random_image_time <= 0.0 || q.relative_time - q.image_time > p.random_image_time;
    if due {
        q.image = (rng.next() * total_images(p) as f32).floor().min(total_images(p) as f32 - 1.0);
        q.image_time = q.relative_time;
    }
}

/// A direction in the emitter's space for a module value in the component's space.
fn to_emitter(v: [f32; 3], p: &EmitterProgram, at: &Placement) -> [f32; 3] {
    if p.local_space { v } else { at.direction(v) }
}

/// One new particle (`pub(super)` for lane V4-PSYSTYPES's trail points).
pub(super) fn spawn(p: &EmitterProgram, et: f32, age: f32, at: &Placement, rng: &mut Rng) -> Particle {
    let mut q = Particle {
        location: if p.local_space { [0.0; 3] } else { at.origin() },
        colour: [1.0; 4],
        base_colour: [1.0; 4],
        ..Particle::default()
    };
    let origin = q.location;
    let mut life = 0.0f32;
    for m in &p.modules {
        match m {
            Module::Lifetime(d) => life += d.eval1(et, rng).max(0.0),
            Module::Size(d) => {
                let s = d.eval(et, rng);
                q.size = add(q.size, s);
                q.base_size = add(q.base_size, s);
            }
            Module::Velocity { start, radial, world, owner_scale } => {
                let mut v = start.as_ref().map_or([0.0; 3], |d| d.eval(et, rng));
                if !p.local_space && !world {
                    v = at.rotate(v);
                }
                if *owner_scale {
                    let s = at.scale();
                    v = [v[0] * s[0], v[1] * s[1], v[2] * s[2]];
                }
                let r = radial.as_ref().map_or(0.0, |d| d.eval1(et, rng));
                let from = normalized([q.location[0] - origin[0], q.location[1] - origin[1], q.location[2] - origin[2]]);
                v = add(v, scale(from, r));
                q.velocity = add(q.velocity, v);
                q.base_velocity = add(q.base_velocity, v);
            }
            Module::Color { colour, alpha, clamp } => {
                let c = colour.as_ref().map_or([1.0; 3], |d| d.eval(et, rng));
                let mut a = alpha.as_ref().map_or(1.0, |d| d.eval1(et, rng));
                if *clamp {
                    a = a.clamp(0.0, 1.0);
                }
                q.colour = [c[0], c[1], c[2], a];
                q.base_colour = q.colour;
            }
            Module::Rotation(d) => q.rotation += d.eval1(et, rng) * std::f32::consts::TAU,
            Module::RotationRate(d) => {
                let r = d.eval1(et, rng) * std::f32::consts::TAU;
                q.rotation_rate += r;
                q.base_rotation_rate += r;
            }
            Module::Acceleration { by, world } => {
                let mut a = by.eval(et, rng);
                if *world && p.local_space {
                    a = at.unrotate(a);
                }
                q.acceleration = add(q.acceleration, a);
            }
            Module::Location(d) => {
                let l = d.eval(et, rng);
                q.location = add(q.location, to_emitter(l, p, at));
            }
            Module::Sphere { start, radius, velocity, velocity_scale, surface, signs } => {
                let s = start.as_ref().map_or([0.0; 3], |d| d.eval(et, rng));
                let r = radius.as_ref().map_or(0.0, |d| d.eval1(et, rng));
                let dir = in_ball(rng, signs, [true; 3], *surface);
                q.location = add(q.location, to_emitter(add(s, scale(dir, r)), p, at));
                if *velocity {
                    let vs = velocity_scale.as_ref().map_or(1.0, |d| d.eval1(et, rng));
                    let v = to_emitter(scale(dir, r * vs), p, at);
                    q.velocity = add(q.velocity, v);
                    q.base_velocity = add(q.base_velocity, v);
                }
            }
            Module::Cylinder { start, radius, height, axis, velocity, radial_velocity, velocity_scale, surface, signs } => {
                let s = start.as_ref().map_or([0.0; 3], |d| d.eval(et, rng));
                let r = radius.as_ref().map_or(0.0, |d| d.eval1(et, rng));
                let h = height.as_ref().map_or(0.0, |d| d.eval1(et, rng));
                let mut mask = [true; 3];
                mask[*axis] = false;
                let mut off = scale(in_ball(rng, signs, mask, *surface), r);
                let [pos, neg] = signs[*axis];
                let u = rng.next() - 0.5;
                off[*axis] = match (pos, neg) {
                    (true, true) => u * h,
                    (true, false) => u.abs() * h,
                    (false, true) => -u.abs() * h,
                    (false, false) => 0.0,
                };
                q.location = add(q.location, to_emitter(add(s, off), p, at));
                if *velocity {
                    let vs = velocity_scale.as_ref().map_or(1.0, |d| d.eval1(et, rng));
                    let mut dir = off;
                    if *radial_velocity {
                        dir[*axis] = 0.0;
                    }
                    let v = to_emitter(scale(dir, vs), p, at);
                    q.velocity = add(q.velocity, v);
                    q.base_velocity = add(q.base_velocity, v);
                }
            }
            Module::SubUv(d) => q.image = d.fixed(0.0)[0],
            // Over-life modules set their value at relative time 0 at spawn as on each update.
            Module::ColorOverLife { .. }
            | Module::ColorScaleOverLife { .. }
            | Module::SizeMultiplyLife { .. }
            | Module::SizeScale { .. }
            | Module::RotationRateMultiplyLife(_)
            | Module::SizeScaleByTime { .. } => {
                let _ = update(m, &mut q, 0.0, et, p, at, rng);
            }
            Module::Typed(t) => super::types::spawn_module(t, &mut q, et, rng), // Lane V4-PSYSTYPES hook
            Module::AccelerationOverLifetime { .. }
            | Module::VelocityOverLifetime { .. }
            | Module::KillHeight { .. }
            | Module::StaticOwner => {}
        }
    }
    q.one_over_life = if life > 0.0 { 1.0 / life } else { 0.0 };
    random_image(&mut q, p, rng);
    // Lived `age` seconds of this step already.
    q.relative_time = age * q.one_over_life;
    q.age = age;
    q.velocity = add(q.velocity, scale(q.acceleration, age));
    q.base_velocity = add(q.base_velocity, scale(q.acceleration, age));
    q.location = add(q.location, scale(q.velocity, age));
    q.rotation += q.rotation_rate * age;
    q
}

/// A random point in the unit ball (on its surface with `surface`), axes whose `mask` is false left at 0, each axis'
/// sign limited by its `[positive, negative]` flags. Rejection sampling, at most 16 tries (then the last try,
/// clamped to the ball).
fn in_ball(rng: &mut Rng, signs: &[[bool; 2]; 3], mask: [bool; 3], surface: bool) -> [f32; 3] {
    let mut v = [0.0f32; 3];
    for _ in 0..16 {
        for k in 0..3 {
            let u = rng.next() * 2.0 - 1.0;
            v[k] = if !mask[k] {
                0.0
            } else {
                match signs[k] {
                    [true, true] => u,
                    [true, false] => u.abs(),
                    [false, true] => -u.abs(),
                    [false, false] => 0.0,
                }
            };
        }
        if length(v) <= 1.0 {
            break;
        }
    }
    if surface || length(v) > 1.0 { normalized(v) } else { v }
}

/// One update module on one particle; true kills it.
fn update(m: &Module, q: &mut Particle, dt: f32, et: f32, p: &EmitterProgram, at: &Placement, _rng: &mut Rng) -> bool {
    let t = q.relative_time.clamp(0.0, 1.0);
    match m {
        Module::ColorOverLife { colour, alpha, clamp } => {
            if let Some(c) = colour {
                let c = c.fixed(t);
                q.colour[0] = c[0];
                q.colour[1] = c[1];
                q.colour[2] = c[2];
            }
            if let Some(a) = alpha {
                let a = a.fixed(t)[0];
                q.colour[3] = if *clamp { a.clamp(0.0, 1.0) } else { a };
            }
        }
        Module::ColorScaleOverLife { colour, alpha, emitter_time } => {
            let at_t = if *emitter_time { et } else { t };
            if let Some(c) = colour {
                let c = c.fixed(at_t);
                q.colour[0] *= c[0];
                q.colour[1] *= c[1];
                q.colour[2] *= c[2];
            }
            if let Some(a) = alpha {
                q.colour[3] *= a.fixed(at_t)[0];
            }
        }
        Module::SizeMultiplyLife { by, axes } => {
            let s = by.fixed(t);
            for k in 0..3 {
                if axes[k] {
                    q.size[k] *= s[k];
                }
            }
        }
        Module::SizeScale { by, axes } => {
            let s = by.fixed(t);
            for k in 0..3 {
                if axes[k] {
                    q.size[k] = q.base_size[k] * s[k];
                }
            }
        }
        Module::SizeScaleByTime { by, axes } => {
            let s = by.fixed(q.age);
            for k in 0..3 {
                if axes[k] {
                    q.size[k] *= s[k];
                }
            }
        }
        Module::RotationRateMultiplyLife(by) => q.rotation_rate *= by.fixed(t)[0],
        Module::Acceleration { .. } => {
            let a = scale(q.acceleration, dt);
            q.velocity = add(q.velocity, a);
            q.base_velocity = add(q.base_velocity, a);
        }
        Module::AccelerationOverLifetime { by, world } => {
            let mut a = by.fixed(t);
            if *world && p.local_space {
                a = at.unrotate(a);
            } else if !*world && !p.local_space {
                a = at.rotate(a);
            }
            let a = scale(a, dt);
            q.velocity = add(q.velocity, a);
            q.base_velocity = add(q.base_velocity, a);
        }
        Module::VelocityOverLifetime { by, absolute, world } => {
            let v = by.fixed(t);
            if *absolute {
                q.velocity = if !*world && !p.local_space { at.rotate(v) } else { v };
            } else {
                q.velocity = [q.velocity[0] * v[0], q.velocity[1] * v[1], q.velocity[2] * v[2]];
            }
        }
        Module::SubUv(d) => {
            if matches!(p.sub_uv, SubUvMethod::Linear | SubUvMethod::LinearBlend) {
                q.image = d.fixed(t)[0];
            }
        }
        Module::KillHeight { height, floor, absolute } => {
            let world = if p.local_space { at.point(q.location) } else { q.location };
            let h = if *absolute { *height } else { height + at.origin()[2] };
            return if *floor { world[2] < h } else { world[2] > h };
        }
        Module::Typed(t) => super::types::update_module(t, q, dt), // Lane V4-PSYSTYPES hook
        _ => {}
    }
    false
}

/// One spawned system.
#[derive(Debug, Clone)]
pub struct SystemInstance {
    pub template: String,
    pub at: Placement,
    pub emitters: Vec<EmitterInstance>,
    /// `MaxDrawDistance` (0: none).
    pub max_draw_distance: f32,
    /// A label for the census (the placed actor's path, say).
    pub label: String,
}

/// A compiled template: one program per simulated emitter (in emitter order), and the skipped emitters with why.
#[derive(Debug, Clone, Default)]
pub struct CompiledSystem {
    pub path: String,
    pub programs: Vec<Arc<EmitterProgram>>,
    pub skipped: Vec<(String, Skip)>,
    pub census: CompileCensus,
    pub max_draw_distance: f32,
}

impl CompiledSystem {
    pub fn compile(def: &ParticleSystemDef) -> CompiledSystem {
        let mut out = CompiledSystem {
            path: def.path.clone(),
            max_draw_distance: def.fields.f32("MaxDrawDistance").unwrap_or(0.0),
            ..CompiledSystem::default()
        };
        for e in &def.emitters {
            match EmitterProgram::compile(e, &mut out.census) {
                Ok(p) => out.programs.push(Arc::new(p)),
                Err(why) => out.skipped.push((e.name.clone(), why)),
            }
        }
        out
    }
}

/// Every spawned system, stepped together. The entry point for the lanes after this one is [`ParticleWorld::spawn`]
/// (a template and a world transform; combat effects, map effects).
#[derive(Debug, Default)]
pub struct ParticleWorld {
    pub systems: Vec<SystemInstance>,
    /// Compiled templates by path.
    pub compiled: BTreeMap<String, Arc<CompiledSystem>>,
    /// The seed every system's stream derives from.
    pub seed: u32,
}

impl ParticleWorld {
    pub fn new(seed: u32) -> ParticleWorld {
        ParticleWorld { seed, ..ParticleWorld::default() }
    }

    /// Compiles `def` once (by path) and returns it.
    pub fn compile(&mut self, def: &ParticleSystemDef) -> Arc<CompiledSystem> {
        Arc::clone(self.compiled.entry(def.path.clone()).or_insert_with(|| Arc::new(CompiledSystem::compile(def))))
    }

    /// Spawns template `def` at `affine` (the component's world transform) and returns its index. Each emitter's
    /// random stream is seeded from the world's seed, the system's index and the emitter's.
    pub fn spawn(&mut self, def: &ParticleSystemDef, affine: Affine, label: &str) -> usize {
        let compiled = self.compile(def);
        self.spawn_compiled(&compiled, affine, label)
    }

    pub fn spawn_compiled(&mut self, compiled: &CompiledSystem, affine: Affine, label: &str) -> usize {
        let index = self.systems.len();
        let emitters = compiled
            .programs
            .iter()
            .enumerate()
            .map(|(k, p)| {
                let seed = self.seed ^ (index as u32).wrapping_mul(0x9E37_79B9) ^ (k as u32).wrapping_mul(0x85EB_CA6B);
                EmitterInstance::new(Arc::clone(p), seed)
            })
            .collect();
        self.systems.push(SystemInstance {
            template: compiled.path.clone(),
            at: Placement { affine },
            emitters,
            max_draw_distance: compiled.max_draw_distance,
            label: label.to_string(),
        });
        index
    }

    /// Steps every system by `dt` seconds.
    pub fn step(&mut self, dt: f32) {
        if dt <= 0.0 {
            return;
        }
        for s in &mut self.systems {
            let at = s.at;
            for e in &mut s.emitters {
                if !(e.finished() && e.program.kill_on_completed) {
                    e.step(dt, &at);
                }
            }
            // Lane V4-PSYSTYPES hook: trails fed by another emitter's particles lay their points; trails capped.
            super::types::after_system_step(s, dt, |e| e.emitter_time.max(0.0));
        }
    }

    /// Steps by `step` seconds until `seconds` have passed (a warm-up).
    pub fn warm_up(&mut self, seconds: f64, step: f64) {
        if step <= 0.0 {
            return;
        }
        let n = (seconds / step).round() as u64;
        for _ in 0..n {
            self.step(step as f32);
        }
    }

    /// Every system back to its spawn state (same seeds): a capture view starts from here.
    pub fn reset(&mut self) {
        let seed = self.seed;
        for (index, s) in self.systems.iter_mut().enumerate() {
            for (k, e) in s.emitters.iter_mut().enumerate() {
                let seed = seed ^ (index as u32).wrapping_mul(0x9E37_79B9) ^ (k as u32).wrapping_mul(0x85EB_CA6B);
                *e = EmitterInstance::new(Arc::clone(&e.program), seed);
            }
        }
    }

    /// Lane V4-MAPFX hook: stops system `index`'s emitters spawning (stock UE3's `DeactivateSystem` as understood,
    /// UNVERIFIED): its live particles finish their lives.
    pub fn deactivate(&mut self, index: usize) {
        if let Some(s) = self.systems.get_mut(index) {
            for e in &mut s.emitters {
                e.completed = true;
            }
        }
    }

    /// Lane V4-MAPFX hook: restarts system `index`'s emitters from their spawn state (same seeds), keeping the
    /// particles alive (stock UE3's `ActivateSystem` as understood, UNVERIFIED).
    pub fn activate(&mut self, index: usize) {
        let seed = self.seed;
        if let Some(s) = self.systems.get_mut(index) {
            for (k, e) in s.emitters.iter_mut().enumerate() {
                let seed = seed ^ (index as u32).wrapping_mul(0x9E37_79B9) ^ (k as u32).wrapping_mul(0x85EB_CA6B);
                let particles = std::mem::take(&mut e.particles);
                *e = EmitterInstance::new(Arc::clone(&e.program), seed);
                e.particles = particles;
            }
        }
    }

    pub fn alive(&self) -> usize {
        self.systems.iter().flat_map(|s| &s.emitters).map(|e| e.particles.len()).sum()
    }

    pub fn emitters(&self) -> usize {
        self.systems.iter().map(|s| s.emitters.len()).sum()
    }
}
