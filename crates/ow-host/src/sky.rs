//! Owner: lane V2-SKY (BL2_MMO fork, visual parity plan). The sky beyond the dome's first approximation: a census
//! of every sky-related placement and material of a map, and what the dome and the sky layers draw from package
//! evidence.
//!
//! AI-assisted (Claude Code). Written from the packages as the repo's readers decode them (`ow-package
//! --properties`, the definition store, the scene), not from any listing or shader dump. No bl-sdk live read and no
//! REA decode were available to this lane. Decision:
//! `docs/decisions/2026-12/2026-12-06-33-sky-census-fog-opt-out-and-aurora-enable-weight.md`.
//!
//! **What the packages say** (Sanctuary, Glacial and Frost, 2026-12-06):
//! - The dome's master `Common_Materials.Sky.Mat_SkyTimeOfDay_Master` sets `bAllowFog` false and
//!   `bDisableEdgeDetection` true. Its graph is stripped: 13 texture sample parameters survive (`Masks` x6,
//!   `Transition_Track` x4, `clouds` x3, one described "Day"), each with an empty `Coordinates` input, so how each
//!   sample is mapped is not in the package.
//! - `Prop_Skybox.Meshes.Sky_Dome` has two UV sets. UV0 runs once around the azimuth and from the apex (v 0.02) to the
//!   rim (v 1, at the horizon seen from the player start); UV1 is a top-down planar projection (least-squares fit
//!   residual about 0.024 of its 0..1 range, [`planar_fit`]). The cloud texture (`Clouds_01`, 1024x256) is a
//!   cylindrical panorama: black top rows, clouds densest at the bottom, a lit cloud layer in R, a darker one in G
//!   and a sun-glow spot in B. That fits UV0, which the approximation already uses; no tiling or scroll parameter
//!   survives, so none is applied (no panner speed is invented).
//! - A day-night Matinee in each map's `_Light` level (`InterpData` of length 200) drives the dome's `Time_of_Day`
//!   (75..180), `sky_brightness` (5..25), `p_CouldBrightness`, `Sun_spot_brightness` and `cloud_cap_opacity`, the
//!   moon's parameters and, on Frost, the aurora's `p_EnableAurara`. Read and printed ([`material_tracks`]). Lane
//!   V1-ANIM hook: applied from the Matinee's start position over time by `crate::material::animated`.
//! - The aurora (`Common_Materials.Sky.Master_ArauraBorealis` on `BorealisMesh`, additive) carries
//!   `p_EnableAurara`: 0 on Sanctuary's day-night instances, 1 as Glacial's base default.
//!
//! **What is drawn** (each UNVERIFIED against the game):
//! - The dome is not fogged where its base sets `bAllowFog` false ([`SkyLook::fog`]; UE3 documents the flag for
//!   translucency, so that BL2 honours it on the opaque unlit sky is a reading).
//! - An aurora layer's colour is weighted by its `p_EnableAurara`, clamped to 0..1 ([`layer_weight`]; by name).
//! - The outline: the dome's material opts out, and the host's sky pass writes no depth, so no dome facet is inked;
//!   the dome is kept out of the outline's opt-out mask, where it would also drop the ink of every silhouette against
//!   the sky.
//! - Everything else stays as `NATIVE_SKY_APPROXIMATION.md` describes.

use ow_core::ObjectPath;
use ow_defs::DefStore;
use ow_object::heap::ObjectSpace;
use ow_object::value::Value;

use crate::draw::DrawPlan;
use crate::draw::movers::{StartState, Visibility};
use crate::material::{MaterialLibrary, SKY_MASTER};
use crate::scene::{MeshStatus, Placement, Scene, read, read_object};
use ow_object::prefix::PropertyPrefix;
use ow_package::props::{self, PropValue};
use ow_package::schema::SchemaTyper;

/// The base material class, and the instance class (a chain link: `Parent`).
const MATERIAL_CLASS: &str = "Engine.Material";
const INSTANCE_CLASS: &str = "Engine.MaterialInstance";
const MAX_CHAIN: usize = 16;

/// What a sky-related placement is, by package evidence (names and the material's base; UNVERIFIED as roles).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SkyRole {
    /// A section's material chain reaches [`SKY_MASTER`]: the time-of-day sky dome.
    Dome,
    /// A section's material base sits in the `Common_Materials.Sky` package (the aurora, say).
    SkyLayer,
    /// A material or mesh named as a cloud layer.
    Cloud,
    /// A mesh or material named as a moon (outside the `FX_` effect packages).
    Moon,
    /// A mesh in the `Prop_Skybox` package, in a level named `*_Skybox`, or named as skybox, distant or panorama
    /// geometry: horizon and backdrop meshes.
    Backdrop,
}

impl SkyRole {
    pub fn text(self) -> &'static str {
        match self {
            SkyRole::Dome => "dome",
            SkyRole::SkyLayer => "sky layer",
            SkyRole::Cloud => "cloud layer",
            SkyRole::Moon => "moon",
            SkyRole::Backdrop => "backdrop",
        }
    }
}

/// The last dot-separated part of an object path.
fn leaf(path: &str) -> &str {
    path.rsplit('.').next().unwrap_or(path)
}

/// The role of a placement from its mesh, its level's name and its sections' effective materials with their bases
/// (`(material, base)`), or `None` when nothing names it as sky.
pub fn classify(mesh: &str, level: &str, materials: &[(String, Option<String>)]) -> Option<SkyRole> {
    if materials.iter().any(|(_, b)| b.as_deref() == Some(SKY_MASTER)) {
        return Some(SkyRole::Dome);
    }
    if materials
        .iter()
        .any(|(_, b)| b.as_deref().is_some_and(|b| b.starts_with("Common_Materials.Sky.")))
    {
        return Some(SkyRole::SkyLayer);
    }
    let names: Vec<String> = std::iter::once(mesh)
        .chain(materials.iter().map(|(m, _)| m.as_str()))
        .filter(|p| !p.starts_with("FX_"))
        .map(|p| leaf(p).to_lowercase())
        .collect();
    if names.iter().any(|n| n.contains("cloud")) {
        return Some(SkyRole::Cloud);
    }
    if names.iter().any(|n| n.contains("moon") && !n.contains("moonbase")) {
        return Some(SkyRole::Moon);
    }
    let mesh_leaf = leaf(mesh).to_lowercase();
    if mesh.starts_with("Prop_Skybox.")
        || level.to_lowercase().ends_with("_skybox")
        || ["skybox", "distant", "panorama", "sky"].iter().any(|k| mesh_leaf.contains(k))
    {
        return Some(SkyRole::Backdrop);
    }
    None
}

/// A base material's flags that bear on the sky: `bAllowFog`, `bDisableEdgeDetection`, `bDisableDepthTest` (each
/// `None` where it does not read).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BaseFlags {
    pub allow_fog: Option<bool>,
    pub disable_edges: Option<bool>,
    pub disable_depth_test: Option<bool>,
}

/// The [`BaseFlags`] of the base material of the chain from `path`.
pub fn base_flags(defs: &mut DefStore, space: &mut ObjectSpace, path: &str) -> Result<BaseFlags, String> {
    let instance = defs.class_id(space, INSTANCE_CLASS).map_err(|e| e.to_string())?;
    let base = defs.class_id(space, MATERIAL_CLASS).map_err(|e| e.to_string())?;
    let object = ObjectPath::parse(path).map_err(|e| e.to_string())?;
    let mut cursor = defs.find(space, &object).map_err(|e| e.to_string())?;
    for _ in 0..MAX_CHAIN {
        let Some(m) = cursor else {
            return Err("the chain ends before a base material".into());
        };
        defs.ensure_loaded(space, m).map_err(|e| e.to_string())?;
        let class = space.heap.get(m).map_err(|e| e.to_string())?.class;
        if space.classes.is_child_of(class, base) {
            let flag = |name: &str| match read(space, m, name) {
                Ok(Some(Value::Bool(b))) => Some(*b),
                _ => None,
            };
            return Ok(BaseFlags {
                allow_fog: flag("bAllowFog"),
                disable_edges: flag("bDisableEdgeDetection"),
                disable_depth_test: flag("bDisableDepthTest"),
            });
        }
        if !space.classes.is_child_of(class, instance) {
            return Err("a material class outside Material and MaterialInstance".into());
        }
        cursor = read_object(space, m, "Parent")?;
    }
    Err(format!("a chain longer than {MAX_CHAIN} parents"))
}

/// The effective material of each section slot of `p`: the component's override, else the mesh's own.
pub fn effective_materials(scene: &Scene, p: &Placement) -> Vec<String> {
    let defaults = scene.meshes.get(p.mesh.as_str()).map(|m| m.section_materials.clone()).unwrap_or_default();
    let slots = defaults.len().max(p.materials.len());
    (0..slots)
        .filter_map(|i| p.materials.get(i).cloned().flatten().or_else(|| defaults.get(i).cloned().flatten()))
        .collect()
}

/// Each UV set's `(min u, min v, max u, max v)` over LOD 0 of a decoded mesh.
pub fn uv_ranges(scene: &Scene, mesh: &str) -> Vec<[f32; 4]> {
    let Some(MeshStatus::Decoded(asset)) = scene.meshes.get(mesh).map(|m| &m.status) else {
        return Vec::new();
    };
    let Some(lod) = asset.lods.first() else {
        return Vec::new();
    };
    let mut out = vec![[f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY]; lod.uv_set_count];
    for v in &lod.vertices {
        for (r, uv) in out.iter_mut().zip(&v.uvs) {
            r[0] = r[0].min(uv[0]);
            r[1] = r[1].min(uv[1]);
            r[2] = r[2].max(uv[0]);
            r[3] = r[3].max(uv[1]);
        }
    }
    out
}

/// How well a UV set of a decoded mesh is a planar projection of its positions: for each UV axis, the least-squares
/// fit `axis = a x + b y + c z + d` over LOD 0's vertices, as `(a, b, c, d, rms residual)`. A residual near zero is the
/// structural oracle that the set is a planar mapping (the fit's coefficients give its plane and scale).
pub fn planar_fit(scene: &Scene, mesh: &str, set: usize) -> Option<[[f64; 5]; 2]> {
    let Some(MeshStatus::Decoded(asset)) = scene.meshes.get(mesh).map(|m| &m.status) else {
        return None;
    };
    let lod = asset.lods.first()?;
    let rows: Vec<([f64; 4], [f64; 2])> = lod
        .vertices
        .iter()
        .filter_map(|v| {
            let uv = v.uvs.get(set)?;
            let p = v.position.map(f64::from);
            Some(([p[0], p[1], p[2], 1.0], [f64::from(uv[0]), f64::from(uv[1])]))
        })
        .collect();
    if rows.len() < 4 {
        return None;
    }
    let mut out = [[0.0; 5]; 2];
    for (axis, slot) in out.iter_mut().enumerate() {
        // Normal equations, 4x4, solved by Gaussian elimination with partial pivoting.
        let mut m = [[0.0f64; 5]; 4];
        for (x, y) in &rows {
            for i in 0..4 {
                for j in 0..4 {
                    m[i][j] += x[i] * x[j];
                }
                m[i][4] += x[i] * y[axis];
            }
        }
        for col in 0..4 {
            let pivot = (col..4).max_by(|&a, &b| m[a][col].abs().total_cmp(&m[b][col].abs()))?;
            m.swap(col, pivot);
            if m[col][col].abs() < 1e-12 {
                return None;
            }
            for r in 0..4 {
                if r != col {
                    let k = m[r][col] / m[col][col];
                    for c in col..5 {
                        m[r][c] -= k * m[col][c];
                    }
                }
            }
        }
        let coef: Vec<f64> = (0..4).map(|i| m[i][4] / m[i][i]).collect();
        let sq: f64 = rows
            .iter()
            .map(|(x, y)| {
                let fit: f64 = (0..4).map(|i| coef[i] * x[i]).sum();
                (fit - y[axis]).powi(2)
            })
            .sum();
        *slot = [coef[0], coef[1], coef[2], coef[3], (sq / rows.len() as f64).sqrt()];
    }
    Some(out)
}

/// For a dome placement: by distinct UV0 `v` (rounded to 0.01), the mean elevation in degrees of its vertices in the
/// world, seen from `eye`, and the vertex count. The structural record of how the dome's `v` runs over the sky.
pub fn v_elevations(scene: &Scene, p: &Placement, eye: [f64; 3]) -> Vec<(f32, f64, usize)> {
    let Some(MeshStatus::Decoded(asset)) = scene.meshes.get(p.mesh.as_str()).map(|m| &m.status) else {
        return Vec::new();
    };
    let (Some(lod), Some(a)) = (asset.lods.first(), crate::draw::world_affine(&p.pose)) else {
        return Vec::new();
    };
    let mut rings: std::collections::BTreeMap<i32, (f64, usize)> = Default::default();
    for v in &lod.vertices {
        let Some(uv) = v.uvs.first() else { continue };
        let q = v.position.map(f64::from);
        // Row vectors: world = q * rows + translation.
        let w: Vec<f64> = (0..3).map(|j| q[0] * a.rows[0][j] + q[1] * a.rows[1][j] + q[2] * a.rows[2][j] + a.translation[j] - eye[j]).collect();
        let elevation = w[2].atan2((w[0] * w[0] + w[1] * w[1]).sqrt()).to_degrees();
        let e = rings.entry((uv[1] * 100.0).round() as i32).or_insert((0.0, 0));
        e.0 += elevation;
        e.1 += 1;
    }
    rings.into_iter().map(|(k, (sum, n))| (k as f32 / 100.0, sum / n as f64, n)).collect()
}

/// The census lines for `scene` (module documentation): each sky-related placement with its start state and
/// materials, then each distinct sky material's evidence, then the level exports of sky-related classes.
pub fn census(
    defs: &mut DefStore,
    space: &mut ObjectSpace,
    scene: &Scene,
    library: &MaterialLibrary,
    plan: &DrawPlan,
    visibility: Option<&Visibility>,
) -> Vec<String> {
    let mut lines = Vec::new();
    let mut materials: Vec<String> = Vec::new();
    let mut meshes: Vec<String> = Vec::new();
    let mut by_role: std::collections::BTreeMap<(SkyRole, &'static str), usize> = Default::default();
    for (key, p) in scene.placements.iter() {
        let level = scene.levels.get(key.level as usize).map_or("?", |l| l.name.as_str());
        let effective = effective_materials(scene, p);
        let with_base: Vec<(String, Option<String>)> = effective
            .iter()
            .map(|m| (m.clone(), library.materials.get(m.as_str()).and_then(|i| i.base.clone())))
            .collect();
        let Some(role) = classify(&p.mesh, level, &with_base) else {
            continue;
        };
        let state = match visibility.map(|v| v.state(key, p)) {
            Some(StartState::Drawn) | None if !p.is_hidden() => "drawn".to_string(),
            Some(StartState::Hidden(why)) | Some(StartState::HiddenMover(why)) => format!("hidden ({})", why.text()),
            _ => "hidden (serialized flags)".to_string(),
        };
        let short = if state == "drawn" { "drawn" } else { "hidden" };
        *by_role.entry((role, short)).or_insert(0) += 1;
        if role == SkyRole::Dome {
            let eye = scene.player_starts.values().next().map_or([0.0; 3], |s| s.pose.location.map(f64::from));
            let rings: Vec<String> =
                v_elevations(scene, p, eye).iter().map(|(v, e, n)| format!("v {v:.2}: {e:.1} deg ({n})")).collect();
            lines.push(format!("dome UV0 v by elevation from the first player start: {}", rings.join(", ")));
        }
        let affine = crate::draw::world_affine(&p.pose);
        let (at, scale) = affine.map_or(([0.0; 3], [0.0; 3]), |a| {
            let s = a.rows.map(|r| (r[0] * r[0] + r[1] * r[1] + r[2] * r[2]).sqrt());
            (a.translation, s)
        });
        lines.push(format!(
            "placement {}: {level}:{} owner {} mesh {} at [{:.0}, {:.0}, {:.0}] scale [{:.1}, {:.1}, {:.1}]; {state}; materials [{}]",
            role.text(),
            p.path,
            leaf(&p.owner_class),
            p.mesh,
            at[0],
            at[1],
            at[2],
            scale[0],
            scale[1],
            scale[2],
            effective.join(", ")
        ));
        for m in effective {
            if !materials.contains(&m) {
                materials.push(m);
            }
        }
        if !meshes.contains(&p.mesh) {
            meshes.push(p.mesh.clone());
        }
    }
    let sky_slots: Vec<&crate::draw::MaterialSlot> = plan.slots.iter().filter(|s| s.sky.is_some()).collect();
    lines.push(format!(
        "plan: {} sky dome slots, {} fogged, {} not fogged (base bAllowFog false); {} sky layer slots weighted by {AURORA_ENABLE}",
        sky_slots.len(),
        sky_slots.iter().filter(|s| s.sky.as_ref().is_some_and(|k| k.look.fog)).count(),
        sky_slots.iter().filter(|s| s.sky.as_ref().is_some_and(|k| !k.look.fog)).count(),
        plan.slots
            .iter()
            .filter(|s| library.materials.get(s.path.as_str()).and_then(layer_weight).is_some())
            .count()
    ));
    for ((role, state), n) in &by_role {
        lines.push(format!("placements {}: {n} {state}", role.text()));
    }
    for mesh in &meshes {
        let tris = scene.meshes.get(mesh.as_str()).and_then(|m| m.lod0_triangles());
        let uvs: Vec<String> = uv_ranges(scene, mesh)
            .iter()
            .enumerate()
            .map(|(i, r)| format!("UV{i} u {:.3}..{:.3} v {:.3}..{:.3}", r[0], r[2], r[1], r[3]))
            .collect();
        let fits: Vec<String> = (0..uv_ranges(scene, mesh).len())
            .filter_map(|set| {
                let f = planar_fit(scene, mesh, set)?;
                Some(format!(
                    "UV{set} planar fit u = {:.3e}x {:+.3e}y {:+.3e}z {:+.3} (rms {:.4}), v = {:.3e}x {:+.3e}y {:+.3e}z {:+.3} (rms {:.4})",
                    f[0][0], f[0][1], f[0][2], f[0][3], f[0][4], f[1][0], f[1][1], f[1][2], f[1][3], f[1][4]
                ))
            })
            .collect();
        lines.push(format!("mesh {mesh}: {:?} triangles; {}; {}", tris, uvs.join(", "), fits.join("; ")));
    }
    for path in &materials {
        let Some(info) = library.materials.get(path.as_str()) else {
            lines.push(format!("material {path}: not in the library"));
            continue;
        };
        let flags = match base_flags(defs, space, path) {
            Ok(f) => format!(
                "bAllowFog {:?}, bDisableEdgeDetection {:?}, bDisableDepthTest {:?}",
                f.allow_fog, f.disable_edges, f.disable_depth_test
            ),
            Err(e) => format!("base flags not read ({e})"),
        };
        let chain = library.params.materials.get(path.as_str());
        let scalars: Vec<String> = info.scalars.iter().map(|(n, v)| format!("{n}={v}")).collect();
        let vectors: Vec<String> = chain
            .map(|c| c.vectors.iter().map(|(n, v)| format!("{n}={v:?}")).collect())
            .unwrap_or_default();
        let switches: Vec<String> = chain
            .map(|c| c.switches.iter().map(|(n, v)| format!("{n}={v}")).collect())
            .unwrap_or_default();
        let textures: Vec<String> = scene
            .materials
            .get(path.as_str())
            .map(|m| {
                m.textures
                    .iter()
                    .map(|t| format!("{}={} (depth {})", t.parameter.as_deref().unwrap_or("-"), t.path, t.depth))
                    .collect()
            })
            .unwrap_or_default();
        let mut classes: std::collections::BTreeMap<&str, usize> = Default::default();
        for c in &info.expression_classes {
            *classes.entry(leaf(c)).or_insert(0) += 1;
        }
        lines.push(format!(
            "material {path}: base {:?}, blend {:?}, lighting {:?}, two-sided {:?}; {flags}; outline opt-out {}; \
             sky inputs {} (look {:?}); layer weight {:?}; scalars [{}]; vectors [{}]; switches [{}]; textures [{}]; surviving expressions {:?}",
            info.base,
            info.blend_name,
            info.lighting_model,
            info.two_sided,
            library.outline.is_disabled(path),
            info.sky.is_some(),
            info.sky.as_ref().map(|k| k.look),
            layer_weight(info),
            scalars.join(", "),
            vectors.join(", "),
            switches.join(", "),
            textures.join(", "),
            classes
        ));
    }
    // The Matinee material tracks that drive a sky material (on Sanctuary the day-night cycle's): census only.
    let (tracks, errors) = material_tracks(defs, scene);
    let mut driving = 0;
    for t in &tracks {
        if !t.targets.iter().any(|m| materials.contains(m)) {
            continue;
        }
        driving += 1;
        let (lo, hi) = t.keys.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), k| (a.min(k.value), b.max(k.value)));
        lines.push(format!(
            "material track {}:{} drives {} of [{}]: {} keys over {:?}, values {lo}..{hi}; applied by lane V1-ANIM \
             where its op starts and a slot draws the target (crate::material::animated)",
            t.level,
            t.path,
            t.parameter,
            t.targets.join(", "),
            t.keys.len(),
            t.length
        ));
    }
    lines.push(format!(
        "material tracks: {} read, {driving} drive a sky material, {} refused{}",
        tracks.len(),
        errors.len(),
        errors.first().map_or(String::new(), |e| format!(" (first: {e})"))
    ));
    // The levels' exports of sky-related classes that are not static mesh placements.
    let mut classes: std::collections::BTreeMap<String, usize> = Default::default();
    for level in &scene.levels {
        let pkg = defs.packages().get(level.package);
        for index in 1..=i32::try_from(pkg.exports.len()).unwrap_or(i32::MAX) {
            let Ok(entry) = pkg.object(index) else { continue };
            if entry.class == 0 {
                continue;
            }
            let class = pkg.path_of(entry.class).unwrap_or_default();
            let lower = class.to_lowercase();
            if ["lensflare", "skylight", "heightfog", "fogvolume", "sky", "cloud", "sun", "moon"]
                .iter()
                .any(|k| leaf(&lower).contains(k))
            {
                *classes.entry(class).or_insert(0) += 1;
            }
        }
    }
    let listed: Vec<String> = classes.iter().map(|(c, n)| format!("{c} x{n}")).collect();
    lines.push(format!("level exports of sky-related classes: [{}]", listed.join(", ")));
    lines
}

/// What the sky dome draws beyond the first approximation's inputs ([`crate::material::SkyInputs::look`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SkyLook {
    /// Whether height fog is drawn over the dome: its base's `bAllowFog` (true where the flag did not read, the
    /// earlier behaviour). UE3 documents the flag for translucent materials; that BL2 honours it on an opaque unlit
    /// sky is UNVERIFIED.
    pub fog: bool,
}

impl Default for SkyLook {
    fn default() -> Self {
        SkyLook { fog: true }
    }
}

/// The scalar that gates the aurora layer (`Common_Materials.Sky.Master_ArauraBorealis`, spelling as packaged).
pub const AURORA_ENABLE: &str = "p_EnableAurara";
/// The aurora's base material.
pub const AURORA_MASTER: &str = "Common_Materials.Sky.Master_ArauraBorealis";

/// The weight a sky layer's colour is drawn with: for a chain whose base is [`AURORA_MASTER`] and that names
/// [`AURORA_ENABLE`], that scalar clamped to 0..1 (read by its name: the graph is stripped; UNVERIFIED); else `None`.
pub fn layer_weight(info: &crate::material::MaterialInfo) -> Option<f32> {
    if info.base.as_deref() != Some(AURORA_MASTER) {
        return None;
    }
    info.scalar(AURORA_ENABLE).filter(|v| v.is_finite()).map(|v| v.clamp(0.0, 1.0))
}

/// Lane V2-SKY hook of `MaterialLibrary::read`: each sky dome's [`SkyLook`], from its base's flags.
pub fn apply(defs: &mut DefStore, space: &mut ObjectSpace, library: &mut MaterialLibrary) {
    let paths: Vec<String> =
        library.materials.iter().filter(|(_, i)| i.sky.is_some()).map(|(p, _)| p.clone()).collect();
    for path in paths {
        let fog = base_flags(defs, space, &path).ok().and_then(|f| f.allow_fog).unwrap_or(true);
        if let Some(sky) = library.materials.get_mut(path.as_str()).and_then(|i| i.sky.as_mut()) {
            sky.look.fog = fog;
        }
    }
}

/// One key of a Matinee float track: time and value.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Key {
    pub time: f32,
    pub value: f32,
}

/// A day-night material track (`Engine.InterpTrackFloatMaterialParam`) of a loaded level: the parameter it drives,
/// the materials it targets, its keys, and its Matinee's `InterpLength`.
#[derive(Debug, Clone, PartialEq)]
pub struct MaterialTrack {
    pub level: String,
    pub path: String,
    pub parameter: String,
    pub targets: Vec<String>,
    pub keys: Vec<Key>,
    pub length: Option<f32>,
}

/// The array element types the track walk needs (UE3 class layouts as the packages' tags show them; the walk checks
/// each element against its tags and consumes the export exactly, or the track is refused).
const TRACK_SCHEMA: &str = "Points=StructProperty:InterpCurvePointFloat\nMaterials=StructProperty:MaterialReferenceList\n";

fn entry<'a>(fields: &'a [props::PropEntry], name: &str) -> Option<&'a PropValue> {
    fields.iter().find(|e| e.name == name).map(|e| &e.value)
}

/// Every float material track of `scene`'s levels, with why a track did not read.
pub fn material_tracks(defs: &DefStore, scene: &Scene) -> (Vec<MaterialTrack>, Vec<String>) {
    let mut typer = SchemaTyper::new_empty();
    if let Err(e) = typer.add_text(TRACK_SCHEMA) {
        return (Vec::new(), vec![format!("track schema: {e}")]);
    }
    let (mut tracks, mut errors) = (Vec::new(), Vec::new());
    for level in &scene.levels {
        let pkg = defs.packages().get(level.package);
        for index in 1..=i32::try_from(pkg.exports.len()).unwrap_or(i32::MAX) {
            let Ok(object) = pkg.object(index) else { continue };
            if object.class == 0 || pkg.path_of(object.class).ok().as_deref() != Some("Engine.InterpTrackFloatMaterialParam") {
                continue;
            }
            let path = pkg.path_of(index).unwrap_or_default();
            let tagged = match props::read_tagged(pkg, index, PropertyPrefix::Ordinary.bytes(), &typer) {
                Ok(t) => t,
                Err(e) => {
                    errors.push(format!("{}:{path}: {e}", level.name));
                    continue;
                }
            };
            let mut track = MaterialTrack {
                level: level.name.clone(),
                path,
                parameter: String::new(),
                targets: Vec::new(),
                keys: Vec::new(),
                length: None,
            };
            if let Some(PropValue::Name(n)) = entry(&tagged.entries, "ParamName") {
                track.parameter = n.clone();
            }
            if let Some(PropValue::Array(items)) = entry(&tagged.entries, "Materials") {
                for item in items {
                    if let PropValue::Struct { fields, .. } = item
                        && let Some(PropValue::Object(r)) = entry(fields, "TargetMaterial")
                        && *r != 0
                    {
                        track.targets.push(pkg.path_of(*r).unwrap_or_default());
                    }
                }
            }
            if let Some(PropValue::Struct { fields, .. }) = entry(&tagged.entries, "FloatTrack")
                && let Some(PropValue::Array(points)) = entry(fields, "Points")
            {
                for point in points {
                    if let PropValue::Struct { fields, .. } = point
                        && let (Some(PropValue::Float(t)), Some(PropValue::Float(v))) =
                            (entry(fields, "InVal"), entry(fields, "OutVal"))
                    {
                        track.keys.push(Key { time: *t, value: *v });
                    }
                }
            }
            // The track's outer is its group, whose outer is the Matinee's InterpData.
            let data = pkg.object(object.outer).ok().map(|g| g.outer);
            if let Some(d) = data.filter(|d| *d > 0)
                && let Ok(t) = props::read_tagged(pkg, d, PropertyPrefix::Ordinary.bytes(), &typer)
                && let Some(PropValue::Float(l)) = entry(&t.entries, "InterpLength")
            {
                track.length = Some(*l);
            }
            tracks.push(track);
        }
    }
    (tracks, errors)
}

#[cfg(test)]
mod tests;
