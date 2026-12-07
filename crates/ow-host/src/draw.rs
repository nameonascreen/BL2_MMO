//! Owner: lane H2-DRAW (host track, stage 2). What the renderer draws, built from a [`Scene`] with no GPU: the meshes
//! to upload (LOD 0 vertices and indices), the textures to decode, and the instance batches, one per mesh section,
//! diffuse texture, sidedness and mirroring, each holding the world matrices of its placements.
//!
//! AI-assisted (Claude Code). Decision: `docs/decisions/2026-11/2026-11-16-51-*`.
//!
//! **World transforms** come from the boundary module ([`crate::frame`], lane H3): an attached placement is
//! [`frame::component_to_world`] of its component pose and its actor pose; a collection placement is
//! [`frame::Affine::from_ue3_matrix`] of the tail matrix, scaled by the kept `Scale3D` times scale. A placement whose
//! transform the boundary refuses (a non-finite value) is counted, not drawn. A mirroring transform
//! ([`frame::Affine::mirrors`]) goes to its own batch, drawn with the other front face. Each instance carries its
//! normal matrix too ([`normal_matrix`]): the inverse transpose of the transform's 3x3, so that a non-uniform scale
//! (Sanctuary has many) turns a slanted face's normal correctly.
//!
//! **The diffuse texture** of a material is picked by parameter name with the rule of `tools/prepare_level.py`
//! (`material_parameters`, `CHANNELS` and `ALIASES`, `channel_for_parameter`, `parameter_priority`, and the
//! channel loop of `Scene.material`): the chain's named texture parameters, a child's replacing its parent's of
//! the same name and the base material's sample-parameter expressions giving the defaults; then, among those whose
//! name maps to the diffuse channel, the first one, replaced by a later one that is not a `Common_Textures.Stub`
//! texture where the current one is, or by one of higher priority. A candidate that does not decode is skipped, as
//! the tool's loop skips a texture whose decode raises: the plan keeps each material's candidates in the tool's order
//! ([`DiffuseCandidate`]) and the renderer takes the best one that decodes ([`pick_from`]), which is the tool's pick
//! among the decodable ones (the loop keeps the first of the best-ranked). The tool's inferences for materials with
//! no named diffuse (a sole unnamed `_Dif` sample, cooked texture resources, inspected fallbacks and recipes) are not
//! ported: such a material is drawn untextured, and [`PlanStats`] counts why. Two more differences: an explicit null override in a child does not hide
//! its parent's texture here (the scene records no null entries), and the tool also accepts the
//! `MaterialExpressionTextureSampleParameter2D_<n>` names, which only its unnamed inference uses.
//!
//! **Sidedness** is the base material's `TwoSided`; a material whose chain gives none (or a section with no material)
//! is drawn two-sided, so that nothing is hidden by a guess.
//!
//! **Material slots** (lane H8-MATERIALS). With a [`MaterialLibrary`] ([`DrawPlan::build_with`]), each section's
//! material becomes a [`MaterialSlot`]: its diffuse candidates (named, or the one texture the library's fallback
//! rules found), an unconnected-input constant colour, its blend mode, unlit or lit, its opacity mask clip value, and
//! the sky inputs of the sky dome's material. Without one ([`DrawPlan::build`]) a slot has only the named
//! candidates and draws opaque and lit, as stage 2 did. Blended instances (translucent, additive, modulate) are drawn
//! after the opaque ones in back-to-front order ([`back_to_front`]).
//!
//! **Baked lighting** (lane H9-LIGHTMAPS). With a [`SceneLighting`] ([`DrawPlan::build_lit`]), each vertex carries
//! its mesh's light-map UV set (`LightMapCoordinateIndex`), and each instance whose component has a light map carries
//! what the renderer needs for it ([`InstanceLight`]): a texture light map's atlas rectangle and coefficient scales,
//! or a per-vertex one's scales, and the dominant light's shadow map rectangle. Instances whose textures differ are
//! batched apart ([`LightingSlot`]); a per-vertex light map is a slot of its own, since its samples are per component.
//! A component whose light map cannot be applied (its mesh has no such UV set, or the per-vertex samples do not match
//! the vertex count) is drawn as before and counted.
//!
//! Status: UNVERIFIED as the game's look. This is the B2 benchmark's level of drawing: one diffuse texture, a sun and
//! ambient light, and the baked light maps where read.

use ow_assets::mesh::MeshLod;
use ow_core::DetMap;

use crate::frame::{self, Affine, Mat4, ToEngine, Ue3Matrix};
use crate::lightmap::{COEFFICIENTS, LightMap, SAMPLE_BYTES, SceneLighting};
use crate::material::{Blend, DEFAULT_CLIP, DiffuseSource, MaterialLibrary, SkyInputs};
use crate::scene::{MeshStatus, Pose, Scene, SceneMaterial};

/// A material channel the tool names (`prepare_level.py` `CHANNELS` values).
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Channel {
    Diffuse,
    Normal,
    Specular,
    Emissive,
}

/// `prepare_level.py` `CHANNELS`, then `ALIASES`, by folded parameter name.
const CHANNEL_NAMES: [(&str, Channel); 23] = [
    ("p_diffuse", Channel::Diffuse),
    ("diffuse", Channel::Diffuse),
    ("p_normal", Channel::Normal),
    ("normal", Channel::Normal),
    ("p_specular", Channel::Specular),
    ("specular", Channel::Specular),
    ("p_emissive", Channel::Emissive),
    ("emissive", Channel::Emissive),
    ("p_dif", Channel::Diffuse),
    ("dif", Channel::Diffuse),
    ("ad_diff", Channel::Diffuse),
    ("tex_diff", Channel::Diffuse),
    ("diff_texture", Channel::Diffuse),
    ("p_snowdiffuse", Channel::Diffuse),
    ("diffuse_a", Channel::Diffuse),
    ("diffuse_b", Channel::Diffuse),
    ("diffuse_c", Channel::Diffuse),
    ("p_nrm", Channel::Normal),
    ("nrm", Channel::Normal),
    ("normalmap", Channel::Normal),
    ("tex_spec", Channel::Specular),
    ("emissive_gp", Channel::Emissive),
    ("emissiveopacityinput", Channel::Emissive),
];

/// The channel a texture parameter feeds (`prepare_level.py` `channel_for_parameter`): its name folded, looked up in
/// `CHANNELS`, then `ALIASES`.
pub fn channel_for_parameter(name: &str) -> Option<Channel> {
    let folded = name.to_lowercase();
    CHANNEL_NAMES
        .iter()
        .find(|(n, _)| *n == folded)
        .map(|&(_, c)| c)
}

/// `prepare_level.py` `parameter_priority`: a direct diffuse override over a shared master default.
pub fn parameter_priority(name: &str) -> i32 {
    match name.to_lowercase().as_str() {
        "p_diffuse" | "diffuse" => 100,
        "diffuse_a" | "diffuse_b" | "diffuse_c" | "p_dif" | "dif" | "ad_diff" | "tex_diff" => 90,
        "p_snowdiffuse" => 50,
        _ => 80,
    }
}

/// A placeholder texture the tool never prefers over a real one (`prepare_level.py`, `'common_textures.stub.'`).
// Lane V1-MASTERS hook: pub(crate), for the permutation gate's census.
pub(crate) fn is_stub(texture: &str) -> bool {
    texture.to_lowercase().contains("common_textures.stub.")
}

/// A texture a material names under a diffuse parameter, with what the tool ranks it by.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DiffuseCandidate {
    /// The texture's object path (a key of [`Scene::textures`]).
    pub path: String,
    /// [`parameter_priority`] of its parameter.
    pub priority: i32,
    /// A `Common_Textures.Stub` texture.
    pub stub: bool,
}

/// The diffuse candidates of `material` in the tool's order (module documentation): its named texture parameters as
/// the tool's dict holds them, the deepest parent first and a nearer level replacing a name in place, then those
/// whose name maps to the diffuse channel.
pub fn diffuse_candidates(material: &SceneMaterial) -> Vec<DiffuseCandidate> {
    channel_candidates(material, Channel::Diffuse)
}

/// Lane V1-NORMAL hook: [`diffuse_candidates`] for any channel (the tool's channel loop is the same for each).
pub fn channel_candidates(material: &SceneMaterial, channel: Channel) -> Vec<DiffuseCandidate> {
    let mut entries: Vec<_> = material
        .textures
        .iter()
        .filter(|t| t.parameter.is_some())
        .collect();
    entries.sort_by_key(|t| std::cmp::Reverse(t.depth));
    let mut parameters: Vec<(String, &str)> = Vec::new();
    for t in entries {
        let Some(name) = t.parameter.as_deref() else {
            continue;
        };
        if channel_for_parameter(name).is_none() {
            continue;
        }
        let folded = name.to_lowercase();
        match parameters.iter_mut().find(|(n, _)| *n == folded) {
            Some(slot) => slot.1 = t.path.as_str(),
            None => parameters.push((folded, t.path.as_str())),
        }
    }
    parameters
        .into_iter()
        .filter(|(name, _)| channel_for_parameter(name) == Some(channel))
        .map(|(name, texture)| DiffuseCandidate {
            path: texture.to_string(),
            priority: parameter_priority(&name),
            stub: is_stub(texture),
        })
        .collect()
}

/// The tool's channel loop over `candidates`, skipping those `usable` refuses (a texture that does not decode): the
/// first candidate, replaced by a later one that is not a stub where the current one is, or by one of the same
/// stubness and higher priority.
pub fn pick_from<'a>(
    candidates: &'a [DiffuseCandidate],
    usable: &dyn Fn(&str) -> bool,
) -> Option<&'a DiffuseCandidate> {
    let mut picked: Option<&DiffuseCandidate> = None;
    for c in candidates.iter().filter(|c| usable(&c.path)) {
        let replace = match picked {
            None => true,
            Some(current) => {
                (current.stub && !c.stub)
                    || (current.stub == c.stub && c.priority > current.priority)
            }
        };
        if replace {
            picked = Some(c);
        }
    }
    picked
}

/// The diffuse texture of `material` by the tool's parameter rule, every candidate taken as decodable, or `None`.
pub fn pick_diffuse(material: &SceneMaterial) -> Option<String> {
    pick_from(&diffuse_candidates(material), &|_| true).map(|c| c.path.clone())
}

/// One vertex as the renderer uploads it: position in uu, the packed normal unpacked, the first UV set, and the
/// light-map UV set (the first set too when the mesh is built without one).
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub lightmap_uv: [f32; 2],
}

/// Bytes per uploaded vertex: 10 floats.
pub const VERTEX_BYTES: usize = 40;

/// A section's index range in its mesh's index buffer.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SectionRange {
    pub first_index: u32,
    pub index_count: u32,
}

/// A mesh's LOD 0 as the renderer uploads it.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq)]
pub struct MeshData {
    /// The mesh's object path (a key of [`Scene::meshes`]).
    pub path: String,
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    /// By section slot.
    pub sections: Vec<SectionRange>,
    /// Every vertex has the light-map UV set asked for ([`MeshData::from_lod_with`]).
    pub lightmap_uvs: bool,
    /// Lane V2-CULL hook: the LOD of the decoded mesh it was read from (0 for LOD 0 and for non-static meshes).
    pub lod: usize,
}

impl MeshData {
    /// LOD 0 of a decoded mesh. `None` for an LOD with no vertex, an index past the vertices, or a section's range
    /// past the index buffer (`ow-assets` checks these already; this keeps the renderer from trusting it blindly).
    pub fn from_lod(path: &str, lod: &MeshLod) -> Option<MeshData> {
        Self::from_lod_with(path, lod, 0)
    }

    /// [`MeshData::from_lod`] with UV set `lightmap_set` as the light-map UVs (the first set where a vertex lacks it,
    /// and then [`MeshData::lightmap_uvs`] is false).
    pub fn from_lod_with(path: &str, lod: &MeshLod, lightmap_set: usize) -> Option<MeshData> {
        if lod.vertices.is_empty()
            || lod
                .indices
                .iter()
                .any(|&i| i as usize >= lod.vertices.len())
        {
            return None;
        }
        let vertices = lod
            .vertices
            .iter()
            .map(|v| {
                let uv = v.uvs.first().copied().unwrap_or([0.0, 0.0]);
                Vertex {
                    position: v.position,
                    normal: v.normal,
                    uv,
                    lightmap_uv: v.uvs.get(lightmap_set).copied().unwrap_or(uv),
                }
            })
            .collect();
        let lightmap_uvs = lod.vertices.iter().all(|v| v.uvs.len() > lightmap_set);
        let mut sections = Vec::with_capacity(lod.sections.len());
        for s in &lod.sections {
            let count = s.face_count.checked_mul(3)?;
            let end = s.first_index.checked_add(count)?;
            if end as usize > lod.indices.len() {
                return None;
            }
            sections.push(SectionRange {
                first_index: s.first_index,
                index_count: count,
            });
        }
        Some(MeshData {
            path: path.to_string(),
            vertices,
            indices: lod.indices.clone(),
            sections,
            lightmap_uvs,
            lod: 0,
        })
    }

    /// The vertices as the vertex buffer holds them: position, normal, UV, light-map UV, little-endian `f32`s.
    pub fn vertex_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.vertices.len() * VERTEX_BYTES);
        for v in &self.vertices {
            for f in v
                .position
                .iter()
                .chain(&v.normal)
                .chain(&v.uv)
                .chain(&v.lightmap_uv)
            {
                out.extend_from_slice(&f.to_le_bytes());
            }
        }
        out
    }

    /// The indices as the index buffer holds them: little-endian `u32`s.
    pub fn index_bytes(&self) -> Vec<u8> {
        self.indices.iter().flat_map(|i| i.to_le_bytes()).collect()
    }
}

/// What one instanced draw shares.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BatchKey {
    /// Index into [`DrawPlan::meshes`].
    pub mesh: u32,
    /// The section slot.
    pub section: u32,
    /// Index into [`DrawPlan::slots`] (the section's material); `None` draws untextured, opaque and lit.
    pub material: Option<u32>,
    /// Index into [`DrawPlan::lightings`]; `None` for instances with no light map or shadow map applied.
    pub lighting: Option<u32>,
    pub two_sided: bool,
    /// Drawn with the other front face ([`Affine::mirrors`]).
    pub mirrored: bool,
}

/// The normal matrix of a transform, for column vectors: the inverse transpose of its 3x3, in the engine's
/// column-major order, as three columns. With the transform's rows (the engine matrix's columns) `a`, `b`, `c`, the
/// inverse transpose is `[b x c, c x a, a x b] / det`; dividing by the determinant's sign only keeps the direction
/// (the shader normalises), and a flattened transform (determinant 0) keeps its cross products. Computed in `f64` and
/// rounded to `f32` once.
pub fn normal_matrix(affine: &Affine) -> [[f32; 3]; 3] {
    let cross = |u: [f64; 3], v: [f64; 3]| {
        [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ]
    };
    let [a, b, c] = affine.rows;
    let sign = if affine.determinant() < 0.0 {
        -1.0
    } else {
        1.0
    };
    [cross(b, c), cross(c, a), cross(a, b)].map(|col| col.map(|v| (v * sign) as f32))
}

/// How an instance's light map is applied ([`InstanceLight::mode`]).
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LightMode {
    /// No light map: the scene's sky term.
    #[default]
    None,
    /// The batch's per-vertex samples.
    Vertex,
    /// The batch's atlas textures.
    Texture,
}

/// How an instance's shadow map is read ([`InstanceLight::shadow`]).
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ShadowMode {
    /// None: the sun is unshadowed.
    #[default]
    None,
    /// The texel is the light's visibility.
    Factor,
    /// The texel is a distance field, thresholded at one half (UNVERIFIED reading).
    DistanceField,
}

/// An instance's baked lighting (module documentation).
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct InstanceLight {
    pub mode: LightMode,
    /// The light map's atlas rectangle: UV scale then bias.
    pub lightmap_rect: [f32; 4],
    /// The scales of coefficients 0 and 1.
    pub scales: [[f32; 3]; 2],
    pub shadow: ShadowMode,
    /// The shadow map's atlas rectangle: UV scale then bias.
    pub shadow_rect: [f32; 4],
}

/// One drawn placement of a batch: its world matrix and its normal matrix ([`normal_matrix`]), and its baked
/// lighting.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Instance {
    pub world: Mat4,
    pub normal: [[f32; 3]; 3],
    pub light: InstanceLight,
    /// Lane V2-FOLIAGE hook: the mesh-local Z range a wind material sways over, and a spare float (the normal
    /// columns' padding in the instance buffer; zeros: no sway). `crate::foliage`.
    pub wind: [f32; 3],
}

impl Instance {
    pub fn new(affine: &Affine) -> Instance {
        Instance {
            world: affine.to_engine(),
            normal: normal_matrix(affine),
            light: InstanceLight::default(),
            wind: [0.0; 3],
        }
    }
}

/// What identifies a texture lighting slot: its coefficient 0 and 1 atlases and its shadow atlas.
type LightingKey = (Option<String>, Option<String>, Option<String>);

/// The lighting textures or samples a batch binds: coefficient 0 and 1 atlases (keys of
/// [`SceneLighting::textures`]), the shadow atlas, or a per-vertex light map's samples.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LightingSlot {
    pub textures: [Option<String>; 2],
    pub shadow: Option<String>,
    /// One sample per LOD 0 vertex of the batch's mesh.
    pub samples: Option<Vec<[u8; SAMPLE_BYTES]>>,
    /// Lane V1-VCOLOR hook: the component's override colours, one per LOD 0 vertex ([`vertex_colour`]).
    pub colours: Option<Vec<[u8; 4]>>,
}

/// One instanced draw: a mesh section and its placements, in placement order.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq)]
pub struct Batch {
    pub key: BatchKey,
    pub instances: Vec<Instance>,
}

/// What [`DrawPlan::build`] counted.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PlanStats {
    /// Terrain actors drawn as one untextured mesh each (BL2_MMO fork, [`terrain_mesh`]).
    pub terrain_meshes: usize,
    /// Root BSP models drawn as one untextured mesh each (BL2_MMO fork, [`bsp_mesh`]).
    pub bsp_meshes: usize,
    pub placements: usize,
    /// Hidden by their serialized flags.
    pub hidden: usize,
    /// Not hidden, but their mesh did not decode.
    pub no_mesh: usize,
    /// Not hidden, but the boundary refused their transform.
    pub bad_transform: usize,
    /// Drawn.
    pub drawn: usize,
    /// Drawn with a mirroring transform.
    pub mirrored: usize,
    /// Section instances over all batches.
    pub instances: usize,
    /// Sections with no triangles, skipped.
    pub empty_sections: usize,
    /// Section instances drawn untextured because the section has no material (no override, no section material).
    pub untextured_no_material: usize,
    /// Untextured because the section's material is not in [`Scene::materials`].
    pub untextured_unknown_material: usize,
    /// Untextured because the material has no diffuse: by parameter, and (with a library) by the fallback rules, as
    /// a constant colour or as the sky.
    pub untextured_no_diffuse: usize,
    /// Textured by a fallback rule of the library (unnamed sample, cooked `_Dif`, sole cooked texture).
    pub fallback_textured: usize,
    /// Drawn with an unconnected input's constant colour.
    pub constant_coloured: usize,
    /// Section instances by blend mode (the sky dome counted under `sky_instances` instead).
    pub by_blend: [usize; 5],
    /// Section instances of the sky dome's material.
    pub sky_instances: usize,
    /// Section instances of a blended material (translucent, additive or modulate) with neither a diffuse nor a
    /// constant, not batched: what they blend is the stripped graph's, and drawn with grey a translucent one covered
    /// Sanctuary's water decals in white, an additive one would lay a grey veil and a modulate one darken by about
    /// half. Counted under `untextured_no_diffuse` and `by_blend` too.
    pub blended_skipped: usize,
    /// Drawn placements lit by a texture light map, by a per-vertex one, and with a shadow map (lane H9).
    pub lit_texture: usize,
    pub lit_vertex: usize,
    pub shadowed: usize,
    /// Drawn placements whose light map was not applied: the mesh lacks the light-map UV set (or its set was not
    /// read: `LightingCensus::uv_set_unread`), or the per-vertex samples do not match the mesh's vertex count.
    pub lightmap_no_uvs: usize,
    pub lightmap_vertex_mismatch: usize,
    /// Texture light maps with a third coefficient texture, which the renderer does not bind (none on Sanctuary).
    pub third_coefficient: usize,
    /// Drawn placements whose shadow map was not applied because the mesh lacks the light-map UV set (review r1 of
    /// PR #365).
    pub shadow_no_uvs: usize,
    /// Lane V2-BSPLIGHT hook: what BSP sections were drawn with (`crate::bsp_light`).
    pub bsp_light: crate::bsp_light::BspDrawStats,
    /// Lane V1-MASTERS hook: slots whose normal map the drawn permutation does not sample (`crate::material::masters`).
    /// (dropped, of which not stubs).
    pub masters_normal_gated: (usize, usize),
}

impl PlanStats {
    /// The section instances of `blend`.
    pub fn blend_count(&self, blend: Blend) -> usize {
        self.by_blend[blend_index(blend)]
    }
}

/// The place of `blend` in [`PlanStats::by_blend`].
fn blend_index(blend: Blend) -> usize {
    match blend {
        Blend::Opaque => 0,
        Blend::Masked => 1,
        Blend::Translucent => 2,
        Blend::Additive => 3,
        Blend::Modulate => 4,
    }
}

/// How a section's material is drawn (module documentation).
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq)]
pub struct MaterialSlot {
    /// The material's object path.
    pub path: String,
    /// The diffuse candidates in the tool's order; empty draws untextured.
    pub diffuse: Vec<DiffuseCandidate>,
    /// An unconnected input's constant, drawn instead of a texture.
    pub constant: Option<[f32; 3]>,
    pub blend: Blend,
    pub unlit: bool,
    /// The opacity mask clip value of a masked material.
    pub clip: f32,
    /// The sky dome's inputs: drawn first, unlit, behind everything.
    pub sky: Option<SkyInputs>,
    /// Lane V1-PARAMS hook: the diffuse colour multiplier its parameters give (`crate::material::params`).
    pub tint: [f32; 3],
    /// Lane V1-SPEC hook: the specular texture, colour and power (`crate::material::specular`).
    pub specular: crate::material::specular::SlotSpecular,
    /// Lane V1-TRANSLUCENT hook: what a blended slot shows and its opacity (`crate::render::translucent`).
    pub translucent: crate::render::translucent::SlotTranslucent,
    /// Lane V1-MASTERS hook: the per-master rule and the diffuse's coordinate scale (`crate::material::masters`).
    pub master: crate::material::masters::SlotMaster,
}

impl MaterialSlot {
    /// Lane V2-PAWNS hook: [`MaterialSlot::new`] for a skeletal mesh's material, so pawns pick their diffuse by the
    /// static meshes' rule.
    pub fn of(path: &str, material: &SceneMaterial, library: Option<&MaterialLibrary>) -> MaterialSlot {
        MaterialSlot::new(path, material, library)
    }

    /// The slot of `material` at `path`, read with `library` when given.
    fn new(
        path: &str,
        material: &SceneMaterial,
        library: Option<&MaterialLibrary>,
    ) -> MaterialSlot {
        let named = diffuse_candidates(material);
        let info = library.and_then(|l| l.materials.get(path));
        let mut slot = MaterialSlot {
            path: path.to_string(),
            diffuse: named,
            constant: None,
            blend: Blend::Opaque,
            unlit: false,
            clip: DEFAULT_CLIP,
            sky: None,
            tint: crate::material::params::NO_TINT,
            specular: Default::default(), // Lane V1-SPEC hook
            translucent: Default::default(),
            master: Default::default(), // Lane V1-MASTERS hook
        };
        if let Some(info) = info {
            slot.blend = info.blend;
            slot.unlit = info.unlit();
            slot.clip = info.opacity_mask_clip;
            slot.sky = info.sky.clone();
            // Lane V1-PARAMS hook.
            slot.tint = library.map_or(crate::material::params::NO_TINT, |l| l.params.tint(path));
            // Lane V2-SKY hook: a sky layer's enable scalar weighs its colour (crate::sky::layer_weight).
            if let Some(w) = crate::sky::layer_weight(info) {
                slot.tint = slot.tint.map(|c| c * w);
            }
            // Lane V1-SPEC hook.
            slot.specular = crate::material::specular::SlotSpecular::of(path, library);
            if slot.diffuse.is_empty() {
                if let Some(t) = info.diffuse.texture() {
                    slot.diffuse.push(DiffuseCandidate {
                        path: t.to_string(),
                        priority: 0,
                        stub: is_stub(t),
                    });
                } else if let DiffuseSource::Constant(c) = info.diffuse {
                    slot.constant = Some(c);
                }
            }
            // Lane V1-TRANSLUCENT hook: a blended slot with no diffuse takes its source's texture.
            let translucent = crate::render::translucent::SlotTranslucent::of(path, library);
            translucent.apply(&mut slot);
            slot.translucent = translucent;
            // Lane V1-MASTERS hook: the rule table, once the diffuse candidates are final.
            if let Some(l) = library {
                let best = pick_from(&slot.diffuse, &|_| true).map(|c| c.path.clone());
                slot.master = crate::material::masters::SlotMaster::of(path, material, l, best.as_deref());
            }
        }
        slot
    }
}

/// The order blended instances are drawn in: farthest from `eye` first (by each instance's origin), ties in
/// `(batch, instance)` order. `items` are `(batch, instance, origin)`; the result keeps `(batch, instance)`.
pub fn back_to_front(items: &[(usize, u32, [f32; 3])], eye: [f32; 3]) -> Vec<(usize, u32)> {
    let mut keyed: Vec<(f64, usize, u32)> = items
        .iter()
        .map(|&(b, i, o)| {
            let d = [0, 1, 2].map(|k| f64::from(o[k]) - f64::from(eye[k]));
            (d[0] * d[0] + d[1] * d[1] + d[2] * d[2], b, i)
        })
        .collect();
    keyed.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
    keyed.into_iter().map(|(_, b, i)| (b, i)).collect()
}

/// Everything the renderer needs from a scene.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq)]
pub struct DrawPlan {
    pub meshes: Vec<MeshData>,
    /// The materials the batches use, first-use order.
    pub slots: Vec<MaterialSlot>,
    /// The lighting the batches bind, first-use order.
    pub lightings: Vec<LightingSlot>,
    /// Sorted by [`BatchKey`].
    pub batches: Vec<Batch>,
    pub stats: PlanStats,
    /// Lane V5-OUTLINE hook: the library's outline inputs (`crate::post::outline`); not read without a library.
    pub outline: crate::post::outline::OutlineInputs,
    /// Lane V5-CHAIN hook: the library's post-process inputs (`crate::post::chain`); not read without a library.
    pub post: crate::post::chain::PostInputs,
    /// Lane V2-TERRAINLAYERS hook: each terrain mesh's layer blend (`crate::terrain::layers`).
    pub terrain_layers: crate::terrain::layers::PlanLayers,
    /// Lane V1-NORMAL hook: each mesh's tangents and each slot's normal map (`crate::material::normal`).
    pub normals: crate::material::normal::PlanNormals,
    /// Lane V1-EMISSIVE hook: each slot's emissive source (`crate::material::emissive`).
    pub emissive: crate::material::emissive::PlanEmissive,
    /// Lane V1-ANIM hook: each slot's animated parameters and the uniform fields they write.
    pub animated: crate::material::animated::PlanAnimated,
    /// Lane V2-MOVERS hook: the start visibility's counts and the movers kept for animation ([`movers`]).
    pub movers: movers::PlanMovers,
    /// Lane V2-FOLIAGE hook: foliage cull entries, wind by slot and counts (`crate::foliage`).
    pub foliage: crate::foliage::PlanFoliage,
    /// Lane V1-VCOLOR hook: each mesh's colours and each slot's vertex paint ([`vertex_colour`]).
    pub vertex_colour: vertex_colour::PlanColours,
    /// Lane V2-CULL hook: draw distances, LOD meshes and the groups the renderer culls and switches ([`cull`]).
    pub cull: cull::PlanCull,
}

/// A terrain's height field as one mesh in its actor's local space (BL2_MMO fork): one vertex per sample at
/// [`ow_assets::terrain::Heightfield::local`], its normal from the neighbouring samples (central differences, one-sided
/// at the edges, as `tools/prepare_terrain.py` writes them), the sample's grid position as both UV sets; two triangles
/// per cell that exists, split along the cell's diagonal and wound to face +Z (`prepare_terrain.py` `cell_faces`).
/// `None` for a field with no cell or more vertices than an index can name.
pub fn terrain_mesh(path: &str, field: &ow_assets::terrain::Heightfield) -> Option<MeshData> {
    terrain_mesh_scaled(path, field, [1.0, 1.0])
}

/// [`terrain_mesh`] with the UVs of sample `(x, y)` at `(x * scale[0], y * scale[1])` (a terrain material's mapping
/// scale; `tools/prepare_terrain.py` writes the same UVs, with its OBJ's flipped V).
pub fn terrain_mesh_scaled(path: &str, field: &ow_assets::terrain::Heightfield, scale: [f64; 2]) -> Option<MeshData> {
    let (w, h) = (field.width, field.height);
    if w < 2 || h < 2 || w.checked_mul(h)? > u32::MAX as usize {
        return None;
    }
    let raw = |x: usize, y: usize| f64::from(field.heights[y * w + x]);
    let mut vertices = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let (xl, xr) = (x.saturating_sub(1), (x + 1).min(w - 1));
            let (yl, yr) = (y.saturating_sub(1), (y + 1).min(h - 1));
            let dx = (raw(xr, y) - raw(xl, y)) / (128.0 * (xr - xl) as f64);
            let dy = (raw(x, yr) - raw(x, yl)) / (128.0 * (yr - yl) as f64);
            let len = (dx * dx + dy * dy + 1.0).sqrt();
            let p = field.local(x, y);
            let uv = [(x as f64 * scale[0]) as f32, (y as f64 * scale[1]) as f32];
            vertices.push(Vertex {
                position: [p[0] as f32, p[1] as f32, p[2] as f32],
                normal: [(-dx / len) as f32, (-dy / len) as f32, (1.0 / len) as f32],
                uv,
                lightmap_uv: uv,
            });
        }
    }
    let mut indices = Vec::new();
    for c in field.cells() {
        let a = (c.y * w + c.x) as u32;
        let (b, cc, d) = (a + 1, a + w as u32, a + w as u32 + 1);
        if c.flipped {
            indices.extend_from_slice(&[a, cc, b, b, cc, d]);
        } else {
            indices.extend_from_slice(&[a, cc, d, a, d, b]);
        }
    }
    if indices.is_empty() {
        return None;
    }
    let count = u32::try_from(indices.len()).ok()?;
    Some(MeshData {
        path: format!("{path} (terrain)"),
        vertices,
        indices,
        sections: vec![SectionRange { first_index: 0, index_count: count }],
        lightmap_uvs: false,
        lod: 0, // Lane V2-CULL hook
    })
}

/// The texel scale of BSP texture coordinates (`tools/prepare_bsp.py` policy `bsp_surface_axes_v1`).
pub const BSP_TEXEL_SCALE: f64 = 128.0;

/// A root BSP model as one mesh in world space (BL2_MMO fork): each polygon's points as vertices with the plane's normal
/// and UVs `((P - Base) . TextureU, (P - Base) . TextureV) / 128` (docs/verification/BSP_TEXTURE_AXES.md), its fan
/// triangles reversed to the host's index convention (as `tools/bsp_decode.py` reverses them for its OBJ). One section
/// per distinct material path (`BspModel::material_paths`, `None` for a polygon without one), in first-use order; the
/// second value is each section's material path. `None` for a model with no triangle or too many vertices.
pub fn bsp_mesh(path: &str, model: &ow_assets::bsp::BspModel) -> Option<(MeshData, Vec<Option<String>>)> {
    // Lane V2-BSPLIGHT hook: built by crate::bsp_light::mesh, which also groups by element when lit.
    let (mesh, keys) = crate::bsp_light::mesh(path, model, None)?;
    Some((mesh, keys.into_iter().map(|(m, _)| m).collect()))
}

/// The world transform of a placement pose (module documentation), or `None` where the boundary refuses it.
pub fn world_affine(pose: &Pose) -> Option<Affine> {
    match *pose {
        Pose::Attached { actor, component } => {
            let c = frame::Placement::new(
                component.translation,
                component.rotation,
                component.scale,
                component.scale3d,
            );
            let a = frame::Placement::new(
                actor.location,
                actor.rotation,
                actor.draw_scale,
                actor.draw_scale3d,
            );
            frame::component_to_world(&c, &a)
        }
        Pose::Collection {
            matrix,
            scale3d,
            scale,
            ..
        } => {
            let plane = |i: usize| [matrix[i], matrix[i + 1], matrix[i + 2], matrix[i + 3]];
            let m = Ue3Matrix {
                x_plane: plane(0),
                y_plane: plane(4),
                z_plane: plane(8),
                w_plane: plane(12),
            };
            // The boundary multiplies each row by an f32 scale; the product of Scale3D and scale is kept in f64 here,
            // as the tool keeps it, and applied to the unscaled rows.
            let mut affine = Affine::from_ue3_matrix(&m, [1.0, 1.0, 1.0])?;
            for (row, s) in affine.rows.iter_mut().zip(scale3d) {
                let k = f64::from(s) * f64::from(scale);
                for cell in row.iter_mut() {
                    *cell *= k;
                }
            }
            affine.is_finite().then_some(affine)
        }
    }
}

impl DrawPlan {
    /// The plan for every placement of `scene` that is not hidden, its materials by named diffuse only (stage 2).
    pub fn build(scene: &Scene) -> DrawPlan {
        Self::build_with(scene, None)
    }

    /// The plan with each material read through `library` when given (module documentation).
    pub fn build_with(scene: &Scene, library: Option<&MaterialLibrary>) -> DrawPlan {
        Self::build_lit(scene, library, None)
    }

    /// [`DrawPlan::build_with`], with the baked lighting of `lighting` when given (module documentation).
    pub fn build_lit(
        scene: &Scene,
        library: Option<&MaterialLibrary>,
        lighting: Option<&SceneLighting>,
    ) -> DrawPlan {
        Self::build_visible(scene, library, lighting, None)
    }

    /// Lane V2-MOVERS hook: [`DrawPlan::build_lit`] with the start visibility and the movers of `visibility`
    /// ([`movers`]); `None` keeps the serialized flags alone.
    pub fn build_visible(
        scene: &Scene,
        library: Option<&MaterialLibrary>,
        lighting: Option<&SceneLighting>,
        visibility: Option<&movers::Visibility>,
    ) -> DrawPlan {
        let mut plan_movers = movers::PlanMovers::default();
        if let Some(v) = visibility {
            plan_movers.lines = v.start.lines.clone();
            // Lane V2-STREAMING hook: the dynamic levels hidden at start, for the mover animator.
            plan_movers.levels.streaming = v.start.streaming.clone();
            for level in v.start.streaming.levels.iter().filter(|l| v.streams(l.scene) && !l.start.shown()) {
                plan_movers.levels.hidden_at_start.insert(level.name.to_ascii_lowercase());
            }
        }
        let mut stats = PlanStats::default();
        let mut lightings: Vec<LightingSlot> = Vec::new();
        let mut lighting_ids: DetMap<LightingKey, u32> = DetMap::new();
        let mut meshes: Vec<MeshData> = Vec::new();
        let mut mesh_ids: DetMap<String, Option<u32>> = DetMap::new();
        let mut slots: Vec<MaterialSlot> = Vec::new();
        let mut slot_ids: DetMap<String, u32> = DetMap::new();
        let mut batches: DetMap<BatchKey, Vec<Instance>> = DetMap::new();
        // Lane V2-FOLIAGE hook: the library's foliage inputs, and what the plan counts of them.
        let foliage_inputs = library.map(|l| &l.foliage);
        let mut foliage = crate::foliage::PlanFoliage::default();
        let mut colour_stats = vertex_colour::ColourStats::default(); // Lane V1-VCOLOR hook
        // Lane V2-CULL hook: the library's distance inputs, and the plan's LOD meshes and groups.
        let cull_inputs = library.map(|l| &l.cull);
        let mut cull = cull::PlanCull::default();
        for (key, p) in scene.placements.iter() {
            stats.placements += 1;
            let is_foliage = foliage.read(foliage_inputs, scene, p); // Lane V2-FOLIAGE hook
            // Lane V2-MOVERS hook: the start visibility (serialized flags, level visibility, Toggle Hidden at load); a
            // mover hidden at start is uploaded as a zero matrix in play, for the world to show.
            let start_hidden = match movers::start_state(visibility, key, p) {
                movers::StartState::Drawn => false,
                movers::StartState::Hidden(why) => {
                    plan_movers.count_hidden(why);
                    stats.hidden += 1;
                    foliage.stats.hidden += usize::from(is_foliage); // Lane V2-FOLIAGE hook
                    continue;
                }
                movers::StartState::HiddenMover(why) => {
                    plan_movers.count_hidden(why);
                    stats.hidden += 1;
                    foliage.stats.hidden += usize::from(is_foliage); // Lane V2-FOLIAGE hook
                    true
                }
            };
            let mesh_id = match mesh_ids.get(&p.mesh) {
                Some(id) => *id,
                None => {
                    let id = match scene.meshes.get(p.mesh.as_str()).map(|m| &m.status) {
                        Some(MeshStatus::Decoded(asset)) => asset
                            .lods
                            .first()
                            .and_then(|lod| {
                                // A mesh whose light-map UV set was not read has none to apply.
                                let set = lighting.map(|l| l.uv_sets.get(p.mesh.as_str()).copied());
                                let mut data = MeshData::from_lod_with(
                                    &p.mesh,
                                    lod,
                                    set.flatten().unwrap_or(0),
                                )?;
                                if set == Some(None) {
                                    data.lightmap_uvs = false;
                                }
                                Some(data)
                            })
                            .map(|data| {
                                meshes.push(data);
                                u32::try_from(meshes.len() - 1).unwrap_or(u32::MAX)
                            }),
                        _ => None,
                    };
                    mesh_ids.insert(p.mesh.clone(), id);
                    id
                }
            };
            let Some(mesh_id) = mesh_id else {
                stats.no_mesh += 1;
                foliage.stats.no_mesh += usize::from(is_foliage); // Lane V2-FOLIAGE hook
                continue;
            };
            let Some(affine) = world_affine(&p.pose) else {
                stats.bad_transform += 1;
                foliage.stats.bad_transform += usize::from(is_foliage); // Lane V2-FOLIAGE hook
                continue;
            };
            // Lane V2-CULL hook: the mesh's LODs past 0, converted once (with LOD 0's light-map UV set).
            let lod_set = lighting.map_or(Some(0), |l| l.uv_sets.get(p.mesh.as_str()).copied());
            let lod_ids = cull.lod_meshes(scene, &p.mesh, lod_set, &mut meshes);
            let mut lod0: Vec<cull::Lod0Slot> = Vec::new();
            stats.drawn += usize::from(!start_hidden);
            let mirrored = affine.mirrors();
            stats.mirrored += usize::from(mirrored);
            let mut instance = Instance::new(&affine);
            // Lane V2-MOVERS hook: the mover entry this placement's instances are recorded under.
            let mover = plan_movers.begin(visibility, scene, key, p, start_hidden, mirrored);
            // Lane V2-STREAMING hook: a dynamic level's non-mover placement is recorded with its drawn matrix.
            let streamed = mover.is_none() && visibility.is_some_and(|v| v.streams(key.level));
            let drawn_world = instance.world;
            if start_hidden {
                instance.world = movers::zero_instance().world;
            }
            let mesh = &meshes[mesh_id as usize];
            // Lane V2-FOLIAGE hook: the wind's height range and the cull distance of a drawn foliage placement (a
            // mover hidden at start is the world's to show, so it is counted as a mover and never culled).
            let as_mover = start_hidden || movers::is_mover(p);
            let placed = foliage.placement(foliage_inputs, scene, key, p, is_foliage, as_mover, mesh, &affine, &mut instance);
            if start_hidden && is_foliage {
                foliage.stats.drawn -= 1; // counted under hidden above
            }
            let lighting_id = match lighting.and_then(|l| l.components.get(key)) {
                Some(light) => {
                    let mut slot = LightingSlot::default();
                    match &light.light_map {
                        Some(LightMap::Texture {
                            textures,
                            scales,
                            uv_scale,
                            uv_bias,
                        }) if mesh.lightmap_uvs => {
                            slot.textures = [textures[0].clone(), textures[1].clone()];
                            stats.third_coefficient +=
                                usize::from(textures[COEFFICIENTS - 1].is_some());
                            instance.light.mode = LightMode::Texture;
                            instance.light.lightmap_rect =
                                [uv_scale[0], uv_scale[1], uv_bias[0], uv_bias[1]];
                            instance.light.scales = [scales[0], scales[1]];
                            stats.lit_texture += 1;
                        }
                        Some(LightMap::Vertex { samples, scales })
                            if samples.len() == mesh.vertices.len() =>
                        {
                            slot.samples = Some(samples.clone());
                            instance.light.mode = LightMode::Vertex;
                            instance.light.scales = [scales[0], scales[1]];
                            stats.lit_vertex += 1;
                        }
                        Some(LightMap::Texture { .. }) => stats.lightmap_no_uvs += 1,
                        Some(LightMap::Vertex { .. }) => stats.lightmap_vertex_mismatch += 1,
                        None => {}
                    }
                    if let Some(shadow) = light.shadow.as_ref().filter(|_| mesh.lightmap_uvs) {
                        slot.shadow = Some(shadow.texture.clone());
                        instance.light.shadow = if shadow.shadow_factor {
                            ShadowMode::Factor
                        } else {
                            ShadowMode::DistanceField
                        };
                        instance.light.shadow_rect = [
                            shadow.uv_scale[0],
                            shadow.uv_scale[1],
                            shadow.uv_bias[0],
                            shadow.uv_bias[1],
                        ];
                        stats.shadowed += 1;
                    } else if light.shadow.is_some() {
                        stats.shadow_no_uvs += 1;
                    }
                    // Lane V1-VCOLOR hook: override colours, used where they match the mesh's vertex count.
                    match &light.override_colours {
                        Some(c) if c.len() == mesh.vertices.len() => {
                            slot.colours = Some(c.clone());
                            colour_stats.overrides_used += 1;
                        }
                        Some(_) => colour_stats.overrides_mismatched += 1,
                        None => {}
                    }
                    if slot == LightingSlot::default() {
                        None
                    } else if slot.samples.is_some() || slot.colours.is_some() {
                        // Per-vertex samples (lane V1-VCOLOR: and override colours) belong to this component alone.
                        lightings.push(slot);
                        Some(u32::try_from(lightings.len() - 1).unwrap_or(u32::MAX))
                    } else {
                        let id = (
                            slot.textures[0].clone(),
                            slot.textures[1].clone(),
                            slot.shadow.clone(),
                        );
                        Some(*lighting_ids.entry(id).or_insert_with(|| {
                            lightings.push(slot);
                            u32::try_from(lightings.len() - 1).unwrap_or(u32::MAX)
                        }))
                    }
                }
                None => None,
            };
            let effective = scene.effective_materials(p);
            for (slot, range) in mesh.sections.iter().enumerate() {
                if range.index_count == 0 {
                    stats.empty_sections += 1;
                    continue;
                }
                let path = effective.get(slot).and_then(|m| m.as_deref());
                let material = path.and_then(|m| scene.materials.get(m).map(|sm| (m, sm)));
                let index = material.map(|(m, sm)| {
                    *slot_ids.entry(m.to_string()).or_insert_with(|| {
                        slots.push(MaterialSlot::new(m, sm, library));
                        u32::try_from(slots.len() - 1).unwrap_or(u32::MAX)
                    })
                });
                let made = index.and_then(|i| slots.get(i as usize));
                match (path, made) {
                    (None, _) => stats.untextured_no_material += 1,
                    (Some(_), None) => stats.untextured_unknown_material += 1,
                    (Some(_), Some(m)) if m.sky.is_some() => {}
                    (Some(_), Some(m)) if m.constant.is_some() => stats.constant_coloured += 1,
                    (Some(_), Some(m)) if m.diffuse.is_empty() => stats.untextured_no_diffuse += 1,
                    (Some(_), Some(m)) => {
                        let named =
                            material.is_some_and(|(_, sm)| !diffuse_candidates(sm).is_empty());
                        if !named && !m.diffuse.is_empty() {
                            stats.fallback_textured += 1;
                        }
                    }
                }
                match made {
                    Some(m) if m.sky.is_some() => stats.sky_instances += 1,
                    Some(m) => stats.by_blend[blend_index(m.blend)] += 1,
                    None => stats.by_blend[blend_index(Blend::Opaque)] += 1,
                }
                if made.is_some_and(|m| {
                    matches!(
                        m.blend,
                        Blend::Translucent | Blend::Additive | Blend::Modulate
                    ) && m.sky.is_none()
                        && m.constant.is_none()
                        && m.diffuse.is_empty()
                        && m.translucent.water.is_none() // Lane V2-WATER hook: the water pass draws it
                }) {
                    stats.blended_skipped += 1;
                    // Lane V1-TRANSLUCENT hook: counted by slot for the census.
                    if let Some(s) = index.and_then(|i| slots.get_mut(i as usize)) {
                        s.translucent.skipped_instances += 1;
                    }
                    foliage.skipped_section(&placed); // Lane V2-FOLIAGE hook
                    continue;
                }
                let two_sided = library
                    .and_then(|l| path.and_then(|m| l.materials.get(m)))
                    .and_then(|i| i.two_sided)
                    .or_else(|| material.and_then(|(_, sm)| sm.two_sided))
                    .unwrap_or(true);
                let batch = BatchKey {
                    mesh: mesh_id,
                    section: u32::try_from(slot).unwrap_or(u32::MAX),
                    material: index,
                    lighting: lighting_id,
                    two_sided,
                    mirrored,
                };
                let list = batches.entry(batch).or_default();
                plan_movers.slot(mover, batch, list.len()); // Lane V2-MOVERS hook
                plan_movers.caster(p, key, batch, list.len()); // Lane V3-SHADOWS hook
                if streamed {
                    // Lane V2-STREAMING hook.
                    plan_movers.levels.record(key.level, batch, list.len(), &Instance { world: drawn_world, ..instance });
                }
                // Lane V2-FOLIAGE hook: counted, and registered for culling at its index in the batch.
                let drawn_as = made.map_or((Blend::Opaque, DEFAULT_CLIP), |m| (m.blend, m.clip));
                foliage.section(&placed, batch, list.len(), &instance, drawn_as);
                lod0.push((batch, list.len(), path.map(str::to_string))); // Lane V2-CULL hook
                list.push(instance);
                stats.instances += 1;
            }
            // Lane V2-CULL hook: the placement's draw distance and usable LODs (movers are neither culled nor LODed).
            let mut add_lighting = |slot: LightingSlot| -> u32 {
                if slot.samples.is_some() || slot.colours.is_some() {
                    lightings.push(slot);
                    return u32::try_from(lightings.len() - 1).unwrap_or(u32::MAX);
                }
                let id = (slot.textures[0].clone(), slot.textures[1].clone(), slot.shadow.clone());
                *lighting_ids.entry(id).or_insert_with(|| {
                    lightings.push(slot);
                    u32::try_from(lightings.len() - 1).unwrap_or(u32::MAX)
                })
            };
            let drawn = cull::DrawnPlacement {
                key,
                placement: p,
                mesh_id,
                affine: &affine,
                instance: &instance,
                light: lighting.and_then(|l| l.components.get(key)),
                mover: mover.is_some() || movers::is_mover(p),
                foliage: is_foliage,
                foliage_distance: placed.cull.map(|(_, d)| d),
                lod0: &lod0,
            };
            let parts = cull::PlanParts { meshes: &meshes, slots: &slots, batches: &mut batches, add_lighting: &mut add_lighting };
            cull.placement(cull_inputs, scene, &drawn, &lod_ids, parts);
        }
        // Terrain (BL2_MMO fork, decision 2026-12-05-11): each actor whose height field reads is one mesh under its
        // actor's pose, drawn opaque and lit, two-sided. A stand-in visual. UNVERIFIED.
        // Lane V2-TERRAINLAYERS: a terrain whose weights read is drawn by the terrain pass with every layer blended
        // (crate::terrain::layers); the first layer's slot below stays its fallback.
        // Lane V2-TERRAINLIGHT: a blended terrain also carries its components' light maps (crate::terrain::light).
        let mut terrain_layers = crate::terrain::layers::PlanLayers::default();
        for (key, t) in scene.terrains.iter() {
            let Ok(field) = &t.field else { continue };
            let pose = frame::Placement::new(t.pose.location, t.pose.rotation, t.pose.draw_scale, t.pose.draw_scale3d);
            let Some(affine) = pose.affine() else {
                stats.bad_transform += 1;
                continue;
            };
            // The first layer's material (the single-layer approximation of `tools/prepare_terrain.py`), tiled by its
            // mapping scale; without one, untextured.
            let scale = t.layer_material.as_ref().and_then(|(_, s)| *s).unwrap_or([1.0, 1.0]);
            let Some(data) = terrain_mesh_scaled(&t.path, field, scale) else { continue };
            meshes.push(data);
            let mesh_id = u32::try_from(meshes.len() - 1).unwrap_or(u32::MAX);
            let material = t.layer_material.as_ref().and_then(|(path, _)| {
                let sm = scene.materials.get(path.as_str())?;
                Some(*slot_ids.entry(path.clone()).or_insert_with(|| {
                    slots.push(MaterialSlot::new(path, sm, library));
                    u32::try_from(slots.len() - 1).unwrap_or(u32::MAX)
                }))
            });
            // Lane V2-TERRAINLAYERS hook: every layer's material as a slot, and the blend the terrain pass draws.
            let blend = crate::terrain::layers::plan_blend(
                t,
                mesh_id,
                &mut |path| {
                    let sm = scene.materials.get(path)?;
                    Some(*slot_ids.entry(path.to_string()).or_insert_with(|| {
                        slots.push(MaterialSlot::new(path, sm, library));
                        u32::try_from(slots.len() - 1).unwrap_or(u32::MAX)
                    }))
                },
                &mut terrain_layers.stats,
            );
            // Lane V2-TERRAINLIGHT hook: a blended terrain's light table, its atlases its batch's lighting slot
            // (crate::terrain::light).
            let mut terrain_lighting = None;
            if let Some(components) = lighting.and_then(|l| l.terrains.terrains.get(key)) {
                if let Some(table) = terrain_layers.light.plan(components, mesh_id, blend.is_some()) {
                    let id: LightingKey = (table.textures[0].clone(), table.textures[1].clone(), table.shadow_texture.clone());
                    let slot = LightingSlot { textures: table.textures.clone(), shadow: table.shadow_texture.clone(), samples: None, colours: None };
                    let index = *lighting_ids.entry(id).or_insert_with(|| {
                        lightings.push(slot);
                        u32::try_from(lightings.len() - 1).unwrap_or(u32::MAX)
                    });
                    table.lighting = Some(index);
                    terrain_lighting = Some(index);
                }
            }
            terrain_layers.blends.extend(blend);
            let batch = BatchKey { mesh: mesh_id, section: 0, material, lighting: terrain_lighting, two_sided: true, mirrored: affine.mirrors() };
            batches.entry(batch).or_default().push(Instance::new(&affine));
            stats.terrain_meshes += 1;
            stats.instances += 1;
        }
        // BSP (BL2_MMO fork, decisions 2026-12-05-12 and -16): each root model is one mesh in world space, one section
        // per material with UVs from the surfaces' texture axes, two-sided. Lane V2-BSPLIGHT hook: with the model's
        // lighting, one section per (material, element), lit by the element's light map and shadow map.
        for (key, model) in scene.bsp.iter() {
            let Ok(model) = model else { continue };
            let model_light = lighting.and_then(|l| l.bsp.models.get(key));
            let Some((data, materials)) =
                crate::bsp_light::mesh(&format!("BSP {}:{}", key.level, key.export), model, model_light)
            else {
                continue;
            };
            meshes.push(data);
            let mesh_id = u32::try_from(meshes.len() - 1).unwrap_or(u32::MAX);
            let Some(identity) = frame::Placement::default().affine() else { continue };
            for (section, (path, element)) in materials.iter().enumerate() {
                // Lane V2-BSPLIGHT hook: the element's lighting slot, shared as the static meshes' are.
                let mut instance = Instance::new(&identity);
                let lit = match (model_light, element) {
                    (Some(l), Some(e)) => l.elements.get(*e as usize).and_then(crate::bsp_light::element_slot),
                    _ => None,
                };
                let bl = &mut stats.bsp_light;
                let lighting_id = match lit {
                    Some((light, slot)) => {
                        bl.lit += usize::from(light.mode == LightMode::Texture);
                        bl.shadowed += usize::from(light.shadow != ShadowMode::None);
                        instance.light = light;
                        let id = (slot.textures[0].clone(), slot.textures[1].clone(), slot.shadow.clone());
                        Some(*lighting_ids.entry(id).or_insert_with(|| {
                            lightings.push(slot);
                            u32::try_from(lightings.len() - 1).unwrap_or(u32::MAX)
                        }))
                    }
                    None => {
                        bl.unlit += 1;
                        match (model_light, element) {
                            (None, _) => bl.no_model_light += 1,
                            (Some(_), None) => bl.uncovered += 1,
                            (Some(_), Some(_)) => bl.element_unlit += 1,
                        }
                        None
                    }
                };
                let material = path.as_ref().and_then(|path| {
                    let sm = scene.materials.get(path.as_str())?;
                    Some(*slot_ids.entry(path.clone()).or_insert_with(|| {
                        slots.push(MaterialSlot::new(path, sm, library));
                        u32::try_from(slots.len() - 1).unwrap_or(u32::MAX)
                    }))
                });
                let batch = BatchKey {
                    mesh: mesh_id,
                    section: u32::try_from(section).unwrap_or(u32::MAX),
                    material,
                    lighting: lighting_id,
                    two_sided: true,
                    mirrored: false,
                };
                batches.entry(batch).or_default().push(instance);
                stats.instances += 1;
            }
            stats.bsp_meshes += 1;
        }
        // Lane V1-NORMAL hook: tangents by mesh and normal maps by slot.
        let mut normals = crate::material::normal::PlanNormals::build(scene, library, &slots, &meshes);
        // Lane V1-MASTERS hook: a normal map the drawn permutation does not sample is not drawn.
        stats.masters_normal_gated = crate::material::masters::gate_normals(scene, library, &slots, &mut normals);
        // Lane V1-EMISSIVE hook: emissive sources by slot.
        let emissive = crate::material::emissive::PlanEmissive::build(scene, library, &slots);
        // Lane V1-ANIM hook: after the emissive sources, whose colours a driver may scale.
        let animated = crate::material::animated::PlanAnimated::build(library, &slots, &emissive);
        foliage.finish(foliage_inputs, &slots); // Lane V2-FOLIAGE hook
        // Lane V1-VCOLOR hook: mesh colours and vertex paint by slot.
        let vertex_colour = vertex_colour::PlanColours::build(scene, library, &slots, &meshes, colour_stats);
        DrawPlan {
            cull, // Lane V2-CULL hook
            vertex_colour,
            foliage,
            normals,
            emissive,
            animated, // Lane V1-ANIM hook
            meshes,
            slots,
            lightings,
            batches: batches
                .into_iter()
                .map(|(key, instances)| Batch { key, instances })
                .collect(),
            stats,
            outline: library.map(|l| l.outline.clone()).unwrap_or_default(),
            post: library.map(|l| l.post.clone()).unwrap_or_default(), // Lane V5-CHAIN hook
            terrain_layers,
            movers: plan_movers,
        }
    }
}

/// Lane V2-CULL: draw distances and static mesh LODs.
pub mod cull;
/// Lane V2-MOVERS: start visibility and animated movers.
pub mod movers;
/// Lane V1-VCOLOR hook: static mesh vertex colours.
pub mod vertex_colour;

#[cfg(test)]
mod tests;
