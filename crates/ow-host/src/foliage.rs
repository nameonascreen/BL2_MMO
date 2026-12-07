//! Owner: lane V2-FOLIAGE (BL2_MMO fork, visual parity plan). Foliage fully drawn: which placements are foliage,
//! their per-component cull distances, and the wind sway their materials ask for.
//!
//! AI-assisted (Claude Code). Written from the packages' own tags (read with `ow-package` and the definition store)
//! and the wgpu API, not from any listing. Decision: `docs/decisions/2026-12/2026-12-06-*-foliage-*`.
//!
//! **What kinds of foliage placement the test maps hold** ([`KindCensus`], counted on every level a scene loads).
//! The installed Sanctuary_P, Glacial_P and Frost_P (and every level they stream) export no
//! `InstancedFoliageActor`, no `InstancedStaticMeshComponent` or other foliage component class, no SpeedTree class,
//! and no terrain with a `DecoLayers` tag (the name is in none of their name tables). Their plants are ordinary
//! `Engine.StaticMeshComponent`s, owned by `StaticMeshActor`s or posed by `StaticMeshCollectionActor` tails, which
//! the scene loader already places (`crate::scene`). This module therefore adds no new placement source: it picks
//! out which placements are foliage, makes sure each is drawn, and adds what the plain path lacked (cull distances
//! and wind). Should a level hold one of the absent kinds, the census counts it and the report names it as not read.
//!
//! **Which placements are foliage.** A placement is foliage when one of its section materials (the effective ones,
//! override or mesh section) has a base `Material` whose own tags set `bUsedWithFoliage` true (the engine's usage
//! flag for meshes placed with the foliage tool; Sanctuary's `Mat_Shrub_01` and `Mat_LichenGrass` set it), or asks
//! for wind (below). No name list is used. The flag is wider than plants: rugs, rocks, signs and light cones set it
//! too (Glacial_P, Frost_P), as UE3's foliage tool paints any mesh; they are counted with the plants. Masked leaves need nothing new: a masked material already discards under its
//! `OpacityMaskClipValue` (`crate::material`, the diffuse alpha as the opacity mask, the old host's approximation:
//! the graphs are stripped); the report counts the foliage section instances drawn masked and their clip values.
//!
//! **Cull distances.** A component's own tags may set `CachedMaxDrawDistance` (uu): in UE3 the distance the editor
//! bakes from the component's own `LDMaxDrawDistance` and the level's `CullDistanceVolume`s (public UE3 behaviour,
//! UNVERIFIED for BL2), so it is the one read here. The census counts the distance tags by name: on the three maps
//! static mesh components tag `CachedMaxDrawDistance` and `MaxDrawDistance`, never `LDMaxDrawDistance` or
//! `MinDrawDistance` (counts in the decision file); `MaxDrawDistance` is not applied (UNVERIFIED how it relates to
//! the cached value in BL2; lane V2-CULL's to settle).
//! For each drawn foliage instance with a distance, the renderer hides it while the eye is farther than that distance
//! from the centre of its world bounds (the mesh's LOD 0 vertex box through the placement's transform), and shows it
//! again inside it ([`FoliageGpu::cull`]); the comparison is UE3's public rule (distance from the bounds origin to the
//! view origin against the cached distance), UNVERIFIED for BL2 (no `LODDistanceFactor` or field-of-view scale is
//! applied). A mover is never culled here (its instance is the world's to write); a non-foliage component's distance
//! is counted and left to lane V2-CULL.
//!
//! **Wind.** A base material's own tags hold `WorldPositionOffset` only where the input was connected when it was
//! cooked (the cooker keeps the input and nulls its stripped expression; UNVERIFIED as a rule, it holds on every
//! material read here). The graph behind it is stripped, so the motion is read from the parameters that survive:
//! - `p_WindSpeed`, `p_WindWaveLength`, `p_WaveScale` (and `Wind_Speed`, `Wind_Scale`): a travelling wave
//!   ([`WindKind::Wave`]), base-anchored, along one world direction;
//! - `BaseSwayPower`, `SecondarySinePower`, `TimeStep`, `swayDirection`: a swing about the top of the mesh
//!   ([`WindKind::Hanging`]) along the material's `swayDirection` in the mesh's space.
//!
//! A material with the input but neither set is counted and not moved (its motion is unknown); one with the
//! parameters but no input is not moved either (the input is what moves vertices). The amplitudes, frequencies and
//! wavelength below (and the caps [`WAVE_MAX_FREQUENCY_HZ`] and [`WAVE_MAX_FRACTION`]: the parameters run to 25 and
//! 250 on Frost_P's flags) are host choices that turn each parameter's unit value into uu and hertz: the graph that does it
//! is stripped. UNVERIFIED as the game's motion; only "the material asks for wind" is read from the packages.
//! Time comes from the scene renderer's clock (`SceneRenderer::set_time` / `advance_time`): the capture sets it from
//! [`crate::capture::FRAME_SECONDS`] per frame from 0 at each view, the play and viewer loops advance it by their frame
//! interval. The renderer had no time input before this lane.
//!
//! **GPU layout.** The wind's mesh-local height range rides in the instance buffer's padding (the normal matrix
//! columns' fourth floats, which were written 0), so the vertex layout keeps its 16 attributes; the material uniform
//! gains two `vec4`s ([`set_wind`]); the globals' `params.y` is the time.

use ow_core::{ObjectPath, OrderedMap};
use ow_defs::DefStore;
use ow_object::heap::{ObjectSpace, Origin};
use ow_object::prefix::PropertyPrefix;
use ow_object::value::Value;
use ow_package::package::Package;
use ow_package::props::{self, NoArrayTypes, PropValue};

use crate::draw::{BatchKey, Instance, MeshData};
use crate::frame::{Affine, Mat4};
use crate::material::{Blend, MaterialInfo, MaterialLibrary};
use crate::scene::{self, ExportKey, Placement, Pose, Scene};

/// The scalar parameters that make a [`WindKind::Wave`].
pub const WAVE_PARAMETERS: [&str; 5] = ["p_WindSpeed", "p_WindWaveLength", "p_WaveScale", "Wind_Speed", "Wind_Scale"];
/// The parameters that make a [`WindKind::Hanging`] (scalars, and the `swayDirection` vector).
pub const HANGING_PARAMETERS: [&str; 4] = ["BaseSwayPower", "SecondarySinePower", "TimeStep", "swayDirection"];
/// A wave's tip displacement at `p_WaveScale` 1, uu (host choice; UNVERIFIED).
pub const WAVE_AMPLITUDE_UU: f32 = 4.0;
/// A wave's frequency at `p_WindSpeed` 1, hertz (host choice; UNVERIFIED).
pub const WAVE_FREQUENCY_HZ: f32 = 0.5;
/// A wave's length at `p_WindWaveLength` 1, uu (host choice; UNVERIFIED).
pub const WAVE_LENGTH_UU: f32 = 1024.0;
/// The world direction the wave travels and pushes along (unit, Z-up; host choice: the maps' wind direction is not
/// read, `WindDirectionalSource` drives no material parameter; UNVERIFIED).
pub const WAVE_DIRECTION: [f32; 3] = [0.894_427_2, 0.447_213_6, 0.0];
/// The fastest wave the host draws, hertz: the maps' `p_WindSpeed` runs to 25, which read at
/// [`WAVE_FREQUENCY_HZ`] per unit would flap a flag at over 12 Hz (host choice; UNVERIFIED).
pub const WAVE_MAX_FREQUENCY_HZ: f32 = 2.0;
/// The largest wave displacement as a fraction of the mesh's height: the maps' `p_WaveScale` runs to 250, whose unit
/// the stripped graph knows, so the shader caps the displacement here (host choice; UNVERIFIED). Kept in step with
/// `WAVE_MAX_FRACTION` in [`SHADER`].
pub const WAVE_MAX_FRACTION: f32 = 0.1;
/// A swing's frequency at `TimeStep` 1, hertz (host choice; UNVERIFIED).
pub const HANGING_FREQUENCY_HZ: f32 = 0.4;
/// The defaults of the hanging parameters where a chain sets none (Sanctuary's master's own defaults are these).
const HANGING_DEFAULTS: (f32, f32, f32, [f32; 3]) = (0.05, 0.25, 1.0, [0.0, 1.0, 0.0]);

/// How a material moves its vertices (module documentation).
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindKind {
    Wave,
    Hanging,
}

/// A material's wind, in the renderer's units.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Wind {
    pub kind: WindKind,
    /// Wave: the tip displacement, uu. Hanging: the swing as a fraction of the mesh's height.
    pub amplitude: f32,
    /// Hertz.
    pub frequency: f32,
    /// Wave: the wavelength, uu. Hanging: unused.
    pub wavelength: f32,
    /// Wave: the world direction. Hanging: the swing direction in the mesh's space.
    pub direction: [f32; 3],
    /// Hanging: the second sine's weight. Wave: unused.
    pub secondary: f32,
}

impl Wind {
    /// The two `vec4`s of the material uniform: `(amplitude, frequency, wavelength, kind)` and
    /// `(direction, secondary)`; kind 1 wave, 2 hanging.
    pub fn uniform(&self) -> [f32; 8] {
        let kind = match self.kind {
            WindKind::Wave => 1.0,
            WindKind::Hanging => 2.0,
        };
        let d = self.direction;
        [self.amplitude, self.frequency, self.wavelength, kind, d[0], d[1], d[2], self.secondary]
    }
}

/// What a material's chain says about wind (module documentation).
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WindRead {
    /// No `WorldPositionOffset` and no wind parameter.
    None,
    Moves(Wind),
    /// `WorldPositionOffset` is connected but no known parameter says how it moves: not animated.
    UnknownOffset,
    /// Wind parameters with no `WorldPositionOffset`: nothing moves the vertices.
    ParametersWithoutOffset,
}

/// The value of a named scalar of `scalars` (case ignored).
fn scalar(scalars: &[(String, f32)], name: &str) -> Option<f32> {
    let folded = name.to_lowercase();
    scalars.iter().find(|(n, _)| n.to_lowercase() == folded).map(|&(_, v)| v)
}

/// A finite, positive value, else `fallback`.
fn positive(v: Option<f32>, fallback: f32) -> f32 {
    v.filter(|v| v.is_finite() && *v > 0.0).unwrap_or(fallback)
}

/// The wind of a material: `offset` whether its base tags `WorldPositionOffset`, `scalars` its chain's named scalars,
/// `sway` its chain's `swayDirection` vector (module documentation).
pub fn wind_of(offset: bool, scalars: &[(String, f32)], sway: Option<[f32; 3]>) -> WindRead {
    let has = |names: &[&str]| names.iter().any(|n| scalar(scalars, n).is_some());
    let wave = has(&WAVE_PARAMETERS);
    let hanging = has(&HANGING_PARAMETERS[..3]) || sway.is_some();
    match (offset, wave || hanging) {
        (false, false) => WindRead::None,
        (false, true) => WindRead::ParametersWithoutOffset,
        (true, false) => WindRead::UnknownOffset,
        (true, true) if hanging && !wave => {
            let (power, secondary, step, default_direction) = HANGING_DEFAULTS;
            let d = sway.unwrap_or(default_direction);
            let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            let direction = if len.is_finite() && len > 0.0 { d.map(|c| c / len) } else { default_direction };
            WindRead::Moves(Wind {
                kind: WindKind::Hanging,
                amplitude: scalar(scalars, "BaseSwayPower").filter(|v| v.is_finite()).unwrap_or(power),
                frequency: HANGING_FREQUENCY_HZ * positive(scalar(scalars, "TimeStep"), step),
                wavelength: 0.0,
                direction,
                secondary: scalar(scalars, "SecondarySinePower").filter(|v| v.is_finite()).unwrap_or(secondary),
            })
        }
        (true, true) => {
            let speed = scalar(scalars, "p_WindSpeed").or_else(|| scalar(scalars, "Wind_Speed"));
            let scale = scalar(scalars, "p_WaveScale").or_else(|| scalar(scalars, "Wind_Scale"));
            WindRead::Moves(Wind {
                kind: WindKind::Wave,
                amplitude: WAVE_AMPLITUDE_UU * scale.filter(|v| v.is_finite()).unwrap_or(1.0),
                frequency: (WAVE_FREQUENCY_HZ * positive(speed, 1.0)).min(WAVE_MAX_FREQUENCY_HZ),
                wavelength: WAVE_LENGTH_UU * positive(scalar(scalars, "p_WindWaveLength"), 1.0),
                direction: WAVE_DIRECTION,
                secondary: 0.0,
            })
        }
    }
}

/// What a material says about foliage.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FoliageMaterial {
    /// The base's own tags set `bUsedWithFoliage` true.
    pub used_with_foliage: bool,
    /// The base's own tags hold `WorldPositionOffset`.
    pub world_position_offset: bool,
    pub wind: WindRead,
}

impl FoliageMaterial {
    /// A foliage material: used with foliage, or moved by wind.
    pub fn is_foliage(&self) -> bool {
        self.used_with_foliage || matches!(self.wind, WindRead::Moves(_))
    }

    pub fn moves(&self) -> Option<Wind> {
        match self.wind {
            WindRead::Moves(w) => Some(w),
            _ => None,
        }
    }
}

/// The placement kinds the scene's levels export (module documentation).
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Default)]
pub struct KindCensus {
    pub levels: usize,
    pub static_mesh_components: usize,
    pub static_mesh_actors: usize,
    pub collection_actors: usize,
    /// Exports of a class whose name holds `Foliage`, `InstancedStaticMesh` or `SpeedTree`, by class path.
    pub foliage_classes: OrderedMap<String, usize>,
    pub terrains: usize,
    /// Terrains whose own tags hold `DecoLayers`.
    pub terrains_with_decorations: usize,
    /// Static mesh components whose own tags set `CachedMaxDrawDistance`, `LDMaxDrawDistance`, `MaxDrawDistance` or
    /// `MinDrawDistance`, by name.
    pub distance_tags: OrderedMap<String, usize>,
}

impl KindCensus {
    pub fn summary(&self) -> String {
        let foliage = if self.foliage_classes.is_empty() {
            String::from("none")
        } else {
            self.foliage_classes.iter().map(|(c, n)| format!("{c} {n}")).collect::<Vec<_>>().join(", ")
        };
        format!(
            "kinds over {} levels: {} StaticMeshComponent, {} StaticMeshActor, {} StaticMeshCollectionActor; \
             foliage or instanced classes: {foliage} (not read: no reader); {} terrains, {} with DecoLayers (not read); \
             distance tags on components: {}",
            self.levels,
            self.static_mesh_components,
            self.static_mesh_actors,
            self.collection_actors,
            self.terrains,
            self.terrains_with_decorations,
            self.distance_tags.iter().map(|(n, c)| format!("{n} {c}")).collect::<Vec<_>>().join(", ")
        )
    }
}

/// What [`FoliageInputs::read`] reads (a hook field of [`MaterialLibrary`]).
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FoliageInputs {
    /// By material path (a key of [`Scene::materials`]).
    pub materials: OrderedMap<String, FoliageMaterial>,
    /// By placement: a `CachedMaxDrawDistance` its own tags set above 0, uu.
    pub cull_distances: OrderedMap<ExportKey, f32>,
    pub kinds: KindCensus,
    /// Placements whose own tags did not walk (no distance read), and base materials whose own tags did not.
    pub components_unread: usize,
    pub bases_unread: usize,
}

/// The own tags of export `index`, from `prefix` bytes in.
fn own_tags(package: &Package, index: i32, prefix: PropertyPrefix) -> Option<Vec<props::PropEntry>> {
    props::read_tagged(package, index, prefix.bytes(), &NoArrayTypes).ok().map(|t| t.entries)
}

/// The class name (last path segment) of export `index`.
fn class_name(package: &Package, index: i32) -> Option<String> {
    let class = package.object(index).ok()?.class;
    if class == 0 {
        return Some(String::from("Class"));
    }
    let path = package.path_of(class).ok()?;
    Some(path.rsplit('.').next().unwrap_or(&path).to_string())
}

impl FoliageInputs {
    /// Reads every scene material's foliage flags and wind, every placement's cull distance and the levels' kinds,
    /// through `defs` and `space` (the store the scene was loaded with) and `library` (its materials' chains).
    pub fn read(defs: &mut DefStore, space: &mut ObjectSpace, scene: &Scene, library: &MaterialLibrary) -> FoliageInputs {
        let mut out = FoliageInputs::default();
        for (path, info) in library.materials.iter() {
            let (used, offset) = match base_tags(defs, space, info) {
                Some(t) => t,
                None => {
                    out.bases_unread += usize::from(info.base.is_some());
                    (false, false)
                }
            };
            let sway = sway_direction(defs, space, path);
            out.materials.insert(
                path.clone(),
                FoliageMaterial { used_with_foliage: used, world_position_offset: offset, wind: wind_of(offset, &info.scalars, sway) },
            );
        }
        for (key, _) in scene.placements.iter() {
            let Some(level) = scene.levels.get(key.level as usize) else { continue };
            let package = defs.packages().get(level.package);
            match own_tags(package, key.export, PropertyPrefix::Component) {
                Some(tags) => {
                    let distance = tags.iter().find_map(|e| match (e.name.as_str(), &e.value) {
                        ("CachedMaxDrawDistance", PropValue::Float(d)) => Some(*d),
                        _ => None,
                    });
                    if let Some(d) = distance.filter(|d| d.is_finite() && *d > 0.0) {
                        out.cull_distances.insert(*key, d);
                    }
                }
                None => out.components_unread += 1,
            }
        }
        out.kinds = census(defs, scene);
        out
    }

    /// The foliage materials among `materials` (a placement's effective section materials).
    fn of<'a>(&'a self, materials: &'a [Option<String>]) -> impl Iterator<Item = &'a FoliageMaterial> + 'a {
        materials.iter().flatten().filter_map(|m| self.materials.get(m.as_str()))
    }

    /// A placement whose effective materials include a foliage one.
    pub fn is_foliage(&self, materials: &[Option<String>]) -> bool {
        self.of(materials).any(FoliageMaterial::is_foliage)
    }

    /// A placement one of whose effective materials moves.
    pub fn has_wind(&self, materials: &[Option<String>]) -> bool {
        self.of(materials).any(|m| m.moves().is_some())
    }

    /// One line per material that is foliage or tags `WorldPositionOffset`: its path, flags, wind and the chain's
    /// scalar names (`library`), for a run's report.
    pub fn details(&self, library: &MaterialLibrary) -> Vec<String> {
        self.materials
            .iter()
            .filter(|(_, m)| m.is_foliage() || m.world_position_offset || m.wind != WindRead::None)
            .map(|(path, m)| {
                let info = library.materials.get(path.as_str());
                let names: Vec<&str> = info.map(|i| i.scalars.iter().map(|(n, _)| n.as_str()).collect()).unwrap_or_default();
                format!(
                    "{path}: used with foliage {}, offset {}, wind {:?}, blend {:?} clip {}, scalars [{}]",
                    m.used_with_foliage,
                    m.world_position_offset,
                    m.wind,
                    info.map(|i| i.blend),
                    info.map_or(0.0, |i| i.opacity_mask_clip),
                    names.join(", ")
                )
            })
            .collect()
    }

    /// One line per count, for a run's report.
    pub fn summary(&self) -> String {
        let n = |f: &dyn Fn(&FoliageMaterial) -> bool| self.materials.iter().filter(|(_, m)| f(m)).count();
        format!(
            "materials: {} used with foliage, {} with WorldPositionOffset ({} wave, {} hanging, {} offset with no known \
             wind parameter: not moved), {} with wind parameters and no offset (not moved); {} base materials' tags \
             unread; {} placements tag a cull distance, {} placements' tags unread",
            n(&|m| m.used_with_foliage),
            n(&|m| m.world_position_offset),
            n(&|m| m.moves().is_some_and(|w| w.kind == WindKind::Wave)),
            n(&|m| m.moves().is_some_and(|w| w.kind == WindKind::Hanging)),
            n(&|m| m.wind == WindRead::UnknownOffset),
            n(&|m| m.wind == WindRead::ParametersWithoutOffset),
            self.bases_unread,
            self.cull_distances.len(),
            self.components_unread
        )
    }
}

/// The base material's own `bUsedWithFoliage` and whether it tags `WorldPositionOffset`; `None` where the chain has
/// no base or its tags do not walk.
fn base_tags(defs: &mut DefStore, space: &mut ObjectSpace, info: &MaterialInfo) -> Option<(bool, bool)> {
    let path = ObjectPath::parse(info.base.as_deref()?).ok()?;
    let o = defs.find(space, &path).ok()??;
    let (package, index) = match space.heap.get(o).ok()?.origin {
        Origin::Export { package, index } => (package, index),
        _ => return None,
    };
    let tags = own_tags(defs.packages().get(package), index, PropertyPrefix::Ordinary)?;
    let used = tags.iter().any(|e| e.name == "bUsedWithFoliage" && e.value == PropValue::Bool(true));
    let offset = tags.iter().any(|e| e.name == "WorldPositionOffset");
    Some((used, offset))
}

/// The chain's `swayDirection` vector parameter: the nearest instance's `VectorParameterValues` entry, else the base
/// expression's `DefaultValue`; RGB as XYZ. `None` where no level names it.
fn sway_direction(defs: &mut DefStore, space: &mut ObjectSpace, path: &str) -> Option<[f32; 3]> {
    let colour = |space: &ObjectSpace, v: &Value| -> Option<[f32; 3]> {
        let mut out = [0f32; 3];
        for (slot, field) in out.iter_mut().zip(["R", "G", "B"]) {
            *slot = match scene::struct_field(space, v, field)? {
                Value::Float(f) => *f,
                _ => return None,
            };
        }
        Some(out)
    };
    let named = |space: &ObjectSpace, v: &Value| match scene::struct_field(space, v, "ParameterName") {
        Some(Value::Name(n)) => space.names.text(*n).eq_ignore_ascii_case("swayDirection"),
        _ => false,
    };
    let mut cursor = defs.find(space, &ObjectPath::parse(path).ok()?).ok()?;
    for _ in 0..32 {
        let m = cursor?;
        defs.ensure_loaded(space, m).ok()?;
        if let Ok(Some(Value::Array(items))) = scene::read(space, m, "VectorParameterValues") {
            for item in items.iter() {
                if named(space, item) {
                    return scene::struct_field(space, item, "ParameterValue").and_then(|v| colour(space, v));
                }
            }
        }
        if let Ok(Some(Value::Array(_))) = scene::read(space, m, "Expressions") {
            for e in scene::read_objects(space, m, "Expressions").ok()?.into_iter().flatten() {
                defs.ensure_loaded(space, e).ok()?;
                let is_sway = matches!(scene::read(space, e, "ParameterName"),
                    Ok(Some(Value::Name(n))) if space.names.text(*n).eq_ignore_ascii_case("swayDirection"));
                if is_sway {
                    return scene::read(space, e, "DefaultValue").ok().flatten().and_then(|v| colour(space, v));
                }
            }
            return None;
        }
        cursor = scene::read_object(space, m, "Parent").ok()?;
    }
    None
}

/// The kinds every scene level exports (module documentation).
fn census(defs: &DefStore, scene: &Scene) -> KindCensus {
    let mut k = KindCensus { levels: scene.levels.len(), ..KindCensus::default() };
    for level in &scene.levels {
        let package = defs.packages().get(level.package);
        let count = i32::try_from(package.exports.len()).unwrap_or(i32::MAX);
        for index in 1..=count {
            let Some(class) = class_name(package, index) else { continue };
            match class.as_str() {
                "StaticMeshComponent" => {
                    k.static_mesh_components += 1;
                    let tagged = own_tags(package, index, PropertyPrefix::Component).unwrap_or_default();
                    for e in &tagged {
                        if matches!(
                            e.name.as_str(),
                            "CachedMaxDrawDistance" | "MaxDrawDistance" | "LDMaxDrawDistance" | "MinDrawDistance"
                        ) {
                            let n = k.distance_tags.get(e.name.as_str()).copied().unwrap_or(0);
                            k.distance_tags.insert(e.name.clone(), n + 1);
                        }
                    }
                }
                "StaticMeshActor" => k.static_mesh_actors += 1,
                "StaticMeshCollectionActor" => k.collection_actors += 1,
                "Terrain" => {
                    k.terrains += 1;
                    let tagged = own_tags(package, index, PropertyPrefix::PlacedActor).unwrap_or_default();
                    k.terrains_with_decorations += usize::from(tagged.iter().any(|e| e.name == "DecoLayers"));
                }
                c if c.contains("Foliage") || c.contains("InstancedStaticMesh") || c.contains("SpeedTree") => {
                    let path = package.path_of(package.object(index).map(|o| o.class).unwrap_or(0)).unwrap_or(class.clone());
                    let n = k.foliage_classes.get(path.as_str()).copied().unwrap_or(0);
                    k.foliage_classes.insert(path, n + 1);
                }
                _ => {}
            }
        }
    }
    k
}

/// One drawn foliage section instance with a cull distance.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CullEntry {
    pub batch: BatchKey,
    /// Its index in the batch.
    pub index: u32,
    /// The centre of its world bounds, uu.
    pub center: [f32; 3],
    /// uu.
    pub distance: f32,
    /// Its world matrix, restored when it comes back into range.
    pub world: Mat4,
}

/// What [`PlanFoliage`] counted while the plan was built.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FoliageStats {
    /// Foliage placements read, and of those posed by a collection tail, or attached to an actor.
    pub placements: usize,
    pub in_collections: usize,
    pub on_actors: usize,
    pub hidden: usize,
    pub no_mesh: usize,
    pub bad_transform: usize,
    pub drawn: usize,
    /// Drawn foliage placements with a cull distance, and those that are movers (not culled here).
    pub with_distance: usize,
    pub distance_on_mover: usize,
    /// Drawn non-foliage placements with a cull distance (lane V2-CULL's).
    pub other_with_distance: usize,
    /// Drawn foliage placements moved by wind.
    pub with_wind: usize,
    /// Foliage section instances by blend, and those whose material is not a foliage one (a trunk's bark, say).
    pub sections: usize,
    pub sections_masked: usize,
    pub sections_opaque: usize,
    pub sections_blended: usize,
    pub sections_skipped: usize,
    /// Cull entries (section instances).
    pub cull_entries: usize,
}

/// Lane V2-FOLIAGE hook of [`crate::draw::DrawPlan`]: the cull list, the wind by material slot and the counts.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PlanFoliage {
    pub entries: Vec<CullEntry>,
    /// By [`crate::draw::DrawPlan::slots`] index.
    pub wind: Vec<Option<Wind>>,
    pub stats: FoliageStats,
    /// The masked foliage materials' clip values, by value's bits (for the report).
    pub clips: OrderedMap<u32, usize>,
}

/// What one placement is to the plan ([`PlanFoliage::placement`]).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct PlacementFoliage {
    pub foliage: bool,
    /// The bounds centre and distance to register each section instance with.
    pub cull: Option<([f32; 3], f32)>,
}

/// The LOD 0 vertex box of `mesh`, mesh-local: `(min, max)`.
pub fn mesh_bounds(mesh: &MeshData) -> Option<([f32; 3], [f32; 3])> {
    let first = mesh.vertices.first()?.position;
    let mut lo = first;
    let mut hi = first;
    for v in &mesh.vertices {
        for k in 0..3 {
            lo[k] = lo[k].min(v.position[k]);
            hi[k] = hi[k].max(v.position[k]);
        }
    }
    Some((lo, hi))
}

impl PlanFoliage {
    /// Counts a placement before its visibility is known; whether it is foliage.
    pub fn read(&mut self, inputs: Option<&FoliageInputs>, scene: &Scene, p: &Placement) -> bool {
        let Some(inputs) = inputs else { return false };
        let foliage = inputs.is_foliage(&scene.effective_materials(p));
        if foliage {
            self.stats.placements += 1;
            match p.pose {
                Pose::Collection { .. } => self.stats.in_collections += 1,
                Pose::Attached { .. } => self.stats.on_actors += 1,
            }
        }
        foliage
    }

    /// A drawn placement: sets `instance`'s wind height range where it moves, and says how to register its section
    /// instances. `mover`: the world writes its instance (never culled here).
    #[allow(clippy::too_many_arguments)]
    pub fn placement(
        &mut self,
        inputs: Option<&FoliageInputs>,
        scene: &Scene,
        key: &ExportKey,
        p: &Placement,
        foliage: bool,
        mover: bool,
        mesh: &MeshData,
        affine: &Affine,
        instance: &mut Instance,
    ) -> PlacementFoliage {
        let Some(inputs) = inputs else { return PlacementFoliage::default() };
        let distance = inputs.cull_distances.get(key).copied();
        if !foliage {
            self.stats.other_with_distance += usize::from(distance.is_some());
            return PlacementFoliage::default();
        }
        self.stats.drawn += 1;
        let bounds = mesh_bounds(mesh);
        if inputs.has_wind(&scene.effective_materials(p))
            && let Some((lo, hi)) = bounds
        {
            instance.wind = [lo[2], hi[2], 0.0];
            self.stats.with_wind += 1;
        }
        let Some(distance) = distance else {
            return PlacementFoliage { foliage, cull: None };
        };
        self.stats.with_distance += 1;
        if mover {
            self.stats.distance_on_mover += 1;
            return PlacementFoliage { foliage, cull: None };
        }
        let local = bounds.map_or([0.0; 3], |(lo, hi)| [0, 1, 2].map(|k| (lo[k] + hi[k]) * 0.5));
        let c = affine.point(local.map(f64::from));
        PlacementFoliage { foliage, cull: Some(([c[0] as f32, c[1] as f32, c[2] as f32], distance)) }
    }

    /// A section instance of a foliage placement that the plan leaves out (a blended material with nothing to draw).
    pub fn skipped_section(&mut self, f: &PlacementFoliage) {
        if f.foliage {
            self.stats.sections += 1;
            self.stats.sections_skipped += 1;
        }
    }

    /// One section instance of a foliage placement, at `index` of `batch`, drawn with `blend` and its clip value.
    pub fn section(&mut self, f: &PlacementFoliage, batch: BatchKey, index: usize, instance: &Instance, blend: (Blend, f32)) {
        if !f.foliage {
            return;
        }
        self.stats.sections += 1;
        match blend {
            (Blend::Masked, clip) => {
                self.stats.sections_masked += 1;
                let n = self.clips.get(&clip.to_bits()).copied().unwrap_or(0);
                self.clips.insert(clip.to_bits(), n + 1);
            }
            (Blend::Opaque, _) => self.stats.sections_opaque += 1,
            _ => self.stats.sections_blended += 1,
        }
        if let Some((center, distance)) = f.cull {
            self.entries.push(CullEntry {
                batch,
                index: u32::try_from(index).unwrap_or(u32::MAX),
                center,
                distance,
                world: instance.world,
            });
            self.stats.cull_entries += 1;
        }
    }

    /// The wind of each slot, by material path.
    pub fn finish(&mut self, inputs: Option<&FoliageInputs>, slots: &[crate::draw::MaterialSlot]) {
        self.wind = slots
            .iter()
            .map(|s| inputs.and_then(|i| i.materials.get(s.path.as_str())).and_then(FoliageMaterial::moves))
            .collect();
    }

    /// The plan's counts as one line.
    pub fn summary(&self) -> String {
        let s = &self.stats;
        let clips: Vec<String> = self.clips.iter().map(|(b, n)| format!("{} x{n}", f32::from_bits(*b))).collect();
        format!(
            "placements: {} foliage read ({} in collections, {} on actors), {} drawn, {} hidden, {} no mesh, {} bad \
             transform; {} drawn with a cull distance ({} movers, not culled here), {} with wind; {} other drawn \
             placements with a cull distance (lane V2-CULL's); sections: {} ({} masked, clips [{}], {} opaque, {} \
             blended, {} skipped by the plan), {} cull entries",
            s.placements,
            s.in_collections,
            s.on_actors,
            s.drawn,
            s.hidden,
            s.no_mesh,
            s.bad_transform,
            s.with_distance,
            s.distance_on_mover,
            s.with_wind,
            s.other_with_distance,
            s.sections,
            s.sections_masked,
            clips.join(", "),
            s.sections_opaque,
            s.sections_blended,
            s.sections_skipped,
            s.cull_entries
        )
    }
}

/// Bytes the wind adds to the material uniform: two `vec4`s, at [`WIND_OFFSET`].
pub const WIND_BYTES: usize = 32;
/// Where the wind's two `vec4`s start in the material uniform (after colour, params, sky and flags).
pub const WIND_OFFSET: usize = 64;

/// Writes `wind` (zeros: none) into a material uniform's wind `vec4`s.
pub fn set_wind(params: &mut [u8], wind: Option<&Wind>) {
    let values = wind.map_or([0.0; 8], Wind::uniform);
    if let Some(bytes) = params.get_mut(WIND_OFFSET..WIND_OFFSET + WIND_BYTES) {
        for (chunk, v) in bytes.chunks_exact_mut(4).zip(values) {
            chunk.copy_from_slice(&v.to_le_bytes());
        }
    }
}

/// The renderer's cull list ([`PlanFoliage::entries`] at their instance-buffer offsets) and its last counts.
#[derive(Debug, Default)]
pub struct FoliageGpu {
    entries: Vec<GpuEntry>,
    /// Entries whose batch was not uploaded (a skipped slot).
    pub not_uploaded: usize,
    /// Entries culled by the last frame, of [`FoliageGpu::len`].
    pub culled: usize,
    /// Lane V2-STREAMING hook: each entry's place by its offset.
    by_offset: ow_core::DetMap<u64, usize>,
}

#[derive(Debug)]
struct GpuEntry {
    offset: u64,
    center: [f32; 3],
    distance_squared: f64,
    world: [u8; 64],
    culled: bool,
}

impl FoliageGpu {
    /// `offset_of` gives a batch instance's byte offset in the instance buffer, `None` for one not uploaded.
    pub fn new(plan: &PlanFoliage, offset_of: &dyn Fn(&BatchKey, u32) -> Option<u64>) -> FoliageGpu {
        let mut gpu = FoliageGpu::default();
        for e in &plan.entries {
            let Some(offset) = offset_of(&e.batch, e.index) else {
                gpu.not_uploaded += 1;
                continue;
            };
            let mut world = [0u8; 64];
            for (chunk, v) in world.chunks_exact_mut(4).zip(e.world.cols.iter().flatten()) {
                chunk.copy_from_slice(&v.to_le_bytes());
            }
            gpu.by_offset.insert(offset, gpu.entries.len()); // Lane V2-STREAMING hook
            gpu.entries.push(GpuEntry {
                offset,
                center: e.center,
                distance_squared: f64::from(e.distance) * f64::from(e.distance),
                world,
                culled: false,
            });
        }
        gpu
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Lane V2-STREAMING hook: the instance at `offset` is rewritten with `world` (a level shown or hidden,
    /// `crate::streaming`): the entry keeps it for its next cull change, and the bytes to write now are returned (zeros
    /// while the entry is culled). `world` itself for an offset that is no entry.
    pub fn rewritten(&mut self, offset: u64, world: [u8; 64]) -> [u8; 64] {
        match self.by_offset.get(&offset).and_then(|&i| self.entries.get_mut(i)) {
            Some(e) => {
                e.world = world;
                if e.culled { [0; 64] } else { world }
            }
            None => world,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Hides each entry farther from `eye` than its distance and shows each within it, writing only what changed
    /// through `write` (byte offset, the 64 bytes of the world matrix); sets [`FoliageGpu::culled`].
    pub fn cull(&mut self, eye: [f32; 3], write: &mut dyn FnMut(u64, &[u8])) {
        const ZERO: [u8; 64] = [0; 64];
        let mut culled = 0;
        for e in &mut self.entries {
            let d: f64 = (0..3).map(|k| (f64::from(e.center[k]) - f64::from(eye[k])).powi(2)).sum();
            let far = d > e.distance_squared;
            if far != e.culled {
                write(e.offset, if far { &ZERO } else { &e.world });
                e.culled = far;
            }
            culled += usize::from(far);
        }
        self.culled = culled;
    }
}

/// The scene shader's wind (appended to `render.rs`'s shader; module documentation). `low` and `high` are the mesh's
/// local Z range (the instance's normal columns' padding), 0 and 0 for an instance that does not move.
pub const SHADER: &str = r#"
// Lane V2-FOLIAGE: the material's wind as a vertex offset (crate::foliage). material.wind is (amplitude, frequency,
// wavelength, kind: 0 none, 1 wave, 2 hanging), material.wind_dir (direction, secondary); globals.params.y the time.
const WIND_TAU: f32 = 6.2831853;
const WAVE_MAX_FRACTION: f32 = 0.1;

fn foliage_wind(model: mat4x4<f32>, p: vec3<f32>, low: f32, high: f32) -> vec4<f32> {
    let world = model * vec4<f32>(p, 1.0);
    let kind = material.wind.w;
    // No wind, no height range, or a hidden (zero) instance.
    if (kind < 0.5 || high <= low || model[3].w < 0.5) {
        return world;
    }
    let t = globals.params.y;
    let h = clamp((p.z - low) / (high - low), 0.0, 1.0);
    let origin = model[3].xyz;
    if (kind < 1.5) {
        let dir = material.wind_dir.xyz;
        let phase = dot(world.xyz, dir) / max(material.wind.z, 1.0);
        let s = sin(WIND_TAU * (t * material.wind.y - phase))
            + 0.35 * sin(WIND_TAU * (t * material.wind.y * 2.3 - phase * 1.7 + 0.37));
        let amplitude = min(material.wind.x, WAVE_MAX_FRACTION * (high - low));
        return vec4<f32>(world.xyz + dir * (amplitude * h * h * s), world.w);
    }
    // Hanging: the top is the pivot, the bottom swings most.
    let below = 1.0 - h;
    let phase = dot(origin.xy, vec2<f32>(0.0013, 0.0017));
    let s = sin(WIND_TAU * (t * material.wind.y + phase))
        + material.wind_dir.w * sin(WIND_TAU * (t * material.wind.y * 2.7 + phase));
    let model3 = mat3x3<f32>(model[0].xyz, model[1].xyz, model[2].xyz);
    let swing = material.wind_dir.xyz * (material.wind.x * (high - low) * below * s);
    return vec4<f32>(world.xyz + model3 * swing, world.w);
}
"#;

#[cfg(test)]
mod tests;
