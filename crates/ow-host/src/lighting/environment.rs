//! Owner: lane V3-LIGHTENV (BL2_MMO fork, visual parity plan). Light environments for pawns: each pawn's
//! `DynamicLightEnvironmentComponent` settings read from its archetype, and a per-pawn light set built from lane
//! V3-DYNLIGHTS's census (`crate::lighting::dynamic`) at the pawn's bounds, which the skin shader draws in place of the
//! camera-chosen list.
//!
//! AI-assisted (Claude Code). Written from the packages as the repo's readers decode them and from UE3's public
//! description of its light environments (the UDK documentation of `DynamicLightEnvironmentComponent`: static lights
//! composited per object into a spherical-harmonic ambient term plus a synthesized directional light, visibility
//! from traces against the scene over samples in the object's bounds, updated over time); not from any listing or
//! shader dump of BL2. No bl-sdk live read and no REA decode were available to this lane (neither is installed
//! here). Decision: `docs/decisions/2026-12/2026-12-06-*-light-environments-*`.
//!
//! **What is read** ([`read_settings`]): the pawn mesh component's `LightEnvironment` reference, else the first
//! entry of the archetype's `Components` array whose class ends in `LightEnvironmentComponent`; its properties in
//! [`SETTING_NAMES`] as the store gives them (class defaults applied under the store's rules). A name the class does
//! not declare is listed as missing and a neutral host value stands in (named in [`EnvSettings::missing`]).
//!
//! **Per pawn, per update** ([`build`]; the public UE3 approach, UNVERIFIED for BL2):
//! - *Bounds*: the pawn mesh's bind-pose box through its placement, a sphere around it, times
//!   `LightingBoundsScale` (UE3 takes the primitive's own bounds, often from the physics asset: not read).
//! - *Gathered*: every light V3-DYNLIGHTS marks as reaching pawns (enabled, positive brightness and radius, the
//!   frame's tracks applied) whose sphere meets the bounds sphere. The camera plays no part.
//! - *Composited or direct*: a light is composited into the environment when it is a static-lighting light (UE3's
//!   rule, `LightRecord::rule_static_lighting`) whose BL2 flag `bAllowCompositingIntoDLE` is not false, when its
//!   channels name `CompositeDynamic`, or when the environment sets `bForceCompositeAllLights`. Any other gathered
//!   light is direct: drawn per pixel as V3-DYNLIGHTS did, unshadowed. A pawn with no light environment takes direct
//!   lights only (UE3 lights such a primitive with its dynamic lights alone).
//! - *Visibility* (composited lights only, when a collision world is given): `NumVolumeVisibilitySamples` points in
//!   the bounds (the centre, then the six half-radius axis points, then the eight half-radius diagonal points; at most
//!   [`MAX_SAMPLES`]), each traced from the light against the H4 collision brushes (`CollisionWorld::trace` with a
//!   1 uu cylinder, [`RAY`]: a shape of no size passes through the zero-thickness triangle brushes, found by a
//!   synthetic test; collision geometry, not render triangles, so a coarse test). The light's visibility is the
//!   unblocked fraction; with `bUseBooleanEnvironmentShadowing` true it is 1 when any sample is unblocked, else 0.
//!   Without a world every light counts as visible (said in the census).
//! - *Contribution*: luminance (0.3, 0.59, 0.11) of the light's colour times its attenuation (V3-DYNLIGHTS's radial
//!   and cone falloff) at the bounds point nearest the light, times visibility. `LightDesaturation` pulls each
//!   composited colour toward its luminance.
//! - *Kept*: with `bSynthesizeDirectionalLight` true, the [`KEPT`] composited lights of largest contribution are
//!   kept as point lights at their own positions, scaled by visibility (UE3 synthesizes one directional light from
//!   the composite; keeping the strongest few whole is the host's form of it).
//! - *Into the SH term*: with `bSynthesizeSHLight` true, every other composited light, as seen from the bounds
//!   centre (its attenuation there, times visibility), is added to a first-order spherical harmonic of irradiance:
//!   a light of intensity `I` from unit direction `d` adds `0.25 I` to the constant part and `0.5 I d` to the linear
//!   part, the standard order-1 projection of `max(n.d, 0)`; the shader draws `max(c + L.n, 0)`. With it false they
//!   are counted and not drawn.
//! - *AmbientGlow* (linear colour) is added to the SH result in the shader, unshadowed.
//! - The per-pawn list: the kept lights first, then the direct lights by contribution, up to
//!   `crate::lighting::dynamic::MAX_LIGHTS`; the rest counted as dropped by the cap. World geometry keeps
//!   V3-DYNLIGHTS's camera list.
//!
//! The sun (BL2's dominant directional light) and the sky light stay as the skin shader drew them: UE3 does not
//! composite a dominant light, and the sky's two hemispheres are the host's form of a sky light in the SH term.
//!
//! **Over time.** UE3 updates an environment every `MinTimeBetweenFullUpdates` seconds (`InvisibleUpdateTime` when
//! not seen) and interpolates between updates. Here, in play, an environment is rebuilt when that time has passed on
//! the renderer's clock, or when the pawn has moved a quarter of its bounds radius, and drawn as built, without
//! interpolation; `bDynamic` false builds it once. Captures rebuild every frame ([`EnvLayer::every_frame`]), so a
//! capture depends only on its fixed clock.
//!
//! Status: UNVERIFIED as the game's lighting ("the host drew this"). Movers (static meshes that move) keep the scene
//! shader's lighting: not done here.

use std::sync::Arc;

use ow_defs::DefStore;
use ow_object::heap::{ObjectSpace, Origin};
use ow_object::ids::ObjRef;
use ow_object::layout::PropKind;
use ow_object::value::Value;

use crate::lighting::dynamic::{DynamicLights, GpuLight, LightList, LightRecord, MAX_LIGHTS, radial_attenuation};
use crate::movement::collide::{CollisionWorld, Shape};
use crate::scene;

/// Composited lights kept whole as point lights (module documentation, "Kept").
pub const KEPT: usize = 3;
/// Most visibility samples per light.
pub const MAX_SAMPLES: usize = 15;
/// Bytes the environment adds to the skin shader's globals, after the run-time lights: four `vec4`s,
/// (SH constant rgb, active), (SH linear red xyz, glow r), (green xyz, glow g), (blue xyz, glow b).
pub const ENV_BYTES: usize = 64;
/// The class name suffix of a light environment component.
pub const ENV_CLASS_SUFFIX: &str = "LightEnvironmentComponent";

/// The light environment properties read and reported (module documentation).
pub const SETTING_NAMES: &[&str] = &[
    "bEnabled",
    "bCastShadows",
    "bDynamic",
    "bForceNonCompositeDynamicLights",
    "InvisibleUpdateTime",
    "MinTimeBetweenFullUpdates",
    "VelocityUpdateTimeScale",
    "ShadowInterpolationSpeed",
    "NumVolumeVisibilitySamples",
    "LightingBoundsScale",
    "LightDistance",
    "ShadowDistance",
    "bShadowFromEnvironment",
    "bUseBooleanEnvironmentShadowing",
    "bSynthesizeDirectionalLight",
    "bSynthesizeSHLight",
    "bForceCompositeAllLights",
    "bAffectedBySmallDynamicLights",
    "bTraceFromClosestBoundsPoint",
    "bIsCharacterLightEnvironment",
    "bCompositeShadowsFromDynamicLights",
    "bRequiresNonLatentUpdates",
    "AmbientGlow",
    "AmbientShadowColor",
    "AmbientShadowSourceDirection",
    "LightDesaturation",
    "ModShadowFadeoutTime",
    "ModShadowFadeoutExponent",
    "MaxModulatedShadowColor",
    "DominantShellShadowTransitionDistance",
    "LightShadowMode",
    "BoundsMethod",
    "MinShadowResolution",
    "MaxShadowResolution",
];

// ---------------------------------------------------------------------------------------------------- the settings

/// A pawn's light environment settings (module documentation, "What is read").
#[derive(Debug, Clone, PartialEq)]
pub struct EnvSettings {
    /// The component's path and class, and where it was found.
    pub component: String,
    pub class: String,
    pub found_by: String,
    /// Every declared name of [`SETTING_NAMES`] with its value as text, in that order.
    pub values: Vec<(String, String)>,
    /// The names the class does not declare (or whose value did not read).
    pub missing: Vec<String>,
    pub enabled: bool,
    pub dynamic: bool,
    pub cast_shadows: bool,
    pub min_time_between_full_updates: f32,
    pub invisible_update_time: f32,
    pub samples: usize,
    pub bounds_scale: f32,
    pub boolean_shadowing: bool,
    pub synthesize_directional: bool,
    pub synthesize_sh: bool,
    pub force_composite_all: bool,
    /// Linear colour.
    pub ambient_glow: [f32; 3],
    pub desaturation: f32,
}

impl Default for EnvSettings {
    /// The neutral host values that stand in for undeclared names (not game values).
    fn default() -> Self {
        EnvSettings {
            component: String::new(),
            class: String::new(),
            found_by: String::new(),
            values: Vec::new(),
            missing: Vec::new(),
            enabled: true,
            dynamic: true,
            cast_shadows: false,
            min_time_between_full_updates: 0.0,
            invisible_update_time: 0.0,
            samples: 1,
            bounds_scale: 1.0,
            boolean_shadowing: false,
            synthesize_directional: true,
            synthesize_sh: true,
            force_composite_all: false,
            ambient_glow: [0.0; 3],
            desaturation: 0.0,
        }
    }
}

impl EnvSettings {
    /// One census line (prefix-free).
    pub fn line(&self) -> String {
        let values: Vec<String> = self.values.iter().map(|(n, v)| format!("{n}={v}")).collect();
        format!(
            "{} ({}, found by {}): {}{}",
            self.component,
            self.class.rsplit('.').next().unwrap_or(&self.class),
            self.found_by,
            values.join(" "),
            if self.missing.is_empty() { String::new() } else { format!("; not declared: {}", self.missing.join(" ")) }
        )
    }
}

/// A property value as read, for the settings.
#[derive(Debug, Clone, PartialEq)]
enum Read {
    F(f32),
    B(bool),
    I(i32),
    Text(String),
    Colour([f32; 4]),
    Vector([f32; 3]),
}

impl Read {
    fn text(&self) -> String {
        match self {
            Read::F(f) => format!("{f}"),
            Read::B(b) => format!("{b}"),
            Read::I(i) => format!("{i}"),
            Read::Text(t) => t.clone(),
            Read::Colour(c) => format!("({},{},{},{})", c[0], c[1], c[2], c[3]),
            Read::Vector(v) => format!("({},{},{})", v[0], v[1], v[2]),
        }
    }
}

fn read_value(space: &ObjectSpace, o: ObjRef, name: &str) -> Option<Read> {
    let v = scene::read(space, o, name).ok()??;
    Some(match v {
        Value::Float(f) => Read::F(*f),
        Value::Bool(b) => Read::B(*b),
        Value::Int(i) => Read::I(*i),
        Value::Byte(n) => {
            let class = space.heap.get(o).ok()?.class;
            let p = space.prop(class, name)?;
            match space.classes.decl(p).map(|d| &d.kind) {
                Some(PropKind::Byte { enum_: Some(e) }) => {
                    let values = space.classes.enum_layout(*e)?.values();
                    Read::Text(space.names.text(*values.get(usize::from(*n))?).to_string())
                }
                _ => Read::I(i32::from(*n)),
            }
        }
        Value::Struct(sv) => {
            let layout = space.classes.struct_layout(sv.ty)?;
            let ty = layout.path().as_str().to_string();
            let f = |n: &str| match scene::struct_field(space, v, n) {
                Some(Value::Float(x)) => Some(*x),
                _ => None,
            };
            let b = |n: &str| match scene::struct_field(space, v, n) {
                Some(Value::Byte(x)) => Some(f32::from(*x) / 255.0),
                _ => None,
            };
            match ty.rsplit('.').next().unwrap_or(&ty) {
                "LinearColor" => Read::Colour([f("R")?, f("G")?, f("B")?, f("A")?]),
                // An sRGB byte colour, kept as read (0..1); only reported.
                "Color" => Read::Colour([b("R")?, b("G")?, b("B")?, b("A")?]),
                "Vector" => Read::Vector([f("X")?, f("Y")?, f("Z")?]),
                _ => return None,
            }
        }
        _ => return None,
    })
}

fn class_path(space: &ObjectSpace, o: ObjRef) -> String {
    space
        .heap
        .get(o)
        .ok()
        .and_then(|h| space.classes.get_layout(h.class).map(|l| l.path().as_str().to_string()))
        .unwrap_or_default()
}

fn path_of(defs: &DefStore, space: &ObjectSpace, o: ObjRef) -> String {
    match space.heap.get(o).ok().map(|h| h.origin) {
        Some(Origin::Export { package, index } | Origin::Resource { package, index }) => {
            defs.packages().get(package).path_of(index).unwrap_or_default()
        }
        _ => String::new(),
    }
}

/// The settings of light environment component `o` (module documentation).
pub fn settings_of(defs: &DefStore, space: &ObjectSpace, o: ObjRef, found_by: &str) -> EnvSettings {
    let mut s = EnvSettings {
        component: path_of(defs, space, o),
        class: class_path(space, o),
        found_by: found_by.to_string(),
        ..EnvSettings::default()
    };
    for name in SETTING_NAMES {
        let Some(v) = read_value(space, o, name) else {
            s.missing.push(name.to_string());
            continue;
        };
        s.values.push((name.to_string(), v.text()));
        match (*name, &v) {
            ("bEnabled", Read::B(b)) => s.enabled = *b,
            ("bDynamic", Read::B(b)) => s.dynamic = *b,
            ("bCastShadows", Read::B(b)) => s.cast_shadows = *b,
            ("MinTimeBetweenFullUpdates", Read::F(f)) => s.min_time_between_full_updates = *f,
            ("InvisibleUpdateTime", Read::F(f)) => s.invisible_update_time = *f,
            ("NumVolumeVisibilitySamples", Read::I(i)) => s.samples = usize::try_from(*i).unwrap_or(0),
            ("LightingBoundsScale", Read::F(f)) => s.bounds_scale = *f,
            ("bUseBooleanEnvironmentShadowing", Read::B(b)) => s.boolean_shadowing = *b,
            ("bSynthesizeDirectionalLight", Read::B(b)) => s.synthesize_directional = *b,
            ("bSynthesizeSHLight", Read::B(b)) => s.synthesize_sh = *b,
            ("bForceCompositeAllLights", Read::B(b)) => s.force_composite_all = *b,
            ("AmbientGlow", Read::Colour(c)) => s.ambient_glow = [c[0], c[1], c[2]],
            ("LightDesaturation", Read::F(f)) => s.desaturation = *f,
            _ => {}
        }
    }
    s
}

/// The light environment of pawn archetype `pawn` whose mesh component is `mesh_component` (module documentation):
/// `Err` says why there is none.
pub fn read_settings(
    defs: &mut DefStore,
    space: &mut ObjectSpace,
    pawn: ObjRef,
    mesh_component: ObjRef,
) -> Result<EnvSettings, String> {
    if let Ok(Some(Value::Object(Some(r)))) = scene::read(space, mesh_component, "LightEnvironment").map(|v| v.cloned()) {
        if defs.ensure_loaded(space, r).is_ok() {
            return Ok(settings_of(defs, space, r, "Mesh.LightEnvironment"));
        }
    }
    let items = match scene::read(space, pawn, "Components").map(|v| v.cloned()) {
        Ok(Some(Value::Array(items))) => items,
        _ => return Err("the archetype has no Components array".into()),
    };
    for (i, item) in items.iter().enumerate() {
        let Value::Object(Some(c)) = item else { continue };
        if defs.ensure_loaded(space, *c).is_err() {
            continue;
        }
        if class_path(space, *c).ends_with(ENV_CLASS_SUFFIX) {
            return Ok(settings_of(defs, space, *c, &format!("Components[{i}]")));
        }
    }
    Err("no light environment component on the mesh or in the archetype's Components".into())
}

// ---------------------------------------------------------------------------------------------------- the build

/// A pawn's bounds sphere, uu.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Bounds {
    pub centre: [f32; 3],
    pub radius: f32,
}

impl Bounds {
    /// The sphere around the box `lo`..`hi` (model space) placed by `placement` (column-major, engine form).
    pub fn of_box(lo: [f32; 3], hi: [f32; 3], placement: &crate::frame::Mat4) -> Option<Bounds> {
        let mut wlo = [f32::INFINITY; 3];
        let mut whi = [f32::NEG_INFINITY; 3];
        for k in 0..8 {
            let p = [
                if k & 1 == 0 { lo[0] } else { hi[0] },
                if k & 2 == 0 { lo[1] } else { hi[1] },
                if k & 4 == 0 { lo[2] } else { hi[2] },
            ];
            let w = placement.apply([p[0], p[1], p[2], 1.0]);
            for i in 0..3 {
                wlo[i] = wlo[i].min(w[i]);
                whi[i] = whi[i].max(w[i]);
            }
        }
        let centre = [0, 1, 2].map(|i| 0.5 * (wlo[i] + whi[i]));
        let half = [0, 1, 2].map(|i| 0.5 * (whi[i] - wlo[i]));
        let radius = (half[0] * half[0] + half[1] * half[1] + half[2] * half[2]).sqrt();
        (centre.iter().all(|c| c.is_finite()) && radius.is_finite()).then_some(Bounds { centre, radius })
    }

    /// The bounds scaled about their centre.
    pub fn scaled(self, s: f32) -> Bounds {
        let s = if s.is_finite() && s > 0.0 { s } else { 1.0 };
        Bounds { centre: self.centre, radius: self.radius * s }
    }

    /// The visibility sample points (module documentation, "Visibility").
    pub fn samples(&self, n: usize) -> Vec<[f32; 3]> {
        let h = 0.5 * self.radius;
        let d = h / 3f32.sqrt();
        let c = self.centre;
        let mut out = vec![c];
        for (axis, sign) in [(0, 1.0), (0, -1.0), (1, 1.0), (1, -1.0), (2, 1.0), (2, -1.0)] {
            let mut p = c;
            p[axis] += sign * h;
            out.push(p);
        }
        for k in 0..8 {
            let s = |b: usize| if k & b == 0 { d } else { -d };
            out.push([c[0] + s(1), c[1] + s(2), c[2] + s(4)]);
        }
        out.truncate(n.clamp(1, MAX_SAMPLES));
        out
    }
}

/// One gathered light: its record index, its shader form and whether it is composited.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Candidate {
    pub record: usize,
    pub light: GpuLight,
    pub composite: bool,
}

/// What one build did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct EnvStats {
    pub gathered: usize,
    pub direct: usize,
    pub composited: usize,
    pub kept: usize,
    pub into_sh: usize,
    /// Composited lights not drawn because `bSynthesizeSHLight` is false.
    pub sh_off: usize,
    pub traced: usize,
    pub blocked: usize,
    pub partly: usize,
    pub dropped_by_cap: usize,
}

/// One pawn's built environment.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct EnvResult {
    /// The lights drawn per pixel on the pawn (kept, then direct).
    pub list: LightList,
    /// SH constant part (rgb) and linear part, by colour channel then axis.
    pub sh_constant: [f32; 3],
    pub sh_linear: [[f32; 3]; 3],
    pub glow: [f32; 3],
    /// False: no environment term (no light environment, or it is disabled).
    pub active: bool,
    pub stats: EnvStats,
}

impl EnvResult {
    /// The [`ENV_BYTES`] the skin shader reads.
    pub fn bytes(&self) -> Vec<u8> {
        let a = if self.active { 1.0 } else { 0.0 };
        let c = self.sh_constant;
        let l = self.sh_linear;
        let g = self.glow;
        let v = [
            c[0], c[1], c[2], a, l[0][0], l[0][1], l[0][2], g[0], l[1][0], l[1][1], l[1][2], g[1], l[2][0], l[2][1],
            l[2][2], g[2],
        ];
        v.iter().flat_map(|f| f.to_le_bytes()).collect()
    }

    /// The environment term at unit normal `n` (the CPU twin of the shader's, for tests).
    pub fn term_at(&self, n: [f32; 3]) -> [f32; 3] {
        if !self.active {
            return [0.0; 3];
        }
        [0, 1, 2].map(|k| {
            let l = self.sh_linear[k];
            (self.sh_constant[k] + l[0] * n[0] + l[1] * n[1] + l[2] * n[2]).max(0.0) + self.glow[k]
        })
    }
}

/// The skin shader's part: reads `globals.env`, which the skin `Globals` declares after the run-time lights.
pub const SHADER: &str = r#"
// Lane V3-LIGHTENV (crate::lighting::environment): the pawn's light environment, order-1 SH plus AmbientGlow, UNVERIFIED.
fn light_environment(n: vec3<f32>) -> vec3<f32> {
    if (globals.env[0].w < 0.5) {
        return vec3<f32>(0.0);
    }
    let lin = vec3<f32>(dot(globals.env[1].xyz, n), dot(globals.env[2].xyz, n), dot(globals.env[3].xyz, n));
    let glow = vec3<f32>(globals.env[1].w, globals.env[2].w, globals.env[3].w);
    return max(globals.env[0].rgb + lin, vec3<f32>(0.0)) + glow;
}
"#;

fn luminance(c: [f32; 3]) -> f32 {
    0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2]
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn length(a: [f32; 3]) -> f32 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}

/// The light's attenuation (radial, and cone for a spot) at `point`, and the unit direction from `point` to it.
pub fn attenuation_at(l: &GpuLight, point: [f32; 3]) -> (f32, [f32; 3]) {
    let d = sub(l.position, point);
    let dist = length(d);
    if dist <= 0.0 {
        return (1.0, [0.0, 0.0, 1.0]);
    }
    let u = d.map(|c| c / dist);
    let mut a = radial_attenuation(dist, l.radius, l.falloff);
    if l.spot {
        let cos_angle = -(u[0] * l.direction[0] + u[1] * l.direction[1] + u[2] * l.direction[2]);
        let k = ((cos_angle - l.cos_outer) / (l.cos_inner - l.cos_outer).max(1e-4)).clamp(0.0, 1.0);
        a *= k * k;
    }
    (a, u)
}

/// The bounds point nearest the light.
fn nearest_point(b: &Bounds, p: [f32; 3]) -> [f32; 3] {
    let d = sub(p, b.centre);
    let dist = length(d);
    if dist <= b.radius || dist <= 0.0 {
        return p;
    }
    let k = b.radius / dist;
    [b.centre[0] + d[0] * k, b.centre[1] + d[1] * k, b.centre[2] + d[2] * k]
}

/// Whether record `r` is composited into a light environment with `settings` (module documentation).
pub fn composited(r: &LightRecord, settings: Option<&EnvSettings>) -> bool {
    let Some(s) = settings else { return false };
    if s.force_composite_all {
        return true;
    }
    (r.rule_static_lighting() && r.allow_dle != Some(false)) || r.channels.iter().any(|c| c == "CompositeDynamic")
}

/// The gathered lights for `bounds` among `candidates` (every pawn-reaching light of the frame, as
/// [`DynamicLights::pawn_candidates`] gives them), marked composited or direct.
pub fn gather(
    lights: &DynamicLights,
    candidates: &[(usize, GpuLight)],
    bounds: &Bounds,
    settings: Option<&EnvSettings>,
) -> Vec<Candidate> {
    candidates
        .iter()
        .filter(|(_, l)| length(sub(l.position, bounds.centre)) < l.radius + bounds.radius)
        .filter_map(|&(record, light)| {
            let r = lights.records.get(record)?;
            Some(Candidate { record, light, composite: composited(r, settings) })
        })
        .collect()
}

/// Builds one pawn's environment from its gathered lights (module documentation, "Per pawn"). `visibility` gives a
/// composited light's visible fraction at `bounds` (and is not called when it returns `None` for "no world"); the
/// settings are `None` for a pawn without a light environment.
pub fn build(
    settings: Option<&EnvSettings>,
    bounds: &Bounds,
    gathered: &[Candidate],
    visibility: &mut dyn FnMut(&GpuLight, &[[f32; 3]]) -> Option<(usize, usize)>,
) -> EnvResult {
    let mut out = EnvResult::default();
    let active = settings.is_some_and(|s| s.enabled);
    out.active = active;
    out.stats.gathered = gathered.len();
    let samples = bounds.samples(settings.map_or(1, |s| s.samples));
    // (contribution, record, light) per drawn light.
    let mut direct: Vec<(f32, usize, GpuLight)> = Vec::new();
    let mut composite: Vec<(f32, usize, GpuLight, f32)> = Vec::new();
    for c in gathered {
        let (a, _) = attenuation_at(&c.light, nearest_point(bounds, c.light.position));
        let mut light = c.light;
        light.pawn = true;
        light.world = false;
        if !(c.composite && active) {
            out.stats.direct += 1;
            direct.push((luminance(light.colour) * a, c.record, light));
            continue;
        }
        let s = settings.expect("active implies settings");
        out.stats.composited += 1;
        let mut vis = 1.0;
        if let Some((open, total)) = visibility(&light, &samples) {
            out.stats.traced += total;
            vis = if open == 0 {
                out.stats.blocked += 1;
                0.0
            } else if s.boolean_shadowing {
                1.0
            } else {
                if open < total {
                    out.stats.partly += 1;
                }
                open as f32 / total as f32
            };
        }
        let des = s.desaturation.clamp(0.0, 1.0);
        let y = luminance(light.colour);
        light.colour = light.colour.map(|c| (c + (y - c) * des) * vis);
        composite.push((luminance(light.colour) * a, c.record, light, vis));
    }
    let order = |a: &(f32, usize), b: &(f32, usize)| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1));
    composite.sort_by(|a, b| order(&(a.0, a.1), &(b.0, b.1)));
    direct.sort_by(|a, b| order(&(a.0, a.1), &(b.0, b.1)));
    let keep = if settings.is_some_and(|s| s.synthesize_directional) { KEPT } else { 0 };
    let mut drawn: Vec<GpuLight> = Vec::new();
    for (i, (contribution, _, light, _)) in composite.iter().enumerate() {
        if i < keep && *contribution > 0.0 {
            out.stats.kept += 1;
            drawn.push(*light);
            continue;
        }
        if !settings.is_some_and(|s| s.synthesize_sh) {
            out.stats.sh_off += 1;
            continue;
        }
        let (a, u) = attenuation_at(light, bounds.centre);
        out.stats.into_sh += 1;
        for k in 0..3 {
            let i = light.colour[k] * a;
            out.sh_constant[k] += 0.25 * i;
            for (axis, d) in u.iter().enumerate() {
                out.sh_linear[k][axis] += 0.5 * i * d;
            }
        }
    }
    for (_, _, light) in &direct {
        if drawn.len() >= MAX_LIGHTS {
            out.stats.dropped_by_cap += 1;
            continue;
        }
        drawn.push(*light);
    }
    for (i, l) in drawn.iter().enumerate() {
        out.list.lights[i] = *l;
    }
    out.list.count = drawn.len();
    if active {
        out.glow = settings.map_or([0.0; 3], |s| s.ambient_glow.map(|c| c.max(0.0)));
    }
    out
}

/// The shape the visibility traces sweep: 1 uu, since a point passes through a triangle brush (zero thickness).
pub const RAY: Shape = Shape::Cylinder { radius: 1.0, half_height: 1.0 };

/// The ray tests of [`build`]'s visibility against `world`: (unblocked, total) samples for `light`.
pub fn trace_visibility(world: &CollisionWorld, light: &GpuLight, samples: &[[f32; 3]]) -> (usize, usize) {
    let from = light.position.map(f64::from);
    let open = samples
        .iter()
        .filter(|p| {
            let hit = world.trace(&RAY, from, p.map(f64::from));
            !hit.blocked()
        })
        .count();
    (open, samples.len())
}

// ---------------------------------------------------------------------------------------------------- the layer

/// One pawn's environment state.
#[derive(Debug, Clone, Default)]
pub struct EnvState {
    pub built_at: Option<f64>,
    pub built_where: [f32; 3],
    pub result: EnvResult,
    pub bounds: Bounds,
}

/// The pawns' environments (lane V2-PAWNS's `PawnLayer` holds one).
#[derive(Debug, Clone, Default)]
pub struct EnvLayer {
    /// The collision world the visibility rays are traced against; `None`: the cache below, else every light visible.
    pub world: Option<Arc<CollisionWorld>>,
    /// Visibility traced ahead ([`EnvLayer::precompute`]), by (pawn, light record): the bounds centre it was traced
    /// for and (unblocked, total) samples. Used without a world while the pawn stays within 1 uu of that centre (a
    /// capture's pawns do not move, so the capture traces once and drops the collision before its upload).
    pub cache: std::collections::BTreeMap<(usize, usize), ([f32; 3], (usize, usize))>,
    /// Rebuild every frame (captures); otherwise by the update rule (module documentation, "Over time").
    pub every_frame: bool,
    pub states: Vec<EnvState>,
}

impl EnvLayer {
    /// Whether pawn `i`, now at `bounds` at clock `t`, needs a rebuild.
    pub fn due(&self, i: usize, settings: Option<&EnvSettings>, bounds: &Bounds, t: f64) -> bool {
        let Some(s) = self.states.get(i) else { return true };
        let Some(at) = s.built_at else { return true };
        if self.every_frame {
            return true;
        }
        if settings.is_some_and(|s| !s.dynamic) {
            return false;
        }
        let interval = f64::from(settings.map_or(0.0, |s| s.min_time_between_full_updates.max(0.0)));
        t < at || t - at >= interval || length(sub(bounds.centre, s.built_where)) > 0.25 * bounds.radius
    }

    /// Pawn `i`'s environment at `bounds` and clock `t` (rebuilt when due) from the frame's `candidates`.
    pub fn update(
        &mut self,
        i: usize,
        lights: &DynamicLights,
        candidates: &[(usize, GpuLight)],
        settings: Option<&EnvSettings>,
        bounds: Bounds,
        t: f64,
    ) -> &EnvResult {
        if self.states.len() <= i {
            self.states.resize_with(i + 1, EnvState::default);
        }
        let bounds = bounds.scaled(settings.map_or(1.0, |s| s.bounds_scale));
        if self.due(i, settings, &bounds, t) {
            let gathered = gather(lights, candidates, &bounds, settings);
            let world = self.world.clone();
            let cache = &self.cache;
            // The light's record, found by its position among the gathered (the closure sees only the light).
            let mut vis = |l: &GpuLight, s: &[[f32; 3]]| match world.as_deref() {
                Some(w) => Some(trace_visibility(w, l, s)),
                None => gathered
                    .iter()
                    .find(|c| c.light.position == l.position)
                    .and_then(|c| cache.get(&(i, c.record)))
                    .filter(|(at, _)| length(sub(*at, bounds.centre)) <= 1.0)
                    .map(|(_, v)| *v),
            };
            let result = build(settings, &bounds, &gathered, &mut vis);
            self.states[i] = EnvState { built_at: Some(t), built_where: bounds.centre, result, bounds };
        }
        &self.states[i].result
    }

    /// Traces pawn `i`'s visibility at `bounds` to every composited light of `candidates` against `world` into
    /// [`EnvLayer::cache`]; returns the rays traced.
    pub fn precompute(
        &mut self,
        i: usize,
        lights: &DynamicLights,
        candidates: &[(usize, GpuLight)],
        settings: Option<&EnvSettings>,
        bounds: Bounds,
        world: &CollisionWorld,
    ) -> usize {
        let bounds = bounds.scaled(settings.map_or(1.0, |s| s.bounds_scale));
        let samples = bounds.samples(settings.map_or(1, |s| s.samples));
        let mut rays = 0;
        for c in gather(lights, candidates, &bounds, settings).iter().filter(|c| c.composite) {
            let v = trace_visibility(world, &c.light, &samples);
            rays += v.1;
            self.cache.insert((i, c.record), (bounds.centre, v));
        }
        rays
    }

    /// Every state back to unbuilt (a capture's new view).
    pub fn reset(&mut self) {
        for s in &mut self.states {
            s.built_at = None;
        }
    }

    /// One line per pawn of the last builds, `names[i]` naming pawn `i` (prefix-free).
    pub fn lines(&self, names: &[String]) -> Vec<String> {
        let mut out = Vec::new();
        let mut sum = EnvStats::default();
        for (i, s) in self.states.iter().enumerate() {
            let st = s.result.stats;
            sum.gathered += st.gathered;
            sum.direct += st.direct;
            sum.composited += st.composited;
            sum.kept += st.kept;
            sum.into_sh += st.into_sh;
            sum.sh_off += st.sh_off;
            sum.traced += st.traced;
            sum.blocked += st.blocked;
            sum.partly += st.partly;
            sum.dropped_by_cap += st.dropped_by_cap;
            let c = s.result.sh_constant;
            out.push(format!(
                "pawn {}: bounds [{:.0}, {:.0}, {:.0}] r {:.0}; {}; {}; SH constant ({:.3}, {:.3}, {:.3}), glow ({:.3}, {:.3}, \
                 {:.3}), {} lights drawn per pixel",
                names.get(i).map_or("?", String::as_str),
                s.bounds.centre[0],
                s.bounds.centre[1],
                s.bounds.centre[2],
                s.bounds.radius,
                if s.result.active { "environment on" } else { "no environment term" },
                stats_text(&st),
                c[0],
                c[1],
                c[2],
                s.result.glow[0],
                s.result.glow[1],
                s.result.glow[2],
                s.result.list.count
            ));
        }
        out.push(format!(
            "pawns {}: {}; visibility {}",
            self.states.len(),
            stats_text(&sum),
            if self.world.is_some() {
                "traced against the collision brushes".to_string()
            } else if !self.cache.is_empty() {
                format!("traced ahead against the collision brushes ({} pawn-light pairs cached)", self.cache.len())
            } else {
                "not traced (no collision world): all visible".to_string()
            }
        ));
        out
    }
}

fn stats_text(s: &EnvStats) -> String {
    format!(
        "{} lights gathered ({} direct, {} composited: {} kept, {} into the SH term, {} not drawn with bSynthesizeSHLight \
         false); {} visibility samples, {} lights fully blocked, {} partly; {} dropped by the cap",
        s.gathered, s.direct, s.composited, s.kept, s.into_sh, s.sh_off, s.traced, s.blocked, s.partly, s.dropped_by_cap
    )
}

#[cfg(test)]
mod tests;
