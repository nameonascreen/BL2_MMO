//! Owner: lane V3-DYNLIGHTS (BL2_MMO fork, visual parity plan). The levels' point, spot, directional and sky lights:
//! a census of every light component with what the packages say about it, which of them the light maps already hold
//! and which the game evaluates at run time, a per-frame list of the run-time ones the scene, terrain and pawn shaders
//! draw per pixel, and the Matinee property tracks and Kismet toggles that drive lights and fog.
//!
//! AI-assisted (Claude Code). Written from the packages as the repo's readers decode them (`ow-package --exports`,
//! `--properties`, the definition store), from UE3's public documentation of its light classes (the UDK lighting
//! reference: static, toggleable and movable lights, light channels, `UseDirectLightMap`) and from the radial and cone
//! falloff of UE3's public shader code as UDK distributed it; not from any listing or shader dump of BL2. No bl-sdk
//! live read and no REA decode were available to this lane (neither is installed here). Decision:
//! `docs/decisions/2026-12/2026-12-06-*-dynamic-lights-*`.
//!
//! **What is read** ([`DynamicLights::read`]): every export of the scene's levels whose class is
//! `Engine.LightComponent` or a subclass. One under `TheWorld.PersistentLevel` is a placed light: it is loaded through
//! the definition store at the component prefix (archetype values applied under `ParityMode::Off`); where that load
//! fails (a dominant light's component serializes its shadow data before its tags) the tags are read from the one
//! start [`crate::lighting::anchored_tags`] accepts, over the class defaults. Any other is an archetype template (an
//! interactive object's light, spawned in play) and is only counted. Its `Brightness`, `LightColor`, `Radius`,
//! `FalloffExponent`, cone angles, `bEnabled`, shadow flags, `LightingChannels`,
//! `bCanAffectDynamicPrimitivesOutsideDynamicChannel`, `UseDirectLightMap`, `bForceDynamicLight`,
//! `LightAffectsClassification`, `bAllowCompositingIntoDLE` and `LightGuid` are kept. Its position and direction are
//! its `CachedParentToWorld` matrix's translation (`WPlane`) and X axis (`XPlane`), which every placed point and spot
//! light of the test maps serializes (the collection actors that hold Sanctuary's lights have no pose of their own
//! for it); an owner actor's `Location` and `Rotation` stand in where the matrix does not read.
//!
//! **Baked or run time.** UE3's public rule decides (UNVERIFIED for BL2): a light has static lighting when its owner
//! is static (a `StaticLightCollectionActor`, or an owner whose `bStatic` is true: not a toggleable, movable or
//! dominant light), `UseDirectLightMap` is true and `bForceDynamicLight` is false. Such a light is never evaluated at
//! run time on a static primitive: where its GUID is in the primitive's light map it is drawn from there (lanes H9,
//! V2-TERRAINLIGHT, V2-BSPLIGHT), elsewhere it is irrelevant to the primitive (UE3's cached interaction). Any other
//! enabled point or spot light is a **run-time light** on world geometry when it reaches static primitives: by its
//! `LightAffectsClassification` (`LAC_STATIC_AFFECTING` and `LAC_DYNAMIC_AND_STATIC_AFFECTING` do), else by its
//! channels (`BSP`, `Static`, or one of the world primitive classes' default channels). Its static shadow map, if any,
//! is not sampled: run-time lights draw unshadowed (counted).
//!
//! Beside the rule, *the light maps' answer* is reported: whether the light's `LightGuid` (16 bytes) occurs in the
//! bytes of any other export of the levels. A light map lists the GUIDs of the lights baked into it
//! (`crate::lightmap`'s layout) and a shadow map export names its light's GUID as a tag, so a hit in a component or
//! model export means "in a light map" and a hit in a `ShadowMap1D` / `ShadowMap2D` "statically shadowed" (a random
//! 128-bit GUID found by chance is not a concern). On the three test maps every light the light maps hold is one the
//! rule calls static; the rule's static lights the light maps do not hold reached no primitive at the bake.
//!
//! **Pawns** (dynamic primitives) take every enabled point and spot light that reaches them, baked or not, as UE3
//! lights characters through a light environment that gathers static lights too: a dynamic classification or a
//! `Dynamic` / `CompositeDynamic` channel, `bCanAffectDynamicPrimitivesOutsideDynamicChannel`, or a
//! `LAC_STATIC_AFFECTING` light whose BL2 flag `bAllowCompositingIntoDLE` is not false (read from its name as
//! "composited into the dynamic light environment"; UNVERIFIED). The game composites them into the pawn's light
//! environment; drawing each per pixel is a host simplification, UNVERIFIED. (Lane V3-LIGHTENV: the skin shader now
//! takes each pawn's own set from `crate::lighting::environment`, chosen at the pawn's bounds; the frame's list below
//! stays for world geometry and the first-person arms.) A light whose `LightingChannels` has
//! `bInitialized` false and no channel set, and no static classification (the dominant point lights of Frost), is
//! read as having UE3's default channels, initialised at load: it reaches world and pawns (UNVERIFIED).
//!
//! **The falloff** (UE3's public shaders, UNVERIFIED for BL2): radial attenuation
//! `pow(saturate(1 - |d / Radius|^2), FalloffExponent)`; a spot light multiplies by
//! `saturate((cos a - cos outer) / (cos inner - cos outer))^2`, `a` the angle from its X axis; the light is
//! `LightColor` (linear) times `Brightness` times `N.L`. Specular from these lights uses lane V1-SPEC's term with the
//! same attenuated light (V1-SPEC's rule: a slot with a specular colour).
//!
//! **The frame's list** ([`DynamicLights::apply`]): every enabled run-time or pawn-affecting light with a positive
//! brightness and radius whose sphere is not wholly outside the view's four side planes, nearest first (distance from
//! the eye to the sphere, then read order), at most [`MAX_LIGHTS`]; the rest are counted as dropped by the cap. The
//! list goes into the per-frame uniforms after the fog ([`DYNAMIC_BYTES`]).
//!
//! **Driven at run time.** Matinee property tracks (`InterpTrackFloatProp`, `InterpTrackColorProp`,
//! `InterpTrackVectorProp`) of every op lane V1-ANIM's reader resolves as started at load or gated
//! (`crate::material::animated::read_matinee`, its clocks, start positions, rates and gates): a track's group names
//! the op's variable link of the same `LinkDesc`, whose `SeqVar_Object` names the actor. The property is the part of
//! `PropertyName` after its last dot (a light actor's bare `Brightness` is read as its light component's, a host
//! reading, UNVERIFIED). Applied: a light's `Brightness`, `LightColor`, `Radius`, `FalloffExponent`; the sun's and the
//! sky light's brightnesses and colours (into the frame's [`Lighting`]); a height fog component's properties (the fog
//! uniform rebuilt each frame through `crate::fog::SceneFog::uniform`). A colour track's vector is taken as linear
//! colour (UE3 converts it to an sRGB `FColor` that is read back with the 2.2 power; quantisation ignored, UNVERIFIED).
//! Anything else (BL2's `TimeOfDay*` sun colours, light shafts, an op link with no actor) is counted with its reason.
//! The exposure stays the one [`Lighting::from_scene`] computed from the serialized lights (a viewer choice).
//! **Kismet toggles at load**: a `SeqAct_Toggle` whose input a level-load event's "Loaded and Visible" or "Beginning
//! of Level" output links (as lane V1-ANIM reads load events), with a `Target` variable naming a light actor or
//! component: Turn On, Turn Off or Toggle applied to `bEnabled` before the first frame. Toggles fired otherwise are
//! counted, not applied. Captures stay deterministic: the clock is the capture's fixed frame step.
//!
//! Status: UNVERIFIED as the game's lighting ("the host drew this").

use std::collections::{BTreeMap, HashMap};

use ow_defs::DefStore;
use ow_object::heap::ObjectSpace;
use ow_object::ids::ObjRef;
use ow_object::layout::PropKind;
use ow_object::prefix::PropertyPrefix;
use ow_object::value::Value;
use ow_package::package::Package;
use ow_package::props::{self, NoArrayTypes, PropEntry, PropValue};
use ow_package::schema::SchemaTyper;

use crate::fog::{FogValue, SceneFog};
use crate::frame::{self, Mat4};
use crate::lighting::{SceneLights, linear_color};
use crate::material::animated::{self, Driver, OpClock, Source};
use crate::render::Lighting;
use crate::scene::{self, Scene};

/// Most run-time lights a frame draws.
pub const MAX_LIGHTS: usize = 64;
/// `vec4`s per light in the uniform: (position, radius), (colour, falloff), (direction, cos inner),
/// (cos outer, spot, world, pawn).
pub const LIGHT_VEC4S: usize = 4;
/// Bytes the lights add to the per-frame uniforms, after the fog: a head `vec4` (count) and the lights.
pub const DYNAMIC_BYTES: usize = 16 * (1 + MAX_LIGHTS * LIGHT_VEC4S);
/// The light component base class.
pub const LIGHT_COMPONENT: &str = "Engine.LightComponent";
/// The collection actor the cooker gathers static lights into.
pub const LIGHT_COLLECTION: &str = "Engine.StaticLightCollectionActor";
/// The Kismet toggle op and its inputs ("Turn On", "Turn Off", "Toggle").
pub const TOGGLE_OP: &str = "Engine.SeqAct_Toggle";
/// The property track classes applied.
pub const PROP_TRACKS: [&str; 3] = ["Engine.InterpTrackFloatProp", "Engine.InterpTrackColorProp", "Engine.InterpTrackVectorProp"];
/// The world primitive classes whose default `LightingChannels` a run-time light must meet.
pub const WORLD_PRIMITIVES: [&str; 3] = ["Engine.StaticMeshComponent", "Engine.ModelComponent", "Engine.TerrainComponent"];
/// The channel dynamic primitives (pawns) are in (UE3's public rule).
pub const DYNAMIC_CHANNEL: &str = "Dynamic";

/// The light properties read (module documentation).
const NAMES: &[&str] = &[
    "Brightness",
    "LightColor",
    "Radius",
    "FalloffExponent",
    "InnerConeAngle",
    "OuterConeAngle",
    "bEnabled",
    "CastShadows",
    "CastStaticShadows",
    "CastDynamicShadows",
    "LightingChannels",
    "bCanAffectDynamicPrimitivesOutsideDynamicChannel",
    "UseDirectLightMap",
    "bForceDynamicLight",
    "LightAffectsClassification",
    "bAllowCompositingIntoDLE",
    "bHasLightEverBeenBuiltIntoLightMap",
    "CachedParentToWorld",
    "LightGuid",
    "LowerBrightness",
    "LowerColor",
];

// ---------------------------------------------------------------------------------------------------- the falloff

/// UE3's radial attenuation (module documentation): `pow(saturate(1 - (d / radius)^2), falloff)`; 0 at or past the
/// radius and for a radius not above 0.
pub fn radial_attenuation(distance: f32, radius: f32, falloff: f32) -> f32 {
    if radius <= 0.0 || !radius.is_finite() {
        return 0.0;
    }
    let x = distance / radius;
    let base = (1.0 - x * x).clamp(0.0, 1.0);
    if base <= 0.0 {
        return 0.0;
    }
    base.powf(falloff.max(0.0))
}

/// UE3's spot cone (module documentation): `saturate((cos a - cos outer) / (cos inner - cos outer))^2`, angles in
/// degrees, `cos_angle` the cosine of the angle from the spot's axis.
pub fn spot_attenuation(cos_angle: f32, inner_degrees: f32, outer_degrees: f32) -> f32 {
    let (ci, co) = cone_cosines(inner_degrees, outer_degrees);
    let k = ((cos_angle - co) / (ci - co).max(1e-4)).clamp(0.0, 1.0);
    k * k
}

/// The cosines of the inner and outer cone angles, the inner kept inside the outer (UE3 clamps it so).
pub fn cone_cosines(inner_degrees: f32, outer_degrees: f32) -> (f32, f32) {
    let outer = outer_degrees.clamp(0.0, 89.0);
    let inner = inner_degrees.clamp(0.0, outer);
    (inner.to_radians().cos(), outer.to_radians().cos())
}

// ---------------------------------------------------------------------------------------------------- the uniform

/// One light as the shaders take it.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct GpuLight {
    pub position: [f32; 3],
    pub radius: f32,
    /// Linear colour times brightness.
    pub colour: [f32; 3],
    pub falloff: f32,
    /// The spot's axis (unit).
    pub direction: [f32; 3],
    pub cos_inner: f32,
    pub cos_outer: f32,
    pub spot: bool,
    /// Drawn on world geometry (a run-time light), and on pawns.
    pub world: bool,
    pub pawn: bool,
}

/// The frame's lights ([`DYNAMIC_BYTES`]); the default draws none.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LightList {
    pub lights: [GpuLight; MAX_LIGHTS],
    pub count: usize,
}

impl Default for LightList {
    fn default() -> Self {
        LightList { lights: [GpuLight::default(); MAX_LIGHTS], count: 0 }
    }
}

impl LightList {
    /// The uniform's bytes: head (count, 0, 0, 0), then per light (position, radius), (colour, falloff),
    /// (direction, cos inner), (cos outer, spot, world, pawn).
    pub fn bytes(&self) -> Vec<u8> {
        let mut v = vec![0f32; DYNAMIC_BYTES / 4];
        let n = self.count.min(MAX_LIGHTS);
        v[0] = n as f32;
        for (i, l) in self.lights.iter().take(n).enumerate() {
            let at = 4 + 16 * i;
            let b = |x: bool| if x { 1.0 } else { 0.0 };
            v[at..at + 16].copy_from_slice(&[
                l.position[0],
                l.position[1],
                l.position[2],
                l.radius,
                l.colour[0],
                l.colour[1],
                l.colour[2],
                l.falloff,
                l.direction[0],
                l.direction[1],
                l.direction[2],
                l.cos_inner,
                l.cos_outer,
                b(l.spot),
                b(l.world),
                b(l.pawn),
            ]);
        }
        v.iter().flat_map(|f| f.to_le_bytes()).collect()
    }

    /// The diffuse light at `point` with unit normal `normal` from the listed lights that reach a world (`pawn`
    /// false) or pawn fragment: the CPU twin of the shader's `dynamic_lights` diffuse sum, for tests.
    pub fn diffuse_at(&self, point: [f32; 3], normal: [f32; 3], pawn: bool) -> [f32; 3] {
        let mut out = [0f32; 3];
        for l in self.lights.iter().take(self.count.min(MAX_LIGHTS)) {
            if !(if pawn { l.pawn } else { l.world }) {
                continue;
            }
            let d = [l.position[0] - point[0], l.position[1] - point[1], l.position[2] - point[2]];
            let dist = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            if dist <= 0.0 {
                continue;
            }
            let u = d.map(|c| c / dist);
            let mut a = radial_attenuation(dist, l.radius, l.falloff);
            if l.spot {
                let cos_angle = -(u[0] * l.direction[0] + u[1] * l.direction[1] + u[2] * l.direction[2]);
                let k = ((cos_angle - l.cos_outer) / (l.cos_inner - l.cos_outer).max(1e-4)).clamp(0.0, 1.0);
                a *= k * k;
            }
            let ndl = (u[0] * normal[0] + u[1] * normal[1] + u[2] * normal[2]).max(0.0);
            for k in 0..3 {
                out[k] += l.colour[k] * a * ndl;
            }
        }
        out
    }
}

/// The run-time lights' term, shared by the scene, terrain and skin shaders. It reads `globals.dyn_head` and
/// `globals.dyn_lights`, which each of those `Globals` declares after the fog, and lane V1-SPEC's `specular_term`.
pub const SHADER: &str = r#"
// Lane V3-DYNLIGHTS (crate::lighting::dynamic): run-time point and spot lights, UE3's public falloff, UNVERIFIED for BL2.
struct DynamicLit {
    diffuse: vec3<f32>,
    specular: vec3<f32>,
};

fn dynamic_lights(world: vec3<f32>, n: vec3<f32>, to_eye: vec3<f32>, pawn: bool, spec: vec4<f32>, mask: vec3<f32>) -> DynamicLit {
    var out: DynamicLit;
    out.diffuse = vec3<f32>(0.0);
    out.specular = vec3<f32>(0.0);
    let count = u32(globals.dyn_head.x);
    let eye_len = length(to_eye);
    for (var i = 0u; i < 64u; i = i + 1u) {
        if (i >= count) {
            break;
        }
        let a = globals.dyn_lights[4u * i];
        let b = globals.dyn_lights[4u * i + 1u];
        let c = globals.dyn_lights[4u * i + 2u];
        let d = globals.dyn_lights[4u * i + 3u];
        if (select(d.z, d.w, pawn) < 0.5 || a.w <= 0.0) {
            continue;
        }
        let to_light = a.xyz - world;
        let v = to_light / a.w;
        let x = dot(v, v);
        let dist = length(to_light);
        if (x >= 1.0 || dist <= 0.0) {
            continue;
        }
        var atten = pow(clamp(1.0 - x, 0.0, 1.0), max(b.w, 0.0));
        let l = to_light / dist;
        if (d.y > 0.5) {
            let k = clamp((dot(-l, c.xyz) - d.x) / max(c.w - d.x, 1e-4), 0.0, 1.0);
            atten = atten * k * k;
        }
        let light = b.rgb * atten;
        out.diffuse = out.diffuse + light * max(dot(n, l), 0.0);
        if (eye_len > 0.0) {
            out.specular = out.specular + specular_term(n, l, to_eye / eye_len, light, spec, mask);
        }
    }
    return out;
}
"#;

// ---------------------------------------------------------------------------------------------------- the records

/// What kind of light a component class is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Point,
    Spot,
    Directional,
    Sky,
    Other,
}

impl Kind {
    /// By the component class's leaf name (`SpotLightComponent` before `PointLightComponent`: a spot light derives
    /// from a point light in UE3).
    pub fn of_class(class: &str) -> Kind {
        let leaf = class.rsplit('.').next().unwrap_or(class);
        if leaf.contains("SpotLight") {
            Kind::Spot
        } else if leaf.contains("PointLight") {
            Kind::Point
        } else if leaf.contains("DirectionalLight") {
            Kind::Directional
        } else if leaf.contains("SkyLight") {
            Kind::Sky
        } else {
            Kind::Other
        }
    }
}

/// How a light is drawn.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Treatment {
    /// The scene's sun or sky light: drawn by `crate::lighting` (and driven by its tracks here).
    Sun,
    Sky,
    /// In the light maps: drawn by them on the world.
    Baked,
    /// Evaluated at run time on world geometry.
    RunTime,
    /// `bEnabled` false (after the load toggles).
    Disabled,
    /// An archetype template, spawned in play.
    Template,
    /// Not drawn, with why.
    Skipped(String),
    /// Not read, with why.
    NotRead(String),
}

impl Treatment {
    pub fn label(&self) -> &str {
        match self {
            Treatment::Sun => "sun (crate::lighting)",
            Treatment::Sky => "sky light (crate::lighting)",
            Treatment::Baked => "baked (light maps)",
            Treatment::RunTime => "run time",
            Treatment::Disabled => "disabled",
            Treatment::Template => "archetype template",
            Treatment::Skipped(_) => "skipped",
            Treatment::NotRead(_) => "not read",
        }
    }
}

/// One light component.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LightRecord {
    pub level: String,
    pub package: u32,
    pub index: i32,
    pub path: String,
    pub class: String,
    pub owner_index: i32,
    pub owner_class: String,
    pub brightness: f32,
    /// Linear colour.
    pub colour: [f32; 3],
    pub radius: f32,
    pub falloff: f32,
    pub inner_degrees: f32,
    pub outer_degrees: f32,
    pub enabled: bool,
    pub cast_shadows: bool,
    /// The `LightingChannels` set to true, `bInitialized` left out, and `bInitialized`.
    pub channels: Vec<String>,
    pub channels_initialised: bool,
    pub outside_dynamic: bool,
    pub use_direct_light_map: bool,
    pub force_dynamic: bool,
    pub classification: String,
    pub allow_dle: Option<bool>,
    pub built_into_light_map: Option<bool>,
    /// The owner's `bStatic` and `bMovable` (class defaults applied); `None` for a collection or unread.
    pub owner_static: Option<bool>,
    pub owner_movable: Option<bool>,
    pub position: Option<[f32; 3]>,
    pub direction: Option<[f32; 3]>,
    /// Where the pose came from.
    pub pose_from: String,
    pub guid: Option<[i32; 4]>,
    /// Exports whose bytes hold the GUID: light-map holders, shadow maps.
    pub in_light_maps: usize,
    pub in_shadow_maps: usize,
    /// A Kismet toggle at load set `bEnabled` to this.
    pub toggled: Option<bool>,
    pub treatment: Option<Treatment>,
    /// Drawn on pawns.
    pub pawn: bool,
    /// Read through the anchored tag stream (the store load failed).
    pub anchored: bool,
}

impl LightRecord {
    pub fn kind(&self) -> Kind {
        Kind::of_class(&self.class)
    }

    /// UE3's public rule for static lighting (module documentation): a static owner, `UseDirectLightMap`, not forced
    /// dynamic.
    pub fn rule_static_lighting(&self) -> bool {
        let static_owner = self.owner_class == LIGHT_COLLECTION || self.owner_static == Some(true);
        static_owner && self.use_direct_light_map && !self.force_dynamic
    }

    /// Whether the light is baked for world geometry: UE3's rule. A static-lighting light is never evaluated at run
    /// time on a static primitive: where its GUID is in the primitive's light map it is drawn from there, elsewhere it
    /// is irrelevant to the primitive (UE3's cached interaction; UNVERIFIED for BL2). The light maps' answer
    /// ([`LightRecord::in_light_maps`]) is reported beside it.
    pub fn baked(&self) -> bool {
        self.rule_static_lighting()
    }

    /// `LightingChannels.bInitialized` false and no channel set (the dominant point lights of the test maps): read
    /// as UE3's default channels, which it initialises at load (BSP, Static, Dynamic), so the light reaches both
    /// world and pawns. A host reading of a light that would otherwise reach nothing; UNVERIFIED.
    pub fn uninitialised_channels(&self) -> bool {
        self.channels.is_empty() && !self.channels_initialised && self.classification != "LAC_STATIC_AFFECTING"
    }

    /// Whether it reaches world (static) primitives: by `LightAffectsClassification` (UE3's public classes), and by
    /// its channels where that is `LAC_USER_SELECTED` or unset.
    pub fn reaches_world(&self, world_channels: &[String]) -> bool {
        if self.uninitialised_channels() {
            return true;
        }
        match self.classification.as_str() {
            "LAC_STATIC_AFFECTING" | "LAC_DYNAMIC_AND_STATIC_AFFECTING" => true,
            "LAC_DYNAMIC_AFFECTING" => false,
            _ => self.meets(world_channels) || self.channels.iter().any(|c| c == "Static" || c == "BSP"),
        }
    }

    /// Whether it reaches pawns (module documentation): a dynamic classification or channel, the outside-channel
    /// flag, or a static-affecting light BL2's `bAllowCompositingIntoDLE` does not refuse (read as: composited into
    /// the pawn's light environment; UNVERIFIED).
    pub fn reaches_pawns(&self) -> bool {
        if self.uninitialised_channels() {
            return true;
        }
        let dynamic_channel = self.channels.iter().any(|c| c == DYNAMIC_CHANNEL || c == "CompositeDynamic");
        match self.classification.as_str() {
            "LAC_DYNAMIC_AFFECTING" | "LAC_DYNAMIC_AND_STATIC_AFFECTING" => true,
            "LAC_STATIC_AFFECTING" => self.outside_dynamic || self.allow_dle != Some(false),
            _ => dynamic_channel || self.outside_dynamic,
        }
    }

    /// Whether its channels meet any of `channels`.
    pub fn meets(&self, channels: &[String]) -> bool {
        self.channels.iter().any(|c| channels.contains(c))
    }

    /// The light as the shader takes it, with `overrides` applied, for world and pawn flags.
    fn gpu(&self, o: &Overrides, world: bool, pawn: bool) -> Option<GpuLight> {
        let position = self.position?;
        let brightness = o.brightness.unwrap_or(self.brightness);
        let colour = o.colour.unwrap_or(self.colour);
        let radius = o.radius.unwrap_or(self.radius);
        let falloff = o.falloff.unwrap_or(self.falloff);
        if brightness <= 0.0 || radius <= 0.0 || !brightness.is_finite() || !radius.is_finite() {
            return None;
        }
        let spot = self.kind() == Kind::Spot;
        let (cos_inner, cos_outer) = cone_cosines(self.inner_degrees, self.outer_degrees);
        Some(GpuLight {
            position,
            radius,
            colour: colour.map(|c| c * brightness),
            falloff,
            direction: self.direction.unwrap_or([1.0, 0.0, 0.0]),
            cos_inner,
            cos_outer,
            spot,
            world,
            pawn,
        })
    }
}

/// Per-frame values a track sets on a light.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Overrides {
    brightness: Option<f32>,
    colour: Option<[f32; 3]>,
    radius: Option<f32>,
    falloff: Option<f32>,
    lower_brightness: Option<f32>,
    lower_colour: Option<[f32; 3]>,
}

impl Overrides {
    /// Applies `property` = `value` (a float in `[0]`); false where the property has no field here.
    fn set(&mut self, property: &str, value: [f32; 3], lower: bool) -> bool {
        let colour = value.map(|c| c.clamp(0.0, 1.0));
        match property {
            "Brightness" => self.brightness = Some(value[0]),
            "LightColor" => self.colour = Some(colour),
            "Radius" if !lower => self.radius = Some(value[0]),
            "FalloffExponent" if !lower => self.falloff = Some(value[0]),
            "LowerBrightness" if lower => self.lower_brightness = Some(value[0]),
            "LowerColor" if lower => self.lower_colour = Some(colour),
            _ => return false,
        }
        true
    }
}

/// What a property track drives.
#[derive(Debug, Clone, PartialEq)]
pub enum TrackTarget {
    /// A light record (by index into [`DynamicLights::records`]).
    Light(usize),
    Sun(usize),
    Sky(usize),
    /// A fog export, by path in [`SceneFog::exports`] (with its level).
    Fog { level: String, path: String },
    /// Not applied, with why.
    Unapplied(String),
}

/// One Matinee property track.
#[derive(Debug, Clone, PartialEq)]
pub struct PropertyTrack {
    pub level: String,
    pub path: String,
    pub group: String,
    pub actor: String,
    /// `PropertyName` as stored, and the property applied (after the last dot).
    pub property_name: String,
    pub property: String,
    pub target: TrackTarget,
    pub driver: Option<Driver>,
}

/// One Kismet toggle of a light.
#[derive(Debug, Clone, PartialEq)]
pub struct ToggleRecord {
    pub level: String,
    pub op: String,
    pub target: String,
    /// The input linked: 0 Turn On, 1 Turn Off, 2 Toggle.
    pub input: i32,
    pub at_load: bool,
    /// The records it toggles.
    pub records: Vec<usize>,
}

/// What a frame drew.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FrameStats {
    pub candidates: usize,
    pub in_view: usize,
    pub drawn: usize,
    pub world: usize,
    pub pawn: usize,
    pub dropped_by_cap: usize,
    pub tracks_applied: usize,
    pub tracks_gated_off: usize,
}

impl std::fmt::Display for FrameStats {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} candidate lights, {} in view, {} drawn ({} on world, {} on pawns), {} dropped by the cap of {MAX_LIGHTS}; \
             {} tracks applied, {} held by a gate",
            self.candidates, self.in_view, self.drawn, self.world, self.pawn, self.dropped_by_cap, self.tracks_applied,
            self.tracks_gated_off
        )
    }
}

/// The GUID scan's census.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct GuidScan {
    pub exports: usize,
    pub bytes: usize,
    /// Hits by holder class.
    pub by_class: BTreeMap<String, usize>,
}

/// The scene's lights (module documentation).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DynamicLights {
    pub map: String,
    pub records: Vec<LightRecord>,
    /// Default `LightingChannels` by primitive class (world classes and the skeletal mesh), or why not read.
    pub primitive_channels: Vec<(String, Result<Vec<String>, String>)>,
    /// The union of the world classes' channels.
    pub world_channels: Vec<String>,
    pub scan: GuidScan,
    pub tracks: Vec<PropertyTrack>,
    pub toggles: Vec<ToggleRecord>,
    /// The fog as read, for the per-frame rebuild; the serialized sun and sky.
    pub fog: SceneFog,
    sun: Option<(usize, [f32; 3], f32)>,
    sky: Option<(usize, [f32; 3], f32, [f32; 3], f32)>,
    pub errors: Vec<String>,
}

/// A light property value as read.
#[derive(Debug, Clone, PartialEq)]
enum V {
    F(f32),
    B(bool),
    Color([u8; 4]),
    Channels(Vec<String>),
    Matrix([[f32; 4]; 4]),
    Guid([i32; 4]),
    Text(String),
}

type Values = BTreeMap<String, V>;

/// The value of `o`'s property `name` as [`V`] (struct kinds by their layout's leaf name).
fn value_of(space: &ObjectSpace, o: ObjRef, name: &str) -> Option<V> {
    let v = scene::read(space, o, name).ok()??;
    Some(match v {
        Value::Float(f) => V::F(*f),
        Value::Bool(b) => V::B(*b),
        Value::Byte(n) => {
            let class = space.heap.get(o).ok()?.class;
            let p = space.prop(class, name)?;
            match space.classes.decl(p).map(|d| &d.kind) {
                Some(PropKind::Byte { enum_: Some(e) }) => {
                    let values = space.classes.enum_layout(*e)?.values();
                    V::Text(space.names.text(*values.get(usize::from(*n))?).to_string())
                }
                _ => V::Text(n.to_string()),
            }
        }
        Value::Struct(sv) => {
            let layout = space.classes.struct_layout(sv.ty)?;
            let ty = layout.path().as_str().to_string();
            let short = ty.rsplit('.').next().unwrap_or(&ty);
            match short {
                "Color" => {
                    let b = |n: &str| match scene::struct_field(space, v, n) {
                        Some(Value::Byte(x)) => Some(*x),
                        _ => None,
                    };
                    V::Color([b("R")?, b("G")?, b("B")?, b("A")?])
                }
                "Guid" => {
                    let i = |n: &str| match scene::struct_field(space, v, n) {
                        Some(Value::Int(x)) => Some(*x),
                        _ => None,
                    };
                    V::Guid([i("A")?, i("B")?, i("C")?, i("D")?])
                }
                "Matrix" => {
                    let mut m = [[0f32; 4]; 4];
                    for (row, plane) in m.iter_mut().zip(["XPlane", "YPlane", "ZPlane", "WPlane"]) {
                        let p = scene::struct_field(space, v, plane)?;
                        for (slot, c) in row.iter_mut().zip(["X", "Y", "Z", "W"]) {
                            *slot = match scene::struct_field(space, p, c) {
                                Some(Value::Float(x)) => *x,
                                _ => return None,
                            };
                        }
                    }
                    V::Matrix(m)
                }
                "LightingChannelContainer" => {
                    let mut on = Vec::new();
                    for (entry, field) in layout.fields() {
                        let fname = space.names.text(field.name).to_string();
                        if let Some(Value::Bool(true)) = usize::try_from(entry).ok().and_then(|i| sv.fields.get(i)) {
                            on.push(fname);
                        }
                    }
                    V::Channels(on)
                }
                _ => return None,
            }
        }
        _ => return None,
    })
}

fn values_of(space: &ObjectSpace, o: ObjRef) -> Values {
    NAMES.iter().filter_map(|n| value_of(space, o, n).map(|v| (n.to_string(), v))).collect()
}

/// Tagged entries over `base` (a class default's values): the struct kinds by their tag's struct name.
fn values_from_tags(mut base: Values, entries: &[PropEntry]) -> Values {
    for e in entries {
        if !NAMES.contains(&e.name.as_str()) {
            continue;
        }
        let field = |fields: &[PropEntry], n: &str| fields.iter().find(|f| f.name == n).map(|f| f.value.clone());
        let v = match &e.value {
            PropValue::Float(f) => V::F(*f),
            PropValue::Bool(b) => V::B(*b),
            PropValue::Enum(s) => V::Text(s.clone()),
            PropValue::Byte(b) => V::Text(b.to_string()),
            PropValue::Struct { ty, fields, .. } => match ty.as_str() {
                "Color" => {
                    let b = |n| match field(fields, n) {
                        Some(PropValue::Byte(x)) => Some(x),
                        _ => None,
                    };
                    match (b("R"), b("G"), b("B"), b("A")) {
                        (Some(r), Some(g), Some(bl), Some(a)) => V::Color([r, g, bl, a]),
                        _ => continue,
                    }
                }
                "Matrix" => {
                    let mut m = [[0f32; 4]; 4];
                    let mut ok = true;
                    for (row, plane) in m.iter_mut().zip(["XPlane", "YPlane", "ZPlane", "WPlane"]) {
                        match field(fields, plane) {
                            Some(PropValue::Struct { fields: p, .. }) => {
                                for (slot, c) in row.iter_mut().zip(["X", "Y", "Z", "W"]) {
                                    match field(&p, c) {
                                        Some(PropValue::Float(x)) => *slot = x,
                                        _ => ok = false,
                                    }
                                }
                            }
                            _ => ok = false,
                        }
                    }
                    if !ok {
                        continue;
                    }
                    V::Matrix(m)
                }
                "Guid" => match crate::lightmap::guid_of(std::slice::from_ref(e), &e.name) {
                    Some(g) => V::Guid(g),
                    None => continue,
                },
                "LightingChannelContainer" => {
                    // Tagged: a field not serialized keeps the base's (the class default's) value.
                    let mut on: Vec<String> = match base.get(&e.name) {
                        Some(V::Channels(c)) => c.clone(),
                        _ => Vec::new(),
                    };
                    for f in fields {
                        if let PropValue::Bool(b) = f.value {
                            on.retain(|c| *c != f.name);
                            if b {
                                on.push(f.name.clone());
                            }
                        }
                    }
                    V::Channels(on)
                }
                _ => continue,
            },
            _ => continue,
        };
        base.insert(e.name.clone(), v);
    }
    base
}

/// The bytes of a GUID as serialized (A, B, C, D little-endian).
pub fn guid_bytes(g: [i32; 4]) -> [u8; 16] {
    let mut out = [0u8; 16];
    for (k, v) in g.iter().enumerate() {
        out[4 * k..4 * k + 4].copy_from_slice(&v.to_le_bytes());
    }
    out
}

/// The offsets in `bytes` where any of `guids` starts, each with the GUID's index (a 64K-entry first-word filter,
/// then the full 16 bytes).
pub fn find_guids(bytes: &[u8], guids: &HashMap<[u8; 16], Vec<usize>>) -> Vec<(usize, usize)> {
    let mut filter = vec![false; 1 << 16];
    for g in guids.keys() {
        filter[usize::from(u16::from_le_bytes([g[0], g[1]]))] = true;
    }
    let mut out = Vec::new();
    if bytes.len() < 16 {
        return out;
    }
    for at in 0..=bytes.len() - 16 {
        if !filter[usize::from(u16::from_le_bytes([bytes[at], bytes[at + 1]]))] {
            continue;
        }
        let mut key = [0u8; 16];
        key.copy_from_slice(&bytes[at..at + 16]);
        if let Some(ids) = guids.get(&key) {
            out.extend(ids.iter().map(|&i| (at, i)));
        }
    }
    out
}

fn typer(text: &str) -> Option<SchemaTyper> {
    let mut t = SchemaTyper::new_empty();
    t.add_text(text).ok().map(|_| t)
}

fn entry<'a>(fields: &'a [PropEntry], name: &str) -> Option<&'a PropValue> {
    fields.iter().find(|e| e.name == name).map(|e| &e.value)
}

/// One export's class path, path and outer, with `"Class"` for a class object.
fn export_row(pkg: &Package, index: i32) -> Option<(String, String, i32)> {
    let e = pkg.object(index).ok()?;
    let class = if e.class == 0 { String::from("Class") } else { pkg.path_of(e.class).ok()? };
    Some((class, pkg.path_of(index).ok()?, e.outer))
}

/// A linear colour from a [`V::Color`].
fn colour_of(v: Option<&V>) -> Option<[f32; 3]> {
    match v? {
        V::Color(c) => Some(linear_color([c[0], c[1], c[2]])),
        _ => None,
    }
}

impl DynamicLights {
    /// Reads `scene`'s lights through `defs` and `space` (the store and space the scene was loaded with); `lights`
    /// says which are the sun and the sky, `fog` is the scene's fog (kept for the per-frame rebuild).
    pub fn read(defs: &mut DefStore, space: &mut ObjectSpace, scene: &Scene, lights: &SceneLights, fog: &SceneFog) -> DynamicLights {
        let mut out = DynamicLights { map: scene.map.clone(), fog: fog.clone(), ..DynamicLights::default() };
        let base = match defs.class_id(space, LIGHT_COMPONENT) {
            Ok(c) => c,
            Err(e) => {
                out.errors.push(format!("{LIGHT_COMPONENT}: {e}"));
                return out;
            }
        };
        let t0 = std::time::Instant::now();
        out.read_primitive_channels(defs, space);
        let t_channels = t0.elapsed().as_millis();
        let mut is_light: HashMap<String, bool> = HashMap::new();
        for level in &scene.levels {
            let package = level.package;
            let rows: Vec<(i32, String, String, i32)> = {
                let pkg = defs.packages().get(package);
                let count = i32::try_from(pkg.exports.len()).unwrap_or(i32::MAX);
                (1..=count).filter_map(|i| export_row(pkg, i).map(|(c, p, o)| (i, c, p, o))).collect()
            };
            for (index, class, path, outer) in &rows {
                if class == "Class" {
                    continue;
                }
                let light = match is_light.get(class) {
                    Some(b) => *b,
                    None => {
                        let b = defs.class_id(space, class).is_ok_and(|c| space.classes.is_child_of(c, base));
                        is_light.insert(class.clone(), b);
                        b
                    }
                };
                if !light {
                    continue;
                }
                let owner_class = rows.iter().find(|r| r.0 == *outer).map_or_else(String::new, |r| r.1.clone());
                let mut r = LightRecord {
                    level: level.name.clone(),
                    package,
                    index: *index,
                    path: path.clone(),
                    class: class.clone(),
                    owner_index: *outer,
                    owner_class,
                    enabled: true,
                    ..LightRecord::default()
                };
                if !path.starts_with("TheWorld.PersistentLevel.") {
                    r.treatment = Some(Treatment::Template);
                    out.records.push(r);
                    continue;
                }
                out.read_record(defs, space, &mut r);
                out.records.push(r);
            }
        }
        let t_records = t0.elapsed().as_millis();
        out.scan_guids(defs, scene);
        let t_guids = t0.elapsed().as_millis();
        out.read_toggles(defs, scene);
        let t_toggles = t0.elapsed().as_millis();
        out.read_tracks(defs, space, scene);
        let t_tracks = t0.elapsed().as_millis();
        out.classify(lights);
        // BL2_MMO fork: the steps' end times, for diagnosing loads.
        println!(
            "dynamic lights steps (ms, end times): channels {t_channels}, records {t_records}, guids {t_guids}, toggles {t_toggles}, tracks {t_tracks}, classify {}",
            t0.elapsed().as_millis()
        );
        out
    }

    fn read_primitive_channels(&mut self, defs: &mut DefStore, space: &mut ObjectSpace) {
        let mut world: Vec<String> = Vec::new();
        for class in WORLD_PRIMITIVES.iter().chain(&["Engine.SkeletalMeshComponent"]) {
            let read = defs
                .with_class_default(space, class, |s, o| value_of(s, o, "LightingChannels"))
                .map_err(|e| e.to_string())
                .and_then(|v| match v {
                    Some(V::Channels(c)) => Ok(c.into_iter().filter(|x| x != "bInitialized").collect()),
                    _ => Err(String::from("no LightingChannels")),
                });
            if let (Ok(c), true) = (&read, WORLD_PRIMITIVES.contains(class)) {
                for x in c {
                    if !world.contains(x) {
                        world.push(x.clone());
                    }
                }
            }
            self.primitive_channels.push((class.to_string(), read));
        }
        self.world_channels = world;
    }

    /// Reads one placed light's values, owner and pose into `r`.
    fn read_record(&mut self, defs: &mut DefStore, space: &mut ObjectSpace, r: &mut LightRecord) {
        let values = match defs.load_export(space, r.package, r.index, PropertyPrefix::Component) {
            Ok(o) => {
                // The store keeps what its class declares transient at its default (the serialized
                // `CachedParentToWorld` reads as zeros): the tags read straight from the export win over it.
                let mut v = values_of(space, o);
                let pkg = defs.packages().get(r.package);
                if let Ok(tags) = props::read_tagged(pkg, r.index, PropertyPrefix::Component.bytes(), &NoArrayTypes) {
                    v = values_from_tags(v, &tags.entries);
                }
                v
            }
            Err(load) => {
                let anchored = {
                    let pkg = defs.packages().get(r.package);
                    crate::lighting::anchored_tags(pkg, r.index, crate::lighting::DIRECTIONAL_ANCHOR, &[])
                };
                match anchored {
                    Ok((_, entries)) => {
                        let base = defs.with_class_default(space, &r.class, values_of).unwrap_or_default();
                        r.anchored = true;
                        values_from_tags(base, &entries)
                    }
                    Err(e) => {
                        r.treatment = Some(Treatment::NotRead(format!("store load: {load}; anchored tags: {e}")));
                        return;
                    }
                }
            }
        };
        let f = |n: &str, d: f32| match values.get(n) {
            Some(V::F(x)) => *x,
            _ => d,
        };
        let b = |n: &str| match values.get(n) {
            Some(V::B(x)) => Some(*x),
            _ => None,
        };
        r.brightness = f("Brightness", 1.0);
        r.colour = colour_of(values.get("LightColor")).unwrap_or([1.0; 3]);
        r.radius = f("Radius", 0.0);
        r.falloff = f("FalloffExponent", 2.0);
        r.inner_degrees = f("InnerConeAngle", 0.0);
        r.outer_degrees = f("OuterConeAngle", 44.0);
        r.enabled = b("bEnabled").unwrap_or(true);
        r.cast_shadows = b("CastShadows").unwrap_or(false);
        let channels = match values.get("LightingChannels") {
            Some(V::Channels(c)) => c.clone(),
            _ => Vec::new(),
        };
        r.channels_initialised = channels.iter().any(|c| c == "bInitialized");
        r.channels = channels.into_iter().filter(|c| c != "bInitialized").collect();
        r.outside_dynamic = b("bCanAffectDynamicPrimitivesOutsideDynamicChannel").unwrap_or(false);
        r.use_direct_light_map = b("UseDirectLightMap").unwrap_or(false);
        r.force_dynamic = b("bForceDynamicLight").unwrap_or(false);
        r.classification = match values.get("LightAffectsClassification") {
            Some(V::Text(t)) => t.clone(),
            _ => String::new(),
        };
        r.allow_dle = b("bAllowCompositingIntoDLE");
        r.built_into_light_map = b("bHasLightEverBeenBuiltIntoLightMap");
        r.guid = match values.get("LightGuid") {
            Some(V::Guid(g)) if *g != [0; 4] => Some(*g),
            _ => None,
        };
        if let Some(V::Matrix(m)) = values.get("CachedParentToWorld") {
            let w = [m[3][0], m[3][1], m[3][2]];
            let x = [m[0][0], m[0][1], m[0][2]];
            let len = (x[0] * x[0] + x[1] * x[1] + x[2] * x[2]).sqrt();
            let identity_origin = w == [0.0; 3] && r.owner_class == LIGHT_COLLECTION;
            if w.iter().all(|v| v.is_finite()) && !identity_origin {
                r.position = Some(w);
                r.pose_from = String::from("CachedParentToWorld");
            }
            if len > 0.5 && len < 2.0 && x.iter().all(|v| v.is_finite()) {
                r.direction = Some(x.map(|v| v / len));
            }
        }
        // The owner actor: its flags, and its pose where the matrix gave none.
        if r.owner_class != LIGHT_COLLECTION && r.owner_index > 0 {
            match defs.load_export(space, r.package, r.owner_index, PropertyPrefix::PlacedActor) {
                Ok(o) => {
                    r.owner_static = scene::read_bool(space, o, "bStatic").ok();
                    r.owner_movable = scene::read_bool(space, o, "bMovable").ok();
                    if r.position.is_none()
                        && let Ok(l) = scene::read_vector(space, o, "Location")
                    {
                        r.position = Some(l);
                        r.pose_from = String::from("owner Location");
                    }
                    if r.direction.is_none()
                        && let Ok(rot) = scene::read_rotator(space, o, "Rotation")
                    {
                        r.direction = Some(frame::rotator_forward(rot));
                    }
                }
                Err(e) => self.errors.push(format!("{}:{}: owner not loaded: {e}", r.level, r.path)),
            }
        }
    }

    /// The light-map GUID oracle (module documentation).
    fn scan_guids(&mut self, defs: &DefStore, scene: &Scene) {
        let mut guids: HashMap<[u8; 16], Vec<usize>> = HashMap::new();
        for (i, r) in self.records.iter().enumerate() {
            if let Some(g) = r.guid {
                guids.entry(guid_bytes(g)).or_default().push(i);
            }
        }
        if guids.is_empty() {
            return;
        }
        let lights: Vec<(u32, i32)> = self.records.iter().map(|r| (r.package, r.index)).collect();
        for level in &scene.levels {
            let pkg = defs.packages().get(level.package);
            let count = i32::try_from(pkg.exports.len()).unwrap_or(i32::MAX);
            for index in 1..=count {
                if lights.contains(&(level.package, index)) {
                    continue;
                }
                let Ok(e) = pkg.object(index) else { continue };
                let (Ok(at), Ok(size)) = (usize::try_from(e.offset), usize::try_from(e.size)) else { continue };
                let Some(bytes) = pkg.data.get(at..at.saturating_add(size)) else { continue };
                self.scan.exports += 1;
                self.scan.bytes += bytes.len();
                let hits = find_guids(bytes, &guids);
                if hits.is_empty() {
                    continue;
                }
                let class = if e.class == 0 { String::from("Class") } else { pkg.path_of(e.class).unwrap_or_default() };
                let shadow = class.contains("ShadowMap");
                let mut seen: Vec<usize> = Vec::new();
                for (_, i) in hits {
                    if seen.contains(&i) {
                        continue;
                    }
                    seen.push(i);
                    *self.scan.by_class.entry(class.clone()).or_default() += 1;
                    if let Some(r) = self.records.get_mut(i) {
                        if shadow {
                            r.in_shadow_maps += 1;
                        } else {
                            r.in_light_maps += 1;
                        }
                    }
                }
            }
        }
    }

    /// Kismet `SeqAct_Toggle`s that name a light (module documentation).
    fn read_toggles(&mut self, defs: &DefStore, scene: &Scene) {
        let Some(t) = typer(
            "OutputLinks=StructProperty:SeqOpOutputLink\nVariableLinks=StructProperty:SeqVarLink\n\
             Links=StructProperty:SeqOpOutputInputLink\nLinkedVariables=ObjectProperty\n",
        ) else {
            self.errors.push("the toggle schema did not parse".into());
            return;
        };
        let start = PropertyPrefix::Ordinary.bytes();
        for level in &scene.levels {
            let pkg = defs.packages().get(level.package);
            let count = i32::try_from(pkg.exports.len()).unwrap_or(i32::MAX);
            let class = |i: i32| export_row(pkg, i).map(|r| r.0).unwrap_or_default();
            // Inputs a level-load event fires: (op, input).
            let mut at_load: Vec<(i32, i32)> = Vec::new();
            for index in 1..=count {
                if !animated::LOAD_EVENTS.contains(&class(index).as_str()) {
                    continue;
                }
                let Ok(tags) = props::read_tagged(pkg, index, start, &t) else { continue };
                if let Some(PropValue::Array(links)) = entry(&tags.entries, "OutputLinks") {
                    for (desc, targets) in animated::output_links(links) {
                        if animated::LOAD_OUTPUTS.contains(&desc.as_str()) {
                            at_load.extend(targets);
                        }
                    }
                }
            }
            // Inputs any op's output links: (op, input).
            let mut linked: Vec<(i32, i32)> = Vec::new();
            for index in 1..=count {
                if !class(index).contains("Seq") {
                    continue;
                }
                let Ok(tags) = props::read_tagged(pkg, index, start, &t) else { continue };
                if let Some(PropValue::Array(links)) = entry(&tags.entries, "OutputLinks") {
                    for (_, targets) in animated::output_links(links) {
                        linked.extend(targets);
                    }
                }
            }
            for index in 1..=count {
                if class(index) != TOGGLE_OP {
                    continue;
                }
                let Ok(tags) = props::read_tagged(pkg, index, start, &t) else { continue };
                let mut targets: Vec<i32> = Vec::new();
                if let Some(PropValue::Array(links)) = entry(&tags.entries, "VariableLinks") {
                    for l in links {
                        let PropValue::Struct { fields, .. } = l else { continue };
                        if !matches!(entry(fields, "LinkDesc"), Some(PropValue::Str(s)) if s == "Target") {
                            continue;
                        }
                        if let Some(PropValue::Array(vars)) = entry(fields, "LinkedVariables") {
                            for v in vars {
                                let PropValue::Object(var) = v else { continue };
                                if *var <= 0 {
                                    continue;
                                }
                                if let Ok(vt) = props::read_tagged(pkg, *var, start, &NoArrayTypes)
                                    && let Some(PropValue::Object(obj)) = entry(&vt.entries, "ObjValue")
                                    && *obj > 0
                                {
                                    targets.push(*obj);
                                }
                            }
                        }
                    }
                }
                for target in targets {
                    let records: Vec<usize> = self
                        .records
                        .iter()
                        .enumerate()
                        .filter(|(_, r)| r.package == level.package && (r.owner_index == target || r.index == target))
                        .map(|(i, _)| i)
                        .collect();
                    if records.is_empty() {
                        continue;
                    }
                    let path = pkg.path_of(index).unwrap_or_default();
                    let tpath = pkg.path_of(target).unwrap_or_default();
                    let inputs: Vec<i32> = linked.iter().filter(|(o, _)| *o == index).map(|(_, i)| *i).collect();
                    for input in if inputs.is_empty() { vec![-1] } else { inputs } {
                        let load = at_load.contains(&(index, input));
                        self.toggles.push(ToggleRecord {
                            level: level.name.clone(),
                            op: path.clone(),
                            target: tpath.clone(),
                            input,
                            at_load: load,
                            records: records.clone(),
                        });
                    }
                }
            }
        }
        // Applied in read order, before the first frame.
        let toggles = self.toggles.clone();
        for t in toggles.iter().filter(|t| t.at_load) {
            for &i in &t.records {
                if let Some(r) = self.records.get_mut(i) {
                    let now = match t.input {
                        0 => true,
                        1 => false,
                        2 => !r.enabled,
                        _ => continue,
                    };
                    r.enabled = now;
                    r.toggled = Some(now);
                }
            }
        }
    }

    /// The Matinee property tracks (module documentation).
    fn read_tracks(&mut self, defs: &mut DefStore, space: &mut ObjectSpace, scene: &Scene) {
        let matinee = animated::read_matinee(defs, space, scene);
        let (Some(group_typer), Some(float_typer), Some(vector_typer)) = (
            typer("InterpTracks=ObjectProperty\n"),
            typer("Points=StructProperty:InterpCurvePointFloat\n"),
            typer("Points=StructProperty:InterpCurvePointVector\n"),
        ) else {
            self.errors.push("the track schema did not parse".into());
            return;
        };
        let start = PropertyPrefix::Ordinary.bytes();
        let ops: Vec<&OpClock> = matinee.ops.iter().filter(|o| o.data.is_some()).collect();
        // BL2_MMO fork: each package's export rows built once, not once per Matinee op (a level with many ops spent
        // seconds rebuilding the same table).
        let mut rows_of: HashMap<u32, std::rc::Rc<Vec<(i32, String, String, i32)>>> = HashMap::new();
        for op in ops {
            let Some(data) = op.data else { continue };
            let pkg = defs.packages().get(op.package);
            let rows = rows_of
                .entry(op.package)
                .or_insert_with(|| {
                    let count = i32::try_from(pkg.exports.len()).unwrap_or(i32::MAX);
                    std::rc::Rc::new((1..=count).filter_map(|i| export_row(pkg, i).map(|(c, p, o)| (i, c, p, o))).collect())
                })
                .clone();
            for (group, _, _, _) in rows.iter().filter(|r| r.3 == data && r.1 == "Engine.InterpGroup") {
                let tracks: Vec<&(i32, String, String, i32)> =
                    rows.iter().filter(|r| r.3 == *group && PROP_TRACKS.contains(&r.1.as_str())).collect();
                if tracks.is_empty() {
                    continue;
                }
                let group_name = match props::read_tagged(pkg, *group, start, &group_typer) {
                    Ok(t) => match entry(&t.entries, "GroupName") {
                        Some(PropValue::Name(n)) => n.clone(),
                        _ => String::new(),
                    },
                    Err(e) => {
                        self.errors.push(format!("{}:{}: {e}", op.level, pkg.path_of(*group).unwrap_or_default()));
                        continue;
                    }
                };
                // The op's variable link of the group's name, and the actors its object variables hold.
                let mut actors: Vec<i32> = Vec::new();
                for (desc, vars) in &op.links {
                    if *desc != group_name {
                        continue;
                    }
                    for var in vars {
                        if let Ok(vt) = props::read_tagged(pkg, *var, start, &NoArrayTypes)
                            && let Some(PropValue::Object(obj)) = entry(&vt.entries, "ObjValue")
                            && *obj > 0
                        {
                            actors.push(*obj);
                        }
                    }
                }
                for (index, class, path, _) in tracks {
                    let vector = !class.ends_with("FloatProp");
                    let tags = props::read_tagged(pkg, *index, start, if vector { &vector_typer } else { &float_typer });
                    let mut track = PropertyTrack {
                        level: op.level.clone(),
                        path: path.clone(),
                        group: group_name.clone(),
                        actor: String::new(),
                        property_name: String::new(),
                        property: String::new(),
                        target: TrackTarget::Unapplied(String::new()),
                        driver: None,
                    };
                    let tags = match tags {
                        Ok(t) => t,
                        Err(e) => {
                            track.target = TrackTarget::Unapplied(format!("tags: {e}"));
                            self.tracks.push(track);
                            continue;
                        }
                    };
                    track.property_name = match entry(&tags.entries, "PropertyName") {
                        Some(PropValue::Name(n)) => n.clone(),
                        _ => String::new(),
                    };
                    track.property = track.property_name.rsplit('.').next().unwrap_or("").to_string();
                    let curve = match entry(&tags.entries, if vector { "VectorTrack" } else { "FloatTrack" }) {
                        Some(PropValue::Struct { fields, .. }) => animated::curve_from_props(fields),
                        _ => Ok(Default::default()),
                    };
                    let curve = match curve {
                        Ok(c) if !c.keys.is_empty() => c,
                        Ok(_) => {
                            track.target = TrackTarget::Unapplied("the curve has no keys".into());
                            self.tracks.push(track);
                            continue;
                        }
                        Err(e) => {
                            track.target = TrackTarget::Unapplied(format!("curve: {e}"));
                            self.tracks.push(track);
                            continue;
                        }
                    };
                    if !op.started && op.gate.is_none() {
                        track.target = TrackTarget::Unapplied(format!(
                            "its op {} is not started at load nor gated",
                            op.path.rsplit('.').next().unwrap_or(&op.path)
                        ));
                        self.tracks.push(track);
                        continue;
                    }
                    track.driver = Some(Driver {
                        source: Source::Matinee { level: op.level.clone(), track: path.clone(), op: op.path.clone() },
                        parameter: track.property.clone(),
                        vector,
                        curve,
                        clock: op.clock,
                        gate: op.gate.clone(),
                    });
                    if actors.is_empty() {
                        track.target = TrackTarget::Unapplied(format!("the op's link {group_name} names no actor"));
                        self.tracks.push(track);
                        continue;
                    }
                    for actor in &actors {
                        let mut t = track.clone();
                        t.actor = pkg.path_of(*actor).unwrap_or_default();
                        t.target = TrackTarget::Unapplied(format!(
                            "{} ({}) has no host field",
                            t.actor.rsplit('.').next().unwrap_or(&t.actor),
                            export_row(pkg, *actor).map(|r| r.0).unwrap_or_default()
                        ));
                        if let Some(i) = self.records.iter().position(|r| {
                            r.package == op.package && r.owner_index == *actor && r.treatment != Some(Treatment::Template)
                        }) {
                            t.target = TrackTarget::Light(i);
                        } else if let Some(e) = self.fog.exports.iter().find(|e| {
                            e.level == op.level && e.path.starts_with(&format!("{}.", t.actor)) && e.class.ends_with("Component")
                        }) {
                            t.target = TrackTarget::Fog { level: e.level.clone(), path: e.path.clone() };
                        }
                        self.tracks.push(t);
                    }
                }
            }
        }
    }

    /// Treatments and pawn flags; the sun and sky targets.
    fn classify(&mut self, lights: &SceneLights) {
        let sun_actor = lights.sun.as_ref().map(|s| (s.level.clone(), s.path.clone()));
        let sky_path = lights.sky.as_ref().map(|s| (s.level.clone(), s.path.clone()));
        let world = self.world_channels.clone();
        for (i, r) in self.records.iter_mut().enumerate() {
            if matches!(r.treatment, Some(Treatment::Template) | Some(Treatment::NotRead(_))) {
                continue;
            }
            let owner_path = r.path.rsplit_once('.').map(|(a, _)| a.to_string()).unwrap_or_default();
            let kind = r.kind();
            let t = if sun_actor.as_ref() == Some(&(r.level.clone(), owner_path)) && kind == Kind::Directional {
                Treatment::Sun
            } else if sky_path.as_ref() == Some(&(r.level.clone(), r.path.clone())) {
                Treatment::Sky
            } else if !r.enabled {
                Treatment::Disabled
            } else {
                match kind {
                    Kind::Directional => Treatment::Skipped("a directional light other than the scene's sun".into()),
                    Kind::Sky => Treatment::Skipped("a sky light other than the scene's first".into()),
                    Kind::Other => Treatment::Skipped("not a point, spot, directional or sky light".into()),
                    Kind::Point | Kind::Spot => {
                        if r.position.is_none() {
                            Treatment::Skipped("no position read".into())
                        } else if r.baked() {
                            Treatment::Baked
                        } else if r.reaches_world(&world) {
                            Treatment::RunTime
                        } else {
                            Treatment::Skipped("its classification and channels reach no world primitive".into())
                        }
                    }
                }
            };
            r.pawn = r.enabled
                && matches!(kind, Kind::Point | Kind::Spot)
                && r.position.is_some()
                && r.reaches_pawns();
            if t == Treatment::Sun {
                self.sun = lights.sun.as_ref().map(|s| (i, s.color, s.brightness));
            }
            if t == Treatment::Sky {
                self.sky = lights.sky.as_ref().map(|s| (i, s.color, s.brightness, s.lower_color, s.lower_brightness));
            }
            r.treatment = Some(t);
        }
        // Track targets that are the sun or sky.
        for t in &mut self.tracks {
            if let TrackTarget::Light(i) = t.target {
                match self.records.get(i).and_then(|r| r.treatment.clone()) {
                    Some(Treatment::Sun) => t.target = TrackTarget::Sun(i),
                    Some(Treatment::Sky) => t.target = TrackTarget::Sky(i),
                    _ => {}
                }
            }
            // A property with no host field.
            let lower = matches!(t.target, TrackTarget::Sky(_));
            let applies = match &t.target {
                TrackTarget::Light(_) | TrackTarget::Sun(_) | TrackTarget::Sky(_) => {
                    Overrides::default().set(&t.property, [0.0; 3], lower) && !(matches!(t.target, TrackTarget::Sun(_)) && matches!(t.property.as_str(), "Radius" | "FalloffExponent"))
                }
                TrackTarget::Fog { level, path } => self
                    .fog
                    .exports
                    .iter()
                    .find(|e| e.level == *level && e.path == *path)
                    .is_some_and(|e| e.values.iter().any(|(n, _)| *n == t.property)),
                TrackTarget::Unapplied(_) => true,
            };
            if !applies {
                t.target = TrackTarget::Unapplied(format!("{} has no host field on its target", t.property));
            }
        }
    }

    /// The run-time and pawn lights whose overrides `t` sets, as (record, overrides).
    fn overrides_at(&self, t: f64, stats: &mut FrameStats) -> BTreeMap<usize, Overrides> {
        let mut out: BTreeMap<usize, Overrides> = BTreeMap::new();
        for track in &self.tracks {
            let (Some(d), Some(i)) = (&track.driver, match track.target {
                TrackTarget::Light(i) | TrackTarget::Sun(i) | TrackTarget::Sky(i) => Some(i),
                _ => None,
            }) else {
                continue;
            };
            match d.value(t) {
                Some(v) => {
                    let lower = matches!(track.target, TrackTarget::Sky(_));
                    if out.entry(i).or_default().set(&track.property, v, lower) {
                        stats.tracks_applied += 1;
                    }
                }
                None => stats.tracks_gated_off += 1,
            }
        }
        out
    }

    /// The frame's lighting at clock `t` seen through `view_proj` from `eye`: `base` with the tracks applied to the
    /// sun, the sky and the fog, and the run-time light list.
    pub fn apply(&self, base: &Lighting, t: f64, view_proj: &Mat4, eye: [f32; 3]) -> (Lighting, FrameStats) {
        let mut stats = FrameStats::default();
        let mut lit = *base;
        let overrides = self.overrides_at(t, &mut stats);
        if let Some((i, colour, brightness)) = self.sun
            && let Some(o) = overrides.get(&i)
        {
            let c = o.colour.unwrap_or(colour);
            let b = o.brightness.unwrap_or(brightness);
            lit.sun = c.map(|v| v * b);
        }
        if let Some((i, colour, brightness, lower_colour, lower_brightness)) = self.sky
            && let Some(o) = overrides.get(&i)
        {
            let c = o.colour.unwrap_or(colour);
            let b = o.brightness.unwrap_or(brightness);
            let lc = o.lower_colour.unwrap_or(lower_colour);
            let lb = o.lower_brightness.unwrap_or(lower_brightness);
            lit.sky_upper = c.map(|v| v * b);
            lit.sky_lower = lc.map(|v| v * lb);
        }
        // Fog: the exports with the tracks' values, the uniform rebuilt.
        let fog_tracks: Vec<&PropertyTrack> = self.tracks.iter().filter(|t| matches!(t.target, TrackTarget::Fog { .. })).collect();
        if !fog_tracks.is_empty() {
            let mut fog = self.fog.clone();
            for track in fog_tracks {
                let (TrackTarget::Fog { level, path }, Some(d)) = (&track.target, &track.driver) else { continue };
                let Some(v) = d.value(t) else {
                    stats.tracks_gated_off += 1;
                    continue;
                };
                let Some(e) = fog.exports.iter_mut().find(|e| e.level == *level && e.path == *path) else { continue };
                let Some(slot) = e.values.iter_mut().find(|(n, _)| *n == track.property) else { continue };
                slot.1 = match slot.1 {
                    FogValue::Color(_) | FogValue::Linear(_) => {
                        let c = v.map(|x| x.clamp(0.0, 1.0));
                        FogValue::Linear([c[0], c[1], c[2], 1.0])
                    }
                    FogValue::Float(_) => FogValue::Float(v[0]),
                    _ => continue,
                };
                stats.tracks_applied += 1;
            }
            lit.fog = fog.uniform().0;
        }
        // The light list.
        let planes = side_planes(view_proj);
        let mut chosen: Vec<(f32, usize, GpuLight)> = Vec::new();
        for (i, r) in self.records.iter().enumerate() {
            let world = r.treatment == Some(Treatment::RunTime);
            if !(world || r.pawn) {
                continue;
            }
            let o = overrides.get(&i).copied().unwrap_or_default();
            let Some(g) = r.gpu(&o, world, r.pawn) else { continue };
            stats.candidates += 1;
            if !sphere_in_view(&planes, g.position, g.radius) {
                continue;
            }
            stats.in_view += 1;
            let d = [g.position[0] - eye[0], g.position[1] - eye[1], g.position[2] - eye[2]];
            let dist = ((d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt() - g.radius).max(0.0);
            chosen.push((dist, i, g));
        }
        chosen.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        stats.dropped_by_cap = chosen.len().saturating_sub(MAX_LIGHTS);
        let mut list = LightList::default();
        for (k, (_, _, g)) in chosen.into_iter().take(MAX_LIGHTS).enumerate() {
            stats.world += usize::from(g.world);
            stats.pawn += usize::from(g.pawn);
            list.lights[k] = g;
            list.count = k + 1;
        }
        stats.drawn = list.count;
        lit.dynamic = list;
        (lit, stats)
    }

    /// Lane V3-LIGHTENV hook: every light that reaches pawns at clock `t` (tracks applied, positive brightness and
    /// radius), as (record index, shader form), in read order and with no view test, for the pawns' light
    /// environments (`crate::lighting::environment`).
    pub fn pawn_candidates(&self, t: f64) -> Vec<(usize, GpuLight)> {
        let mut stats = FrameStats::default();
        let overrides = self.overrides_at(t, &mut stats);
        self.records
            .iter()
            .enumerate()
            .filter(|(_, r)| r.pawn)
            .filter_map(|(i, r)| {
                let o = overrides.get(&i).copied().unwrap_or_default();
                r.gpu(&o, false, true).map(|g| (i, g))
            })
            .collect()
    }

    /// Records by treatment label.
    pub fn by_treatment(&self) -> BTreeMap<String, usize> {
        let mut m = BTreeMap::new();
        for r in &self.records {
            let label = r.treatment.as_ref().map_or("unclassified", |t| t.label()).to_string();
            *m.entry(label).or_default() += 1;
        }
        m
    }

    /// The census, one line each (prefix-free).
    pub fn census(&self) -> Vec<String> {
        let mut out = Vec::new();
        let placed = self.records.iter().filter(|r| r.treatment != Some(Treatment::Template)).count();
        let mut by_class: BTreeMap<String, (usize, usize)> = BTreeMap::new();
        let mut by_owner: BTreeMap<String, usize> = BTreeMap::new();
        for r in &self.records {
            let e = by_class.entry(r.class.clone()).or_default();
            e.0 += 1;
            e.1 += usize::from(r.treatment == Some(Treatment::Template));
            *by_owner.entry(if r.owner_class.is_empty() { "?".into() } else { r.owner_class.clone() }).or_default() += 1;
        }
        let classes: Vec<String> = by_class.iter().map(|(c, (n, t))| format!("{c} {n} ({t} templates)")).collect();
        let owners: Vec<String> = by_owner.iter().map(|(c, n)| format!("{c} {n}")).collect();
        out.push(format!(
            "dynamic lights {}: {} light components, {placed} placed, {} archetype templates; by class: {}; by owner: {}",
            self.map,
            self.records.len(),
            self.records.len() - placed,
            classes.join(", "),
            owners.join(", ")
        ));
        for (class, c) in &self.primitive_channels {
            match c {
                Ok(c) => out.push(format!("dynamic lights primitive channels {class}: [{}]", c.join(", "))),
                Err(e) => out.push(format!("dynamic lights primitive channels {class}: not read: {e}")),
            }
        }
        out.push(format!("dynamic lights world channels: [{}]", self.world_channels.join(", ")));
        // Values over the placed point and spot lights.
        let ps: Vec<&LightRecord> = self
            .records
            .iter()
            .filter(|r| r.treatment != Some(Treatment::Template) && matches!(r.kind(), Kind::Point | Kind::Spot))
            .collect();
        let count = |f: &dyn Fn(&LightRecord) -> bool| ps.iter().filter(|r| f(r)).count();
        let mut channel_sets: BTreeMap<String, usize> = BTreeMap::new();
        let mut classifications: BTreeMap<String, usize> = BTreeMap::new();
        for r in &ps {
            *channel_sets.entry(format!("[{}]", r.channels.join(", "))).or_default() += 1;
            *classifications.entry(r.classification.clone()).or_default() += 1;
        }
        out.push(format!(
            "dynamic lights point/spot {}: enabled {}, CastShadows {}, UseDirectLightMap {}, bForceDynamicLight {}, \
             bCanAffectDynamicPrimitivesOutsideDynamicChannel {}, bAllowCompositingIntoDLE false {}, \
             bHasLightEverBeenBuiltIntoLightMap {}, anchored reads {}, pose from matrix {}, from owner {}, none {}; \
             channel sets {:?}; LightAffectsClassification {:?}",
            ps.len(),
            count(&|r| r.enabled),
            count(&|r| r.cast_shadows),
            count(&|r| r.use_direct_light_map),
            count(&|r| r.force_dynamic),
            count(&|r| r.outside_dynamic),
            count(&|r| r.allow_dle == Some(false)),
            count(&|r| r.built_into_light_map == Some(true)),
            count(&|r| r.anchored),
            count(&|r| r.pose_from == "CachedParentToWorld"),
            count(&|r| r.pose_from == "owner Location"),
            count(&|r| r.position.is_none()),
            channel_sets,
            classifications
        ));
        let classes: Vec<String> = self.scan.by_class.iter().map(|(c, n)| format!("{c} {n}")).collect();
        out.push(format!(
            "dynamic lights guid oracle: {} exports ({} bytes) scanned; GUID hits by holder class: {}; point/spot lights \
             with a GUID {}, in light maps {}, in shadow maps {}, in neither {}",
            self.scan.exports,
            self.scan.bytes,
            if classes.is_empty() { String::from("none") } else { classes.join(", ") },
            count(&|r| r.guid.is_some()),
            count(&|r| r.in_light_maps > 0),
            count(&|r| r.in_shadow_maps > 0),
            count(&|r| r.guid.is_some() && r.in_light_maps == 0 && r.in_shadow_maps == 0)
        ));
        let withg: Vec<&&LightRecord> = ps.iter().filter(|r| r.guid.is_some()).collect();
        let agree = |rule: bool, maps: bool| withg.iter().filter(|r| r.rule_static_lighting() == rule && (r.in_light_maps > 0) == maps).count();
        out.push(format!(
            "dynamic lights UE3 rule vs light maps (point/spot with a GUID): rule static and in light maps {}, rule static \
             not in light maps {}, rule not static in light maps {}, rule not static not in light maps {}",
            agree(true, true),
            agree(true, false),
            agree(false, true),
            agree(false, false)
        ));
        let treatments: Vec<String> = self.by_treatment().iter().map(|(t, n)| format!("{t} {n}")).collect();
        out.push(format!(
            "dynamic lights treatment: {}; pawn-affecting {}; run-time unshadowed (a static shadow map exists, not sampled) {}",
            treatments.join(", "),
            self.records.iter().filter(|r| r.pawn).count(),
            self.records.iter().filter(|r| r.treatment == Some(Treatment::RunTime) && r.in_shadow_maps > 0).count()
        ));
        let mut skipped: BTreeMap<String, usize> = BTreeMap::new();
        for r in &self.records {
            match &r.treatment {
                Some(Treatment::Skipped(w)) => *skipped.entry(w.clone()).or_default() += 1,
                Some(Treatment::NotRead(w)) => *skipped.entry(format!("not read: {w}")).or_default() += 1,
                _ => {}
            }
        }
        for (w, n) in skipped {
            out.push(format!("dynamic lights skipped {n}: {w}"));
        }
        for r in self.records.iter().filter(|r| {
            matches!(r.treatment, Some(Treatment::RunTime) | Some(Treatment::Disabled) | Some(Treatment::Sun) | Some(Treatment::Sky))
                || r.toggled.is_some()
                || (r.owner_class != LIGHT_COLLECTION && r.treatment != Some(Treatment::Template))
        }) {
            out.push(format!(
                "dynamic lights light {}:{} {} (owner {}): {}; brightness {} colour ({:.3}, {:.3}, {:.3}) radius {} falloff {} \
                 cone {}/{}, enabled {}{}, channels [{}], UseDirectLightMap {}, owner static {:?} movable {:?}, light maps {} \
                 shadow maps {}, pawns {}, at {}",
                r.level,
                r.path,
                r.class,
                r.owner_class,
                r.treatment.as_ref().map_or("?", |t| t.label()),
                r.brightness,
                r.colour[0],
                r.colour[1],
                r.colour[2],
                r.radius,
                r.falloff,
                r.inner_degrees,
                r.outer_degrees,
                r.enabled,
                r.toggled.map_or(String::new(), |t| format!(" (toggled {} at load)", if t { "on" } else { "off" })),
                r.channels.join(", "),
                r.use_direct_light_map,
                r.owner_static,
                r.owner_movable,
                r.in_light_maps,
                r.in_shadow_maps,
                r.pawn,
                r.position.map_or(String::from("?"), |p| format!("[{:.0}, {:.0}, {:.0}]", p[0], p[1], p[2]))
            ));
        }
        for t in &self.toggles {
            let action = match t.input {
                0 => "Turn On",
                1 => "Turn Off",
                2 => "Toggle",
                -1 => "(no op links it)",
                _ => "another input",
            };
            out.push(format!(
                "dynamic lights toggle {}:{} {action} {} ({} lights): {}",
                t.level,
                t.op,
                t.target,
                t.records.len(),
                if t.at_load { "fired at load, applied" } else { "not fired at load, not applied" }
            ));
        }
        if self.toggles.is_empty() {
            out.push(String::from("dynamic lights toggles: no SeqAct_Toggle names a light"));
        }
        let applied = self.tracks.iter().filter(|t| !matches!(t.target, TrackTarget::Unapplied(_))).count();
        out.push(format!("dynamic lights tracks: {} property tracks in the levels' Matinee data, {applied} applied", self.tracks.len()));
        for t in &self.tracks {
            let target = match &t.target {
                TrackTarget::Light(i) => format!("light {}", self.records.get(*i).map_or("?", |r| r.path.as_str())),
                TrackTarget::Sun(_) => String::from("the sun (applied)"),
                TrackTarget::Sky(_) => String::from("the sky light (applied)"),
                TrackTarget::Fog { path, .. } => format!("fog {path} (applied)"),
                TrackTarget::Unapplied(why) => format!("not applied: {why}"),
            };
            let clock = t.driver.as_ref().map_or(String::new(), |d| {
                format!(
                    "; clock start {} rate {} length {} looping {}{}, {} keys",
                    d.clock.start,
                    d.clock.rate,
                    d.clock.length,
                    d.clock.looping,
                    if d.gate.is_some() { ", gated" } else { "" },
                    d.curve.keys.len()
                )
            });
            out.push(format!(
                "dynamic lights track {}:{} group {} actor {} property {:?}: {target}{clock}",
                t.level,
                t.path.rsplit("Main_Sequence.").next().unwrap_or(&t.path),
                t.group,
                if t.actor.is_empty() { "-" } else { t.actor.rsplit('.').next().unwrap_or(&t.actor) },
                t.property_name
            ));
        }
        for e in &self.errors {
            out.push(format!("dynamic lights refused {e}"));
        }
        out
    }

    /// One line for a frame at clock `t`: the stats and the sun, sky and fog the tracks gave.
    pub fn view_line(&self, lit: &Lighting, stats: &FrameStats) -> String {
        let fog: Vec<String> = lit
            .fog
            .layers
            .iter()
            .flatten()
            .map(|l| format!("height {} density {} inscatter ({:.3}, {:.3}, {:.3})", l.height, l.density, l.inscatter[0], l.inscatter[1], l.inscatter[2]))
            .collect();
        format!(
            "{stats}; sun ({:.3}, {:.3}, {:.3}), sky upper ({:.3}, {:.3}, {:.3}) lower ({:.3}, {:.3}, {:.3}), fog [{}]",
            lit.sun[0],
            lit.sun[1],
            lit.sun[2],
            lit.sky_upper[0],
            lit.sky_upper[1],
            lit.sky_upper[2],
            lit.sky_lower[0],
            lit.sky_lower[1],
            lit.sky_lower[2],
            fog.join("; ")
        )
    }
}

/// The view's left, right, bottom and top planes from a column-major `view_proj` (rows 3 +- 0 and 3 +- 1): each
/// `(a, b, c, d)` with `a x + b y + c z + d >= 0` inside. Independent of the depth convention.
pub fn side_planes(m: &Mat4) -> [[f32; 4]; 4] {
    let row = |r: usize| [m.cols[0][r], m.cols[1][r], m.cols[2][r], m.cols[3][r]];
    let (r0, r1, r3) = (row(0), row(1), row(3));
    let add = |a: [f32; 4], b: [f32; 4], s: f32| [a[0] + s * b[0], a[1] + s * b[1], a[2] + s * b[2], a[3] + s * b[3]];
    [add(r3, r0, 1.0), add(r3, r0, -1.0), add(r3, r1, 1.0), add(r3, r1, -1.0)]
}

/// Whether a sphere is not wholly outside any of `planes`.
pub fn sphere_in_view(planes: &[[f32; 4]; 4], centre: [f32; 3], radius: f32) -> bool {
    planes.iter().all(|p| {
        let len = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
        len <= 0.0 || p[0] * centre[0] + p[1] * centre[1] + p[2] * centre[2] + p[3] >= -radius * len
    })
}

// ---------------------------------------------------------------------------------------------------- the census command

/// `ow-host --game DIR --lights-census MAP [MAP]...`.
#[derive(Debug, Clone, PartialEq)]
pub struct CensusArgs {
    pub game: std::path::PathBuf,
    pub maps: Vec<String>,
}

/// Parses `--lights-census`'s arguments.
pub fn parse_args(args: &[std::ffi::OsString]) -> Result<CensusArgs, String> {
    let (mut game, mut maps, mut on) = (None, Vec::new(), false);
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
            "--lights-census" => on = true,
            flag if flag.starts_with("--") => return Err(format!("--lights-census takes --game and maps, not {flag}")),
            map if on => maps.push(map.to_string()),
            other => return Err(format!("unknown argument {other}")),
        }
    }
    if maps.is_empty() {
        return Err("--lights-census needs at least one map name".into());
    }
    Ok(CensusArgs { game: game.ok_or("--game is required")?, maps })
}

/// Prints each map's census.
pub fn run(args: &CensusArgs) -> std::process::ExitCode {
    let mut code = std::process::ExitCode::SUCCESS;
    for map in &args.maps {
        match run_map(args, map) {
            Ok(lines) => lines.iter().for_each(|l| println!("{l}")),
            Err(e) => {
                eprintln!("ow-host --lights-census: {map}: {e}");
                code = std::process::ExitCode::from(1);
            }
        }
    }
    code
}

fn run_map(args: &CensusArgs, map: &str) -> Result<Vec<String>, String> {
    use ow_core::{PackageName, ParityMode};
    use ow_defs::identity::IdentityPolicy;
    let install = crate::find_install(&args.game).map_err(|e| e.to_string())?;
    let (map, map_file) = crate::movement::sanctuary::resolve_map(&install.cooked, map).map_err(|e| e.to_string())?;
    let name = PackageName::parse(&map).map_err(|_| format!("{map:?} is not a package name"))?;
    let mut defs = DefStore::open(install.cooked.clone(), IdentityPolicy::FirstInScanOrder, ParityMode::Off)
        .map_err(|e| e.to_string())?;
    let mut space = ObjectSpace::new();
    let assets = crate::scene::SceneAssets::new(install.cooked.clone());
    let scene = Scene::load_at(&mut defs, &mut space, &assets, &name, map_file.as_deref())
        .map_err(|e| format!("loading {map}: {e}"))?;
    let lights = SceneLights::read(&mut defs, &mut space, &scene);
    let fog = SceneFog::read(&mut defs, &mut space, &scene);
    let dynamic = DynamicLights::read(&mut defs, &mut space, &scene, &lights, &fog);
    let mut out = dynamic.census();
    // The tracks' values at the clock's start, through the serialized lighting.
    let base = Lighting::from_scene(&lights);
    let base = Lighting { fog: fog.uniform().0, ..base };
    let identity = Mat4 { cols: [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]] };
    let (lit, stats) = dynamic.apply(&base, 0.0, &identity, [0.0; 3]);
    out.push(format!(
        "dynamic lights at clock 0: serialized sun ({:.3}, {:.3}, {:.3}) exposure {}; {}",
        base.sun[0],
        base.sun[1],
        base.sun[2],
        base.exposure,
        dynamic.view_line(&lit, &stats)
    ));
    Ok(out)
}

#[cfg(test)]
mod tests;
