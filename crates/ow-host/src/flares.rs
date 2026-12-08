//! Owner: lane V4-FLARES (BL2_MMO fork, visual parity plan). Lens flares and light shafts as the levels carry them:
//! a census of every lens flare and light shaft object of the scene's levels, and the light shafts drawn by the host
//! as a pass of the post-process chain, before bloom.
//!
//! AI-assisted (Claude Code). Written from the packages as the repo's readers decode them (`ow-package --census`,
//! `--exports`, `--properties`, the definition store with class defaults), from the property names and the public
//! descriptions of UE3's light shaft parameters (the light component's `OcclusionDepthRange`,
//! `OcclusionMaskDarkness`, `BloomScale`, `BloomThreshold`, `BloomScreenBlendThreshold`, `BloomTint`,
//! `RadialBlurPercent`, as UE3/UDK and later Unreal documentation describe them), and from the wgpu 30 API; not from
//! any listing or shader dump. No bl-sdk live read and no REA decode were available to this lane (neither is
//! installed here). Decision: `docs/decisions/2026-12/2026-12-06-*-light-shafts-*`.
//!
//! **What the Sanctuary packages hold** (counted by this lane with `ow-package --census` on every `Sanctuary*`
//! package, 2026-12-08): **no lens flare object at all**: no `Engine.LensFlare` asset, `LensFlareComponent` or
//! `LensFlareSource` actor, export or import. The flare-named things in them are materials and textures
//! (`Mat_Lens_Flare_PD`, `Mati_LensFlare02`, `Round_Flare_Sun_Dif`, ...), which draw through the meshes and particle
//! systems that use them (the material and particle lanes), not through UE3's lens flare path. The light shafts are
//! one `Engine.LightShafts` actor and its `Engine.LightShaftComponent` in `Sanctuary_Light`, and two Matinee property
//! tracks of the day-night cycle on the component's `BloomScale` and `BloomTint` (read by lane V3-DYNLIGHTS, which
//! leaves them unapplied, and applied here).
//!
//! **What is read** ([`SceneFlares::read`]): in every level of the scene, each export under `TheWorld.PersistentLevel`
//! whose class name holds `LensFlare` or `LightShaft`, loaded through the store (an actor at the placed-actor prefix,
//! a component at the component prefix, class defaults applied where the export serializes nothing). For a component
//! every property a `LightShaft` class declares and each of [`SHAFT_PROPERTIES`] is listed with its value; for an
//! actor its `Rotation`. Each level's imports whose class is a lens flare class are counted too. The dominant
//! directional light's own shaft properties are reported beside them (its serialized tags, over its class default),
//! since UE3 also lets any light component draw shafts.
//!
//! **What is drawn** ([`ShaftSource`]): the first light shaft component whose `bEnabled` and `bRenderLightShafts` are
//! true (class defaults included), at most [`MAX_SHAFTS`]; the others are listed as skipped. Its direction is its
//! owning actor's: a directional source, toward the negative of the actor's forward axis (UE3 lights shine along
//! their X axis; the host's reading for this class, UNVERIFIED). Matinee tracks on the component's shaft properties
//! override the serialized values each frame at the renderer's clock ([`ShaftSource::at`]).
//!
//! **The pass** ([`LightShaftPass`]; the host's reading of the public descriptions, **every step UNVERIFIED for
//! BL2**, whose light shaft shaders are native and not read):
//! 1. The source's screen point is the projection of the direction (`w = 0`); a source behind the camera draws
//!    nothing. The effect fades with `max(cos a, 0)`, `a` the angle between the view axis and the source direction
//!    (Unreal documents that shafts fade out as the view turns 90 degrees from the light; the cosine is the host's
//!    curve).
//! 2. **Mask** at half resolution ([`DOWNSAMPLE`]): a pixel is unoccluded when its view depth is beyond
//!    `OcclusionDepthRange` ("everything closer than this occludes") or it is empty (the cleared far depth). The
//!    bloom source is the unoccluded pixels' scene colour above `BloomThreshold`, by luminance, hue kept
//!    (`c * max(L - T, 0) / L`; "scene colour luminance must be larger than this"); the occlusion source is 1 where
//!    unoccluded, 0 elsewhere.
//! 3. **Radial blur** toward the source: [`BLUR_PASSES`] passes of [`BLUR_TAPS`] taps each, the taps of pass `k`
//!    spaced `1 / TAPS^(k+1)` of the blur length (a progressive radial blur), the length `RadialBlurPercent / 100`
//!    of the distance to the source ("100 is the longest blur, 0 none").
//! 4. **Composite** at full resolution: within the host's screen falloff `w = saturate(1 - d / FALLOFF_RADIUS)`
//!    times the fade (`d` the distance to the source in screen heights; [`FALLOFF_RADIUS`] is a host constant), the
//!    scene is darkened toward `OcclusionMaskDarkness` where the blurred occlusion is low (1 is "no darkening"), and
//!    the blurred bloom times `BloomScale` and `BloomTint` (linear, an `FColor` through the 2.2 power) is added,
//!    screen-blended against `BloomScreenBlendThreshold` as lane V5-BLOOM does it ("scene colour luminance must be
//!    less than this to receive bloom").
//!
//! It runs in the chain's Uber slot at [`UBER_ORDER_SHAFTS`], before bloom and the grade: UE3 draws light shafts in
//! the scene renderer, before its post-process chain (public UE3 behaviour, UNVERIFIED for BL2). Values are compared
//! on the HDR scene target's scale, where the host's exposure maps the brightest sun and sky sum to 1 (lane
//! V5-BLOOM's note applies: whether BL2's scene colour has that scale is not known).
//!
//! **Lens flares** (UE3's `LensFlare` assets with their reflection elements) are not drawn: none of the scene's
//! levels hold one, so there is nothing to read the element layout from or check a drawing against. The census
//! counts them on any map that has them.

use ow_core::units::Rotator;
use ow_defs::DefStore;
use ow_object::heap::ObjectSpace;
use ow_object::ids::ObjRef;
use ow_object::layout::PropKind;
use ow_object::prefix::PropertyPrefix;
use ow_object::value::Value;
use ow_package::props::PropValue;

use std::sync::{Arc, Mutex};

use crate::fog::FogValue;
use crate::frame::{self, Mat4};
use crate::lighting::{SceneLights, linear_color};
use crate::lighting::dynamic::DynamicLights;
use crate::material::animated::Driver;
use crate::post::chain::{PostFrame, PostPass, SCENE_FORMAT};
use crate::scene::{Scene, read_rotator, struct_field};

/// The light component properties UE3 gives its light shafts, read and shown for every shaft component.
pub const SHAFT_PROPERTIES: [&str; 9] = [
    "bEnabled",
    "bRenderLightShafts",
    "OcclusionDepthRange",
    "OcclusionMaskDarkness",
    "BloomScale",
    "BloomThreshold",
    "BloomScreenBlendThreshold",
    "BloomTint",
    "RadialBlurPercent",
];
/// Light shaft components drawn (the first enabled one).
pub const MAX_SHAFTS: usize = 1;
/// Where the pass goes in the Uber slot: before bloom (`crate::post::chain::UBER_ORDER_BLOOM`, 10).
pub const UBER_ORDER_SHAFTS: crate::post::chain::PassOrder = 5;
/// The mask and blur resolution divisor on each axis (host choice).
pub const DOWNSAMPLE: u32 = 2;
/// Radial blur passes and taps per pass (host choice: 8^3 = 512 effective samples over the blur length).
pub const BLUR_PASSES: usize = 3;
pub const BLUR_TAPS: u32 = 8;
/// Host constant, UNVERIFIED: the screen distance from the source, in screen heights, at which the darkening and
/// the bloom have faded to nothing.
pub const FALLOFF_RADIUS: f32 = 1.0;
/// Rec. 709 luminance weights (host choice, as lane V5-BLOOM's).
pub const LUMA: [f32; 3] = [0.2126, 0.7152, 0.0722];

/// One lens flare or light shaft export of a level.
#[derive(Debug, Clone, PartialEq)]
pub struct FlareExport {
    pub level: String,
    pub path: String,
    pub class: String,
    /// An actor's `Rotation`; for a component, its owning actor's.
    pub rotation: Option<Rotator>,
    /// The owning actor's path (a component's outer; an actor's own).
    pub actor: String,
    /// The shaft properties ([`SHAFT_PROPERTIES`] and every property a `LightShaft` class declares), class defaults
    /// applied. Empty for an actor.
    pub values: Vec<(String, FogValue)>,
    pub error: Option<String>,
}

impl FlareExport {
    fn get(&self, name: &str) -> Option<&FogValue> {
        self.values.iter().find(|(n, _)| n == name).map(|(_, v)| v)
    }
    fn float(&self, name: &str) -> Option<f32> {
        match self.get(name)? {
            FogValue::Float(v) => Some(*v),
            _ => None,
        }
    }
    fn flag(&self, name: &str) -> Option<bool> {
        match self.get(name)? {
            FogValue::Bool(b) => Some(*b),
            _ => None,
        }
    }
    pub fn short_class(&self) -> &str {
        self.class.rsplit('.').next().unwrap_or(&self.class)
    }
    pub fn is_shaft_component(&self) -> bool {
        let c = self.short_class();
        c.contains("LightShaft") && c.ends_with("Component")
    }
    pub fn is_lens_flare(&self) -> bool {
        self.short_class().contains("LensFlare")
    }
}

/// The shaft settings a frame draws with (module documentation).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShaftSettings {
    pub occlusion_depth_range: f32,
    pub occlusion_mask_darkness: f32,
    pub bloom_scale: f32,
    pub bloom_threshold: f32,
    pub bloom_screen_blend_threshold: f32,
    /// Linear RGB.
    pub bloom_tint: [f32; 3],
    pub radial_blur_percent: f32,
}

impl ShaftSettings {
    /// The settings of an enabled shaft component that renders shafts; `Err` says why there are none.
    pub fn of(e: &FlareExport) -> Result<ShaftSettings, String> {
        if let Some(err) = &e.error {
            return Err(format!("not read: {err}"));
        }
        if e.flag("bEnabled") == Some(false) {
            return Err(String::from("bEnabled is false"));
        }
        match e.flag("bRenderLightShafts") {
            Some(true) => {}
            Some(false) => return Err(String::from("bRenderLightShafts is false")),
            None => return Err(String::from("no bRenderLightShafts")),
        }
        let need = |n: &str| e.float(n).ok_or_else(|| format!("no float {n}"));
        let tint = match e.get("BloomTint") {
            Some(FogValue::Color(c)) => linear_color([c[0], c[1], c[2]]),
            Some(FogValue::Linear(c)) => [c[0], c[1], c[2]],
            _ => return Err(String::from("no BloomTint colour")),
        };
        Ok(ShaftSettings {
            occlusion_depth_range: need("OcclusionDepthRange")?,
            occlusion_mask_darkness: need("OcclusionMaskDarkness")?,
            bloom_scale: need("BloomScale")?,
            bloom_threshold: need("BloomThreshold")?,
            bloom_screen_blend_threshold: need("BloomScreenBlendThreshold")?,
            bloom_tint: tint,
            radial_blur_percent: need("RadialBlurPercent")?,
        })
    }

    /// `self` with a track's value for `property` applied (a float track's value in X; a colour track's vector
    /// taken as linear colour, as lane V3-DYNLIGHTS takes it). `false` when the property has no field here.
    pub fn set(&mut self, property: &str, v: [f32; 3]) -> bool {
        match property {
            "OcclusionDepthRange" => self.occlusion_depth_range = v[0],
            "OcclusionMaskDarkness" => self.occlusion_mask_darkness = v[0],
            "BloomScale" => self.bloom_scale = v[0],
            "BloomThreshold" => self.bloom_threshold = v[0],
            "BloomScreenBlendThreshold" => self.bloom_screen_blend_threshold = v[0],
            "BloomTint" => self.bloom_tint = v,
            "RadialBlurPercent" => self.radial_blur_percent = v[0],
            _ => return false,
        }
        true
    }
}

/// A Matinee track on the drawn shaft's component.
#[derive(Debug, Clone, PartialEq)]
pub struct ShaftTrack {
    pub path: String,
    pub property: String,
    pub driver: Driver,
}

/// The light shaft drawn: its direction, serialized settings and tracks.
#[derive(Debug, Clone, PartialEq)]
pub struct ShaftSource {
    pub path: String,
    /// Unit direction toward the source.
    pub toward: [f32; 3],
    pub settings: ShaftSettings,
    pub tracks: Vec<ShaftTrack>,
}

impl ShaftSource {
    /// The settings at clock `t`: the serialized ones with each track's value (a track a gate holds keeps the
    /// serialized value).
    pub fn at(&self, t: f64) -> ShaftSettings {
        let mut s = self.settings;
        for track in &self.tracks {
            if let Some(v) = track.driver.value(t) {
                s.set(&track.property, v);
            }
        }
        s
    }
}

/// Where the source falls on the screen for one view.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScreenSource {
    /// Texture coordinates (0..1 across, 0 at the top); may lie off the screen.
    pub uv: [f32; 2],
    /// `max(cos a, 0)`, `a` between the view axis and the source direction; 0 behind the camera.
    pub fade: f32,
}

/// The source direction `toward` seen through `view_proj`: the projection of the direction (`w = 0`); `None` when it
/// is behind the camera or the projection does not read.
pub fn screen_source(view_proj: &Mat4, toward: [f32; 3]) -> Option<ScreenSource> {
    let c = view_proj.apply([toward[0], toward[1], toward[2], 0.0]);
    if !(c[3] > 1e-6) || !c.iter().all(|v| v.is_finite()) {
        return None;
    }
    let (x, y) = (c[0] / c[3], c[1] / c[3]);
    // The clip `w` of a direction is its view z, the cosine to the view axis for a unit direction.
    let len = (toward[0] * toward[0] + toward[1] * toward[1] + toward[2] * toward[2]).sqrt();
    let fade = (c[3] / len.max(1e-6)).clamp(0.0, 1.0);
    Some(ScreenSource { uv: [x * 0.5 + 0.5, 0.5 - y * 0.5], fade })
}

/// The near plane of the host's reverse-Z infinite projection (`crate::frame::perspective_reverse_z_infinite`):
/// clip z is the near distance for every point, so it is row 2 of the view-projection's translation column. View
/// depth is then `near / depth`.
pub fn near_of(view_proj: &Mat4) -> f32 {
    view_proj.cols[3][2]
}

/// The scene's lens flares and light shafts (module documentation).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SceneFlares {
    pub map: String,
    pub exports: Vec<FlareExport>,
    /// Lens flare class imports, by level: `(level, import path, class)`.
    pub lens_flare_imports: Vec<(String, String, String)>,
    /// The dominant directional light's shaft properties: `(name, value, where from)`.
    pub dominant: Vec<(String, String, &'static str)>,
    /// The unit direction toward the serialized sun, to compare.
    pub sun_toward: Option<[f32; 3]>,
    /// The drawn source, with tracks.
    pub source: Option<ShaftSource>,
    /// Shaft tracks found and why each other one is not applied: `(track path, property, applied or why not)`.
    pub track_lines: Vec<String>,
    pub skipped: Vec<String>,
    pub errors: Vec<String>,
}

impl SceneFlares {
    /// Reads the lens flares and light shafts of `scene`'s levels through `defs` and `space`; `lights` gives the
    /// dominant light, `dynamic` the Matinee tracks lane V3-DYNLIGHTS resolved.
    pub fn read(
        defs: &mut DefStore,
        space: &mut ObjectSpace,
        scene: &Scene,
        lights: &SceneLights,
        dynamic: &DynamicLights,
    ) -> SceneFlares {
        let mut out = SceneFlares { map: scene.map.clone(), ..SceneFlares::default() };
        out.sun_toward = lights.sun.as_ref().map(|s| s.toward());
        for level in &scene.levels {
            let package = level.package;
            let (count, imports) = {
                let pkg = defs.packages().get(package);
                (pkg.exports.len(), pkg.imports.len())
            };
            for i in 1..=i32::try_from(imports).unwrap_or(i32::MAX) {
                let pkg = defs.packages().get(package);
                let Ok(entry) = pkg.object(-i) else { continue };
                if entry.class_name.contains("LensFlare") {
                    let class = format!("{}.{}", entry.class_package, entry.class_name);
                    out.lens_flare_imports.push((level.name.clone(), pkg.path_of(-i).unwrap_or_default(), class));
                }
            }
            for index in 1..=i32::try_from(count).unwrap_or(i32::MAX) {
                let (class, path, outer) = {
                    let pkg = defs.packages().get(package);
                    let Ok(entry) = pkg.object(index) else { continue };
                    if entry.class == 0 {
                        continue;
                    }
                    (pkg.path_of(entry.class).unwrap_or_default(), pkg.path_of(index).unwrap_or_default(), entry.outer)
                };
                let short = class.rsplit('.').next().unwrap_or(&class).to_string();
                if !(short.contains("LensFlare") || short.contains("LightShaft")) {
                    continue;
                }
                let Some(rest) = path.strip_prefix("TheWorld.PersistentLevel.") else {
                    out.skipped.push(format!("{}:{path} ({short}): not placed in the level (a template)", level.name));
                    continue;
                };
                let actor = !rest.contains('.');
                let actor_path = if actor {
                    path.clone()
                } else {
                    defs.packages().get(package).path_of(outer).unwrap_or_default()
                };
                let mut e = FlareExport {
                    level: level.name.clone(),
                    path: path.clone(),
                    class: class.clone(),
                    rotation: None,
                    actor: actor_path,
                    values: Vec::new(),
                    error: None,
                };
                let prefix = if actor { PropertyPrefix::PlacedActor } else { PropertyPrefix::Component };
                match defs.load_export(space, package, index, prefix) {
                    Ok(o) => {
                        if actor {
                            e.rotation = read_rotator(space, o, "Rotation").ok();
                        } else {
                            e.values = shaft_values(space, o);
                        }
                    }
                    Err(err) => e.error = Some(err.to_string()),
                }
                if !actor {
                    match defs.load_export(space, package, outer, PropertyPrefix::PlacedActor) {
                        Ok(o) => match read_rotator(space, o, "Rotation") {
                            Ok(r) => e.rotation = Some(r),
                            Err(err) => out.errors.push(format!("{}:{}: the actor's Rotation: {err}", level.name, e.actor)),
                        },
                        Err(err) => out.errors.push(format!("{}:{}: {err}", level.name, e.actor)),
                    }
                }
                out.exports.push(e);
            }
        }
        out.read_dominant(defs, space, scene, lights);
        out.choose(dynamic);
        out
    }

    /// The dominant light's shaft properties: its class default, then its serialized tags where they hold one.
    fn read_dominant(&mut self, defs: &mut DefStore, space: &mut ObjectSpace, scene: &Scene, lights: &SceneLights) {
        let Some(sun) = &lights.sun else { return };
        const CLASS: &str = "Engine.DominantDirectionalLightComponent";
        match defs.class_default(space, CLASS) {
            Ok(o) => {
                for (n, v) in shaft_values(space, o) {
                    self.dominant.push((n, v.to_string(), "class default"));
                }
            }
            Err(e) => self.errors.push(format!("{CLASS} class default: {e}")),
        }
        let Some(level) = scene.levels.iter().find(|l| l.name == sun.level) else { return };
        let pkg = defs.packages().get(level.package);
        let component = (1..=i32::try_from(pkg.exports.len()).unwrap_or(i32::MAX)).find(|&i| {
            pkg.object(i).is_ok_and(|e| pkg.path_of(e.outer).ok().as_deref() == Some(sun.path.as_str()))
                && pkg.object(i).ok().and_then(|e| pkg.path_of(e.class).ok()).as_deref() == Some(CLASS)
        });
        let Some(component) = component else { return };
        match crate::lighting::anchored_tags(pkg, component, crate::lighting::DIRECTIONAL_ANCHOR, &["Brightness"]) {
            Ok((_, entries)) => {
                for entry in entries.iter().filter(|e| SHAFT_PROPERTIES.contains(&e.name.as_str())) {
                    let text = match &entry.value {
                        PropValue::Float(f) => f.to_string(),
                        PropValue::Bool(b) => b.to_string(),
                        PropValue::Struct { fields, .. } => {
                            let parts: Vec<String> = fields
                                .iter()
                                .filter_map(|f| match &f.value {
                                    PropValue::Byte(b) => Some(format!("{}={b}", f.name)),
                                    PropValue::Float(v) => Some(format!("{}={v}", f.name)),
                                    _ => None,
                                })
                                .collect();
                            format!("({})", parts.join(", "))
                        }
                        other => format!("{other:?}"),
                    };
                    self.dominant.retain(|(n, _, _)| *n != entry.name);
                    self.dominant.push((entry.name.clone(), text, "serialized"));
                }
            }
            Err(e) => self.errors.push(format!("{}:{}: the component's tags: {e}", sun.level, sun.path)),
        }
    }

    /// The drawn source (the first shaft component that draws) and its tracks; why each other one is skipped.
    fn choose(&mut self, dynamic: &DynamicLights) {
        for e in &self.exports {
            let what = format!("{}:{} ({})", e.level, e.path, e.short_class());
            if e.is_lens_flare() {
                self.skipped.push(format!("{what}: UE3 lens flares are not drawn by the host (none on the test maps)"));
                continue;
            }
            if !e.is_shaft_component() {
                continue;
            }
            let settings = match ShaftSettings::of(e) {
                Ok(s) => s,
                Err(why) => {
                    self.skipped.push(format!("{what}: {why}"));
                    continue;
                }
            };
            if self.source.is_some() {
                self.skipped.push(format!("{what}: past the {MAX_SHAFTS} light shaft drawn"));
                continue;
            }
            let Some(rotation) = e.rotation else {
                self.skipped.push(format!("{what}: its actor's Rotation did not read"));
                continue;
            };
            let forward = frame::rotator_forward(rotation);
            self.source = Some(ShaftSource {
                path: format!("{}:{}", e.level, e.path),
                toward: forward.map(|v| -v),
                settings,
                tracks: Vec::new(),
            });
        }
        // Tracks on the drawn shaft's actor (lane V3-DYNLIGHTS names the actor by its path in its level's file).
        let Some(source) = &mut self.source else {
            for t in dynamic.tracks.iter().filter(|t| t.property_name.contains("LightShaft")) {
                self.track_lines.push(format!("{}:{} {:?}: no light shaft drawn", t.level, t.path, t.property_name));
            }
            return;
        };
        let actor = self
            .exports
            .iter()
            .find(|e| format!("{}:{}", e.level, e.path) == source.path)
            .map(|e| (e.level.clone(), e.actor.clone()));
        let Some((level, actor_path)) = actor else { return };
        for t in &dynamic.tracks {
            if t.level != level || t.actor != actor_path {
                continue;
            }
            let applies = source.settings.clone().set(&t.property, [0.0; 3]);
            let line = match (&t.driver, applies) {
                (Some(d), true) => {
                    source.tracks.push(ShaftTrack { path: t.path.clone(), property: t.property.clone(), driver: d.clone() });
                    String::from("applied")
                }
                (None, _) => String::from("not applied: the track has no driver (lane V3-DYNLIGHTS's reason in its census)"),
                (Some(_), false) => format!("not applied: {} has no shaft field", t.property),
            };
            self.track_lines.push(format!("{}:{} {:?}: {line}", t.level, t.path, t.property_name));
        }
    }

    /// The census, one line each.
    pub fn census(&self) -> Vec<String> {
        let mut out = Vec::new();
        let mut by_class: Vec<(String, usize)> = Vec::new();
        for e in &self.exports {
            match by_class.iter_mut().find(|(c, _)| *c == e.class) {
                Some(row) => row.1 += 1,
                None => by_class.push((e.class.clone(), 1)),
            }
        }
        let classes: Vec<String> = by_class.iter().map(|(c, n)| format!("{c} {n}")).collect();
        let flares = self.exports.iter().filter(|e| e.is_lens_flare()).count();
        out.push(format!(
            "flares {}: {} lens flare exports, {} lens flare class imports, {} light shaft exports; by class: {}",
            self.map,
            flares,
            self.lens_flare_imports.len(),
            self.exports.len() - flares,
            if classes.is_empty() { String::from("none") } else { classes.join(", ") }
        ));
        for (level, path, class) in &self.lens_flare_imports {
            out.push(format!("flares import {level}:{path} {class}"));
        }
        for e in &self.exports {
            let values: Vec<String> = e.values.iter().map(|(n, v)| format!("{n}={v}")).collect();
            let rot = e.rotation.map_or(String::from("?"), |r| format!("({}, {}, {})", r.pitch, r.yaw, r.roll));
            match &e.error {
                Some(err) => out.push(format!("flares export {}:{} {}: not read: {err}", e.level, e.path, e.class)),
                None => out.push(format!(
                    "flares export {}:{} {} rotation {rot}{}{}",
                    e.level,
                    e.path,
                    e.class,
                    if values.is_empty() { "" } else { ": " },
                    values.join(" ")
                )),
            }
        }
        if !self.dominant.is_empty() {
            let d: Vec<String> = self.dominant.iter().map(|(n, v, w)| format!("{n}={v} ({w})")).collect();
            out.push(format!("flares dominant light shaft properties: {}", d.join(" ")));
        }
        match &self.source {
            Some(s) => {
                let angle = self.sun_toward.map_or(String::from("?"), |sun| {
                    let dot = (sun[0] * s.toward[0] + sun[1] * s.toward[1] + sun[2] * s.toward[2]).clamp(-1.0, 1.0);
                    format!("{:.1}", dot.acos().to_degrees())
                });
                out.push(format!(
                    "flares drawn light shaft {}: toward ({:.3}, {:.3}, {:.3}), {angle} degrees from the sun; {:?}; {} tracks",
                    s.path, s.toward[0], s.toward[1], s.toward[2], s.settings, s.tracks.len()
                ));
            }
            None => out.push(String::from("flares drawn light shaft: none")),
        }
        for t in &self.track_lines {
            out.push(format!("flares track {t}"));
        }
        for s in &self.skipped {
            out.push(format!("flares skipped {s}"));
        }
        for e in &self.errors {
            out.push(format!("flares refused {e}"));
        }
        out
    }
}

/// [`SHAFT_PROPERTIES`] and every property a `LightShaft` class declares, in `o`'s class chain, with values.
fn shaft_values(space: &ObjectSpace, o: ObjRef) -> Vec<(String, FogValue)> {
    let Ok(obj) = space.heap.get(o) else { return Vec::new() };
    let Ok(props) = space.classes.props(obj.class) else { return Vec::new() };
    let mut out = Vec::new();
    for (p, decl) in props {
        let name = space.names.text(decl.name).to_string();
        let declared = space.classes.layout(p.declared_in).path().as_str().to_string();
        if !(SHAFT_PROPERTIES.contains(&name.as_str()) || declared.rsplit('.').next().unwrap_or("").contains("LightShaft")) {
            continue;
        }
        let Ok(Some(v)) = crate::scene::read(space, o, &name) else { continue };
        if let Some(fv) = value_of(space, &decl.kind, v) {
            out.push((name, fv));
        }
    }
    out
}

/// A scalar, colour or vector value as the census shows it (lane V3-FOG's [`FogValue`]).
fn value_of(space: &ObjectSpace, kind: &PropKind, v: &Value) -> Option<FogValue> {
    Some(match v {
        Value::Float(f) => FogValue::Float(*f),
        Value::Int(i) => FogValue::Int(*i),
        Value::Bool(b) => FogValue::Bool(*b),
        Value::Byte(b) => FogValue::Byte(*b),
        Value::Struct(_) => {
            let PropKind::Struct(s) = kind else { return None };
            let ty = space.classes.struct_layout(*s)?.path().as_str().to_string();
            let float = |n| match struct_field(space, v, n) {
                Some(Value::Float(f)) => Some(*f),
                _ => None,
            };
            match ty.rsplit('.').next().unwrap_or(&ty) {
                "Color" => {
                    let b = |n| match struct_field(space, v, n) {
                        Some(Value::Byte(b)) => Some(*b),
                        _ => None,
                    };
                    FogValue::Color([b("R")?, b("G")?, b("B")?, b("A")?])
                }
                "LinearColor" => FogValue::Linear([float("R")?, float("G")?, float("B")?, float("A")?]),
                "Vector" => FogValue::Vector([float("X")?, float("Y")?, float("Z")?]),
                _ => return None,
            }
        }
        _ => return None,
    })
}

// ------------------------------------------------------------------------------------------------------------- GPU

/// What the last frame drew, for the capture's per-view line.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShaftFrame {
    pub screen: Option<ScreenSource>,
    pub settings: ShaftSettings,
    /// Whether the mask, blur and composite ran (the source in front, a non-zero fade, something to add or darken).
    pub drawn: bool,
}

#[derive(Default)]
struct Shared {
    source: Option<ShaftSource>,
    time: f64,
    last: Option<ShaftFrame>,
}

/// The handle the renderer and the callers hold on the installed pass: the scene's source, the clock, and the last
/// frame's values.
#[derive(Clone, Default)]
pub struct ShaftHandle(Arc<Mutex<Shared>>);

impl ShaftHandle {
    /// Sets the source the pass draws (`None`: it copies the image).
    pub fn set_source(&self, source: Option<ShaftSource>) {
        if let Ok(mut s) = self.0.lock() {
            s.source = source;
        }
    }
    /// Sets the clock the tracks read, seconds (the renderer's).
    pub fn set_time(&self, t: f64) {
        if let Ok(mut s) = self.0.lock() {
            s.time = t;
        }
    }
    /// The last frame's values, `None` before a frame with a source.
    pub fn last(&self) -> Option<ShaftFrame> {
        self.0.lock().ok().and_then(|s| s.last)
    }
    /// One line for the capture's per-view output.
    pub fn view_line(&self) -> String {
        match self.last() {
            None => String::from("no light shaft source"),
            Some(f) => {
                let s = f.settings;
                let at = f.screen.map_or(String::from("behind the camera"), |p| {
                    format!("source at uv ({:.3}, {:.3}) fade {:.3}", p.uv[0], p.uv[1], p.fade)
                });
                format!(
                    "{at}, drawn {}; BloomScale {:.3} BloomTint linear ({:.3}, {:.3}, {:.3}) threshold {} screen blend {} \
                     darkness {} depth range {} blur {}%",
                    f.drawn,
                    s.bloom_scale,
                    s.bloom_tint[0],
                    s.bloom_tint[1],
                    s.bloom_tint[2],
                    s.bloom_threshold,
                    s.bloom_screen_blend_threshold,
                    s.occlusion_mask_darkness,
                    s.occlusion_depth_range,
                    s.radial_blur_percent
                )
            }
        }
    }
}

/// Bytes of the shader's `Params`: six `vec4`s.
const PARAMS_BYTES: u64 = 6 * 16;

/// The uniform bytes: `a` (source uv, fade, near), `b` (depth range, darkness, threshold, screen blend threshold),
/// `c` (bloom scale, blur fraction, tap spacing, draws), `tint`, `size` (full, small), `d` (aspect, falloff radius).
pub fn params_bytes(s: &ShaftSettings, screen: ScreenSource, near: f32, spacing: f32, size: (u32, u32), draws: bool) -> Vec<u8> {
    let small = small_size(size);
    let floats = [
        screen.uv[0],
        screen.uv[1],
        screen.fade,
        near,
        s.occlusion_depth_range,
        s.occlusion_mask_darkness,
        s.bloom_threshold,
        s.bloom_screen_blend_threshold,
        s.bloom_scale,
        (s.radial_blur_percent / 100.0).clamp(0.0, 1.0),
        spacing,
        if draws { 1.0 } else { 0.0 },
        s.bloom_tint[0],
        s.bloom_tint[1],
        s.bloom_tint[2],
        0.0,
        size.0 as f32,
        size.1 as f32,
        small.0 as f32,
        small.1 as f32,
        size.0 as f32 / size.1.max(1) as f32,
        FALLOFF_RADIUS,
        0.0,
        0.0,
    ];
    floats.iter().flat_map(|f| f.to_le_bytes()).collect()
}

/// The mask and blur size for a frame size.
pub fn small_size(size: (u32, u32)) -> (u32, u32) {
    (size.0.div_ceil(DOWNSAMPLE).max(1), size.1.div_ceil(DOWNSAMPLE).max(1))
}

/// Whether a frame with these settings changes the image: the source in front with a fade, and a bloom to add or a
/// darkening to apply.
pub fn draws(s: &ShaftSettings, screen: Option<ScreenSource>) -> bool {
    let Some(p) = screen else { return false };
    let bloom = s.bloom_scale > 0.0 && s.bloom_tint.iter().any(|c| *c > 0.0);
    let darken = s.occlusion_mask_darkness < 1.0;
    p.fade > 0.0 && (bloom || darken)
}

/// The CPU twin of the composite for one pixel, for tests: scene colour `s`, blurred bloom `b`, blurred occlusion
/// `o`, at screen distance `d` (screen heights) from the source.
pub fn composite(s: [f32; 3], b: [f32; 3], o: f32, d: f32, fade: f32, p: &ShaftSettings) -> [f32; 3] {
    let w = (1.0 - d / FALLOFF_RADIUS).clamp(0.0, 1.0) * fade;
    let dark = 1.0 + (p.occlusion_mask_darkness + (1.0 - p.occlusion_mask_darkness) * o - 1.0) * w;
    let lum = s[0] * LUMA[0] + s[1] * LUMA[1] + s[2] * LUMA[2];
    let screen = if p.bloom_screen_blend_threshold > 0.0 {
        (1.0 - lum / p.bloom_screen_blend_threshold).clamp(0.0, 1.0)
    } else {
        0.0
    };
    std::array::from_fn(|i| s[i] * dark + b[i] * p.bloom_scale * p.bloom_tint[i] * w * screen)
}

/// The CPU twin of the mask's bloom term: the part of `c` above `threshold` by luminance, hue kept.
pub fn bright(c: [f32; 3], threshold: f32) -> [f32; 3] {
    let l = c[0] * LUMA[0] + c[1] * LUMA[1] + c[2] * LUMA[2];
    if l <= 1e-6 {
        return [0.0; 3];
    }
    let k = (l - threshold).max(0.0) / l;
    c.map(|v| v.max(0.0) * k)
}

const SHADER: &str = r#"
// Lane V4-FLARES (crate::flares): the light shafts, the host's reading of UE3's public descriptions; UNVERIFIED.
struct Params {
    a: vec4<f32>,
    b: vec4<f32>,
    c: vec4<f32>,
    tint: vec4<f32>,
    size: vec4<f32>,
    d: vec4<f32>,
};
@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var samp: sampler;
@group(0) @binding(2) var<uniform> p: Params;
@group(0) @binding(3) var depth_tex: texture_depth_2d;
@group(0) @binding(4) var shaft_tex: texture_2d<f32>;

const LUMA: vec3<f32> = vec3<f32>(0.2126, 0.7152, 0.0722);
const DOWNSAMPLE: i32 = 2;
const TAPS: i32 = 8;

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    return vec4<f32>(x * 2.0 - 1.0, y * 2.0 - 1.0, 0.0, 1.0);
}

fn bright(c: vec3<f32>) -> vec3<f32> {
    let l = dot(c, LUMA);
    if (l <= 1e-6) {
        return vec3<f32>(0.0);
    }
    return max(c, vec3<f32>(0.0)) * (max(l - p.b.z, 0.0) / l);
}

// Step 2: bloom source (rgb) and occlusion source (a), averaged over the full pixels a small pixel covers.
@fragment
fn fs_mask(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let full = vec2<i32>(p.size.xy);
    let base = vec2<i32>(pos.xy) * DOWNSAMPLE;
    var bloom = vec3<f32>(0.0);
    var open = 0.0;
    for (var j = 0; j < DOWNSAMPLE; j++) {
        for (var i = 0; i < DOWNSAMPLE; i++) {
            let c = clamp(base + vec2<i32>(i, j), vec2<i32>(0), full - vec2<i32>(1));
            let depth = textureLoad(depth_tex, c, 0);
            var far = 1.0;
            if (depth > 0.0 && p.a.w / depth <= p.b.x) {
                far = 0.0;
            }
            bloom += bright(textureLoad(src, c, 0).rgb) * far;
            open += far;
        }
    }
    let n = f32(DOWNSAMPLE * DOWNSAMPLE);
    return vec4<f32>(bloom / n, open / n);
}

// Step 3: one pass of the radial blur toward the source.
@fragment
fn fs_blur(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let uv = pos.xy / p.size.zw;
    let step = (p.a.xy - uv) * p.c.y * p.c.z;
    var sum = vec4<f32>(0.0);
    for (var k = 0; k < TAPS; k++) {
        sum += textureSampleLevel(src, samp, uv + step * f32(k), 0.0);
    }
    return sum / f32(TAPS);
}

// Step 4: darkening and bloom, within the screen falloff around the source.
@fragment
fn fs_composite(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let s = textureLoad(src, vec2<i32>(pos.xy), 0);
    if (p.c.w < 0.5) {
        return s;
    }
    let uv = pos.xy / p.size.xy;
    let b = textureSampleLevel(shaft_tex, samp, uv, 0.0);
    let d = length((uv - p.a.xy) * vec2<f32>(p.d.x, 1.0));
    let w = clamp(1.0 - d / p.d.y, 0.0, 1.0) * p.a.z;
    let dark = 1.0 + (mix(p.b.y, 1.0, b.a) - 1.0) * w;
    var screen = 0.0;
    if (p.b.w > 0.0) {
        screen = clamp(1.0 - dot(s.rgb, LUMA) / p.b.w, 0.0, 1.0);
    }
    let add = b.rgb * p.c.x * p.tint.rgb * w * screen;
    return vec4<f32>(s.rgb * dark + add, s.a);
}
"#;

/// The light shaft pass (module documentation), installed in the chain's Uber slot.
pub struct LightShaftPass {
    shared: ShaftHandle,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    mask: wgpu::RenderPipeline,
    blur: wgpu::RenderPipeline,
    composite: wgpu::RenderPipeline,
    /// Uniforms: the mask's and composite's, then each blur pass's.
    params: [wgpu::Buffer; 1 + BLUR_PASSES],
    /// Two small targets (ping-pong) with their size.
    small: Option<((u32, u32), [wgpu::TextureView; 2])>,
}

fn texture_entry(binding: u32, sample_type: wgpu::TextureSampleType) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture { sample_type, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
        count: None,
    }
}

impl LightShaftPass {
    /// The pass and the handle the renderer keeps on it.
    pub fn new(device: &wgpu::Device) -> (LightShaftPass, ShaftHandle) {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("light shafts shader"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let colour = wgpu::TextureSampleType::Float { filterable: true };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("light shafts"),
            entries: &[
                texture_entry(0, colour),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                texture_entry(3, wgpu::TextureSampleType::Depth),
                texture_entry(4, colour),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("light shafts"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = |entry: &str| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("light shafts"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: SCENE_FORMAT,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("light shafts"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let shared = ShaftHandle::default();
        let pass = LightShaftPass {
            shared: shared.clone(),
            mask: pipeline("fs_mask"),
            blur: pipeline("fs_blur"),
            composite: pipeline("fs_composite"),
            layout,
            sampler,
            params: std::array::from_fn(|_| {
                device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("light shafts params"),
                    size: PARAMS_BYTES,
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                })
            }),
            small: None,
        };
        (pass, shared)
    }

    fn group(
        &self,
        device: &wgpu::Device,
        src: &wgpu::TextureView,
        params: usize,
        depth: &wgpu::TextureView,
        shafts: &wgpu::TextureView,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("light shafts"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(src) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                wgpu::BindGroupEntry { binding: 2, resource: self.params[params].as_entire_binding() },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(depth) },
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(shafts) },
            ],
        })
    }
}

fn small_target(device: &wgpu::Device, size: (u32, u32)) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("light shafts small"),
            size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: SCENE_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
        .create_view(&Default::default())
}

fn draw(encoder: &mut wgpu::CommandEncoder, pipeline: &wgpu::RenderPipeline, group: &wgpu::BindGroup, target: &wgpu::TextureView) {
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("light shafts"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: target,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
        })],
        ..Default::default()
    });
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, group, &[]);
    pass.draw(0..3, 0..1);
}

impl PostPass for LightShaftPass {
    fn encode(&mut self, frame: &PostFrame<'_>, encoder: &mut wgpu::CommandEncoder, input: &wgpu::TextureView, output: &wgpu::TextureView) {
        let _p = crate::profile::scope("post: light shafts");
        let (device, size) = (frame.device, frame.size);
        let (source, time) = match self.shared.0.lock() {
            Ok(s) => (s.source.clone(), s.time),
            Err(_) => (None, 0.0),
        };
        let small = small_size(size);
        if self.small.as_ref().is_none_or(|(s, _)| *s != small) {
            self.small = Some((small, std::array::from_fn(|_| small_target(device, small))));
        }
        let Some((_, [a, b])) = &self.small else { return };
        let near = near_of(frame.view_proj);
        let (settings, screen) = match &source {
            Some(s) => (Some(s.at(time)), screen_source(frame.view_proj, s.toward)),
            None => (None, None),
        };
        let on = settings.as_ref().is_some_and(|s| draws(s, screen));
        let none = ShaftSettings {
            occlusion_depth_range: 0.0,
            occlusion_mask_darkness: 1.0,
            bloom_scale: 0.0,
            bloom_threshold: 0.0,
            bloom_screen_blend_threshold: 0.0,
            bloom_tint: [0.0; 3],
            radial_blur_percent: 0.0,
        };
        let s = settings.unwrap_or(none);
        let at = screen.unwrap_or(ScreenSource { uv: [0.5, 0.5], fade: 0.0 });
        frame.queue.write_buffer(&self.params[0], 0, &params_bytes(&s, at, near, 0.0, size, on));
        if on {
            let mut spacing = 1.0 / BLUR_TAPS as f32;
            for k in 0..BLUR_PASSES {
                frame.queue.write_buffer(&self.params[1 + k], 0, &params_bytes(&s, at, near, spacing, size, on));
                spacing /= BLUR_TAPS as f32;
            }
            draw(encoder, &self.mask, &self.group(device, input, 0, frame.depth, b), a);
            let (mut from, mut to) = (a, b);
            for k in 0..BLUR_PASSES {
                // Binding 4 is unused by the blur; it takes `from` so the target is bound only as the target.
                draw(encoder, &self.blur, &self.group(device, from, 1 + k, frame.depth, from), to);
                std::mem::swap(&mut from, &mut to);
            }
            draw(encoder, &self.composite, &self.group(device, input, 0, frame.depth, from), output);
        } else {
            draw(encoder, &self.composite, &self.group(device, input, 0, frame.depth, a), output);
        }
        if let (Ok(mut shared), Some(settings)) = (self.shared.0.lock(), settings) {
            shared.last = Some(ShaftFrame { screen, settings, drawn: on });
        }
    }
}

#[cfg(test)]
mod tests;
