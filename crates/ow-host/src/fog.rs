//! Owner: lane V3-FOG (BL2_MMO fork, visual parity plan). The fog the levels place: every fog actor and component of
//! the scene's levels, read through the definition store with class defaults applied, a census of them, and the
//! per-fragment height-fog term the scene, terrain and pawn shaders apply.
//!
//! AI-assisted (Claude Code). Written from the packages as the repo's readers decode them, from the public UDK
//! documentation of UE3's fog actors (`docs.unrealengine.com/udk/Three/HeightFog.html`, `FogVolumes.html`) and from
//! the wgpu 30 API; not from any listing or shader dump. Decision: `docs/decisions/2026-12/2026-12-06-*-height-fog-*`.
//!
//! **What is read** ([`SceneFog::read`]): in every level of the scene, each export under `TheWorld.PersistentLevel`
//! whose class name holds `Fog` (UE3's `HeightFog` / `HeightFogComponent`, `ExponentialHeightFog`, the
//! `FogVolume*DensityInfo` actors and their components, and any Willow class so named). An actor is loaded with the
//! placed-actor prefix, a component with the component prefix, both through the store, so a property the export
//! does not serialize keeps its class default. Every property a `Fog` class declares is listed with its value
//! ([`FogExport::values`]), so the census shows what the packages hold, not only what the shader uses.
//!
//! **What is drawn.** A `HeightFogComponent` (not exponential) whose `bEnabled` is true and whose `Density` is above
//! zero becomes one height layer ([`HeightLayer`]) (the `HeightFog` actor's own `bEnabled` is not used: its
//! `PostBeginPlay` copies the component's flag into it, as `research/script_disasm.py` shows for `Engine.u`, so the
//! serialized actor value is the pre-play default; `ExponentialHeightFog` does the same); at most [`MAX_LAYERS`] are drawn, in level then export order,
//! as UE3 documents a one-layer and a four-layer height fog. An `ExponentialHeightFogComponent`, if a level holds
//! one, becomes the exponential term ([`ExponentialFog`]). Fog volumes are counted and not drawn: they render
//! through their own mesh and an emissive translucent material, which this lane does not port (listed as skipped).
//!
//! **The height layer's formula** (host reading of the public description, **UNVERIFIED for BL2**): the layer is a
//! constant-density medium filling everything below the plane `z = Height`. Along the ray from the camera to the
//! fragment, the length `l` that lies below the plane and farther than `StartDistance` from the camera is fogged;
//! the transmittance is `exp(-Density * l)`, and no more than `1 - l / ExtinctionDistance` (UDK: "the distance at
//! which light passing through the fog is 100% extinguished"). The colour is `rgb * t + inscatter * (1 - t)`, with
//! the inscattered colour `LightColor` (linear) times `LightBrightness`, **not** times the host's exposure: the
//! exposure is the host's normalisation of the sun and sky sum (`crate::render::Lighting::from_scene`), which the
//! host's unlit materials and sky dome do not take either, and with it Sanctuary's haze (exposure 0.14) drew darker
//! than the sky beside it in the host's capture. A host choice, UNVERIFIED: how BL2 tonemaps fog against the lit
//! scene is not read. Several layers apply one after the other (UE3's combination is not read). That `Density` is per Unreal unit, and the extinction cap, are readings of the documentation's words.
//!
//! **The exponential term** (UE's public exponential height fog, **UNVERIFIED for BL2**): density
//! `FogDensity * exp(-FogHeightFalloff * (z - height))`, integrated in closed form along the ray past
//! `StartDistance`; the fog amount `1 - exp(-integral)` is capped at `FogMaxOpacity`; the colour goes from
//! `OppositeLightColor * OppositeLightBrightness` to `LightInscatteringColor * LightInscatteringBrightness` as the
//! view turns toward the dominant light, over `LightTerminatorAngle` degrees around the perpendicular.
//!
//! **Passes**: opaque, masked and translucent fragments take the full term; additive ones only the transmittance (an
//! added colour fades with distance and adds no fog of its own); modulate ones none, as UDK documents that
//! modulative translucency is not fogged by height fog. The sky dome is fogged like any mesh (UE3 fogs by depth;
//! whether BL2's sky materials opt out with `bAllowFog` is not read).

use ow_defs::DefStore;
use ow_object::heap::ObjectSpace;
use ow_object::ids::ObjRef;
use ow_object::layout::PropKind;
use ow_object::prefix::PropertyPrefix;
use ow_object::value::Value;

use crate::lighting::linear_color;
use crate::scene::{Scene, read_vector, struct_field};

/// Most height layers drawn (UE3 documents a one-layer and a four-layer height fog).
pub const MAX_LAYERS: usize = 4;
/// Bytes the fog adds to the per-frame uniforms: a head `vec4` (layer count, exponential on), two `vec4`s per height
/// layer, three for the exponential term.
pub const FOG_BYTES: usize = 16 * (1 + 2 * MAX_LAYERS + 3);
/// The post-process chain checked for fog settings (lane V5-OUTLINE's chain, `crate::post::outline::CHAIN`).
const CHAIN: &str = crate::post::outline::CHAIN;

/// One property value as the census shows it.
#[derive(Debug, Clone, PartialEq)]
pub enum FogValue {
    Float(f32),
    Int(i32),
    Bool(bool),
    Byte(u8),
    /// An `FColor`: R, G, B, A bytes.
    Color([u8; 4]),
    /// An `FLinearColor`: R, G, B, A.
    Linear([f32; 4]),
    Vector([f32; 3]),
    /// An object reference's path, or `None`.
    Object(Option<String>),
}

impl std::fmt::Display for FogValue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FogValue::Float(v) => write!(f, "{v}"),
            FogValue::Int(v) => write!(f, "{v}"),
            FogValue::Bool(v) => write!(f, "{v}"),
            FogValue::Byte(v) => write!(f, "{v}"),
            FogValue::Color(c) => write!(f, "rgba({}, {}, {}, {})", c[0], c[1], c[2], c[3]),
            FogValue::Linear(c) => write!(f, "linear({}, {}, {}, {})", c[0], c[1], c[2], c[3]),
            FogValue::Vector(v) => write!(f, "({}, {}, {})", v[0], v[1], v[2]),
            FogValue::Object(p) => write!(f, "{}", p.as_deref().unwrap_or("None")),
        }
    }
}

/// One fog export of a level.
#[derive(Debug, Clone, PartialEq)]
pub struct FogExport {
    pub level: String,
    pub path: String,
    pub class: String,
    /// The owning actor's `Location` (a component's outer, or the actor itself), when it reads.
    pub location: Option<[f32; 3]>,
    /// Every property a `Fog` class declares, by name, class defaults applied.
    pub values: Vec<(String, FogValue)>,
    /// Why it could not be loaded or read.
    pub error: Option<String>,
}

impl FogExport {
    fn get(&self, name: &str) -> Option<&FogValue> {
        self.values.iter().find(|(n, _)| n == name).map(|(_, v)| v)
    }
    fn float(&self, name: &str) -> Option<f32> {
        match self.get(name)? {
            FogValue::Float(v) => Some(*v),
            _ => None,
        }
    }
    /// `bEnabled` where the class declares it; true otherwise.
    pub fn enabled(&self) -> bool {
        !matches!(self.get("bEnabled"), Some(FogValue::Bool(false)))
    }
    /// A colour property as linear RGB (an `FColor` through [`linear_color`]).
    fn colour(&self, name: &str) -> Option<[f32; 3]> {
        match self.get(name)? {
            FogValue::Color(c) => Some(linear_color([c[0], c[1], c[2]])),
            FogValue::Linear(c) => Some([c[0], c[1], c[2]]),
            _ => None,
        }
    }
    fn short_class(&self) -> &str {
        self.class.rsplit('.').next().unwrap_or(&self.class)
    }
    /// Whether this is a constant-density height fog component.
    pub fn is_height_component(&self) -> bool {
        let c = self.short_class();
        c.ends_with("HeightFogComponent") && !c.contains("Exponential")
    }
    /// Whether this is an exponential height fog component.
    pub fn is_exponential_component(&self) -> bool {
        let c = self.short_class();
        c.contains("ExponentialHeightFog") && c.ends_with("Component")
    }
}

/// A constant-density height fog layer as the shader takes it (module documentation).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HeightLayer {
    pub height: f32,
    pub density: f32,
    pub start_distance: f32,
    /// 0 or less: no extinction cap.
    pub extinction_distance: f32,
    /// Linear colour times brightness.
    pub inscatter: [f32; 3],
}

impl HeightLayer {
    /// The layer of an enabled height fog component with a positive density; `Err` says why there is none.
    pub fn of(e: &FogExport) -> Result<HeightLayer, String> {
        if !e.enabled() {
            return Err(String::from("bEnabled is false"));
        }
        let need = |n: &str| e.float(n).ok_or_else(|| format!("no float {n}"));
        let density = need("Density")?;
        if density <= 0.0 || !density.is_finite() {
            return Err(format!("Density {density}"));
        }
        let colour = e.colour("LightColor").ok_or("no LightColor")?;
        let brightness = need("LightBrightness")?;
        Ok(HeightLayer {
            height: need("Height")?,
            density,
            start_distance: need("StartDistance")?,
            extinction_distance: need("ExtinctionDistance")?,
            inscatter: colour.map(|c| c * brightness),
        })
    }

    /// The transmittance over the ray from `camera` to `point`: the CPU twin of the shader's term, for tests.
    pub fn transmittance(&self, camera: [f32; 3], point: [f32; 3]) -> f32 {
        let l = fogged_length(camera, point, self.height, self.start_distance);
        let mut t = (-self.density * l).exp();
        if self.extinction_distance > 0.0 {
            t = t.min((1.0 - l / self.extinction_distance).clamp(0.0, 1.0));
        }
        t
    }
}

/// The length of the segment from `camera` to `point` that lies below `z = height` and farther than `start` from
/// the camera (the shader's `fog_below`).
pub fn fogged_length(camera: [f32; 3], point: [f32; 3], height: f32, start: f32) -> f32 {
    let ray = [point[0] - camera[0], point[1] - camera[1], point[2] - camera[2]];
    let len = (ray[0] * ray[0] + ray[1] * ray[1] + ray[2] * ray[2]).sqrt();
    if len <= 0.0 {
        return 0.0;
    }
    let (mut t0, mut t1) = (0.0f32, 1.0f32);
    if ray[2].abs() < 1e-4 {
        if camera[2] >= height {
            return 0.0;
        }
    } else {
        let th = (height - camera[2]) / ray[2];
        if ray[2] > 0.0 {
            t1 = t1.min(th);
        } else {
            t0 = t0.max(th);
        }
    }
    t0 = t0.max(start / len);
    (t1 - t0).max(0.0) * len
}

/// The exponential height fog term as the shader takes it (module documentation).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ExponentialFog {
    pub height: f32,
    pub density: f32,
    pub falloff: f32,
    pub max_opacity: f32,
    pub start_distance: f32,
    pub terminator_degrees: f32,
    /// Linear colours times brightness: toward the dominant light, and away from it.
    pub toward: [f32; 3],
    pub opposite: [f32; 3],
}

impl ExponentialFog {
    /// The term of an enabled exponential height fog component; the fog height is its `FogHeight` (the installed
    /// classes declare it; it matches the actor's `Location.Z` on the test maps), else the owning actor's
    /// `Location.Z`. `Err` says why there is none.
    pub fn of(e: &FogExport) -> Result<ExponentialFog, String> {
        if !e.enabled() {
            return Err(String::from("bEnabled is false"));
        }
        let need = |n: &str| e.float(n).ok_or_else(|| format!("no float {n}"));
        let height = match e.float("FogHeight") {
            Some(h) => h,
            None => e.location.ok_or("no Height and no actor Location")?[2],
        };
        let scaled = |c: &str, b: &str| -> Result<[f32; 3], String> {
            let colour = e.colour(c).ok_or_else(|| format!("no {c}"))?;
            let brightness = need(b)?;
            Ok(colour.map(|v| v * brightness))
        };
        Ok(ExponentialFog {
            height,
            density: need("FogDensity")?,
            falloff: need("FogHeightFalloff")?,
            max_opacity: need("FogMaxOpacity")?,
            start_distance: need("StartDistance")?,
            terminator_degrees: need("LightTerminatorAngle")?,
            toward: scaled("LightInscatteringColor", "LightInscatteringBrightness")?,
            opposite: scaled("OppositeLightColor", "OppositeLightBrightness")?,
        })
    }
}

/// The fog part of the per-frame uniforms ([`FOG_BYTES`]); the default draws no fog.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct FogUniform {
    pub layers: [Option<HeightLayer>; MAX_LAYERS],
    pub exponential: Option<ExponentialFog>,
}

impl FogUniform {
    /// The uniform's bytes: head (layer count, exponential on, 0, 0); per layer (height, density, start,
    /// extinction), (inscatter, 0); the exponential term (height, density, falloff, max opacity), (toward, start),
    /// (opposite, terminator degrees).
    pub fn bytes(&self) -> Vec<u8> {
        let mut v = [0f32; FOG_BYTES / 4];
        let layers: Vec<&HeightLayer> = self.layers.iter().flatten().collect();
        v[0] = layers.len() as f32;
        for (i, l) in layers.iter().enumerate() {
            let at = 4 + 8 * i;
            v[at..at + 4].copy_from_slice(&[l.height, l.density, l.start_distance, l.extinction_distance]);
            v[at + 4..at + 7].copy_from_slice(&l.inscatter);
        }
        if let Some(e) = &self.exponential {
            v[1] = 1.0;
            let at = 4 + 8 * MAX_LAYERS;
            v[at..at + 4].copy_from_slice(&[e.height, e.density, e.falloff, e.max_opacity]);
            v[at + 4..at + 7].copy_from_slice(&e.toward);
            v[at + 7] = e.start_distance;
            v[at + 8..at + 11].copy_from_slice(&e.opposite);
            v[at + 11] = e.terminator_degrees;
        }
        v.iter().flat_map(|f| f.to_le_bytes()).collect()
    }
}

/// The scene's fog: every fog export, what is drawn, and the fog-named settings of the post-process chain and the
/// levels' `WorldInfo`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SceneFog {
    pub map: String,
    pub exports: Vec<FogExport>,
    /// The fog-named properties of the chain's effects and of each `WorldInfo`: `(object, property, value)`.
    pub settings: Vec<(String, String, String)>,
    /// What could not be read outside the exports (the chain, a `WorldInfo`).
    pub errors: Vec<String>,
}

impl SceneFog {
    /// Reads the fog of `scene`'s levels through `defs` and `space` (the store and space the scene was loaded with).
    pub fn read(defs: &mut DefStore, space: &mut ObjectSpace, scene: &Scene) -> SceneFog {
        let mut fog = SceneFog { map: scene.map.clone(), ..SceneFog::default() };
        for level in &scene.levels {
            let package = level.package;
            let count = defs.packages().get(package).exports.len();
            for index in 1..=i32::try_from(count).unwrap_or(i32::MAX) {
                let (class, path, outer) = {
                    let pkg = defs.packages().get(package);
                    let Ok(entry) = pkg.object(index) else { continue };
                    if entry.class == 0 {
                        continue;
                    }
                    (pkg.path_of(entry.class).unwrap_or_default(), pkg.path_of(index).unwrap_or_default(), entry.outer)
                };
                let short = class.rsplit('.').next().unwrap_or(&class);
                let Some(rest) = path.strip_prefix("TheWorld.PersistentLevel.") else { continue };
                if short.starts_with("WorldInfo") || short == "WillowWorldInfo" {
                    if !rest.contains('.') {
                        fog.read_world_info(defs, space, package, index, &level.name, &path);
                    }
                    continue;
                }
                if !short.contains("Fog") {
                    continue;
                }
                let actor = !rest.contains('.');
                let mut e = FogExport {
                    level: level.name.clone(),
                    path,
                    class: class.clone(),
                    location: None,
                    values: Vec::new(),
                    error: None,
                };
                let prefix = if actor { PropertyPrefix::PlacedActor } else { PropertyPrefix::Component };
                match defs.load_export(space, package, index, prefix) {
                    Ok(o) => {
                        e.values = fog_values(space, o);
                        if actor {
                            e.location = read_vector(space, o, "Location").ok();
                        }
                    }
                    Err(err) => e.error = Some(err.to_string()),
                }
                if !actor
                    && let Ok(o) = defs.load_export(space, package, outer, PropertyPrefix::PlacedActor)
                {
                    e.location = read_vector(space, o, "Location").ok();
                }
                fog.exports.push(e);
            }
        }
        fog.read_chain(defs, space);
        fog
    }

    fn read_world_info(
        &mut self,
        defs: &mut DefStore,
        space: &mut ObjectSpace,
        package: u32,
        index: i32,
        level: &str,
        path: &str,
    ) {
        match defs.load_export(space, package, index, PropertyPrefix::PlacedActor) {
            Ok(o) => {
                for (name, value) in named_fog_fields(space, o) {
                    self.settings.push((format!("{level}:{path}"), name, value));
                }
            }
            Err(e) => self.errors.push(format!("{level}:{path}: {e}")),
        }
    }

    fn read_chain(&mut self, defs: &mut DefStore, space: &mut ObjectSpace) {
        let read = |defs: &mut DefStore, space: &mut ObjectSpace| -> Result<Vec<(String, String, String)>, String> {
            let path = ow_core::ObjectPath::parse(CHAIN).map_err(|e| e.to_string())?;
            let chain = defs
                .find(space, &path)
                .map_err(|e| e.to_string())?
                .ok_or_else(|| format!("{CHAIN} is not in the packages"))?;
            defs.ensure_loaded(space, chain).map_err(|e| e.to_string())?;
            let mut out = Vec::new();
            for (i, effect) in crate::scene::read_objects(space, chain, "Effects")?.into_iter().flatten().enumerate() {
                defs.ensure_loaded(space, effect).map_err(|e| e.to_string())?;
                let class = space.heap.get(effect).map_err(|e| e.to_string())?.class;
                let class_path = space.classes.layout(class).path().as_str().to_string();
                let fields = named_fog_fields(space, effect);
                out.push((format!("{CHAIN}.Effects[{i}]"), String::from("class"), class_path));
                for (name, value) in fields {
                    out.push((format!("{CHAIN}.Effects[{i}]"), name, value));
                }
            }
            Ok(out)
        };
        match read(defs, space) {
            Ok(rows) => self.settings.extend(rows),
            Err(e) => self.errors.push(format!("{CHAIN}: {e}")),
        }
    }

    /// The fog drawn: the first [`MAX_LAYERS`] height layers and the first exponential term, with why each other
    /// fog export is not drawn.
    pub fn uniform(&self) -> (FogUniform, Vec<String>) {
        let mut u = FogUniform::default();
        let mut skipped = Vec::new();
        let mut n = 0;
        for e in &self.exports {
            let what = format!("{}:{} ({})", e.level, e.path, e.short_class());
            if let Some(err) = &e.error {
                skipped.push(format!("{what}: not read: {err}"));
            } else if e.is_height_component() {
                match HeightLayer::of(e) {
                    Ok(l) if n < MAX_LAYERS => {
                        u.layers[n] = Some(l);
                        n += 1;
                    }
                    Ok(_) => skipped.push(format!("{what}: past the {MAX_LAYERS} layers drawn")),
                    Err(r) => skipped.push(format!("{what}: {r}")),
                }
            } else if e.is_exponential_component() {
                match ExponentialFog::of(e) {
                    Ok(x) if u.exponential.is_none() => u.exponential = Some(x),
                    Ok(_) => skipped.push(format!("{what}: a second exponential fog")),
                    Err(r) => skipped.push(format!("{what}: {r}")),
                }
            } else if e.short_class().contains("FogVolume") && e.short_class().ends_with("Component") {
                skipped.push(format!("{what}: fog volumes draw through their own mesh and material, not ported"));
            }
        }
        (u, skipped)
    }

    /// The census, one line each: exports by class, each export's values, what is drawn and skipped, and the
    /// chain's and `WorldInfo`s' fog settings.
    pub fn census(&self) -> Vec<String> {
        let mut out = Vec::new();
        let mut by_class: Vec<(String, usize, usize)> = Vec::new();
        for e in &self.exports {
            match by_class.iter_mut().find(|(c, _, _)| *c == e.class) {
                Some(row) => {
                    row.1 += 1;
                    row.2 += usize::from(e.enabled());
                }
                None => by_class.push((e.class.clone(), 1, usize::from(e.enabled()))),
            }
        }
        let classes: Vec<String> = by_class.iter().map(|(c, n, on)| format!("{c} {n} ({on} enabled)")).collect();
        out.push(format!(
            "fog {}: {} fog exports; by class: {}",
            self.map,
            self.exports.len(),
            if classes.is_empty() { String::from("none") } else { classes.join(", ") }
        ));
        for e in &self.exports {
            let values: Vec<String> = e.values.iter().map(|(n, v)| format!("{n}={v}")).collect();
            let at = e.location.map_or(String::from("?"), |l| format!("[{:.0}, {:.0}, {:.0}]", l[0], l[1], l[2]));
            match &e.error {
                Some(err) => out.push(format!("fog export {}:{} {}: not read: {err}", e.level, e.path, e.class)),
                None => out.push(format!(
                    "fog export {}:{} {} at {at}, enabled {}: {}",
                    e.level,
                    e.path,
                    e.class,
                    e.enabled(),
                    values.join(" ")
                )),
            }
        }
        if self.exports.iter().any(|e| matches!(e.short_class(), "HeightFog" | "ExponentialHeightFog")) {
            out.push(String::from(
                "fog note: HeightFog's and ExponentialHeightFog's PostBeginPlay copy the component's bEnabled into the \
                 actor's (Engine.u script, research/script_disasm.py), so the component's flag decides what is drawn",
            ));
        }
        let (u, skipped) = self.uniform();
        for (i, l) in u.layers.iter().flatten().enumerate() {
            out.push(format!(
                "fog drawn layer {i}: height {} density {} start {} extinction {} inscatter linear ({:.4}, {:.4}, {:.4})",
                l.height, l.density, l.start_distance, l.extinction_distance, l.inscatter[0], l.inscatter[1], l.inscatter[2]
            ));
        }
        if let Some(x) = &u.exponential {
            out.push(format!("fog drawn exponential: {x:?}"));
        }
        if u.layers.iter().all(Option::is_none) && u.exponential.is_none() {
            out.push(String::from("fog drawn: none"));
        }
        for s in skipped {
            out.push(format!("fog skipped {s}"));
        }
        if self.settings.iter().all(|(_, n, _)| n == "class") {
            out.push(String::from("fog settings: no fog-named property in the chain's effects or the WorldInfos"));
        }
        for (object, name, value) in &self.settings {
            out.push(format!("fog setting {object} {name} = {value}"));
        }
        for e in &self.errors {
            out.push(format!("fog refused {e}"));
        }
        out
    }
}

/// The class path of a class id.
fn class_path(space: &ObjectSpace, class: ow_object::ids::ClassId) -> String {
    space.classes.layout(class).path().as_str().to_string()
}

/// Every property declared by a class whose name holds `Fog`, in `o`'s class chain, with its value.
fn fog_values(space: &ObjectSpace, o: ObjRef) -> Vec<(String, FogValue)> {
    let Ok(obj) = space.heap.get(o) else { return Vec::new() };
    let Ok(props) = space.classes.props(obj.class) else { return Vec::new() };
    let mut out = Vec::new();
    for (p, decl) in props {
        if !class_path(space, p.declared_in).rsplit('.').next().unwrap_or("").contains("Fog") {
            continue;
        }
        let name = space.names.text(decl.name).to_string();
        let Ok(Some(v)) = crate::scene::read(space, o, &name) else { continue };
        if let Some(fv) = fog_value(space, &decl.kind, v) {
            out.push((name, fv));
        }
    }
    out
}

/// A value as the census shows it, where it is a scalar, a colour, a vector or an object reference.
fn fog_value(space: &ObjectSpace, kind: &PropKind, v: &Value) -> Option<FogValue> {
    Some(match v {
        Value::Float(f) => FogValue::Float(*f),
        Value::Int(i) => FogValue::Int(*i),
        Value::Bool(b) => FogValue::Bool(*b),
        Value::Byte(b) => FogValue::Byte(*b),
        Value::Object(r) => FogValue::Object(r.map(|_| String::from("set"))),
        Value::Struct(_) => {
            let PropKind::Struct(s) = kind else { return None };
            let ty = space.classes.struct_layout(*s)?.path().as_str().to_string();
            let short = ty.rsplit('.').next().unwrap_or(&ty);
            let field = |n: &str| struct_field(space, v, n);
            match short {
                "Color" => {
                    let b = |n| match field(n) {
                        Some(Value::Byte(b)) => Some(*b),
                        _ => None,
                    };
                    FogValue::Color([b("R")?, b("G")?, b("B")?, b("A")?])
                }
                "LinearColor" => {
                    let f = |n| match field(n) {
                        Some(Value::Float(f)) => Some(*f),
                        _ => None,
                    };
                    FogValue::Linear([f("R")?, f("G")?, f("B")?, f("A")?])
                }
                "Vector" => {
                    let f = |n| match field(n) {
                        Some(Value::Float(f)) => Some(*f),
                        _ => None,
                    };
                    FogValue::Vector([f("X")?, f("Y")?, f("Z")?])
                }
                _ => return None,
            }
        }
        _ => return None,
    })
}

/// Every property of `o` whose name holds `fog` (any case), and every such field one level inside its struct
/// properties (`Settings.FieldName`), with its value as text.
fn named_fog_fields(space: &ObjectSpace, o: ObjRef) -> Vec<(String, String)> {
    let Ok(obj) = space.heap.get(o) else { return Vec::new() };
    let Ok(props) = space.classes.props(obj.class) else { return Vec::new() };
    let mut out = Vec::new();
    for (_, decl) in props {
        let name = space.names.text(decl.name).to_string();
        let Ok(Some(v)) = crate::scene::read(space, o, &name) else { continue };
        if name.to_ascii_lowercase().contains("fog") {
            let text = fog_value(space, &decl.kind, v).map_or_else(|| format!("({})", v.kind_name()), |f| f.to_string());
            out.push((name.clone(), text));
        }
        if let (PropKind::Struct(s), Value::Struct(sv)) = (&decl.kind, v)
            && let Some(layout) = space.classes.struct_layout(*s)
        {
            for (entry, field) in layout.fields() {
                let fname = space.names.text(field.name).to_string();
                if !fname.to_ascii_lowercase().contains("fog") {
                    continue;
                }
                let Some(fv) = usize::try_from(entry).ok().and_then(|i| sv.fields.get(i)) else { continue };
                let text = fog_value(space, &field.kind, fv).map_or_else(|| format!("({})", fv.kind_name()), |f| f.to_string());
                out.push((format!("{name}.{fname}"), text));
            }
        }
    }
    out
}

/// The fog term, shared by the scene, terrain and skin shaders. It reads `globals.fog`, `globals.camera` and
/// `globals.sun_dir`, which each of those `Globals` declares.
pub const SHADER: &str = r#"
// Lane V3-FOG (crate::fog): the packages' height fog, UNVERIFIED for BL2.
fn fog_below(c: vec3<f32>, p: vec3<f32>, height: f32, start: f32) -> f32 {
    let ray = p - c;
    let len = length(ray);
    if (len <= 0.0) {
        return 0.0;
    }
    var t0 = 0.0;
    var t1 = 1.0;
    if (abs(ray.z) < 1e-4) {
        if (c.z >= height) {
            return 0.0;
        }
    } else {
        let th = (height - c.z) / ray.z;
        if (ray.z > 0.0) {
            t1 = min(t1, th);
        } else {
            t0 = max(t0, th);
        }
    }
    t0 = max(t0, start / len);
    return max(t1 - t0, 0.0) * len;
}

// mode: the material's alpha mode (0 opaque, 1 translucent, 2 additive, 3 modulate).
fn fog_apply(rgb: vec3<f32>, world: vec3<f32>, mode: f32) -> vec3<f32> {
    if (mode > 2.5) {
        return rgb;
    }
    let additive = mode > 1.5;
    let c = globals.camera.xyz;
    var out = rgb;
    let count = u32(globals.fog[0].x);
    for (var i = 0u; i < 4u; i = i + 1u) {
        if (i >= count) {
            break;
        }
        let a = globals.fog[1u + 2u * i];
        let b = globals.fog[2u + 2u * i];
        let l = fog_below(c, world, a.x, a.z);
        var t = exp(-a.y * l);
        if (a.w > 0.0) {
            t = min(t, clamp(1.0 - l / a.w, 0.0, 1.0));
        }
        let inscatter = select(b.rgb, vec3<f32>(0.0), additive);
        out = out * t + inscatter * (1.0 - t);
    }
    if (globals.fog[0].y > 0.5) {
        let e0 = globals.fog[9];
        let e1 = globals.fog[10];
        let e2 = globals.fog[11];
        let ray = world - c;
        let len = length(ray);
        if (len > e1.w) {
            let dir = ray / len;
            let begin = c + dir * e1.w;
            let run = len - e1.w;
            let dz = (world.z - begin.z) * e0.z;
            var shape = 1.0;
            if (abs(dz) > 1e-4) {
                shape = (1.0 - exp(-dz)) / dz;
            }
            let integral = e0.y * exp(-e0.z * (begin.z - e0.x)) * run * shape;
            let amount = min(1.0 - exp(-integral), e0.w);
            let toward = dot(dir, normalize(globals.sun_dir.xyz));
            let half_width = max(sin(radians(e2.w) * 0.5), 1e-4);
            let k = clamp(toward / half_width * 0.5 + 0.5, 0.0, 1.0);
            let colour = select(mix(e2.rgb, e1.rgb, k), vec3<f32>(0.0), additive);
            out = out * (1.0 - amount) + colour * amount;
        }
    }
    return out;
}
"#;

#[cfg(test)]
mod tests;
