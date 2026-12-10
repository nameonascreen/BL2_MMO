//! Owner: lane V1-NORMAL (BL2_MMO fork, visual parity plan). Normal maps: each material's normal texture, the mesh
//! tangent basis that turns its texels into a world direction, and the shader function that perturbs the surface
//! normal before lighting (`render.rs` `fs_main`).
//!
//! AI-assisted (Claude Code). Written from the wgpu 30 API and public UE3 conventions, not from any listing.
//! Decision: `docs/decisions/2026-12/2026-12-06-*-normal-maps-*`.
//!
//! **Which texture** ([`normal_source`]), in the order the diffuse is picked (`crate::draw`, `crate::material`):
//! 1. Named: the chain's texture parameters whose name maps to the normal channel by `tools/prepare_level.py`'s
//!    `CHANNELS` and `ALIASES` (`p_normal`, `normal`, `p_nrm`, `nrm`, `normalmap`), a child's replacing its parent's of
//!    the same name, picked by the tool's channel loop ([`crate::draw::pick_from`]; every normal name has the tool's
//!    default priority, so the first that is not a `Common_Textures.Stub`, else the first). A candidate that does not
//!    decode is skipped for the next, as for the diffuse.
//! 2. With no normal name in the chain, a sole unnamed `MaterialExpressionTextureSampleParameter2D_<n>` sample whose
//!    texture name ends in `_Nrm` or `_Normal` (an optional `_<digits>` after it).
//! 3. Else, from the base material's cooked texture list, a sole `Texture2D` whose name ends that way.
//!
//! Rules 2 and 3 are this lane's analogues of the tool's diffuse inferences; the tool itself takes normals only from
//! names and from its inspected per-material fallbacks (not ported). **UNVERIFIED** that the stripped graphs wire
//! these textures to the normal input.
//!
//! **Decode.** A normal texture is uploaded linear whatever its tags say (lane V0-COLOUR's rule for vector
//! compressions; a picked texture whose own tags would say sRGB is counted, [`NormalUpload::srgb_tagged`]). Its form
//! ([`NormalForm`], [`form_of`]) decides which channels hold X and Y; Z is always rebuilt as
//! `sqrt(max(1 - x^2 - y^2, 0))` from X and Y, each `texel * 2 - 1`. `ow-assets` decodes PF_DXT1, PF_DXT5,
//! PF_A8R8G8B8 and PF_G8 only, so a two-channel BC5/V8U8 texture would fail to decode and be counted, not drawn.
//!
//! **Tangent basis.** A static mesh vertex stores two packed normals before its UVs (`ow_assets::mesh`): TangentX,
//! then TangentZ (the vertex normal), each byte `b / 127.5 - 1`. The W byte of TangentZ is taken as the sign of the
//! binormal, `TangentY = cross(TangentZ, TangentX) * W` (public UE3 `FPackedNormal` convention, **UNVERIFIED for
//! BL2**; the structural oracles in [`TangentStats`] check that TangentX is perpendicular to TangentZ and that W holds
//! only 0 or 255). Meshes with no packed tangents (terrain, BSP) get tangents derived from their UVs per triangle
//! ([`derived_tangents`], a host choice). The vertex shader carries tangent and binormal through the model matrix's
//! 3x3 (tangent-plane vectors), the normal through the normal matrix as before; the fragment shader removes their
//! components along the normal and builds `T * x + B * y + N * z`. On a two-sided material's back face only N is
//! flipped (the perturbation is mirrored through the surface). Which way the green channel points (DirectX or OpenGL
//! convention) is the host's reading of UE3 (Y along `TangentY`), **UNVERIFIED**.
//!
//! **What it changes.** The sun term and the sky hemisphere term see the perturbed normal. A texture light map's
//! coefficients are applied as before (the host's light map fit reads no direction), so on light-mapped surfaces only
//! the sun shows the normal map. The terrain pass (`crate::terrain::layers`, `fs_terrain`) blends diffuse layers only
//! and binds no normal textures, so it is not perturbed: noted, not mirrored.
//!
//! Status: UNVERIFIED as the game's look ("the host drew this").

use std::collections::BTreeMap;

use ow_assets::mesh::MeshLod;
use ow_assets::texture::{PixelFormat, TextureAsset};

use crate::draw::{Channel, DiffuseCandidate, MaterialSlot, MeshData, channel_candidates, pick_from};
use crate::material::{MaterialLibrary, ends_with_suffix, is_unnamed_sample};
use crate::scene::{MeshStatus, Scene, SceneMaterial};

/// The texture name endings rules 2 and 3 take as a normal map (module documentation).
pub const NORMAL_SUFFIXES: &[&str] = &["_nrm", "_normal"];

/// The packed tangent of a vertex with no tangent: zero vector, zero sign (bytes 128 unpack to about 0.004).
pub const NO_TANGENT: [u8; 4] = [128, 128, 128, 128];

/// Bytes per vertex of the tangent buffer (`Unorm8x4`: TangentX's three bytes, then the binormal sign byte).
pub const TANGENT_BYTES: u64 = 4;

/// Whether `path` names a normal map by rules 2 and 3.
pub fn is_normal_name(path: &str) -> bool {
    ends_with_suffix(path, NORMAL_SUFFIXES)
}

/// Where a material's normal texture comes from.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum NormalSource {
    /// Named by normal-channel parameters (the slot's candidates).
    Named,
    /// A sole unnamed sample parameter whose texture is named as a normal map.
    Unnamed(String),
    /// The sole cooked `Texture2D` named as a normal map.
    Cooked(String),
    /// None of the rules applies.
    #[default]
    None,
}

impl NormalSource {
    /// The label the report counts by.
    pub fn label(&self) -> &'static str {
        match self {
            NormalSource::Named => "named",
            NormalSource::Unnamed(_) => "unnamed sample parameter",
            NormalSource::Cooked(_) => "sole cooked _Nrm texture",
            NormalSource::None => "none",
        }
    }
}

/// The normal source of `material` (module documentation); `cooked` is its base's cooked texture list and `class_of`
/// gives a texture's class path.
pub fn normal_source(
    material: &SceneMaterial,
    cooked: &[String],
    class_of: &dyn Fn(&str) -> Option<String>,
) -> NormalSource {
    if !channel_candidates(material, Channel::Normal).is_empty() {
        return NormalSource::Named;
    }
    // Rule 2: the chain's unnamed sample parameters (nearest level winning a name), named as normal maps; exactly one.
    let mut entries: Vec<_> = material.textures.iter().filter(|t| t.parameter.is_some()).collect();
    entries.sort_by_key(|t| std::cmp::Reverse(t.depth));
    let mut parameters: Vec<(String, &str)> = Vec::new();
    for t in entries {
        let Some(name) = t.parameter.as_deref() else { continue };
        if !is_unnamed_sample(name) {
            continue;
        }
        let folded = name.to_lowercase();
        match parameters.iter_mut().find(|(n, _)| *n == folded) {
            Some(slot) => slot.1 = t.path.as_str(),
            None => parameters.push((folded, t.path.as_str())),
        }
    }
    let mut unnamed: Vec<&str> = parameters.iter().map(|&(_, t)| t).filter(|t| is_normal_name(t)).collect();
    unnamed.sort_unstable();
    unnamed.dedup();
    if let [only] = unnamed.as_slice() {
        return NormalSource::Unnamed((*only).to_string());
    }
    // Rule 3: the cooked list's sole `Texture2D` named as a normal map.
    let mut named: Vec<&str> = cooked
        .iter()
        .map(String::as_str)
        .filter(|t| class_of(t).as_deref() == Some("Engine.Texture2D") && is_normal_name(t))
        .collect();
    named.sort_unstable();
    named.dedup();
    if let [only] = named.as_slice() {
        return NormalSource::Cooked((*only).to_string());
    }
    NormalSource::None
}

/// One slot's normal: its candidates in the tool's order (empty: no normal map) and where they came from.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SlotNormal {
    pub candidates: Vec<DiffuseCandidate>,
    pub source: NormalSource,
}

/// The tangent buffer of one plan mesh.
#[derive(Debug, Clone, PartialEq)]
pub enum MeshTangents {
    /// Read from the mesh's packed TangentX and TangentZ.W.
    Packed(Vec<[u8; 4]>),
    /// Derived from the mesh's UVs ([`derived_tangents`]).
    Derived(Vec<[u8; 4]>),
}

impl MeshTangents {
    pub fn bytes(&self) -> &[[u8; 4]] {
        match self {
            MeshTangents::Packed(t) | MeshTangents::Derived(t) => t,
        }
    }
}

/// The structural oracles over the packed tangents of the plan's static meshes (module documentation).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TangentStats {
    pub vertices: usize,
    /// TangentZ's W byte: 255, 0, or anything else.
    pub sign_positive: usize,
    pub sign_negative: usize,
    pub sign_other: usize,
    /// TangentX's W byte (unused by the host), by value.
    pub x_w: BTreeMap<u8, usize>,
    /// |TangentX . TangentZ| (both unpacked and normalised) under 0.05, under 0.2, and above; zero-length vectors.
    pub perpendicular: usize,
    pub near_perpendicular: usize,
    pub oblique: usize,
    pub degenerate: usize,
}

/// What the plan counted.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct NormalPlanStats {
    /// Plan meshes with packed tangents, with derived tangents, with none (no UV-derived tangent could be built, or
    /// the LOD did not match).
    pub packed_meshes: usize,
    pub derived_meshes: usize,
    pub no_tangent_meshes: usize,
    /// Slots by [`NormalSource::label`].
    pub sources: BTreeMap<&'static str, usize>,
    pub tangents: TangentStats,
}

/// Lane V1-NORMAL's part of the draw plan: each mesh's tangents and each slot's normal, aligned with
/// `DrawPlan::meshes` and `DrawPlan::slots`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PlanNormals {
    pub tangents: Vec<Option<MeshTangents>>,
    pub slots: Vec<SlotNormal>,
    pub stats: NormalPlanStats,
}

impl PlanNormals {
    /// The normals of a plan's `meshes` and `slots`: a static mesh's packed tangents (its LOD 0 found by the mesh's
    /// path in `scene`, used when its vertex count matches), else tangents derived from the UVs; each slot's
    /// normal by [`normal_source`] (rules 2 and 3 need `library`).
    pub fn build(
        scene: &Scene,
        library: Option<&MaterialLibrary>,
        slots: &[MaterialSlot],
        meshes: &[MeshData],
    ) -> PlanNormals {
        let mut out = PlanNormals::default();
        for mesh in meshes {
            let lod = match scene.meshes.get(mesh.path.as_str()).map(|m| &m.status) {
                Some(MeshStatus::Decoded(asset)) => asset.lods.get(mesh.lod), // Lane V2-CULL hook: its own LOD
                _ => None,
            };
            let tangents = match lod.filter(|l| l.vertices.len() == mesh.vertices.len()) {
                Some(lod) => {
                    count_tangents(lod, &mut out.stats.tangents);
                    out.stats.packed_meshes += 1;
                    Some(MeshTangents::Packed(packed_tangents(lod)))
                }
                None => {
                    let derived = derived_tangents(mesh);
                    if derived.iter().all(|t| *t == NO_TANGENT) {
                        out.stats.no_tangent_meshes += 1;
                        None
                    } else {
                        out.stats.derived_meshes += 1;
                        Some(MeshTangents::Derived(derived))
                    }
                }
            };
            out.tangents.push(tangents);
        }
        for slot in slots {
            let material = scene.materials.get(slot.path.as_str());
            let mut normal = SlotNormal::default();
            if let Some(material) = material {
                normal.candidates = channel_candidates(material, Channel::Normal);
                let info = library.and_then(|l| l.materials.get(slot.path.as_str()));
                normal.source = match (normal.candidates.is_empty(), info) {
                    (false, _) => NormalSource::Named,
                    (true, Some(info)) => {
                        let class_of = |t: &str| library.and_then(|l| l.texture(scene, t)).map(|t| t.class);
                        normal_source(material, &info.cooked_textures, &class_of)
                    }
                    (true, None) => NormalSource::None,
                };
                if let NormalSource::Unnamed(t) | NormalSource::Cooked(t) = &normal.source {
                    normal.candidates.push(DiffuseCandidate {
                        path: t.clone(),
                        priority: 0,
                        stub: t.to_lowercase().contains("common_textures.stub."),
                    });
                }
            }
            // The sky dome draws no lit surface.
            if slot.sky.is_some() || slot.unlit {
                normal = SlotNormal::default();
            }
            *out.stats.sources.entry(normal.source.label()).or_default() += 1;
            out.slots.push(normal);
        }
        out
    }
}

/// Unpacks a packed-normal byte (`b / 127.5 - 1`, as `ow_assets::mesh` unpacks TangentZ).
pub fn unpack(b: u8) -> f32 {
    f32::from(b) / 127.5 - 1.0
}

/// Packs a unit-range value into a byte (the inverse of [`unpack`], rounded and clamped).
pub fn pack(v: f32) -> u8 {
    ((v.clamp(-1.0, 1.0) + 1.0) * 127.5).round() as u8
}

/// A LOD's tangent buffer: per vertex TangentX's X, Y, Z bytes and TangentZ's W byte (the binormal sign).
pub fn packed_tangents(lod: &MeshLod) -> Vec<[u8; 4]> {
    lod.vertices
        .iter()
        .map(|v| [v.tangent_x[0], v.tangent_x[1], v.tangent_x[2], v.tangent_z[3]])
        .collect()
}

/// Counts a LOD's packed tangents into `stats` (module documentation).
pub fn count_tangents(lod: &MeshLod, stats: &mut TangentStats) {
    for v in &lod.vertices {
        stats.vertices += 1;
        match v.tangent_z[3] {
            255 => stats.sign_positive += 1,
            0 => stats.sign_negative += 1,
            _ => stats.sign_other += 1,
        }
        *stats.x_w.entry(v.tangent_x[3]).or_default() += 1;
        let x = [0, 1, 2].map(|k| unpack(v.tangent_x[k]));
        let z = [0, 1, 2].map(|k| unpack(v.tangent_z[k]));
        let (lx, lz) = (dot(x, x).sqrt(), dot(z, z).sqrt());
        if lx < 0.5 || lz < 0.5 {
            stats.degenerate += 1;
            continue;
        }
        let d = (dot(x, z) / (lx * lz)).abs();
        if d < 0.05 {
            stats.perpendicular += 1;
        } else if d < 0.2 {
            stats.near_perpendicular += 1;
        } else {
            stats.oblique += 1;
        }
    }
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

/// Tangents from a mesh's first UV set (a host choice for meshes that store none): per triangle the direction of
/// increasing U (`T`) and V (`B`) in the triangle's plane, summed per vertex, `T` made perpendicular to the vertex
/// normal, and the sign of `B . cross(N, T)` as the binormal sign. A vertex whose sum vanishes gets [`NO_TANGENT`].
pub fn derived_tangents(mesh: &MeshData) -> Vec<[u8; 4]> {
    let n = mesh.vertices.len();
    let mut t_sum = vec![[0.0f32; 3]; n];
    let mut b_sum = vec![[0.0f32; 3]; n];
    for tri in mesh.indices.chunks_exact(3) {
        let [i0, i1, i2] = [tri[0] as usize, tri[1] as usize, tri[2] as usize];
        let (Some(a), Some(b), Some(c)) = (mesh.vertices.get(i0), mesh.vertices.get(i1), mesh.vertices.get(i2))
        else {
            continue;
        };
        let e1 = [0, 1, 2].map(|k| b.position[k] - a.position[k]);
        let e2 = [0, 1, 2].map(|k| c.position[k] - a.position[k]);
        let (du1, dv1) = (b.uv[0] - a.uv[0], b.uv[1] - a.uv[1]);
        let (du2, dv2) = (c.uv[0] - a.uv[0], c.uv[1] - a.uv[1]);
        let det = du1 * dv2 - du2 * dv1;
        if det.abs() < 1e-12 || !det.is_finite() {
            continue;
        }
        let r = 1.0 / det;
        let t = [0, 1, 2].map(|k| (e1[k] * dv2 - e2[k] * dv1) * r);
        let bt = [0, 1, 2].map(|k| (e2[k] * du1 - e1[k] * du2) * r);
        if !t.iter().chain(&bt).all(|v| v.is_finite()) {
            continue;
        }
        for i in [i0, i1, i2] {
            for k in 0..3 {
                t_sum[i][k] += t[k];
                b_sum[i][k] += bt[k];
            }
        }
    }
    mesh.vertices
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let nrm = v.normal;
            let ln = dot(nrm, nrm).sqrt();
            if ln < 1e-6 {
                return NO_TANGENT;
            }
            let nu = nrm.map(|x| x / ln);
            let t = t_sum[i];
            let d = dot(t, nu);
            let t = [0, 1, 2].map(|k| t[k] - nu[k] * d);
            let lt = dot(t, t).sqrt();
            if lt < 1e-12 || !lt.is_finite() {
                return NO_TANGENT;
            }
            let t = t.map(|x| x / lt);
            let sign = if dot(cross(nu, t), b_sum[i]) < 0.0 { 0 } else { 255 };
            [pack(t[0]), pack(t[1]), pack(t[2]), sign]
        })
        .collect()
}

/// Which channels of a decoded normal texture hold X and Y.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum NormalForm {
    /// X in red, Y in green (blue and alpha ignored; Z rebuilt).
    Rg,
    /// The swizzled DXT5 form: X in alpha, Y in green (red constant).
    Ag,
}

impl NormalForm {
    /// The shader's form value (`Material.flags.z`): 0 none, 1 [`NormalForm::Rg`], 2 [`NormalForm::Ag`].
    pub fn shader_value(form: Option<NormalForm>) -> f32 {
        match form {
            None => 0.0,
            Some(NormalForm::Rg) => 1.0,
            Some(NormalForm::Ag) => 2.0,
        }
    }
}

/// The form of a decoded normal texture, from its largest decoded mip: `None` for PF_G8 (one channel holds no
/// vector) or a texture with no mip; [`NormalForm::Ag`] for a PF_DXT5 whose red channel is one value everywhere while
/// its alpha varies (the swizzled form; a heuristic, UNVERIFIED as the game's rule); else [`NormalForm::Rg`].
pub fn form_of(texture: &TextureAsset) -> Option<NormalForm> {
    let mip = texture.mips.first()?;
    match texture.format {
        PixelFormat::G8 => None,
        PixelFormat::Dxt5 => {
            // Lane R8-UPRENDER hook: a texture holding blocks decodes its top mip for this test only.
            let decoded;
            let rgba = match texture.blocks {
                Some(_) => {
                    decoded = ow_assets::texture::dxt(&mip.blocks, mip.width, mip.height, true).ok()?;
                    &decoded
                }
                None => &mip.rgba,
            };
            let mut px = rgba.chunks_exact(4);
            let first = px.next()?;
            let (r0, a0) = (first[0], first[3]);
            let (mut r_const, mut a_varies) = (true, false);
            for p in rgba.chunks_exact(4) {
                r_const &= p[0] == r0;
                a_varies |= p[3] != a0;
            }
            Some(if r_const && a_varies { NormalForm::Ag } else { NormalForm::Rg })
        }
        _ => Some(NormalForm::Rg),
    }
}

/// What the upload counted.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct NormalUpload {
    /// Slots drawn with a normal map; with candidates of which none decoded (or none had a vector form).
    pub mapped: usize,
    pub undecoded: usize,
    /// Slots drawn with a later candidate because a better one failed.
    pub fallbacks: usize,
    /// Normal textures uploaded, by form and by `PixelFormat / CompressionSettings`.
    pub forms: BTreeMap<String, usize>,
    pub formats: BTreeMap<String, usize>,
    /// Uploaded normal textures whose own tags would decode sRGB (uploaded linear here).
    pub srgb_tagged: usize,
    /// Textures uploaded without their top mip (resident-mip fallback, lane V0-TEXFMT).
    pub lower_mip: usize,
    /// Mesh tangent buffers uploaded (packed, derived), and meshes drawn with the no-tangent buffer.
    pub packed_buffers: usize,
    pub derived_buffers: usize,
    pub no_tangent_meshes: usize,
}

impl std::fmt::Display for NormalUpload {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let join = |m: &BTreeMap<String, usize>| {
            m.iter().map(|(k, v)| format!("{k} {v}")).collect::<Vec<_>>().join(", ")
        };
        write!(
            f,
            "{} slots normal-mapped, {} with no candidate decoding ({} fallbacks); textures by form [{}], by format \
             [{}], {} sRGB-tagged (uploaded linear), {} lower mip; tangents {} packed, {} derived, {} meshes none",
            self.mapped,
            self.undecoded,
            self.fallbacks,
            join(&self.forms),
            join(&self.formats),
            self.srgb_tagged,
            self.lower_mip,
            self.packed_buffers,
            self.derived_buffers,
            self.no_tangent_meshes
        )
    }
}

/// The uploaded normal maps (by slot) and tangent buffers (by mesh).
pub struct NormalMaps {
    /// By slot: the normal view and its form, `None` for a slot drawn with no normal map.
    pub views: Vec<Option<(wgpu::TextureView, NormalForm)>>,
    /// The texture a slot with no normal map binds (flat, never read: its form is 0).
    pub flat: wgpu::TextureView,
    /// By mesh: its tangent buffer, `None` to bind [`NormalMaps::none`]. Lane V1-VCOLOR hook: each vertex's tangent
    /// word is followed by its colour word (`crate::draw::vertex_colour::TANGENT_COLOUR_BYTES` per vertex).
    pub tangents: Vec<Option<wgpu::Buffer>>,
    /// [`NO_TANGENT`] (and lane V1-VCOLOR's white colour) for as many vertices as the longest mesh has.
    pub none: wgpu::Buffer,
    pub upload: NormalUpload,
}

impl NormalMaps {
    /// Decodes each slot's normal (the best candidate that decodes into a vector form) through `textures` and
    /// uploads it linear with `upload_levels` (the renderer's `upload_rgba`, given `srgb` false); uploads each mesh's
    /// tangent buffer.
    pub fn new(
        device: &wgpu::Device,
        plan: &crate::draw::DrawPlan,
        textures: &mut dyn FnMut(&str) -> Result<TextureAsset, String>,
        upload_levels: &mut dyn FnMut(&TextureAsset) -> Option<wgpu::TextureView>,
        flat: wgpu::TextureView,
    ) -> NormalMaps {
        use wgpu::util::DeviceExt;
        let mut upload = NormalUpload::default();
        let mut cache: BTreeMap<String, Option<(wgpu::TextureView, NormalForm)>> = BTreeMap::new();
        let mut views = Vec::with_capacity(plan.slots.len());
        for index in 0..plan.slots.len() {
            let Some(normal) = plan.normals.slots.get(index).filter(|n| !n.candidates.is_empty()) else {
                views.push(None);
                continue;
            };
            let best = pick_from(&normal.candidates, &|_| true).map(|c| c.path.clone());
            let mut failed: Vec<String> = Vec::new();
            let chosen = loop {
                let Some(pick) = pick_from(&normal.candidates, &|p| !failed.iter().any(|f| f == p)) else {
                    break None;
                };
                let path = pick.path.clone();
                let entry = cache.entry(path.clone()).or_insert_with(|| {
                    let t = textures(&path).ok()?;
                    let form = form_of(&t)?;
                    let view = upload_levels(&t)?;
                    *upload.forms.entry(format!("{form:?}")).or_default() += 1;
                    let key = format!("{} / {}", t.format.name(), t.compression.as_deref().unwrap_or("no tag"));
                    *upload.formats.entry(key).or_default() += 1;
                    upload.srgb_tagged += usize::from(crate::colour::space_of(&t).is_srgb());
                    upload.lower_mip += usize::from(!t.has_top_mip());
                    Some((view, form))
                });
                match entry {
                    Some(v) => break Some((path, v.clone())),
                    None => failed.push(path),
                }
            };
            match chosen {
                Some((path, v)) => {
                    upload.mapped += 1;
                    upload.fallbacks += usize::from(best.as_deref() != Some(path.as_str()));
                    views.push(Some(v));
                }
                None => {
                    upload.undecoded += 1;
                    views.push(None);
                }
            }
        }
        let mut tangents = Vec::with_capacity(plan.meshes.len());
        // Lane V1-VCOLOR hook: each vertex's colour word follows its tangent word (crate::draw::vertex_colour).
        use crate::draw::vertex_colour::tangent_colour_bytes;
        for (i, mesh) in plan.meshes.iter().enumerate() {
            let t = plan.normals.tangents.get(i).and_then(Option::as_ref);
            let colours = plan.vertex_colour.mesh(i);
            match t {
                Some(t) if t.bytes().len() == mesh.vertices.len() => {
                    match t {
                        MeshTangents::Packed(_) => upload.packed_buffers += 1,
                        MeshTangents::Derived(_) => upload.derived_buffers += 1,
                    }
                    let bytes = tangent_colour_bytes(mesh.vertices.len(), Some(t.bytes()), colours, NO_TANGENT);
                    tangents.push(Some(device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("tangents"),
                        contents: &bytes,
                        usage: wgpu::BufferUsages::VERTEX,
                    })));
                }
                _ => {
                    upload.no_tangent_meshes += 1;
                    // Lane V1-VCOLOR hook: a mesh with colours and no tangents still gets its own buffer.
                    tangents.push(colours.map(|c| {
                        device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                            label: Some("colours"),
                            contents: &tangent_colour_bytes(mesh.vertices.len(), None, Some(c), NO_TANGENT),
                            usage: wgpu::BufferUsages::VERTEX,
                        })
                    }));
                }
            }
        }
        let longest = plan.meshes.iter().map(|m| m.vertices.len()).max().unwrap_or(1).max(1);
        let none_bytes = tangent_colour_bytes(longest, None, None, NO_TANGENT); // Lane V1-VCOLOR hook
        let none = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("no tangents"),
            contents: &none_bytes,
            usage: wgpu::BufferUsages::VERTEX,
        });
        NormalMaps { views, flat, tangents, none, upload }
    }

    /// The tangent buffer mesh `mesh` draws with.
    pub fn tangent_buffer(&self, mesh: u32) -> &wgpu::Buffer {
        self.tangents.get(mesh as usize).and_then(Option::as_ref).unwrap_or(&self.none)
    }

    /// The normal view and shader form value of slot `slot`.
    pub fn slot(&self, slot: usize) -> (&wgpu::TextureView, f32) {
        match self.views.get(slot).and_then(Option::as_ref) {
            Some((view, form)) => (view, NormalForm::shader_value(Some(*form))),
            None => (&self.flat, 0.0),
        }
    }
}

/// Byte offset of `Material.flags.z` (the normal form) in the material uniform.
pub const FORM_OFFSET: usize = 56;

/// Writes the normal form value into a material uniform's bytes.
pub fn set_form(params: &mut [u8], form: f32) {
    if let Some(b) = params.get_mut(FORM_OFFSET..FORM_OFFSET + 4) {
        b.copy_from_slice(&form.to_le_bytes());
    }
}

/// The scene shader's normal perturbation (appended to `render.rs`'s shader; module documentation).
pub const SHADER: &str = r#"
// Lane V1-NORMAL: the normal map's perturbation (crate::material::normal). `n` is the unit surface normal (flipped on a
// back face), `tangent.xyz` and `binormal` the interpolated tangent-plane vectors, `tangent.w` 1 where the mesh has a
// tangent, `form` 0 (no map), 1 (X, Y in R, G) or 2 (X, Y in A, G). Z is rebuilt from X and Y.
fn perturb_normal(n: vec3<f32>, tangent: vec4<f32>, binormal: vec3<f32>, texel: vec4<f32>, form: f32) -> vec3<f32> {
    if (form < 0.5 || tangent.w < 0.5) {
        return n;
    }
    var xy = texel.rg * 2.0 - 1.0;
    if (form > 1.5) {
        xy = texel.ag * 2.0 - 1.0;
    }
    let z = sqrt(max(1.0 - dot(xy, xy), 0.0));
    let t = tangent.xyz - n * dot(n, tangent.xyz);
    let b = binormal - n * dot(n, binormal);
    let lt = length(t);
    let lb = length(b);
    if (lt < 1e-6 || lb < 1e-6) {
        return n;
    }
    let p = (t / lt) * xy.x + (b / lb) * xy.y + n * z;
    let lp = length(p);
    if (lp <= 0.0) {
        return n;
    }
    return p / lp;
}
"#;

/// The normal census of a loaded map (`ow-host --texture-census`): slot sources, tangent oracles, and the picked
/// normal textures' formats, compressions and forms as decoded through `decode`.
pub fn census_report(
    map: &str,
    plan: &crate::draw::DrawPlan,
    decode: &mut dyn FnMut(&str) -> Result<TextureAsset, String>,
) -> String {
    use std::fmt::Write as _;
    let mut out = String::new();
    let s = &plan.normals.stats;
    let sources: Vec<String> = s.sources.iter().map(|(k, v)| format!("{k} {v}")).collect();
    let _ = writeln!(out, "normal census {map}: {} slots: {}", plan.normals.slots.len(), sources.join(", "));
    let _ = writeln!(
        out,
        "  meshes: {} packed tangents, {} derived, {} none",
        s.packed_meshes, s.derived_meshes, s.no_tangent_meshes
    );
    let t = &s.tangents;
    let _ = writeln!(
        out,
        "  packed vertices {}: TangentZ.W 255 {} / 0 {} / other {}; TangentX.W by value {:?}; \
         |X.Z| < 0.05 {}, < 0.2 {}, oblique {}, degenerate {}",
        t.vertices,
        t.sign_positive,
        t.sign_negative,
        t.sign_other,
        t.x_w,
        t.perpendicular,
        t.near_perpendicular,
        t.oblique,
        t.degenerate
    );
    let mut paths: Vec<&str> =
        plan.normals.slots.iter().flat_map(|n| n.candidates.iter().map(|c| c.path.as_str())).collect();
    paths.sort_unstable();
    paths.dedup();
    let mut rows: BTreeMap<String, usize> = BTreeMap::new();
    for path in paths {
        let key = match decode(path) {
            Ok(t) => format!(
                "{} / {} / SRGB {} / form {}",
                t.format.name(),
                t.compression.as_deref().unwrap_or("no tag"),
                t.srgb.map_or("no tag".to_string(), |b| b.to_string()),
                form_of(&t).map_or("none".to_string(), |f| format!("{f:?}"))
            ),
            Err(e) => format!("failed: {e}"),
        };
        let _ = writeln!(out, "    {path}: {key}");
        *rows.entry(key).or_default() += 1;
    }
    let total: usize = rows.values().sum();
    let _ = writeln!(out, "  normal candidates {total}, by format / compression / SRGB / form:");
    for (k, v) in rows {
        let _ = writeln!(out, "    {v:>5}  {k}");
    }
    out
}

#[cfg(test)]
mod tests;
