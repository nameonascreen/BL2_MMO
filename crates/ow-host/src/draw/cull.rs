//! Owner: lane V2-CULL (BL2_MMO fork, visual parity plan). Draw distances and static mesh LODs for every placement:
//! which distance hides a placement, which of its mesh's LODs is drawn, and the per-frame pass that writes both into
//! the instance buffer.
//!
//! AI-assisted (Claude Code). Written from the packages' own tags (read with `ow-package`) and public UE3 behaviour,
//! not from any listing. Decision: `docs/decisions/2026-12/2026-12-06-*-cull-*`.
//!
//! **Distances** ([`CullInputs::read`], [`effective_distance`]). A static mesh component's own tags may set
//! `CachedMaxDrawDistance`, `MaxDrawDistance`, `LDMaxDrawDistance` and `MinDrawDistance` (uu). Each `CullDistanceVolume`
//! of a scene level is read too: its `CullDistances` pairs (`Size`, `CullDistance`), `bEnabled` and its brush's hulls,
//! placed by the actor's location, rotation and scale. Public UE3 (UNVERIFIED for BL2): a volume applies to a
//! component whose bounds origin it encompasses, unless the component tags `bAllowCullDistanceVolume` false, and gives
//! the `CullDistance` of the pair whose `Size` is closest to the component's bounds diameter; the editor bakes the
//! smallest non-zero of the component's own distance and every such volume's into `CachedMaxDrawDistance`.
//! The packages bear this out as an oracle (counts in the decision file): on Frost_P, of the components inside its
//! volume that allow it and carry a baked value, 2,633 of 2,756 carry exactly the value this rule gives with the bounds
//! sphere's diameter (the other size rules tried match far fewer), and those that refuse it carry their own
//! `MaxDrawDistance`. So the host takes `CachedMaxDrawDistance` where it is tagged (the game's own bake; never below
//! `MaxDrawDistance` on the test maps), and only for a component without one the smallest positive of
//! `MaxDrawDistance`, `LDMaxDrawDistance`, the volume rule (where allowed) and lane V2-FOLIAGE's distance. Which value
//! set it is counted per source. A placement is hidden while the eye is farther than
//! that distance from the centre of its world bounds (the LOD 0 vertex box through its transform; public UE3 compares
//! the bounds origin with the view origin; no `MaxDrawDistanceScale` or field-of-view factor is applied).
//! `MinDrawDistance` is counted, never set on the test maps, and not applied.
//!
//! **LODs** ([`PlanCull::lod_meshes`], [`lod_for`]). `ow-assets` decodes every LOD a mesh serializes; each LOD past 0
//! is uploaded as its own mesh. A placement's LOD is picked every frame by its projected screen size: the bounds
//! sphere's diameter over the viewport's height, `radius * P11 / distance` (P11 the projection's vertical scale, read
//! from the view-projection matrix). LOD `l` is drawn while that size is below `LOD_SCREEN_SIZES[l - 1]`, divided by
//! the mesh's own `LODDistanceRatio` where it tags one (a larger ratio keeps detail longer). Host thresholds, UNVERIFIED: the game's selection rule is native and not read. A component's
//! `ForcedLodModel` above 0 forces LOD `ForcedLodModel - 1` (public UE3, clamped to the mesh's LODs).
//!
//! A placement's LOD past 0 is used only where it stays as the plan drew LOD 0: each of its sections' materials
//! (the component's override at that section index, else the LOD's own section material, matched by reference to a
//! LOD 0 section's) is one LOD 0 drew in a batch of this placement, and it carries every kind of baked lighting LOD 0
//! drew with (light map, sun shadow map, override colours: the component's per-LOD data, `crate::lightmap`, applied
//! by LOD 0's rules: a texture light map needs the LOD's light-map UV set, per-vertex samples the LOD's vertex
//! count). Otherwise the placement keeps LOD 0 from that LOD on (counted by reason). A placement with a blended
//! section keeps LOD 0 (its sort origins are the upload's). Movers (lane V2-MOVERS) are neither culled nor LODed;
//! placements hidden at start in a streamed level (lane V2-STREAMING) are, through [`CullGpu::rewritten`].
//!
//! **GPU.** A LOD past 0's instances are uploaded with a zero world matrix (drawn as nothing, the movers' convention);
//! [`CullGpu::update`] writes each placement's world matrix into the slots of the LOD it shows and zeros into the
//! rest, only where that changed. It replaces lane V2-FOLIAGE's foliage-only list: foliage placements are flagged in
//! their groups, so the foliage report keeps counting them, and their distance is one of the sources above.

use ow_core::{DetMap, OrderedMap};
use ow_defs::DefStore;
use ow_object::prefix::PropertyPrefix;
use ow_package::package::Package;
use ow_package::props::{self, NoArrayTypes, PropEntry, PropValue};
use ow_package::schema::SchemaTyper;

use crate::draw::{BatchKey, Instance, LightMode, LightingSlot, MeshData, ShadowMode};
use crate::frame::{Affine, Mat4, Placement as FramePlacement};
use crate::lightmap::{ComponentLight, LightMap};
use crate::scene::{ExportKey, MeshStatus, Placement, Scene};
use crate::streaming::{Hull, hull_planes};

/// The class name of a cull distance volume.
pub const VOLUME_CLASS: &str = "CullDistanceVolume";
/// The array element type of a volume's `CullDistances` (the struct is tagged).
pub const VOLUME_ARRAYS: &str = "CullDistances=StructProperty:CullDistanceSizePair\n";
/// The component distance tags read, in [`DistanceSource`] order.
pub const DISTANCE_TAGS: [&str; 4] = ["CachedMaxDrawDistance", "MaxDrawDistance", "LDMaxDrawDistance", "MinDrawDistance"];
/// The screen sizes below which LOD 1, 2, 3, ... are drawn, at `LODDistanceRatio` 1 (host choice; UNVERIFIED). A
/// mesh with more LODs than entries halves the last size for each further LOD.
pub const LOD_SCREEN_SIZES: [f32; 3] = [0.3, 0.15, 0.075];
/// The most LODs one mesh may upload (the reader allows 32).
pub const MAX_LODS: usize = 8;

/// Where a placement's effective distance came from (the smallest positive one; ties go to the first here).
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DistanceSource {
    Cached,
    Max,
    Ld,
    Volume,
    Foliage,
}

impl DistanceSource {
    pub const ALL: [DistanceSource; 5] =
        [DistanceSource::Cached, DistanceSource::Max, DistanceSource::Ld, DistanceSource::Volume, DistanceSource::Foliage];

    pub fn text(self) -> &'static str {
        match self {
            DistanceSource::Cached => "CachedMaxDrawDistance",
            DistanceSource::Max => "MaxDrawDistance",
            DistanceSource::Ld => "LDMaxDrawDistance",
            DistanceSource::Volume => "CullDistanceVolume",
            DistanceSource::Foliage => "foliage",
        }
    }
}

/// A component's own distance tags (positive values only) and `ForcedLodModel`.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ComponentDistances {
    pub cached: Option<f32>,
    pub max: Option<f32>,
    pub ld: Option<f32>,
    pub min: Option<f32>,
    /// Above 0 only.
    pub forced_lod: Option<i32>,
    /// `bAllowCullDistanceVolume` tagged false (the flag's default is true, public UE3).
    pub volume_refused: bool,
}

impl ComponentDistances {
    /// From a component's own tags.
    pub fn of(tags: &[PropEntry]) -> ComponentDistances {
        let float = |name: &str| {
            tags.iter().find_map(|e| match (&e.value, e.name == name) {
                (PropValue::Float(d), true) if d.is_finite() && *d > 0.0 => Some(*d),
                _ => None,
            })
        };
        let forced = tags.iter().find_map(|e| match (&e.value, e.name == "ForcedLodModel") {
            (PropValue::Int(n), true) if *n > 0 => Some(*n),
            _ => None,
        });
        ComponentDistances {
            cached: float(DISTANCE_TAGS[0]),
            max: float(DISTANCE_TAGS[1]),
            ld: float(DISTANCE_TAGS[2]),
            min: float(DISTANCE_TAGS[3]),
            forced_lod: forced,
            volume_refused: tags.iter().any(|e| e.name == "bAllowCullDistanceVolume" && e.value == PropValue::Bool(false)),
        }
    }
}

/// `own`'s `CachedMaxDrawDistance` where it is tagged (the editor's bake), else the smallest positive of its max and LD
/// distances, `volume` (already dropped where the component refuses volumes) and `foliage`, with its source.
pub fn effective_distance(
    own: &ComponentDistances,
    volume: Option<f32>,
    foliage: Option<f32>,
) -> Option<(f32, DistanceSource)> {
    if let Some(cached) = own.cached.filter(|d| d.is_finite() && *d > 0.0) {
        return Some((cached, DistanceSource::Cached));
    }
    let candidates = [
        (own.max, DistanceSource::Max),
        (own.ld, DistanceSource::Ld),
        (volume, DistanceSource::Volume),
        (foliage, DistanceSource::Foliage),
    ];
    let mut best: Option<(f32, DistanceSource)> = None;
    for (d, source) in candidates {
        let Some(d) = d.filter(|d| d.is_finite() && *d > 0.0) else { continue };
        if best.is_none_or(|(b, _)| d < b) {
            best = Some((d, source));
        }
    }
    best
}

/// One cull distance volume (module documentation).
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CullVolume {
    /// Level package name, then its path in the file.
    pub path: String,
    pub enabled: bool,
    /// `(Size, CullDistance)`, as tagged.
    pub pairs: Vec<(f32, f32)>,
    pub hulls: Vec<Hull>,
    /// Why it is not applied, when it is not.
    pub unread: Option<String>,
}

impl CullVolume {
    /// Whether `p` (uu) is inside one of its hulls.
    pub fn contains(&self, p: [f64; 3]) -> bool {
        self.hulls.iter().any(|h| !h.is_empty() && h.iter().all(|(n, d)| n[0] * p[0] + n[1] * p[1] + n[2] * p[2] - d <= 1e-6))
    }

    /// The `CullDistance` of the pair whose `Size` is closest to `size` (the first on a tie), `None` where it is 0 or
    /// there is no pair (public UE3; UNVERIFIED for BL2).
    pub fn distance_for(&self, size: f32) -> Option<f32> {
        let mut best: Option<(f32, f32)> = None;
        for &(s, d) in &self.pairs {
            let error = (size - s).abs();
            if best.is_none_or(|(e, _)| error < e) {
                best = Some((error, d));
            }
        }
        best.map(|(_, d)| d).filter(|d| d.is_finite() && *d > 0.0)
    }
}

/// The smallest volume distance that applies to bounds at `origin` of diameter `size`.
pub fn volume_distance(volumes: &[CullVolume], origin: [f64; 3], size: f32) -> Option<f32> {
    volumes
        .iter()
        .filter(|v| v.enabled && v.unread.is_none() && v.contains(origin))
        .filter_map(|v| v.distance_for(size))
        .reduce(f32::min)
}

/// What a mesh's own tags say about its LODs.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct MeshLodTags {
    /// LODs decoded.
    pub lods: usize,
    pub distance_ratio: Option<f32>,
    pub max_range: Option<f32>,
}

/// What [`CullInputs::read`] counted.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CullCensus {
    pub components: usize,
    pub components_unread: usize,
    /// Components setting each tag of [`DISTANCE_TAGS`] (positive), and `ForcedLodModel` above 0.
    pub tagged: [usize; 4],
    pub forced_lod: usize,
    /// Components tagging `bAllowCullDistanceVolume` false.
    pub refuse_volumes: usize,
    /// Components setting both `CachedMaxDrawDistance` and `MaxDrawDistance`, and of those the ones whose
    /// `MaxDrawDistance` is the smaller (evidence on how the two relate).
    pub cached_and_max: usize,
    pub max_below_cached: usize,
    pub volumes: usize,
    pub volumes_unread: usize,
    pub volume_pairs: usize,
    /// Decoded meshes by LOD count (index: LODs - 1).
    pub meshes_by_lods: Vec<usize>,
    /// Decoded meshes with more than one LOD whose own tags set each name (LOD-related tags only), by name.
    pub lod_tags: OrderedMap<String, usize>,
    pub mesh_tags_unread: usize,
}

/// What the scene's levels and meshes say about distances and LODs (a hook field of `MaterialLibrary`).
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CullInputs {
    pub components: OrderedMap<ExportKey, ComponentDistances>,
    pub volumes: Vec<CullVolume>,
    /// By mesh path, decoded meshes only.
    pub meshes: OrderedMap<String, MeshLodTags>,
    pub census: CullCensus,
}

/// The own tags of export `index`, from `prefix` bytes in.
fn own_tags(package: &Package, index: i32, prefix: PropertyPrefix, typer: &dyn props::ArrayTyper) -> Option<Vec<PropEntry>> {
    props::read_tagged(package, index, prefix.bytes(), typer).ok().map(|t| t.entries)
}

/// The fields of a struct value.
fn fields(v: &PropValue) -> &[PropEntry] {
    match v {
        PropValue::Struct { fields, .. } => fields,
        _ => &[],
    }
}

fn field<'v>(entries: &'v [PropEntry], name: &str) -> Option<&'v PropValue> {
    entries.iter().find(|e| e.name == name).map(|e| &e.value)
}

fn number(v: Option<&PropValue>) -> Option<f64> {
    match v? {
        PropValue::Float(f) => Some(f64::from(*f)),
        PropValue::Int(n) => Some(f64::from(*n)),
        _ => None,
    }
}

/// A fixed-layout struct's three named fields.
fn triple(v: Option<&PropValue>, names: [&str; 3]) -> Option<[f64; 3]> {
    let f = fields(v?);
    Some([number(field(f, names[0]))?, number(field(f, names[1]))?, number(field(f, names[2]))?])
}

/// Reads volume export `index` of `package` (placed actor tags).
fn read_volume(package: &Package, index: i32, path: String) -> CullVolume {
    let mut v = CullVolume { path, enabled: true, ..CullVolume::default() };
    let mut typer = SchemaTyper::new_empty();
    if let Err(e) = typer.add_text(VOLUME_ARRAYS) {
        v.unread = Some(format!("schema: {e}"));
        return v;
    }
    let Some(tags) = own_tags(package, index, PropertyPrefix::PlacedActor, &typer) else {
        v.unread = Some("its tags do not walk".into());
        return v;
    };
    if let Some(PropValue::Bool(b)) = field(&tags, "bEnabled") {
        v.enabled = *b;
    }
    if let Some(PropValue::Array(items)) = field(&tags, "CullDistances") {
        for item in items {
            let f = fields(item);
            let size = number(field(f, "Size")).unwrap_or(0.0) as f32;
            let distance = number(field(f, "CullDistance")).unwrap_or(0.0) as f32;
            v.pairs.push((size, distance));
        }
    }
    let location = triple(field(&tags, "Location"), ["X", "Y", "Z"]).unwrap_or([0.0; 3]);
    let rotation = triple(field(&tags, "Rotation"), ["Pitch", "Yaw", "Roll"]).unwrap_or([0.0; 3]);
    let scale = number(field(&tags, "DrawScale")).unwrap_or(1.0);
    let scale3d = triple(field(&tags, "DrawScale3D"), ["X", "Y", "Z"]).unwrap_or([1.0; 3]);
    let placement = FramePlacement::new(
        location.map(|c| c as f32),
        ow_core::units::Rotator::new(rotation[0] as i32, rotation[1] as i32, rotation[2] as i32),
        scale as f32,
        scale3d.map(|c| c as f32),
    );
    let Some(affine) = placement.affine() else {
        v.unread = Some("its placement is refused".into());
        return v;
    };
    let brush = match field(&tags, "BrushComponent") {
        Some(PropValue::Object(b)) if *b > 0 => *b,
        _ => {
            v.unread = Some("no BrushComponent export".into());
            return v;
        }
    };
    match ow_assets::collision::read_brush_aggregate(package, brush) {
        Ok(body) => {
            for h in &body.hulls {
                let placed: Vec<[f64; 3]> = h.vertices.iter().map(|p| affine.point(*p)).collect();
                v.hulls.push(hull_planes(&placed, &h.triangles));
            }
            if v.hulls.iter().all(Vec::is_empty) {
                v.unread = Some("the brush has no hull".into());
            }
        }
        Err(e) => v.unread = Some(format!("the brush does not read ({e:?})")),
    }
    v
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

/// Whether a mesh tag name is about LODs or draw distance (for the census).
fn lod_tag(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.contains("lod") || n.contains("distance") || n.contains("screensize")
}

impl CullInputs {
    /// Reads every placement's distance tags, every scene level's cull distance volumes, and every decoded mesh's LOD
    /// tags, from the packages `defs` holds (the store `scene` was loaded with).
    pub fn read(defs: &DefStore, scene: &Scene) -> CullInputs {
        let mut out = CullInputs::default();
        for (key, _) in scene.placements.iter() {
            let Some(level) = scene.levels.get(key.level as usize) else { continue };
            out.census.components += 1;
            let package = defs.packages().get(level.package);
            let Some(tags) = own_tags(package, key.export, PropertyPrefix::Component, &NoArrayTypes) else {
                out.census.components_unread += 1;
                continue;
            };
            let d = ComponentDistances::of(&tags);
            for (n, v) in out.census.tagged.iter_mut().zip([d.cached, d.max, d.ld, d.min]) {
                *n += usize::from(v.is_some());
            }
            out.census.forced_lod += usize::from(d.forced_lod.is_some());
            out.census.refuse_volumes += usize::from(d.volume_refused);
            if let (Some(c), Some(m)) = (d.cached, d.max) {
                out.census.cached_and_max += 1;
                out.census.max_below_cached += usize::from(m < c);
            }
            if d != ComponentDistances::default() {
                out.components.insert(*key, d);
            }
        }
        for level in &scene.levels {
            let package = defs.packages().get(level.package);
            let count = i32::try_from(package.exports.len()).unwrap_or(i32::MAX);
            for index in 1..=count {
                if class_name(package, index).as_deref() != Some(VOLUME_CLASS) {
                    continue;
                }
                let path = format!("{}.{}", level.name, package.path_of(index).unwrap_or_default());
                let v = read_volume(package, index, path);
                out.census.volumes += 1;
                out.census.volumes_unread += usize::from(v.unread.is_some());
                out.census.volume_pairs += v.pairs.len();
                out.volumes.push(v);
            }
        }
        for (path, mesh) in scene.meshes.iter() {
            let MeshStatus::Decoded(asset) = &mesh.status else { continue };
            let lods = asset.lods.len();
            if lods == 0 {
                continue;
            }
            if out.census.meshes_by_lods.len() < lods {
                out.census.meshes_by_lods.resize(lods, 0);
            }
            out.census.meshes_by_lods[lods - 1] += 1;
            let mut tags = MeshLodTags { lods, ..MeshLodTags::default() };
            let entries = mesh
                .holder
                .as_ref()
                .and_then(|h| own_tags(defs.packages().get(h.package), h.export, PropertyPrefix::Ordinary, &NoArrayTypes));
            match entries {
                Some(entries) => {
                    let float = |name: &str| match field(&entries, name) {
                        Some(PropValue::Float(f)) if f.is_finite() => Some(*f),
                        _ => None,
                    };
                    tags.distance_ratio = float("LODDistanceRatio");
                    tags.max_range = float("LODMaxRange");
                    if lods > 1 {
                        for e in entries.iter().filter(|e| lod_tag(&e.name)) {
                            let n = out.census.lod_tags.get(e.name.as_str()).copied().unwrap_or(0);
                            out.census.lod_tags.insert(e.name.clone(), n + 1);
                        }
                    }
                }
                None => out.census.mesh_tags_unread += 1,
            }
            out.meshes.insert(path.clone(), tags);
        }
        out
    }

    /// One line per volume: path, enabled, hulls and its pairs (for a local run's evidence).
    pub fn details(&self) -> Vec<String> {
        self.volumes
            .iter()
            .map(|v| {
                let pairs: Vec<String> = v.pairs.iter().map(|(s, d)| format!("{s}:{d}")).collect();
                format!("volume {}: enabled {}, {} hulls, pairs [{}]", v.path, v.enabled, v.hulls.len(), pairs.join(", "))
            })
            .chain(self.meshes.iter().filter(|(_, t)| t.lods > 1).map(|(path, t)| {
                format!("mesh {path}: {} LODs, LODDistanceRatio {:?}, LODMaxRange {:?}", t.lods, t.distance_ratio, t.max_range)
            }))
            .collect()
    }

    /// The census as lines, for a run's report.
    pub fn summary(&self) -> Vec<String> {
        let c = &self.census;
        let tags: Vec<String> = DISTANCE_TAGS.iter().zip(c.tagged).map(|(n, k)| format!("{n} {k}")).collect();
        let pairs = |m: &OrderedMap<String, usize>| m.iter().map(|(n, k)| format!("{n} {k}")).collect::<Vec<_>>().join(", ");
        let by_lods: Vec<String> =
            c.meshes_by_lods.iter().enumerate().filter(|(_, n)| **n > 0).map(|(i, n)| format!("{} LOD {n}", i + 1)).collect();
        let unread: Vec<&str> = self.volumes.iter().filter_map(|v| v.unread.as_deref()).collect();
        vec![
            format!(
                "read: {} placements' components ({} tags unread); positive distance tags: {}; ForcedLodModel {}; \
                 bAllowCullDistanceVolume false {}; cached and max both set {} (max the smaller {}); MinDrawDistance \
                 not applied",
                c.components,
                c.components_unread,
                tags.join(", "),
                c.forced_lod,
                c.refuse_volumes,
                c.cached_and_max,
                c.max_below_cached
            ),
            format!(
                "volumes: {} {VOLUME_CLASS} ({} not applied{}{}), {} size pairs",
                c.volumes,
                c.volumes_unread,
                if unread.is_empty() { "" } else { ": " },
                unread.join("; "),
                c.volume_pairs
            ),
            format!(
                "meshes: decoded by LOD count [{}]; LOD tags on multi-LOD meshes [{}]; {} meshes' tags unread",
                by_lods.join(", "),
                pairs(&c.lod_tags),
                c.mesh_tags_unread
            ),
        ]
    }
}

/// The screen size at which each LOD past 0 starts, for a mesh of `lods` LODs and `ratio` (`LODDistanceRatio`).
pub fn lod_thresholds(lods: usize, ratio: Option<f32>) -> Vec<f32> {
    let ratio = ratio.filter(|r| r.is_finite() && *r > 0.0).unwrap_or(1.0);
    let mut out = Vec::with_capacity(lods.saturating_sub(1));
    for l in 1..lods {
        let size = match LOD_SCREEN_SIZES.get(l - 1) {
            Some(s) => *s,
            None => out.last().map_or(LOD_SCREEN_SIZES[0], |s: &f32| s * ratio * 0.5),
        };
        out.push(size / ratio);
    }
    out
}

/// The LOD drawn at screen size `size` with `thresholds` ([`lod_thresholds`]): the last whose threshold is above it.
pub fn lod_for(size: f32, thresholds: &[f32]) -> usize {
    thresholds.iter().take_while(|t| size < **t).count()
}

/// The projection's vertical scale over the view distance's: `|row 1| / |row 3|` of `view_proj`'s 3x3 (both rows carry
/// the view's rotation and any unit scale, which cancel). `None` for a degenerate matrix.
pub fn projection_scale(view_proj: &Mat4) -> Option<f32> {
    let row = |r: usize| (0..3).map(|c| f64::from(view_proj.cols[c][r]).powi(2)).sum::<f64>().sqrt();
    let (y, w) = (row(1), row(3));
    (w > 1e-12 && y.is_finite()).then(|| (y / w) as f32)
}

/// The world bounds of `mesh` through `affine`: centre (the vertex box's) and the radius of the sphere about it that
/// holds every vertex.
pub fn world_bounds(mesh: &MeshData, affine: &Affine) -> Option<([f64; 3], f64)> {
    let (lo, hi) = crate::foliage::mesh_bounds(mesh)?;
    let local = [0, 1, 2].map(|k| f64::from((lo[k] + hi[k]) * 0.5));
    let c = affine.point(local);
    let mut r2 = 0.0f64;
    for v in &mesh.vertices {
        let p = affine.point(v.position.map(f64::from));
        r2 = r2.max((0..3).map(|k| (p[k] - c[k]).powi(2)).sum());
    }
    Some((c, r2.sqrt()))
}

/// Why a placement keeps LOD 0 from some LOD on ([`CullPlanStats::kept`]).
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum KeptWhy {
    /// The LOD did not convert to a mesh (no vertex, an index or section past its buffers).
    LodMesh,
    /// One of its sections' materials is no LOD 0 section's of this placement, or was not drawn.
    Material,
    /// LOD 0 drew a light map and this LOD has none that applies.
    LightMap,
    /// LOD 0 drew the sun's shadow map and this LOD has none that applies.
    Shadow,
    /// LOD 0 drew override colours and this LOD has none of its vertex count.
    Colours,
    /// The placement draws a blended section.
    Blended,
}

impl KeptWhy {
    pub fn text(self) -> &'static str {
        match self {
            KeptWhy::LodMesh => "LOD mesh refused",
            KeptWhy::Material => "LOD material not drawn by LOD 0",
            KeptWhy::LightMap => "no light map at the LOD",
            KeptWhy::Shadow => "no shadow map at the LOD",
            KeptWhy::Colours => "no override colours at the LOD",
            KeptWhy::Blended => "blended section",
        }
    }
}

/// What [`PlanCull`] counted.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CullPlanStats {
    /// Drawn placements seen, and movers among them (never culled or LODed).
    pub placements: usize,
    pub movers: usize,
    /// Placements with an effective distance, by source ([`DistanceSource::ALL`] order).
    pub by_source: [usize; 5],
    /// Placements with an effective distance (the sum of `by_source`).
    pub with_distance: usize,
    /// Placements inside a volume: refusing it (`bAllowCullDistanceVolume` false), allowing it with a baked
    /// `CachedMaxDrawDistance` equal to the volume rule's value or not, and allowing it with no baked value (the
    /// only ones the volume sets).
    pub volume_refused: usize,
    pub volume_matches_cached: usize,
    pub volume_differs_from_cached: usize,
    pub volume_without_cached: usize,
    /// Placements of a mesh with more than one LOD, and those that can show each LOD past 0 (index: LOD - 1).
    pub multi_lod: usize,
    pub lod_usable: Vec<usize>,
    /// Placements forced to a LOD by `ForcedLodModel`.
    pub forced: usize,
    /// Placements keeping LOD 0 from some LOD on, by reason.
    pub kept: OrderedMap<String, usize>,
    /// LOD meshes uploaded past LOD 0, and section instances added for them.
    pub lod_meshes: usize,
    pub lod_instances: usize,
    /// LOD lighting from each LOD's own baked data: texture, per-vertex.
    pub lod_lit_texture: usize,
    pub lod_lit_vertex: usize,
    /// Groups registered (placements with a distance or a LOD choice).
    pub groups: usize,
}

/// One placement the renderer may cull or switch LOD.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq)]
pub struct CullGroup {
    /// Its section instances, by LOD (index 0: LOD 0, as the plan drew it).
    pub slots: Vec<Vec<(BatchKey, u32)>>,
    pub center: [f32; 3],
    pub radius: f32,
    pub distance: Option<f32>,
    /// [`lod_thresholds`], cut to the usable LODs.
    pub thresholds: Vec<f32>,
    pub forced: Option<usize>,
    /// Its world matrix as uploaded at LOD 0 (zero when hidden at start).
    pub world: Mat4,
    pub foliage: bool,
}

/// Lane V2-CULL hook of [`crate::draw::DrawPlan`]: the groups, the LOD meshes and the counts.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PlanCull {
    pub groups: Vec<CullGroup>,
    /// By mesh path: the plan's mesh index of each LOD past 0 (`None` where it did not convert).
    pub lod_mesh_ids: DetMap<String, Vec<Option<u32>>>,
    pub stats: CullPlanStats,
}

/// A drawn LOD 0 section instance of the current placement: its batch, index, and effective material path.
pub type Lod0Slot = (BatchKey, usize, Option<String>);

/// What [`PlanCull::placement`] needs of the plan being built.
pub struct PlanParts<'a> {
    pub meshes: &'a [MeshData],
    pub slots: &'a [crate::draw::MaterialSlot],
    pub batches: &'a mut DetMap<BatchKey, Vec<Instance>>,
    /// Adds a lighting slot (shared where it may be) and gives its index.
    pub add_lighting: &'a mut dyn FnMut(LightingSlot) -> u32,
}

/// One placement as the plan drew it at LOD 0.
pub struct DrawnPlacement<'a> {
    pub key: &'a ExportKey,
    pub placement: &'a Placement,
    pub mesh_id: u32,
    pub affine: &'a Affine,
    /// LOD 0's instance, its baked lighting as drawn.
    pub instance: &'a Instance,
    pub light: Option<&'a ComponentLight>,
    /// A mover kept by lane V2-MOVERS, or an attached mover placement.
    pub mover: bool,
    pub foliage: bool,
    /// Lane V2-FOLIAGE's cull distance for a foliage placement.
    pub foliage_distance: Option<f32>,
    pub lod0: &'a [Lod0Slot],
}

/// A LOD's lighting by LOD 0's rules (`crate::draw`'s plan): the slot and instance light, or why it falls short of
/// what LOD 0 drew (`drawn`: LOD 0's instance light; `colours`: LOD 0 drew override colours).
fn lod_lighting(
    light: &ComponentLight,
    mesh: &MeshData,
    drawn: &crate::draw::InstanceLight,
    colours: bool,
) -> Result<(LightingSlot, crate::draw::InstanceLight), KeptWhy> {
    let mut slot = LightingSlot::default();
    let mut out = crate::draw::InstanceLight::default();
    if drawn.mode != LightMode::None {
        match &light.light_map {
            Some(LightMap::Texture { textures, scales, uv_scale, uv_bias }) if mesh.lightmap_uvs => {
                slot.textures = [textures[0].clone(), textures[1].clone()];
                out.mode = LightMode::Texture;
                out.lightmap_rect = [uv_scale[0], uv_scale[1], uv_bias[0], uv_bias[1]];
                out.scales = [scales[0], scales[1]];
            }
            Some(LightMap::Vertex { samples, scales }) if samples.len() == mesh.vertices.len() => {
                slot.samples = Some(samples.clone());
                out.mode = LightMode::Vertex;
                out.scales = [scales[0], scales[1]];
            }
            _ => return Err(KeptWhy::LightMap),
        }
    }
    if drawn.shadow != ShadowMode::None {
        match light.shadow.as_ref().filter(|_| mesh.lightmap_uvs) {
            Some(shadow) => {
                slot.shadow = Some(shadow.texture.clone());
                out.shadow = if shadow.shadow_factor { ShadowMode::Factor } else { ShadowMode::DistanceField };
                out.shadow_rect = [shadow.uv_scale[0], shadow.uv_scale[1], shadow.uv_bias[0], shadow.uv_bias[1]];
            }
            None => return Err(KeptWhy::Shadow),
        }
    }
    if colours {
        match &light.override_colours {
            Some(c) if c.len() == mesh.vertices.len() => slot.colours = Some(c.clone()),
            _ => return Err(KeptWhy::Colours),
        }
    }
    Ok((slot, out))
}

impl PlanCull {
    /// The plan's mesh index of each LOD past 0 of `mesh` (a key of `scene.meshes`), converting and pushing them onto
    /// `meshes` on first use; `lightmap_set` as LOD 0 was converted with (`None`: no light-map UV set is known).
    pub fn lod_meshes(&mut self, scene: &Scene, mesh: &str, lightmap_set: Option<usize>, meshes: &mut Vec<MeshData>) -> Vec<Option<u32>> {
        if let Some(ids) = self.lod_mesh_ids.get(mesh) {
            return ids.clone();
        }
        let mut ids = Vec::new();
        if let Some(MeshStatus::Decoded(asset)) = scene.meshes.get(mesh).map(|m| &m.status) {
            for (l, lod) in asset.lods.iter().enumerate().skip(1).take(MAX_LODS - 1) {
                let id = MeshData::from_lod_with(mesh, lod, lightmap_set.unwrap_or(0)).map(|mut data| {
                    data.lod = l; // Lane V2-CULL: the LOD it was read from.
                    if lightmap_set.is_none() {
                        data.lightmap_uvs = false;
                    }
                    meshes.push(data);
                    self.stats.lod_meshes += 1;
                    u32::try_from(meshes.len() - 1).unwrap_or(u32::MAX)
                });
                ids.push(id);
            }
        }
        self.lod_mesh_ids.insert(mesh.to_string(), ids.clone());
        ids
    }

    fn keep(&mut self, why: KeptWhy) {
        let n = self.stats.kept.get(why.text()).copied().unwrap_or(0);
        self.stats.kept.insert(why.text().to_string(), n + 1);
    }

    /// A drawn placement: its distance and usable LODs; the LODs' instances added to `parts.batches` (zero world) and
    /// a group registered where there is a distance or a LOD choice. `inputs`: the library's (none: no distance tags
    /// or volumes, LODs still picked).
    pub fn placement(&mut self, inputs: Option<&CullInputs>, scene: &Scene, d: &DrawnPlacement<'_>, lod_ids: &[Option<u32>], parts: PlanParts<'_>) {
        self.stats.placements += 1;
        if d.mover {
            self.stats.movers += 1;
            return;
        }
        let Some(mesh) = parts.meshes.get(d.mesh_id as usize) else { return };
        let Some((center, radius)) = world_bounds(mesh, d.affine) else { return };
        let own = inputs.and_then(|i| i.components.get(d.key)).copied().unwrap_or_default();
        let inside = inputs.and_then(|i| volume_distance(&i.volumes, center, (radius * 2.0) as f32));
        // The oracle on the volume rule: where the component allows volumes and has a baked distance, does the
        // rule give the same value?
        if let Some(v) = inside {
            match (own.volume_refused, own.cached) {
                (true, _) => self.stats.volume_refused += 1,
                (false, Some(c)) if c == v => self.stats.volume_matches_cached += 1,
                (false, Some(_)) => self.stats.volume_differs_from_cached += 1,
                (false, None) => self.stats.volume_without_cached += 1,
            }
        }
        let volume = inside.filter(|_| !own.volume_refused);
        let distance = effective_distance(&own, volume, d.foliage_distance);
        if let Some((_, source)) = distance {
            self.stats.with_distance += 1;
            if let Some(i) = DistanceSource::ALL.iter().position(|s| *s == source) {
                self.stats.by_source[i] += 1;
            }
        }
        // The usable LODs past 0.
        let mut lods: Vec<Vec<(BatchKey, u32)>> = vec![d.lod0.iter().map(|(b, i, _)| (*b, u32::try_from(*i).unwrap_or(u32::MAX))).collect()];
        let asset = match scene.meshes.get(d.placement.mesh.as_str()).map(|m| &m.status) {
            Some(MeshStatus::Decoded(a)) if a.lods.len() > 1 => Some(a),
            _ => None,
        };
        if let Some(asset) = asset {
            self.stats.multi_lod += 1;
            let blended = d.lod0.iter().any(|(b, _, _)| {
                b.material.and_then(|m| parts.slots.get(m as usize)).is_some_and(|s| s.blend != crate::material::Blend::Opaque && s.blend != crate::material::Blend::Masked)
            });
            let colours = d.light.and_then(|l| l.override_colours.as_ref()).is_some_and(|c| c.len() == mesh.vertices.len());
            let section_materials = scene.meshes.get(d.placement.mesh.as_str()).map(|m| m.section_materials.as_slice()).unwrap_or_default();
            let lod0_refs: Vec<i32> = asset.lods[0].sections.iter().map(|s| s.material).collect();
            let mut pending: Vec<(BatchKey, Instance)> = Vec::new();
            for (l, id) in lod_ids.iter().enumerate().map(|(i, id)| (i + 1, id)) {
                if blended {
                    self.keep(KeptWhy::Blended);
                    break;
                }
                let Some(lod_mesh) = id.and_then(|i| parts.meshes.get(i as usize)) else {
                    self.keep(KeptWhy::LodMesh);
                    break;
                };
                let Some(raw) = asset.lods.get(l) else { break };
                let lit = match (d.light, d.instance.light.mode != LightMode::None || d.instance.light.shadow != ShadowMode::None || colours) {
                    (_, false) => Ok(None),
                    (Some(light), true) => match light.lods.get(l - 1) {
                        Some(at) => lod_lighting(at, lod_mesh, &d.instance.light, colours).map(Some),
                        None if d.instance.light.mode != LightMode::None => Err(KeptWhy::LightMap),
                        None if d.instance.light.shadow != ShadowMode::None => Err(KeptWhy::Shadow),
                        None => Err(KeptWhy::Colours),
                    },
                    (None, true) => Err(KeptWhy::LightMap),
                };
                let lit = match lit {
                    Ok(lit) => lit,
                    Err(why) => {
                        self.keep(why);
                        break;
                    }
                };
                // Each section's batch: the LOD 0 batch of the same effective material.
                let mut keys = Vec::new();
                let mut ok = true;
                for (j, (section, range)) in raw.sections.iter().zip(&lod_mesh.sections).enumerate() {
                    if range.index_count == 0 {
                        continue;
                    }
                    let path = match d.placement.materials.get(j) {
                        Some(Some(over)) => Some(over.clone()),
                        _ => lod0_refs.iter().position(|r| *r == section.material).and_then(|k| section_materials.get(k).cloned().flatten()),
                    };
                    let Some(lod0) = path.as_ref().and_then(|p| d.lod0.iter().find(|(_, _, m)| m.as_ref() == Some(p))) else {
                        ok = false;
                        break;
                    };
                    keys.push(BatchKey { mesh: id.unwrap_or(0), section: u32::try_from(j).unwrap_or(u32::MAX), ..lod0.0 });
                }
                if !ok || keys.is_empty() {
                    self.keep(KeptWhy::Material);
                    break;
                }
                let mut instance = *d.instance;
                instance.world = Mat4 { cols: [[0.0; 4]; 4] };
                let lighting = match lit {
                    Some((slot, light)) => {
                        instance.light = light;
                        self.stats.lod_lit_texture += usize::from(light.mode == LightMode::Texture);
                        self.stats.lod_lit_vertex += usize::from(light.mode == LightMode::Vertex);
                        (slot != LightingSlot::default()).then(|| (parts.add_lighting)(slot))
                    }
                    None => {
                        instance.light = crate::draw::InstanceLight::default();
                        None
                    }
                };
                let mut slots = Vec::new();
                for mut key in keys {
                    key.lighting = lighting;
                    let index = parts.batches.get(&key).map_or(0, Vec::len)
                        + pending.iter().filter(|(k, _)| *k == key).count();
                    slots.push((key, u32::try_from(index).unwrap_or(u32::MAX)));
                    pending.push((key, instance));
                }
                lods.push(slots);
                if self.stats.lod_usable.len() < l {
                    self.stats.lod_usable.resize(l, 0);
                }
                self.stats.lod_usable[l - 1] += 1;
            }
            for (key, instance) in pending {
                parts.batches.entry(key).or_default().push(instance);
                self.stats.lod_instances += 1;
            }
        }
        let thresholds = lod_thresholds(asset.map_or(1, |a| a.lods.len()), inputs.and_then(|i| i.meshes.get(d.placement.mesh.as_str())).and_then(|t| t.distance_ratio));
        let usable = lods.len();
        let forced = own.forced_lod.map(|f| (usize::try_from(f).unwrap_or(1).clamp(1, asset.map_or(1, |a| a.lods.len())) - 1).min(usable - 1));
        self.stats.forced += usize::from(forced.is_some());
        if distance.is_none() && usable < 2 {
            return;
        }
        self.groups.push(CullGroup {
            slots: lods,
            center: center.map(|c| c as f32),
            radius: radius as f32,
            distance: distance.map(|(d, _)| d),
            thresholds: thresholds.into_iter().take(usable - 1).collect(),
            forced,
            world: d.instance.world,
            foliage: d.foliage,
        });
        self.stats.groups += 1;
    }

    /// The plan's counts as lines.
    pub fn summary(&self) -> Vec<String> {
        let s = &self.stats;
        let sources: Vec<String> =
            DistanceSource::ALL.iter().zip(s.by_source).map(|(src, n)| format!("{} {n}", src.text())).collect();
        let usable: Vec<String> = s.lod_usable.iter().enumerate().map(|(i, n)| format!("LOD {} {n}", i + 1)).collect();
        let kept: Vec<String> = s.kept.iter().map(|(w, n)| format!("{w} {n}")).collect();
        vec![
            format!(
                "plan: {} drawn placements ({} movers, not culled or LODed); {} with a distance, set by [{}]; inside a \
                 volume: {} refuse it, {} allow it with a baked distance equal to the volume rule's, {} differing (the \
                 baked one kept), {} with none (the volume's applied)",
                s.placements,
                s.movers,
                s.with_distance,
                sources.join(", "),
                s.volume_refused,
                s.volume_matches_cached,
                s.volume_differs_from_cached,
                s.volume_without_cached
            ),
            format!(
                "plan LODs: {} placements of multi-LOD meshes, usable [{}], {} forced; kept at LOD 0 from a LOD on by [{}]; \
                 {} LOD meshes uploaded, {} LOD section instances ({} texture-lit, {} vertex-lit LODs); {} groups",
                s.multi_lod,
                usable.join(", "),
                s.forced,
                kept.join(", "),
                s.lod_meshes,
                s.lod_instances,
                s.lod_lit_texture,
                s.lod_lit_vertex,
                s.groups
            ),
        ]
    }
}

/// The world matrix's 64 bytes as the instance buffer holds them.
fn matrix_bytes(m: &Mat4) -> [u8; 64] {
    let mut out = [0u8; 64];
    for (chunk, v) in out.chunks_exact_mut(4).zip(m.cols.iter().flatten()) {
        chunk.copy_from_slice(&v.to_le_bytes());
    }
    out
}

#[derive(Debug)]
struct GpuGroup {
    /// Byte offsets by LOD.
    offsets: Vec<Vec<u64>>,
    center: [f32; 3],
    radius: f32,
    distance_squared: Option<f64>,
    thresholds: Vec<f32>,
    forced: Option<usize>,
    world: [u8; 64],
    /// The LOD shown (`None`: culled).
    shown: Option<usize>,
    /// The world changed ([`CullGpu::rewritten`]): every slot is written at the next update.
    dirty: bool,
    foliage: bool,
}

/// The renderer's groups at their instance-buffer offsets, and the last update's counts.
#[derive(Debug, Default)]
pub struct CullGpu {
    groups: Vec<GpuGroup>,
    /// LOD 0 offsets to their group.
    by_offset: DetMap<u64, usize>,
    /// Section instances whose batch was not uploaded (a skipped slot).
    pub not_uploaded: usize,
    /// Groups culled by the last update, and foliage groups' LOD 0 section instances culled.
    pub culled: usize,
    pub foliage_culled: usize,
    /// Groups showing each LOD at the last update (culled ones not counted).
    pub lod_picks: Vec<usize>,
}

impl CullGpu {
    /// `offset_of` gives a batch instance's byte offset in the instance buffer, `None` for one not uploaded.
    pub fn new(plan: &PlanCull, offset_of: &dyn Fn(&BatchKey, u32) -> Option<u64>) -> CullGpu {
        let mut gpu = CullGpu::default();
        for g in &plan.groups {
            let mut offsets = Vec::with_capacity(g.slots.len());
            for lod in &g.slots {
                let mut at = Vec::with_capacity(lod.len());
                for (key, index) in lod {
                    match offset_of(key, *index) {
                        Some(o) => at.push(o),
                        None => gpu.not_uploaded += 1,
                    }
                }
                offsets.push(at);
            }
            let index = gpu.groups.len();
            for o in offsets.first().into_iter().flatten() {
                gpu.by_offset.insert(*o, index);
            }
            gpu.groups.push(GpuGroup {
                offsets,
                center: g.center,
                radius: g.radius,
                distance_squared: g.distance.map(|d| f64::from(d) * f64::from(d)),
                thresholds: g.thresholds.clone(),
                forced: g.forced,
                world: matrix_bytes(&g.world),
                shown: Some(0),
                dirty: false,
                foliage: g.foliage,
            });
        }
        gpu
    }

    pub fn len(&self) -> usize {
        self.groups.len()
    }

    pub fn is_empty(&self) -> bool {
        self.groups.is_empty()
    }

    /// Foliage groups with a distance, and their LOD 0 section instances (lane V2-FOLIAGE's report).
    pub fn foliage_instances(&self) -> usize {
        self.groups.iter().filter(|g| g.foliage && g.distance_squared.is_some()).map(|g| g.offsets.first().map_or(0, Vec::len)).sum()
    }

    /// Lane V2-STREAMING and V2-MOVERS hook: the instance at `offset` is rewritten with `world`; a group's LOD 0 slot
    /// keeps it and has every slot rewritten at the next update. The bytes to write now are returned (zeros while
    /// the group shows no LOD 0); `world` itself for an offset that is no group's.
    pub fn rewritten(&mut self, offset: u64, world: [u8; 64]) -> [u8; 64] {
        match self.by_offset.get(&offset).and_then(|&i| self.groups.get_mut(i)) {
            Some(g) => {
                g.world = world;
                g.dirty = true;
                if g.shown == Some(0) { world } else { [0; 64] }
            }
            None => world,
        }
    }

    /// Picks each group's LOD (or none, past its distance) from `eye` (uu) through `view_proj`, writing only what
    /// changed through `write` (byte offset, the 64 bytes of a world matrix); sets the counts.
    pub fn update(&mut self, eye: [f32; 3], view_proj: &Mat4, write: &mut dyn FnMut(u64, &[u8])) {
        const ZERO: [u8; 64] = [0; 64];
        let scale = projection_scale(view_proj);
        // Lane R2-OPTIONS hook: the view distance and foliage distance options' factors on every cull distance
        // (crate::settings::draw_scales; 1 and 1 unless the settings file was loaded).
        let options = crate::settings::draw_scales();
        self.culled = 0;
        self.foliage_culled = 0;
        self.lod_picks.clear();
        for g in &mut self.groups {
            let d2: f64 = (0..3).map(|k| (f64::from(g.center[k]) - f64::from(eye[k])).powi(2)).sum();
            let factor = f64::from(options.factor(g.foliage)); // Lane R2-OPTIONS hook
            let want = if g.distance_squared.is_some_and(|m| d2 > m * factor * factor) {
                None
            } else if let Some(f) = g.forced {
                Some(f.min(g.offsets.len() - 1))
            } else {
                let size = match scale {
                    Some(s) if d2 > 0.0 => (f64::from(g.radius) * f64::from(s) / d2.sqrt()) as f32,
                    _ => f32::INFINITY,
                };
                Some(lod_for(size, &g.thresholds).min(g.offsets.len() - 1))
            };
            if want != g.shown || g.dirty {
                for (l, offsets) in g.offsets.iter().enumerate() {
                    let touched = g.dirty || Some(l) == want || Some(l) == g.shown;
                    if !touched {
                        continue;
                    }
                    let bytes = if Some(l) == want { &g.world } else { &ZERO };
                    for o in offsets {
                        write(*o, bytes);
                    }
                }
                g.shown = want;
                g.dirty = false;
            }
            match want {
                None => {
                    self.culled += 1;
                    if g.foliage {
                        self.foliage_culled += g.offsets.first().map_or(0, Vec::len);
                    }
                }
                Some(l) => {
                    if self.lod_picks.len() <= l {
                        self.lod_picks.resize(l + 1, 0);
                    }
                    self.lod_picks[l] += 1;
                }
            }
        }
    }

    /// The last update's counts as one line.
    pub fn view_line(&self) -> String {
        let picks: Vec<String> = self.lod_picks.iter().enumerate().map(|(l, n)| format!("LOD {l} {n}")).collect();
        format!(
            "{} of {} groups culled by distance ({} foliage section instances); LOD picks [{}]",
            self.culled,
            self.groups.len(),
            self.foliage_culled,
            picks.join(", ")
        )
    }
}

#[cfg(test)]
mod tests;
