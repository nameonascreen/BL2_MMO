//! Owner: lane V3-SHADOWS (BL2_MMO fork, visual parity plan). Dynamic shadows from the dominant directional light for
//! the things that move: pawns (skinned, `crate::anim::gpu`) and movers (`crate::draw::movers`). The static world's
//! shadows stay baked (the dominant light's shadow maps on static meshes, terrain and BSP); this module adds the
//! shadows those maps cannot hold.
//!
//! AI-assisted (Claude Code). Written from the packages as the repo's readers decode them (the definition store, the
//! anchored tag stream of the dominant light's component, `crate::lighting::anchored_tags`) and from UE3's public
//! documentation of its shadow settings (the UDK "Shadowing Reference": dynamic shadows of dominant lights, light
//! environment shadows, modulated versus normal shadows, PCF filter quality); not from any listing or shader dump of
//! BL2. No bl-sdk live read and no REA decode were available to this lane (neither is installed here). Decision:
//! `docs/decisions/2026-12/2026-12-06-*-dynamic-shadows-*`.
//!
//! **What is read** ([`ShadowSettings::read`], [`SceneShadows::read`]):
//! - the dominant directional light's component (the one `crate::lighting::SceneLights` reads): its shadow
//!   properties ([`LIGHT_FIELDS`]) from the class defaults of its class, with the values its anchored tag stream
//!   serializes over them;
//! - every placed static mesh component of the scene (`crate::scene::Placement`), loaded through the store at the
//!   component prefix: [`PRIMITIVE_FIELDS`] and, through its `LightEnvironment`, the light environment's
//!   [`ENVIRONMENT_FIELDS`]; counted by owner kind (mover or static) and, for movers, kept as casters;
//! - each drawn pawn's archetype: its `Mesh` component's [`PRIMITIVE_FIELDS`] and its light environment's
//!   [`ENVIRONMENT_FIELDS`].
//! A name the class does not declare is reported as "not declared" and its UE3 default stands in (UNVERIFIED).
//!
//! **The rule** (UE3's public behaviour, UNVERIFIED for BL2). A primitive casts a dynamic shadow from the dominant
//! light when the light has `CastShadows` and `CastDynamicShadows`, and the primitive has `CastShadow` and
//! `bCastDynamicShadow` and is not `bSelfShadowOnly`. Its light environment does not decide it: UE3 documents that a
//! dominant light is never composited into a light environment but lights and shadows the dynamic primitive itself
//! (a whole-scene dynamic shadow within `WholeSceneDynamicShadowRadius`), so a light environment's `bCastShadows`
//! governs the composite shadow of the lights it gathers, not this one. Every placed pawn of Sanctuary has a light
//! environment with `bCastShadows` false and a mesh with `CastShadow` and `bCastDynamicShadow` true; read the other
//! way, no pawn would cast at all. Light environment values are reported in the census. Static primitives never cast
//! here: their shadow is in the baked maps.
//!
//! **One cascade fitted to the casters** ([`fit`]), not per-object projected shadows: one depth map from the
//! dominant light, an orthographic box fitted each frame around the bounding spheres of the casters within the fade
//! distance of the camera. Why: the casters in view are few (Sanctuary's pawns and movers), one map keeps a single
//! pass, a single binding in three shaders and one PCF rule, and it gives pawn-on-pawn and mover-on-pawn shadows that
//! per-object maps would need an atlas and a receiver pass per object for. UE3 draws a light environment's shadow as
//! a per-object projected shadow; with few casters near the camera the fitted cascade's texel is as small (it
//! shrinks to the casters' box), so the difference is in cost, not in the look. A host choice, UNVERIFIED.
//!
//! **Receivers** (the scene shader's `fs_main`, the terrain's `fs_terrain`, the skin shader): [`SHADER`]'s
//! `dyn_shadow` projects the fragment (pushed out along its normal by a texel and a half against acne) into the map
//! and takes a PCF average of comparison taps (`ShadowFilterQuality`: low one bilinear tap, medium 3x3, high 5x5;
//! UE3's public filter sizes are not read, UNVERIFIED), faded to lit over the last fifth of the fade distance. A
//! normal-mode light darkens only the sun term: the baked visibility becomes `min(baked, dynamic)`, so a pawn
//! standing in a baked shadow does not darken it twice. A modulated light (`LightShadowMode` naming a modulated mode)
//! instead multiplies the lit colour by `ModShadowColor` where the shadow falls, only as far as the baked visibility
//! says the sun reached (no double shadow). `ModShadowFadeoutTime` and `ModShadowFadeoutExponent` fade a modulated
//! shadow in time as UE3's light environments change; they are read and reported, not applied (a capture is a still).
//!
//! **Determinism.** The fit uses the casters' poses and the camera only; captures fix both per frame, so the same
//! frame draws the same bytes.
//!
//! Status: UNVERIFIED as the game's shadows ("the host drew this"). No real-game reference was compared.

use ow_defs::DefStore;
use ow_object::heap::ObjectSpace;
use ow_object::ids::{ObjRef, PropAddr};
use ow_object::prefix::PropertyPrefix;
use ow_object::value::Value;
use ow_package::props::{PropEntry, PropValue};

use crate::draw::{BatchKey, DrawPlan};
use crate::frame::Mat4;
use crate::lighting::SceneLights;
use crate::scene::{ExportKey, Scene};

/// The shadow depth map's width and height, texels.
pub const MAP_SIZE: u32 = 2048;
/// The shadow depth map's format.
pub const MAP_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// Bytes the shadow adds to the per-frame uniforms, after the run-time lights: the light's view-projection, then
/// (enabled, fade start, fade end, texel size uu), (modulate colour, mode), (PCF radius, depth bias, 0, 0).
pub const SHADOW_BYTES: usize = 64 + 3 * 16;
/// The fade distance where the light sets no `WholeSceneDynamicShadowRadius`: UE3's light environment default
/// `ShadowDistance` would apply per object; this host value stands in (UNVERIFIED).
pub const DEFAULT_FADE_DISTANCE: f32 = 4000.0;
/// The fraction of the fade distance over which a shadow fades out at its end (a host choice, UNVERIFIED).
pub const FADE_FRACTION: f32 = 0.2;
/// Margin added to a pawn's bind-pose bounding sphere for animation (a host choice).
pub const PAWN_MARGIN: f32 = 1.25;

/// The dominant light's shadow properties read (module documentation).
pub const LIGHT_FIELDS: &[&str] = &[
    "CastShadows",
    "CastStaticShadows",
    "CastDynamicShadows",
    "bCastCompositeShadow",
    "bAffectCompositeShadowDirection",
    "LightShadowMode",
    "ShadowProjectionTechnique",
    "ShadowFilterQuality",
    "ModShadowColor",
    "ModShadowFadeoutTime",
    "ModShadowFadeoutExponent",
    "MinShadowResolution",
    "MaxShadowResolution",
    "ShadowFadeResolution",
    "WholeSceneDynamicShadowRadius",
    "NumWholeSceneDynamicShadowCascades",
    "CascadeDistributionExponent",
];

/// A primitive's shadow flags read (module documentation).
pub const PRIMITIVE_FIELDS: &[&str] = &[
    "CastShadow",
    "bCastDynamicShadow",
    "bSelfShadowOnly",
    "bNoModSelfShadow",
    "bAcceptsDynamicDominantLightShadows",
    "bCastHiddenShadow",
    "LightEnvironment",
];

/// A light environment's shadow settings read (module documentation).
pub const ENVIRONMENT_FIELDS: &[&str] = &[
    "bEnabled",
    "bCastShadows",
    "bDynamic",
    "ShadowDistance",
    "LightShadowMode",
    "ShadowFilterQuality",
    "ModShadowFadeoutTime",
    "ModShadowFadeoutExponent",
    "bCompositeShadowsFromDynamicLights",
    "bForceCompositeAllLights",
    "bUseBooleanEnvironmentShadowing",
    "bShadowFromEnvironment",
    "MinShadowResolution",
    "MaxShadowResolution",
];

// ------------------------------------------------------------------------------------------------- reading values

/// One read property value.
#[derive(Debug, Clone, PartialEq)]
pub enum Field {
    Bool(bool),
    Float(f32),
    Int(i32),
    /// An enum value's name (or a byte's number where the enum is unknown).
    Enum(String),
    /// A `Color`: R, G, B, A bytes.
    Colour([u8; 4]),
    /// A `LinearColor`: R, G, B, A floats.
    LinearColour([f32; 4]),
    /// An object reference: whether it is set.
    Object(bool),
    /// Anything else, by kind.
    Other(String),
}

impl Field {
    pub fn text(&self) -> String {
        match self {
            Field::Bool(b) => b.to_string(),
            Field::Float(f) => ow_core::fmt::fmt_f(f64::from(*f), 3),
            Field::Int(i) => i.to_string(),
            Field::Enum(s) => s.clone(),
            Field::Colour(c) => format!("({},{},{},{})", c[0], c[1], c[2], c[3]),
            Field::LinearColour(c) => {
                format!("({})", c.iter().map(|v| ow_core::fmt::fmt_f(f64::from(*v), 3)).collect::<Vec<_>>().join(","))
            }
            Field::Object(set) => String::from(if *set { "set" } else { "None" }),
            Field::Other(k) => format!("<{k}>"),
        }
    }
}

/// Where a value came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// Serialized in the export's tags.
    Serialized,
    /// The class default (or the archetype's value, through the store).
    Default,
    /// The class declares no such property.
    NotDeclared,
}

/// Named values, in the order of their name list.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Fields(pub Vec<(String, Option<Field>, Option<Source>)>);

impl Fields {
    pub fn get(&self, name: &str) -> Option<&Field> {
        self.0.iter().find(|(n, _, _)| n == name).and_then(|(_, v, _)| v.as_ref())
    }

    pub fn bool_or(&self, name: &str, default: bool) -> bool {
        match self.get(name) {
            Some(Field::Bool(b)) => *b,
            _ => default,
        }
    }

    pub fn float_or(&self, name: &str, default: f32) -> f32 {
        match self.get(name) {
            Some(Field::Float(f)) => *f,
            Some(Field::Int(i)) => *i as f32,
            _ => default,
        }
    }

    pub fn enum_or(&self, name: &str, default: &str) -> String {
        match self.get(name) {
            Some(Field::Enum(s)) => s.clone(),
            _ => default.to_string(),
        }
    }

    /// `name=value` pairs, separated by spaces (`-` for not declared).
    pub fn line(&self) -> String {
        self.0
            .iter()
            .map(|(n, v, s)| {
                let v = match (v, s) {
                    (_, Some(Source::NotDeclared)) => String::from("-"),
                    (Some(v), _) => v.text(),
                    (None, _) => String::from("?"),
                };
                format!("{n}={v}")
            })
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// The value name of byte `n` of the enum property `name` of `o`'s class, if the property is an enum byte.
fn enum_name(space: &ObjectSpace, o: ObjRef, name: &str, n: u8) -> Option<String> {
    let class = space.heap.get(o).ok()?.class;
    let p = space.prop(class, name)?;
    let Some(ow_object::layout::PropKind::Byte { enum_: Some(e) }) = space.classes.decl(p).map(|d| &d.kind) else {
        return None;
    };
    let values = space.classes.enum_layout(*e)?.values();
    let value = values.get(usize::from(n))?;
    Some(space.names.text(*value).to_string())
}

fn struct_value<'v>(space: &ObjectSpace, v: &'v Value, name: &str) -> Option<&'v Value> {
    let s = v.as_struct()?;
    let layout = space.classes.struct_layout(s.ty)?;
    let (entry, _) = layout.field(space.names.find(name)?)?;
    s.fields.get(usize::try_from(entry).ok()?)
}

/// Property `name` of loaded object `o` as a [`Field`]; `None` where the class does not declare it.
pub fn field_of(space: &ObjectSpace, o: ObjRef, name: &str) -> Option<Field> {
    let class = space.heap.get(o).ok()?.class;
    let p = space.prop(class, name)?;
    let v = space.read(o, PropAddr::scalar(p)).ok()?;
    Some(match v {
        Value::Bool(b) => Field::Bool(*b),
        Value::Float(f) => Field::Float(*f),
        Value::Int(i) => Field::Int(*i),
        Value::Byte(b) => Field::Enum(enum_name(space, o, name, *b).unwrap_or_else(|| b.to_string())),
        Value::Object(r) => Field::Object(r.is_some()),
        Value::Struct(_) => match ["R", "G", "B", "A"].map(|c| struct_value(space, v, c)) {
            [Some(Value::Byte(r)), Some(Value::Byte(g)), Some(Value::Byte(b)), Some(Value::Byte(a))] => {
                Field::Colour([*r, *g, *b, *a])
            }
            [Some(Value::Float(r)), Some(Value::Float(g)), Some(Value::Float(b)), Some(Value::Float(a))] => {
                Field::LinearColour([*r, *g, *b, *a])
            }
            _ => Field::Other(String::from("struct")),
        },
        other => Field::Other(other.kind_name().to_string()),
    })
}

/// A serialized tag's value as a [`Field`].
pub fn field_of_tag(value: &PropValue) -> Field {
    match value {
        PropValue::Bool(b) => Field::Bool(*b),
        PropValue::Float(f) => Field::Float(*f),
        PropValue::Int(i) => Field::Int(*i),
        PropValue::Byte(b) => Field::Enum(b.to_string()),
        PropValue::Enum(s) => Field::Enum(s.clone()),
        PropValue::Object(r) => Field::Object(*r != 0),
        PropValue::Struct { fields, .. } => {
            let byte = |c: &str| {
                fields.iter().find_map(|f| match (f.name.as_str(), &f.value) {
                    (n, PropValue::Byte(b)) if n == c => Some(*b),
                    _ => None,
                })
            };
            let float = |c: &str| {
                fields.iter().find_map(|f| match (f.name.as_str(), &f.value) {
                    (n, PropValue::Float(v)) if n == c => Some(*v),
                    _ => None,
                })
            };
            match ([byte("R"), byte("G"), byte("B"), byte("A")], [float("R"), float("G"), float("B"), float("A")]) {
                ([Some(r), Some(g), Some(b), Some(a)], _) => Field::Colour([r, g, b, a]),
                (_, [Some(r), Some(g), Some(b), Some(a)]) => Field::LinearColour([r, g, b, a]),
                _ => Field::Other(String::from("struct")),
            }
        }
        _ => Field::Other(String::from("value")),
    }
}

/// `names` of loaded object `o`, through the store (archetype and class defaults applied).
pub fn fields_of(space: &ObjectSpace, o: ObjRef, names: &[&str]) -> Fields {
    Fields(
        names
            .iter()
            .map(|n| match field_of(space, o, n) {
                Some(v) => (n.to_string(), Some(v), Some(Source::Default)),
                None => (n.to_string(), None, Some(Source::NotDeclared)),
            })
            .collect(),
    )
}

/// `base` (class defaults) with the serialized `tags` over it.
pub fn fields_with_tags(mut base: Fields, tags: &[PropEntry]) -> Fields {
    for (name, value, source) in &mut base.0 {
        if let Some(e) = tags.iter().find(|e| e.name == *name && e.index == 0) {
            *value = Some(field_of_tag(&e.value));
            *source = Some(Source::Serialized);
        }
    }
    base
}

// ------------------------------------------------------------------------------------------- the light's settings

/// The dominant light's shadow settings, and what the module draws with them.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ShadowSettings {
    /// The light's component path and class, and the values read (`None` with no dominant light).
    pub light: Option<(String, String)>,
    pub fields: Fields,
    /// Every serialized tag name of the component (for the census).
    pub serialized: Vec<String>,
    /// What could not be read.
    pub error: Option<String>,
    /// The derived drawing values.
    pub enabled: bool,
    pub modulated: bool,
    /// Linear `ModShadowColor` (a `LinearColor` as read; an `FColor` over 255 to the power 2.2, as
    /// `crate::lighting::linear_color`).
    pub mod_colour: [f32; 3],
    pub fade_distance: f32,
    /// PCF radius in taps: 0 (one bilinear tap), 1 (3x3), 2 (5x5).
    pub pcf_radius: u32,
}

/// The light shadow modes read as modulated (UE3's `LightShadow_Modulate`, `LightShadow_ModulateBetter`; BL2's
/// `SLS_ModShadow` by its name).
pub fn is_modulated(mode: &str) -> bool {
    let m = mode.to_ascii_lowercase();
    m.contains("modulate") || m.contains("modshadow")
}

/// The PCF radius for a `ShadowFilterQuality` value (module documentation; UNVERIFIED).
pub fn pcf_radius(quality: &str) -> u32 {
    let q = quality.to_ascii_lowercase();
    if q.ends_with("low") {
        0
    } else if q.ends_with("high") || q.ends_with("ultra") {
        2
    } else {
        1
    }
}

impl ShadowSettings {
    /// Reads the shadow settings of the dominant directional light `lights` found.
    pub fn read(defs: &mut DefStore, space: &mut ObjectSpace, scene: &Scene, lights: &SceneLights) -> ShadowSettings {
        let mut out = ShadowSettings { fade_distance: DEFAULT_FADE_DISTANCE, pcf_radius: 1, ..Default::default() };
        let Some(sun) = &lights.sun else {
            out.error = Some(String::from("no dominant directional light"));
            return out;
        };
        let Some(level) = scene.levels.iter().find(|l| l.name == sun.level) else {
            out.error = Some(format!("the light's level {} is not loaded", sun.level));
            return out;
        };
        let package = level.package;
        let found = {
            let pkg = defs.packages().get(package);
            let count = i32::try_from(pkg.exports.len()).unwrap_or(i32::MAX);
            let actor = (1..=count).find(|&i| pkg.path_of(i).ok().as_deref() == Some(sun.path.as_str()));
            actor.and_then(|a| {
                (1..=count).find_map(|i| {
                    let e = pkg.object(i).ok()?;
                    let class = pkg.path_of(e.class).ok()?;
                    (e.outer == a && class.ends_with("LightComponent")).then(|| (i, class, pkg.path_of(i).unwrap_or_default()))
                })
            })
        };
        let Some((component, class, path)) = found else {
            out.error = Some(format!("{}: no light component inside the actor", sun.path));
            return out;
        };
        let base = defs
            .with_class_default(space, &class, |s, o| fields_of(s, o, LIGHT_FIELDS))
            .map_err(|e| e.to_string());
        let anchored = {
            let pkg = defs.packages().get(package);
            crate::lighting::anchored_tags(pkg, component, crate::lighting::DIRECTIONAL_ANCHOR, &[])
        };
        match (base, anchored) {
            (Ok(base), Ok((_, tags))) => {
                out.serialized = tags.iter().map(|e| e.name.clone()).collect();
                out.fields = fields_with_tags(base, &tags);
            }
            (Ok(base), Err(e)) => {
                out.error = Some(format!("tags: {e}"));
                out.fields = base;
            }
            (Err(e), _) => out.error = Some(format!("class default {class}: {e}")),
        }
        out.light = Some((path, class));
        out.derive();
        out
    }

    /// The drawing values from the fields (module documentation).
    pub fn derive(&mut self) {
        let f = &self.fields;
        self.enabled = self.light.is_some() && f.bool_or("CastShadows", true) && f.bool_or("CastDynamicShadows", true);
        self.modulated = is_modulated(&f.enum_or("LightShadowMode", ""));
        self.mod_colour = match f.get("ModShadowColor") {
            Some(Field::Colour(c)) => crate::lighting::linear_color([c[0], c[1], c[2]]),
            Some(Field::LinearColour(c)) => [c[0], c[1], c[2]],
            _ => [0.0; 3],
        };
        let radius = f.float_or("WholeSceneDynamicShadowRadius", 0.0);
        self.fade_distance = if radius > 0.0 { radius } else { DEFAULT_FADE_DISTANCE };
        self.pcf_radius = pcf_radius(&f.enum_or("ShadowFilterQuality", "SFQ_Medium"));
    }

    pub fn line(&self) -> String {
        match &self.light {
            None => format!("shadows light: none ({})", self.error.as_deref().unwrap_or("not read")),
            Some((path, class)) => format!(
                "shadows light {path} ({class}): {}; serialized tags: {}{}",
                self.fields.line(),
                self.serialized.join(","),
                self.error.as_ref().map(|e| format!("; error: {e}")).unwrap_or_default()
            ),
        }
    }

    pub fn drawn_line(&self) -> String {
        format!(
            "shadows drawn: enabled {}, mode {}, mod colour ({:.3},{:.3},{:.3}), fade distance {} uu ({}), PCF {}x{}, map {}x{}",
            self.enabled,
            if self.modulated { "modulated" } else { "normal (sun term)" },
            self.mod_colour[0],
            self.mod_colour[1],
            self.mod_colour[2],
            self.fade_distance,
            if self.fields.float_or("WholeSceneDynamicShadowRadius", 0.0) > 0.0 {
                "WholeSceneDynamicShadowRadius"
            } else {
                "host default"
            },
            2 * self.pcf_radius + 1,
            2 * self.pcf_radius + 1,
            MAP_SIZE,
            MAP_SIZE
        )
    }
}

// ----------------------------------------------------------------------------------------------------- the casters

/// Whether a primitive with `prim` flags casts the dominant light's dynamic shadow (module documentation, "The
/// rule"). `Err` names why not. Its light environment does not decide it (it is reported in the census).
pub fn casts(prim: &Fields) -> Result<(), &'static str> {
    if !prim.bool_or("CastShadow", true) {
        return Err("CastShadow false");
    }
    if !prim.bool_or("bCastDynamicShadow", true) {
        return Err("bCastDynamicShadow false");
    }
    if prim.bool_or("bSelfShadowOnly", false) {
        return Err("bSelfShadowOnly");
    }
    Ok(())
}

/// A mover's section instance as a shadow caster.
#[derive(Debug, Clone, PartialEq)]
pub struct MoverCaster {
    pub batch: BatchKey,
    pub index: u32,
    /// The section's mesh-space bounding sphere (centre, radius).
    pub centre: [f32; 3],
    pub radius: f32,
    /// The world matrix uploaded at start.
    pub world: Mat4,
}

/// What [`SceneShadows::read`] gathered: the settings, the casters and the census.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SceneShadows {
    pub settings: ShadowSettings,
    pub movers: Vec<MoverCaster>,
    /// Per pawn (the pawn layer's order): whether it casts.
    pub pawns: Vec<bool>,
    pub census: Vec<String>,
}

/// The mesh-space bounding sphere of `indices`' vertices of `mesh` (the box's centre and half diagonal).
fn section_sphere(plan: &DrawPlan, batch: &BatchKey) -> Option<([f32; 3], f32)> {
    let mesh = plan.meshes.get(batch.mesh as usize)?;
    let range = mesh.sections.get(batch.section as usize)?;
    let first = range.first_index as usize;
    let indices = mesh.indices.get(first..first + range.index_count as usize)?;
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for &i in indices {
        let p = mesh.vertices.get(i as usize)?.position;
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    if lo[0] > hi[0] {
        return None;
    }
    let centre = [0, 1, 2].map(|k| (lo[k] + hi[k]) * 0.5);
    let r = [0, 1, 2].map(|k| (hi[k] - lo[k]) * 0.5);
    Some((centre, (r[0] * r[0] + r[1] * r[1] + r[2] * r[2]).sqrt()))
}

/// A tally of flag lines.
#[derive(Default)]
struct Tally(std::collections::BTreeMap<String, usize>);

impl Tally {
    fn add(&mut self, line: String) {
        *self.0.entry(line).or_default() += 1;
    }

    fn lines(&self, head: &str) -> Vec<String> {
        self.0.iter().map(|(l, n)| format!("{head} x{n}: {l}")).collect()
    }
}

/// The light environment `o`'s `LightEnvironment` names, loaded, and its fields.
fn environment_of(defs: &mut DefStore, space: &mut ObjectSpace, o: ObjRef) -> Option<Result<Fields, String>> {
    let class = space.heap.get(o).ok()?.class;
    let p = space.prop(class, "LightEnvironment")?;
    let Ok(Value::Object(Some(env))) = space.read(o, PropAddr::scalar(p)).cloned() else {
        return None;
    };
    Some(defs.ensure_loaded(space, env).map(|_| fields_of(space, env, ENVIRONMENT_FIELDS)).map_err(|e| e.to_string()))
}

impl SceneShadows {
    /// Reads the settings, the movers among `plan`'s casters (`plan.movers.casters`) and each pawn archetype of
    /// `pawn_archetypes`, with the census (module documentation).
    pub fn read(
        defs: &mut DefStore,
        space: &mut ObjectSpace,
        scene: &Scene,
        lights: &SceneLights,
        plan: &DrawPlan,
        pawn_archetypes: &[&str],
    ) -> SceneShadows {
        let settings = ShadowSettings::read(defs, space, scene, lights);
        let mut census = vec![settings.line(), settings.drawn_line()];
        let mut out = SceneShadows::default();
        // The placed static mesh components, by owner kind.
        let mut tally = Tally::default();
        let mut env_tally = Tally::default();
        let mut mover_casts: std::collections::BTreeMap<ExportKey, bool> = Default::default();
        let mut errors = 0usize;
        for (key, p) in scene.placements.iter() {
            let mover = crate::draw::movers::is_mover(p);
            let Some(level) = scene.levels.get(key.level as usize) else { continue };
            let o = match defs.load_export(space, level.package, key.export, PropertyPrefix::Component) {
                Ok(o) => o,
                Err(_) => {
                    errors += 1;
                    continue;
                }
            };
            let prim = fields_of(space, o, PRIMITIVE_FIELDS);
            let env = environment_of(defs, space, o).and_then(Result::ok);
            let kind = if mover { "mover" } else { "static" };
            tally.add(format!("{kind} {}", prim.line()));
            if let Some(env) = &env {
                env_tally.add(format!("{kind} {}", env.line()));
            }
            if mover {
                mover_casts.insert(*key, casts(&prim).is_ok());
            }
        }
        census.extend(tally.lines("shadows primitives"));
        census.extend(env_tally.lines("shadows light environments"));
        if errors > 0 {
            census.push(format!("shadows primitives: {errors} placements not loaded through the store"));
        }
        // The movers' section instances in the plan.
        let (mut kept, mut not_casting, mut no_bounds) = (0usize, 0usize, 0usize);
        for (key, batch, index) in &plan.movers.casters {
            if !mover_casts.get(key).copied().unwrap_or(true) {
                not_casting += 1;
                continue;
            }
            let instance = plan
                .batches
                .iter()
                .find(|b| b.key == *batch)
                .and_then(|b| b.instances.get(*index as usize));
            match (section_sphere(plan, batch), instance) {
                (Some((centre, radius)), Some(i)) => {
                    out.movers.push(MoverCaster { batch: *batch, index: *index, centre, radius, world: i.world });
                    kept += 1;
                }
                _ => no_bounds += 1,
            }
        }
        census.push(format!(
            "shadows mover casters: {} mover section instances in the plan, {kept} cast, {not_casting} do not (flags), \
             {no_bounds} without bounds or instance",
            plan.movers.casters.len()
        ));
        // The pawns.
        let mut pawn_tally = Tally::default();
        for archetype in pawn_archetypes {
            let read = read_pawn_flags(defs, space, archetype);
            let cast = match &read {
                Ok((prim, env)) => {
                    let why = casts(prim);
                    pawn_tally.add(format!(
                        "mesh {}; light environment {}; casts: {}",
                        prim.line(),
                        env.as_ref().map_or_else(|| String::from("none"), Fields::line),
                        why.err().unwrap_or("yes")
                    ));
                    why.is_ok()
                }
                Err(e) => {
                    pawn_tally.add(format!("not read ({e}); casts by UE3's defaults"));
                    true
                }
            };
            out.pawns.push(cast);
        }
        census.extend(pawn_tally.lines("shadows pawns"));
        out.settings = settings;
        out.census = census;
        out
    }
}

/// A pawn archetype's `Mesh` component's flags and its light environment's.
pub fn read_pawn_flags(
    defs: &mut DefStore,
    space: &mut ObjectSpace,
    archetype: &str,
) -> Result<(Fields, Option<Fields>), String> {
    let path = ow_core::ObjectPath::parse(archetype).map_err(|_| format!("{archetype} is not an object path"))?;
    let pawn = defs
        .find(space, &path)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("no package holds {archetype}"))?;
    let class = space.heap.get(pawn).map_err(|e| e.to_string())?.class;
    let p = space.prop(class, "Mesh").ok_or("the class declares no Mesh")?;
    let Ok(Value::Object(Some(mesh))) = space.read(pawn, PropAddr::scalar(p)).cloned() else {
        return Err(String::from("Mesh is None"));
    };
    defs.ensure_loaded(space, mesh).map_err(|e| e.to_string())?;
    let prim = fields_of(space, mesh, PRIMITIVE_FIELDS);
    let env = environment_of(defs, space, mesh).transpose()?;
    Ok((prim, env))
}

// ------------------------------------------------------------------------------------------------------- the fit

/// A caster's world bounding sphere.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sphere {
    pub centre: [f32; 3],
    pub radius: f32,
}

/// The world sphere of a mesh-space sphere under `world`: the centre through the matrix, the radius times the
/// longest axis's length.
pub fn world_sphere(world: &Mat4, centre: [f32; 3], radius: f32) -> Sphere {
    let c = world.apply([centre[0], centre[1], centre[2], 1.0]);
    let scale = (0..3)
        .map(|k| {
            let col = world.cols[k];
            (col[0] * col[0] + col[1] * col[1] + col[2] * col[2]).sqrt()
        })
        .fold(0.0f32, f32::max);
    Sphere { centre: [c[0], c[1], c[2]], radius: radius * scale }
}

/// The light's orthographic view-projection fitted around `spheres`, and the world size of one texel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fit {
    pub view_proj: Mat4,
    pub texel: f32,
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn normalise(a: [f32; 3]) -> Option<[f32; 3]> {
    let l = dot(a, a).sqrt();
    (l > 1e-6 && l.is_finite()).then(|| a.map(|v| v / l))
}

/// Fits the map around `spheres` seen from a light shining away from `toward` (the direction toward the light): x
/// and y of the light's square box span the spheres, depth 0 at the nearest sphere's front and 1 at the farthest's
/// back (a receiver past 1 is clamped to 1 in the shader, so it is still behind every caster). `None` with no sphere
/// or a degenerate direction.
pub fn fit(toward: [f32; 3], spheres: &[Sphere]) -> Option<Fit> {
    let d = normalise(toward.map(|v| -v))?;
    let helper = if d[2].abs() < 0.99 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] };
    let x = normalise(cross(helper, d))?;
    let y = cross(d, x);
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for s in spheres.iter().filter(|s| s.radius.is_finite() && s.centre.iter().all(|v| v.is_finite())) {
        let c = [dot(s.centre, x), dot(s.centre, y), dot(s.centre, d)];
        let r = s.radius.max(1.0);
        for k in 0..3 {
            lo[k] = lo[k].min(c[k] - r);
            hi[k] = hi[k].max(c[k] + r);
        }
    }
    if lo[0] > hi[0] {
        return None;
    }
    let side = (hi[0] - lo[0]).max(hi[1] - lo[1]);
    let (uc, vc) = ((lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5);
    let s = 2.0 / side;
    let k = 1.0 / (hi[2] - lo[2]).max(1.0);
    let mut cols = [[0.0f32; 4]; 4];
    for c in 0..3 {
        cols[c] = [x[c] * s, y[c] * s, d[c] * k, 0.0];
    }
    cols[3] = [-uc * s, -vc * s, -lo[2] * k, 1.0];
    let view_proj = Mat4 { cols };
    view_proj.is_finite().then_some(Fit { view_proj, texel: side / MAP_SIZE as f32 })
}

// ------------------------------------------------------------------------------------------ the per-frame uniform

/// The shadow part of the per-frame uniforms ([`SHADOW_BYTES`]); the default draws no shadow.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShadowFrame {
    pub enabled: bool,
    pub view_proj: Mat4,
    pub fade_start: f32,
    pub fade_end: f32,
    pub texel: f32,
    pub modulated: bool,
    pub mod_colour: [f32; 3],
    pub pcf_radius: u32,
    /// Depth bias in map depth units.
    pub bias: f32,
}

impl Default for ShadowFrame {
    fn default() -> Self {
        ShadowFrame {
            enabled: false,
            view_proj: Mat4::IDENTITY,
            fade_start: 0.0,
            fade_end: 0.0,
            texel: 0.0,
            modulated: false,
            mod_colour: [1.0; 3],
            pcf_radius: 0,
            bias: 0.0,
        }
    }
}

impl ShadowFrame {
    pub fn bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(SHADOW_BYTES);
        let floats = self.view_proj.cols.iter().flatten().copied().chain([
            if self.enabled { 1.0 } else { 0.0 },
            self.fade_start,
            self.fade_end,
            self.texel,
            self.mod_colour[0],
            self.mod_colour[1],
            self.mod_colour[2],
            if self.modulated { 1.0 } else { 0.0 },
            self.pcf_radius as f32,
            self.bias,
            0.0,
            0.0,
        ]);
        for v in floats {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out
    }
}

/// The receivers' WGSL (module documentation): appended to the scene and skin shaders, whose `Globals` end with
/// `shadow_vp`, `shadow_params`, `shadow_mod`, `shadow_extra`, and whose group 0 holds the map at binding 1 and its
/// comparison sampler at binding 2.
pub const SHADER: &str = r#"
// Lane V3-SHADOWS: the dynamic shadow map of the dominant light (crate::lighting::shadows).
@group(0) @binding(1) var dyn_shadow_map: texture_depth_2d;
@group(0) @binding(2) var dyn_shadow_sampler: sampler_comparison;

// The fraction of the dominant light reaching `world` past the dynamic casters (1 lit), faded out by distance.
fn dyn_shadow(world: vec3<f32>, normal: vec3<f32>) -> f32 {
    let p = globals.shadow_params;
    if (p.x < 0.5) {
        return 1.0;
    }
    let fade = 1.0 - smoothstep(p.y, p.z, distance(world, globals.camera.xyz));
    if (fade <= 0.0) {
        return 1.0;
    }
    var n = vec3<f32>(0.0, 0.0, 0.0);
    if (length(normal) > 0.0) {
        n = normalize(normal);
    }
    let c = globals.shadow_vp * vec4<f32>(world + n * (p.w * 1.5), 1.0);
    let uv = vec2<f32>(c.x * 0.5 + 0.5, 0.5 - c.y * 0.5);
    if (uv.x < 0.0 || uv.y < 0.0 || uv.x > 1.0 || uv.y > 1.0 || c.z < 0.0) {
        return 1.0;
    }
    let depth = min(c.z, 1.0) - globals.shadow_extra.y;
    let step = 1.0 / f32(textureDimensions(dyn_shadow_map).x);
    // One loop with a uniform bound and one sample site (a constant bound unrolls into 25 sample sites, which a
    // software rasterizer compiles into every scene pipeline).
    let r = clamp(i32(globals.shadow_extra.x), 0, 2);
    let width = 2 * r + 1;
    var sum = 0.0;
    var count = 0.0;
    for (var k = 0; k < width * width; k = k + 1) {
        let offset = vec2<f32>(f32(k % width - r), f32(k / width - r));
        sum = sum + textureSampleCompareLevel(dyn_shadow_map, dyn_shadow_sampler, uv + offset * step, depth);
        count = count + 1.0;
    }
    return mix(1.0, sum / max(count, 1.0), fade);
}

// The sun's visibility with the dynamic shadow: min(baked, dynamic) for a normal-mode light; unchanged for a
// modulated one (dyn_shadow_modulate applies it).
fn dyn_shadow_sun(baked: f32, dynamic: f32) -> f32 {
    if (globals.shadow_mod.w > 0.5) {
        return baked;
    }
    return min(baked, dynamic);
}

// A modulated light's factor on the lit colour: ModShadowColor where the shadow falls, as far as the sun reached.
fn dyn_shadow_modulate(dynamic: f32, baked: f32) -> vec3<f32> {
    if (globals.shadow_mod.w < 0.5) {
        return vec3<f32>(1.0, 1.0, 1.0);
    }
    let shadowed = mix(globals.shadow_mod.rgb, vec3<f32>(1.0, 1.0, 1.0), dynamic);
    return mix(vec3<f32>(1.0, 1.0, 1.0), shadowed, clamp(baked, 0.0, 1.0));
}
"#;

/// The casters' WGSL: depth only, from the light.
const CASTER_SHADER: &str = r#"
struct Caster {
    view_proj: mat4x4<f32>,
};
@group(0) @binding(0) var<uniform> caster: Caster;

@vertex
fn vs_static(@location(0) position: vec3<f32>, @location(1) m0: vec4<f32>, @location(2) m1: vec4<f32>,
    @location(3) m2: vec4<f32>, @location(4) m3: vec4<f32>) -> @builtin(position) vec4<f32> {
    let model = mat4x4<f32>(m0, m1, m2, m3);
    return caster.view_proj * (model * vec4<f32>(position, 1.0));
}

@vertex
fn vs_skinned(@location(0) position: vec4<f32>) -> @builtin(position) vec4<f32> {
    return caster.view_proj * vec4<f32>(position.xyz, 1.0);
}
"#;

// ------------------------------------------------------------------------------------------------------- the GPU

/// A skinned mesh drawn into the map: its skinned vertex buffer ([`crate::anim::gpu::OUT_VERTEX_BYTES`] a vertex,
/// the world position first), its index buffer, and its world bounds.
#[derive(Debug, Clone)]
pub struct PawnCaster {
    pub vertices: wgpu::Buffer,
    pub indices: wgpu::Buffer,
    pub index_count: u32,
    pub sphere: Sphere,
    /// The pawn's index in its layer ([`SceneShadows::pawns`]).
    pub pawn: usize,
}

/// One static section instance drawn into the map (the renderer resolves its buffers).
pub struct StaticDraw<'a> {
    pub vertices: &'a wgpu::Buffer,
    pub indices: &'a wgpu::Buffer,
    pub first_index: u32,
    pub index_count: u32,
    pub instance: u32,
}

/// A frame's counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ShadowStats {
    pub movers_drawn: usize,
    pub movers_far: usize,
    pub pawns_drawn: usize,
    pub pawns_far: usize,
    pub pawns_not_casting: usize,
}

/// The map, its sampler and pipelines, the casters and the settings.
pub struct Shadows {
    pub view: wgpu::TextureView,
    pub sampler: wgpu::Sampler,
    static_pipeline: wgpu::RenderPipeline,
    skinned_pipeline: wgpu::RenderPipeline,
    uniform: wgpu::Buffer,
    group: wgpu::BindGroup,
    pub settings: ShadowSettings,
    /// The movers (and, per entry, the renderer's batch index, or `None` where the batch was not uploaded or is
    /// blended), each with its current world matrix.
    pub movers: Vec<(MoverCaster, Option<usize>)>,
    pub pawn_casts: Vec<bool>,
    pub pawns: Vec<PawnCaster>,
    pub stats: ShadowStats,
}

impl Shadows {
    /// The map (cleared lit), its sampler and the caster pipelines for static vertices of `vertex_stride` bytes with
    /// instances of `instance_stride` bytes (the world matrix first).
    pub fn new(device: &wgpu::Device, vertex_stride: u64, instance_stride: u64) -> Shadows {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("dynamic shadow map"),
            size: wgpu::Extent3d { width: MAP_SIZE, height: MAP_SIZE, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: MAP_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        let sampler = comparison_sampler(device);
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("shadow caster"),
            size: 64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("shadow caster"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("shadow caster"),
            layout: &layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("shadow caster"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("shadow caster"),
            source: wgpu::ShaderSource::Wgsl(CASTER_SHADER.into()),
        });
        let static_vertex = wgpu::vertex_attr_array![0 => Float32x3];
        let static_instance = wgpu::vertex_attr_array![1 => Float32x4, 2 => Float32x4, 3 => Float32x4, 4 => Float32x4];
        let skinned_vertex = wgpu::vertex_attr_array![0 => Float32x4];
        let static_buffers = [
            Some(wgpu::VertexBufferLayout {
                array_stride: vertex_stride,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &static_vertex,
            }),
            Some(wgpu::VertexBufferLayout {
                array_stride: instance_stride,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &static_instance,
            }),
        ];
        let skinned_buffers = [Some(wgpu::VertexBufferLayout {
            array_stride: crate::anim::gpu::OUT_VERTEX_BYTES,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &skinned_vertex,
        })];
        let pipeline = |entry: &str, buffers: &[Option<wgpu::VertexBufferLayout<'_>>]| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("shadow caster"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    buffers,
                },
                // Both faces cast: a caster's winding (mirrored placements, open meshes) does not matter here.
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: MAP_FORMAT,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::Less),
                    stencil: Default::default(),
                    bias: wgpu::DepthBiasState { constant: 0, slope_scale: 1.5, clamp: 0.0 },
                }),
                multisample: Default::default(),
                fragment: None,
                multiview_mask: None,
                cache: None,
            })
        };
        let static_pipeline = pipeline("vs_static", &static_buffers);
        let skinned_pipeline = pipeline("vs_skinned", &skinned_buffers);
        Shadows {
            view,
            sampler,
            static_pipeline,
            skinned_pipeline,
            uniform,
            group,
            settings: ShadowSettings::default(),
            movers: Vec::new(),
            pawn_casts: Vec::new(),
            pawns: Vec::new(),
            stats: ShadowStats::default(),
        }
    }

    /// The casters inside the fade distance of `eye`, as spheres, and the counts.
    fn near_casters(&self, eye: [f32; 3]) -> (Vec<Sphere>, ShadowStats) {
        let reach = self.settings.fade_distance;
        let near = |s: &Sphere| {
            let d = [0, 1, 2].map(|k| s.centre[k] - eye[k]);
            dot(d, d).sqrt() - s.radius <= reach
        };
        let mut stats = ShadowStats::default();
        let mut spheres = Vec::new();
        for (m, batch) in &self.movers {
            if batch.is_none() || m.world.cols.iter().all(|c| c.iter().all(|v| *v == 0.0)) {
                continue;
            }
            let s = world_sphere(&m.world, m.centre, m.radius);
            if near(&s) {
                spheres.push(s);
                stats.movers_drawn += 1;
            } else {
                stats.movers_far += 1;
            }
        }
        for p in &self.pawns {
            if !self.pawn_casts.get(p.pawn).copied().unwrap_or(true) {
                stats.pawns_not_casting += 1;
            } else if near(&p.sphere) {
                spheres.push(p.sphere);
                stats.pawns_drawn += 1;
            } else {
                stats.pawns_far += 1;
            }
        }
        (spheres, stats)
    }

    /// The frame's uniform for a camera at `eye` with the light toward `toward` (no shadow when disabled or with
    /// no caster near), and the counts.
    pub fn frame(&self, eye: [f32; 3], toward: [f32; 3]) -> (ShadowFrame, ShadowStats) {
        let (spheres, stats) = self.near_casters(eye);
        if !self.settings.enabled {
            return (ShadowFrame::default(), stats);
        }
        let Some(fit) = fit(toward, &spheres) else {
            return (ShadowFrame::default(), stats);
        };
        let end = self.settings.fade_distance;
        (
            ShadowFrame {
                enabled: true,
                view_proj: fit.view_proj,
                fade_start: end * (1.0 - FADE_FRACTION),
                fade_end: end,
                texel: fit.texel,
                modulated: self.settings.modulated,
                mod_colour: self.settings.mod_colour,
                pcf_radius: self.settings.pcf_radius,
                bias: 0.0005,
            },
            stats,
        )
    }

    /// A mover's instance was rewritten (lane V2-MOVERS): its new world matrix.
    pub fn moved(&mut self, batch: usize, index: u32, world: &Mat4) {
        for (m, b) in &mut self.movers {
            if *b == Some(batch) && m.index == index {
                m.world = *world;
            }
        }
    }

    /// Clears the map and draws the casters of `frame` into it: `statics` (with `instances`, the renderer's instance
    /// buffer) and the pawns near enough. Nothing but the clear when `frame` is disabled.
    pub fn encode(
        &mut self,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        frame: &ShadowFrame,
        eye: [f32; 3],
        instances: Option<&wgpu::Buffer>,
        statics: &[StaticDraw<'_>],
    ) {
        let (_, stats) = self.near_casters(eye);
        self.stats = stats;
        let mut bytes = Vec::with_capacity(64);
        for v in frame.view_proj.cols.iter().flatten() {
            bytes.extend_from_slice(&v.to_le_bytes());
        }
        queue.write_buffer(&self.uniform, 0, &bytes);
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("dynamic shadow casters"),
            color_attachments: &[],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &self.view,
                depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        if !frame.enabled {
            return;
        }
        pass.set_bind_group(0, &self.group, &[]);
        if let Some(instances) = instances
            && !statics.is_empty()
        {
            pass.set_pipeline(&self.static_pipeline);
            pass.set_vertex_buffer(1, instances.slice(..));
            for d in statics {
                pass.set_vertex_buffer(0, d.vertices.slice(..));
                pass.set_index_buffer(d.indices.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(d.first_index..d.first_index + d.index_count, 0, d.instance..d.instance + 1);
            }
        }
        pass.set_pipeline(&self.skinned_pipeline);
        let reach = self.settings.fade_distance;
        for p in &self.pawns {
            let d = [0, 1, 2].map(|k| p.sphere.centre[k] - eye[k]);
            if !self.pawn_casts.get(p.pawn).copied().unwrap_or(true) || dot(d, d).sqrt() - p.sphere.radius > reach {
                continue;
            }
            pass.set_vertex_buffer(0, p.vertices.slice(..));
            pass.set_index_buffer(p.indices.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..p.index_count, 0, 0..1);
        }
    }

    /// The movers near `eye` to draw: (renderer batch index, instance index).
    pub fn mover_draws(&self, eye: [f32; 3]) -> Vec<(usize, u32)> {
        let reach = self.settings.fade_distance;
        self.movers
            .iter()
            .filter_map(|(m, b)| {
                let b = (*b)?;
                if m.world.cols.iter().all(|c| c.iter().all(|v| *v == 0.0)) {
                    return None;
                }
                let s = world_sphere(&m.world, m.centre, m.radius);
                let d = [0, 1, 2].map(|k| s.centre[k] - eye[k]);
                (dot(d, d).sqrt() - s.radius <= reach).then_some((b, m.index))
            })
            .collect()
    }

    /// One line per pawn caster: its layer index and world bounding sphere (`OW_SHADOW_DETAILS`).
    pub fn pawn_lines(&self) -> Vec<String> {
        self.pawns
            .iter()
            .map(|p| {
                let c = p.sphere.centre;
                format!("pawn {} caster at ({:.0}, {:.0}, {:.0}) radius {:.0}", p.pawn, c[0], c[1], c[2], p.sphere.radius)
            })
            .collect()
    }

    /// One line for a view: the casters drawn and skipped and the receivers.
    pub fn view_line(&self, frame: &ShadowFrame, receivers: &str) -> String {
        let s = &self.stats;
        format!(
            "map {}, casters drawn: {} mover section instances, {} pawn meshes; skipped: {} movers and {} pawn meshes past \
             {} uu, {} pawn meshes not casting; texel {} uu; receivers: {receivers}",
            if frame.enabled { "drawn" } else { "empty (no caster near, or disabled)" },
            s.movers_drawn,
            s.pawns_drawn,
            s.movers_far,
            s.pawns_far,
            self.settings.fade_distance,
            s.pawns_not_casting,
            ow_core::fmt::fmt_f(f64::from(frame.texel), 2)
        )
    }
}

/// The receivers' comparison sampler: linear (a 2x2 PCF per tap), clamped.
pub fn comparison_sampler(device: &wgpu::Device) -> wgpu::Sampler {
    device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("dynamic shadow"),
        address_mode_u: wgpu::AddressMode::ClampToEdge,
        address_mode_v: wgpu::AddressMode::ClampToEdge,
        address_mode_w: wgpu::AddressMode::ClampToEdge,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        compare: Some(wgpu::CompareFunction::LessEqual),
        ..Default::default()
    })
}

/// The receivers' group-0 layout entries for the map (binding 1) and its sampler (binding 2).
pub fn layout_entries() -> [wgpu::BindGroupLayoutEntry; 2] {
    [
        wgpu::BindGroupLayoutEntry {
            binding: 1,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Depth,
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        },
        wgpu::BindGroupLayoutEntry {
            binding: 2,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
            count: None,
        },
    ]
}

/// A 1x1 map that is never sampled past its flag (the skin shader before a scene's map is given), and its sampler.
pub fn placeholder(device: &wgpu::Device) -> (wgpu::TextureView, wgpu::Sampler) {
    let view = device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("no dynamic shadow map"),
            size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: MAP_FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
        .create_view(&Default::default());
    (view, comparison_sampler(device))
}

// ----------------------------------------------------------------------------------------------------- the census

/// `ow-host --game DIR --shadows-census MAP [MAP]...`.
#[derive(Debug, Clone, PartialEq)]
pub struct CensusArgs {
    pub game: std::path::PathBuf,
    pub maps: Vec<String>,
}

/// Parses `--shadows-census`'s arguments.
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
            "--shadows-census" => on = true,
            flag if flag.starts_with("--") => return Err(format!("--shadows-census takes --game and maps, not {flag}")),
            map if on => maps.push(map.to_string()),
            other => return Err(format!("unknown argument {other}")),
        }
    }
    if maps.is_empty() {
        return Err("--shadows-census needs at least one map name".into());
    }
    Ok(CensusArgs { game: game.ok_or("--game is required")?, maps })
}

/// Prints each map's census: the light's settings, the placed primitives and light environments, the mover casters
/// (pawns are placed by the world in play; their census is printed by `--capture` and `--play`).
pub fn run(args: &CensusArgs) -> std::process::ExitCode {
    let mut code = std::process::ExitCode::SUCCESS;
    for map in &args.maps {
        match run_map(args, map) {
            Ok(lines) => lines.iter().for_each(|l| println!("{map}: {l}")),
            Err(e) => {
                eprintln!("ow-host --shadows-census: {map}: {e}");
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
    let start = crate::draw::movers::read_start_visibility(&install.cooked, &scene);
    let visibility = crate::draw::movers::Visibility::new(start, false);
    let plan = DrawPlan::build_visible(&scene, None, None, Some(&visibility));
    Ok(SceneShadows::read(&mut defs, &mut space, &scene, &lights, &plan, &[]).census)
}

#[cfg(test)]
mod tests;
