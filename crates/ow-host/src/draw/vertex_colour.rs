//! Owner: lane V1-VCOLOR (BL2_MMO fork, visual parity plan). Static mesh vertex colours: what the packages hold (each
//! mesh's own colour stream and each placed component's per-vertex override colours), which materials read them, and
//! the stream the scene shader gets.
//!
//! AI-assisted (Claude Code). Written from the wgpu 30 API and public UE3 conventions, not from any listing.
//! Decision: `docs/decisions/2026-12/2026-12-06-*-static-mesh-vertex-colours-*`.
//!
//! **What the packages hold.** Both layouts were already read by earlier lanes; nothing here re-derives an offset:
//! - a static mesh LOD's colour stream (`ow_assets::mesh`, the C++ reader's layout: a stride word of 4, the vertex
//!   count or twice it, then a bulk array of 4-byte `FColor`s, B G R A). [`mesh_colours`] keeps LOD 0's first
//!   vertex-count entries, as the reader does; which half of a doubled stream the game binds is UNVERIFIED.
//! - a `StaticMeshComponent`'s per-vertex override colours: the flag byte and colour array at the end of each LOD in
//!   the component's untagged tail (lane H9's fitted layout, `crate::lightmap`, checked there on every Sanctuary
//!   component). They are kept as LOD 0's [`crate::lightmap::ComponentLight::override_colours`]. An override list is
//!   used only where its length is the mesh's LOD 0 vertex count (public UE3 replaces the mesh's colour stream for
//!   that component; UNVERIFIED for BL2), else counted and not used.
//!
//! **Which materials read them** ([`decide_paint`]). Evidence first:
//! - **The graph:** no base material of Sanctuary keeps a `MaterialExpressionVertexColor` expression, either in its
//!   `Expressions` list or under any input's walk (the census prints the counts): the cooked graphs keep parameter
//!   nodes only (lane V1-PARAMS). So **no use is backed by the graph**.
//! - **By name (UNVERIFIED):** `Master_Rocks` (and the masters sharing its parameters) carry a static switch
//!   [`PAINT_SWITCH`] (`sw_VertexPaint`), a texture parameter [`PAINT_TEXTURE`] (`p_DiffuseVertexPaint`), a colour
//!   [`PAINT_DIFMOD`] (`p_VertexPaintDifMod`) and a noise texture and modulation (`p_VertexPaintNoise`,
//!   `p_VertexPaintNoiseMod`, `p_VertexNoiseUVMod`). The names read as a second diffuse layer painted in by the vertex
//!   colour. Where the drawn permutation has the switch on and the chain names a paint texture, the host draws
//!   `diffuse = mix(diffuse, paint x p_VertexPaintDifMod, w)`, `w` the vertex colour's red channel. Red is a host
//!   choice (UNVERIFIED: the stripped graph would say which channel; on Sanctuary's only painted mesh R = G = B at
//!   every vertex, so the choice does not change what is drawn there), and so is the direction (white paints): on that
//!   mesh the white vertices sit higher (mean Z +15 against -53 uu), which fits snow painted on the upper part, not
//!   proof. The noise terms are counted, not applied: no evidence gives their formula. The paint texture is sampled
//!   at the diffuse UVs (the host does not apply `p_Diff_UVMod` to the diffuse either).
//!
//! **The stream** (`render.rs`). The 16 vertex attribute locations are all used, so no location is added:
//! - the mesh's colours share vertex buffer 3 with lane V1-NORMAL's tangents: location 10 is read as two `u32`s
//!   ([`TANGENT_COLOUR_BYTES`] per vertex), the packed tangent word (the same four bytes the `Unorm8x4` read took,
//!   unpacked in the shader the same way) then the colour word. A mesh with no colour stream gets [`NO_COLOUR`] (white
//!   opaque: public UE3 binds a white colour buffer for such a mesh; UNVERIFIED for BL2).
//! - a component's override colours share vertex buffer 2 with the per-vertex light map (location 15, now four `u32`s,
//!   [`LIGHT_WORDS_BYTES`] per vertex: sample 0, sample 1, the override colour, and 1 where an override is present).
//!   A component with overrides gets a lighting slot of its own, as a per-vertex light map does; every other draw
//!   reads the zero buffer (no override).
//!
//! Colours are applied as stored, each byte over 255, with no colour space conversion (UNVERIFIED).

use std::collections::BTreeMap;
use std::fmt;

use ow_assets::mesh::MeshLod;
use ow_core::ObjectPath;
use ow_defs::DefStore;
use ow_object::heap::ObjectSpace;

use crate::draw::{MaterialSlot, MeshData};
use crate::lightmap::{SAMPLE_BYTES, SceneLighting};
use crate::material::MaterialLibrary;
use crate::material::params::{GraphNode, walk};
use crate::scene::{self, MeshStatus, Scene};

/// The expression class a material reads the vertex colour with.
pub const VERTEX_COLOR_CLASS: &str = "MaterialExpressionVertexColor";
/// The colour of a vertex whose mesh has no colour stream: white, opaque (B G R A).
pub const NO_COLOUR: [u8; 4] = [255; 4];
/// Bytes per vertex of vertex buffer 3: the tangent word, then the colour word.
pub const TANGENT_COLOUR_BYTES: u64 = 8;
/// Bytes per vertex of vertex buffer 2: two light map samples, the override colour, and the override flag.
pub const LIGHT_WORDS_BYTES: u64 = 16;
/// The vertex paint names, case folded (module documentation; by name, UNVERIFIED).
pub const PAINT_SWITCH: &str = "sw_vertexpaint";
pub const PAINT_TEXTURE: &str = "p_diffusevertexpaint";
pub const PAINT_DIFMOD: &str = "p_vertexpaintdifmod";
/// Vertex paint parameters counted, not applied.
pub const PAINT_UNAPPLIED: &[&str] = &["p_vertexpaintnoise", "p_vertexpaintnoisemod", "p_vertexnoiseuvmod"];
/// Where the vertex paint's `vec4` sits in the material uniform (after lane V1-SPEC's two), and its size.
// Merged after V1-TRANSLUCENT: at 192, after its vec4 (the shader's field follows it too).
pub const PAINT_OFFSET: usize =
    crate::render::translucent::TRANSLUCENT_OFFSET + crate::render::translucent::TRANSLUCENT_BYTES;
pub const PAINT_BYTES: usize = 16;

/// LOD 0's colours, one per vertex, when the mesh has a colour stream.
pub fn mesh_colours(lod: &MeshLod) -> Option<Vec<[u8; 4]>> {
    if lod.vertices.is_empty() || !lod.vertices.iter().all(|v| v.has_color) {
        return None;
    }
    Some(lod.vertices.iter().map(|v| v.color).collect())
}

/// Vertex buffer 3's bytes for `n` vertices: each tangent word (`no_tangent` where `tangents` is `None`) and each
/// colour word ([`NO_COLOUR`] where `colours` is `None`).
pub fn tangent_colour_bytes(n: usize, tangents: Option<&[[u8; 4]]>, colours: Option<&[[u8; 4]]>, no_tangent: [u8; 4]) -> Vec<u8> {
    let mut out = Vec::with_capacity(n * TANGENT_COLOUR_BYTES as usize);
    for i in 0..n {
        out.extend_from_slice(&tangents.and_then(|t| t.get(i)).copied().unwrap_or(no_tangent));
        out.extend_from_slice(&colours.and_then(|c| c.get(i)).copied().unwrap_or(NO_COLOUR));
    }
    out
}

/// Vertex buffer 2's bytes for a lighting slot: per vertex, the two samples (zeros without), the override colour and
/// its flag (zeros without). `None` when the slot has neither, or their lengths differ.
pub fn light_words(samples: Option<&[[u8; SAMPLE_BYTES]]>, colours: Option<&[[u8; 4]]>) -> Option<Vec<u8>> {
    let n = match (samples, colours) {
        (None, None) => return None,
        (Some(s), Some(c)) if s.len() != c.len() => return None,
        (Some(s), _) => s.len(),
        (None, Some(c)) => c.len(),
    };
    let mut out = Vec::with_capacity(n * LIGHT_WORDS_BYTES as usize);
    for i in 0..n {
        out.extend_from_slice(&samples.map_or([0; SAMPLE_BYTES], |s| s[i]));
        match colours {
            Some(c) => {
                out.extend_from_slice(&c[i]);
                out.extend_from_slice(&1u32.to_le_bytes());
            }
            None => out.extend_from_slice(&[0; 8]),
        }
    }
    Some(out)
}

/// A slot's vertex paint layer.
#[derive(Debug, Clone, PartialEq)]
pub struct VertexPaint {
    /// The paint texture's object path.
    pub texture: String,
    /// The paint colour multiplier (`p_VertexPaintDifMod` RGB; white where the chain has none).
    pub dif_mod: [f32; 3],
}

/// Why a slot draws no vertex paint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PaintSkip {
    /// The chain has no [`PAINT_SWITCH`].
    NoSwitch,
    /// The drawn permutation has it off.
    SwitchOff,
    /// The switch is on but the chain names no paint texture.
    NoTexture,
    /// No parameter reading (no library, or the chain was not read).
    Unread,
}

/// The vertex paint of a chain (module documentation): `switch` the drawn permutation's [`PAINT_SWITCH`], `textures`
/// the chain's texture entries as (path, parameter, depth), `dif_mod` its [`PAINT_DIFMOD`]. The nearest entry named
/// [`PAINT_TEXTURE`] is taken, a `Common_Textures.Stub` one only when there is no other.
pub fn decide_paint<'a>(
    switch: Option<bool>,
    textures: impl Iterator<Item = (&'a str, Option<&'a str>, u32)>,
    dif_mod: Option<[f32; 4]>,
) -> Result<VertexPaint, PaintSkip> {
    match switch {
        None => return Err(PaintSkip::NoSwitch),
        Some(false) => return Err(PaintSkip::SwitchOff),
        Some(true) => {}
    }
    let mut best: Option<(bool, u32, &str)> = None;
    for (path, parameter, depth) in textures {
        if !parameter.is_some_and(|p| p.eq_ignore_ascii_case(PAINT_TEXTURE)) {
            continue;
        }
        let stub = path.to_lowercase().contains("common_textures.stub.");
        if best.is_none_or(|(s, d, _)| (stub, depth) < (s, d)) {
            best = Some((stub, depth, path));
        }
    }
    let (_, _, texture) = best.ok_or(PaintSkip::NoTexture)?;
    let m = dif_mod.unwrap_or([1.0; 4]);
    Ok(VertexPaint { texture: texture.to_string(), dif_mod: [m[0], m[1], m[2]] })
}

/// Writes a slot's paint `vec4` into its material uniform: (dif_mod, 1) when `drawn`, zeros (no paint) otherwise.
pub fn set_paint(params: &mut [u8], paint: Option<&VertexPaint>, drawn: bool) {
    let v = match paint {
        Some(p) if drawn => [p.dif_mod[0], p.dif_mod[1], p.dif_mod[2], 1.0],
        _ => [0.0; 4],
    };
    if let Some(bytes) = params.get_mut(PAINT_OFFSET..PAINT_OFFSET + PAINT_BYTES) {
        for (chunk, f) in bytes.chunks_exact_mut(4).zip(v) {
            chunk.copy_from_slice(&f.to_le_bytes());
        }
    }
}

/// What the plan counted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ColourStats {
    /// Plan meshes, and those with a colour stream.
    pub meshes: usize,
    pub coloured_meshes: usize,
    /// Drawn components with override colours: used, and not used because the count is not the mesh's.
    pub overrides_used: usize,
    pub overrides_mismatched: usize,
}

impl fmt::Display for ColourStats {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} of {} plan meshes with a colour stream; {} components drawn with override colours, {} override lists \
             not used (count is not the mesh's)",
            self.coloured_meshes, self.meshes, self.overrides_used, self.overrides_mismatched
        )
    }
}

/// Lane V1-VCOLOR's part of the draw plan: each mesh's colours and each slot's paint, aligned with
/// `DrawPlan::meshes` and `DrawPlan::slots`.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PlanColours {
    pub meshes: Vec<Option<Vec<[u8; 4]>>>,
    pub paint: Vec<Result<VertexPaint, PaintSkip>>,
    pub stats: ColourStats,
}

impl PlanColours {
    /// The colours of `meshes` (from `scene`'s decoded LOD 0) and the paint of `slots` (from `library`'s chains);
    /// `stats` holds the override counts the plan made.
    pub fn build(
        scene: &Scene,
        library: Option<&MaterialLibrary>,
        slots: &[MaterialSlot],
        meshes: &[MeshData],
        mut stats: ColourStats,
    ) -> PlanColours {
        let colours: Vec<Option<Vec<[u8; 4]>>> = meshes
            .iter()
            .map(|m| match scene.meshes.get(m.path.as_str()).map(|s| &s.status) {
                Some(MeshStatus::Decoded(a)) => {
                    // Lane V2-CULL hook: the LOD the mesh was read from.
                    a.lods.get(m.lod).and_then(mesh_colours).filter(|c| c.len() == m.vertices.len())
                }
                _ => None,
            })
            .collect();
        stats.meshes = meshes.len();
        stats.coloured_meshes = colours.iter().filter(|c| c.is_some()).count();
        let paint = slots
            .iter()
            .map(|s| {
                let Some(chain) = library.and_then(|l| l.params.materials.get(s.path.as_str())) else {
                    return Err(PaintSkip::Unread);
                };
                let textures = scene.materials.get(s.path.as_str()).map(|m| m.textures.as_slice()).unwrap_or_default();
                decide_paint(
                    chain.switch(PAINT_SWITCH),
                    textures.iter().map(|t| (t.path.as_str(), t.parameter.as_deref(), t.depth)),
                    chain.vector(PAINT_DIFMOD),
                )
            })
            .collect();
        PlanColours { meshes: colours, paint, stats }
    }

    /// The paint of slot `slot`, if the plan draws one.
    pub fn paint(&self, slot: usize) -> Option<&VertexPaint> {
        self.paint.get(slot).and_then(|p| p.as_ref().ok())
    }

    /// The colours of mesh `mesh`, if it has a colour stream.
    pub fn mesh(&self, mesh: usize) -> Option<&[[u8; 4]]> {
        self.meshes.get(mesh).and_then(Option::as_deref)
    }

    /// One line: the counts and the slots by paint decision.
    pub fn summary(&self) -> String {
        let mut by: BTreeMap<String, usize> = BTreeMap::new();
        for p in &self.paint {
            let k = match p {
                Ok(_) => "painted".to_string(),
                Err(e) => format!("{e:?}"),
            };
            *by.entry(k).or_insert(0) += 1;
        }
        format!("{}; slots by vertex paint {by:?}", self.stats)
    }
}

/// What the renderer uploaded for the vertex colours.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ColourUpload {
    /// Slots drawn with vertex paint, and slots whose paint texture did not decode (drawn without paint).
    pub painted: usize,
    pub paint_failed: usize,
    /// Meshes whose colours went up with their tangents, and lighting slots carrying override colours.
    pub coloured_meshes: usize,
    pub override_slots: usize,
}

impl fmt::Display for ColourUpload {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} slots painted, {} paint textures failed to decode; {} meshes' colours uploaded, {} lighting slots with \
             override colours",
            self.painted, self.paint_failed, self.coloured_meshes, self.override_slots
        )
    }
}

/// The scene shader's vertex paint (appended to `render.rs`'s shader; module documentation). `colour` is the vertex
/// colour as R G B A, `paint` the material's paint `vec4` (w 1 where painted).
pub const SHADER: &str = r#"
// Lane V1-VCOLOR: the vertex paint layer (crate::draw::vertex_colour). By name, UNVERIFIED.
fn vertex_paint(base: vec3<f32>, texel: vec4<f32>, colour: vec4<f32>, paint: vec4<f32>) -> vec3<f32> {
    if (paint.w < 0.5) {
        return base;
    }
    return mix(base, texel.rgb * paint.rgb, clamp(colour.r, 0.0, 1.0));
}
"#;

// ------------------------------------------------------------------------------------------------- the census

/// One base material's vertex colour evidence.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct BaseEvidence {
    /// Surviving `VertexColor` expressions in `Expressions`.
    pub expressions: usize,
    /// Each material input whose walk reaches a `VertexColor` node: the input, then the `class(parameter).input`
    /// steps down to it.
    pub reached: Vec<(String, Vec<String>)>,
    /// Surviving expressions with a `VertexColor` input: `class(parameter).input`.
    pub consumers: Vec<String>,
    pub error: Option<String>,
}

fn label(node: &GraphNode) -> String {
    let class = node.class.strip_prefix("MaterialExpression").unwrap_or(&node.class);
    match &node.parameter {
        Some(p) => format!("{class}({p})"),
        None => class.to_string(),
    }
}

/// The paths from `node` down to every `VertexColor` node.
pub fn paths_to_vertex_colour(node: &GraphNode, out: &mut Vec<Vec<String>>, at: &mut Vec<String>) {
    if node.class == VERTEX_COLOR_CLASS {
        out.push(at.clone());
        return;
    }
    for (input, child) in &node.inputs {
        at.push(format!("{}.{input}", label(node)));
        paths_to_vertex_colour(child, out, at);
        at.pop();
    }
}

/// Reads base material `path`'s evidence: every input's walk, and every surviving expression.
pub fn read_base(defs: &mut DefStore, space: &mut ObjectSpace, path: &str) -> BaseEvidence {
    let mut out = BaseEvidence::default();
    if let Err(e) = read_base_into(defs, space, path, &mut out) {
        out.error = Some(e);
    }
    out
}

fn read_base_into(defs: &mut DefStore, space: &mut ObjectSpace, path: &str, out: &mut BaseEvidence) -> Result<(), String> {
    let object = ObjectPath::parse(path).map_err(|e| e.to_string())?;
    let base = defs.find(space, &object).map_err(|e| e.to_string())?.ok_or("not found")?;
    // The material's own walk: its inputs are its struct properties with an `Expression` field.
    let root = walk(defs, space, base, 0)?;
    for (input, child) in &root.inputs {
        let mut paths = Vec::new();
        paths_to_vertex_colour(child, &mut paths, &mut Vec::new());
        out.reached.extend(paths.into_iter().map(|p| (input.clone(), p)));
    }
    for e in scene::read_objects(space, base, "Expressions")?.into_iter().flatten() {
        let node = walk(defs, space, e, 0)?;
        out.expressions += usize::from(node.class == VERTEX_COLOR_CLASS);
        for (input, child) in &node.inputs {
            if child.class == VERTEX_COLOR_CLASS {
                out.consumers.push(format!("{}.{input}", label(&node)));
            }
        }
    }
    Ok(())
}

/// The census lines (`--capture`): the graph evidence by base material, the vertex paint names, the meshes with a
/// colour stream and the components with override colours, and the paint switch of the materials they draw with.
pub fn survey(
    defs: &mut DefStore,
    space: &mut ObjectSpace,
    scene: &Scene,
    library: &MaterialLibrary,
    lighting: &SceneLighting,
) -> Vec<String> {
    let mut lines = Vec::new();
    let mut bases: BTreeMap<String, usize> = BTreeMap::new();
    for (_, info) in library.materials.iter() {
        if let Some(base) = &info.base {
            *bases.entry(base.clone()).or_insert(0) += 1;
        }
    }
    let (mut expressions, mut reached, mut consumers, mut errors) = (0usize, 0usize, 0usize, 0usize);
    for (base, chains) in &bases {
        let ev = read_base(defs, space, base);
        expressions += ev.expressions;
        reached += ev.reached.len();
        consumers += ev.consumers.len();
        errors += usize::from(ev.error.is_some());
        if ev.expressions > 0 || !ev.reached.is_empty() || !ev.consumers.is_empty() {
            lines.push(format!(
                "vertex colour graph {base} ({chains} chains): {} VertexColor expressions, reached from inputs {:?}, \
                 consumers {:?}",
                ev.expressions, ev.reached, ev.consumers
            ));
        }
    }
    lines.push(format!(
        "vertex colour graph: {} base materials ({errors} unread): {expressions} VertexColor expressions survive, \
         {reached} input walks reach one, {consumers} surviving expressions take one as an input",
        bases.len()
    ));
    let mut names: BTreeMap<String, usize> = BTreeMap::new();
    for (path, chain) in library.params.materials.iter() {
        if let Some(v) = chain.switch(PAINT_SWITCH) {
            *names.entry(format!("{PAINT_SWITCH} {}", if v { "on" } else { "off" })).or_insert(0) += 1;
        }
        let scalars: Vec<String> = library
            .materials
            .get(path.as_str())
            .map(|i| i.scalars.iter().map(|(n, _)| n.to_lowercase()).collect())
            .unwrap_or_default();
        let textures: Vec<String> = scene
            .materials
            .get(path.as_str())
            .map(|m| m.textures.iter().filter_map(|t| t.parameter.as_ref().map(|p| p.to_lowercase())).collect())
            .unwrap_or_default();
        for name in [PAINT_TEXTURE, PAINT_DIFMOD].iter().chain(PAINT_UNAPPLIED) {
            if chain.vector(name).is_some() || scalars.iter().any(|s| s == name) || textures.iter().any(|t| t == name) {
                *names.entry((*name).to_string()).or_insert(0) += 1;
            }
        }
    }
    lines.push(format!("vertex colour names (chains having each): {names:?}"));
    let switch_of = |m: &str| match library.params.materials.get(m).map(|c| c.switch(PAINT_SWITCH)) {
        Some(Some(true)) => "on",
        Some(Some(false)) => "off",
        _ => "absent",
    };
    let (mut decoded, mut coloured) = (0usize, 0usize);
    let mut mesh_switch: BTreeMap<&str, usize> = BTreeMap::new();
    for (_, m) in scene.meshes.iter() {
        let MeshStatus::Decoded(asset) = &m.status else { continue };
        decoded += 1;
        if asset.lods.first().and_then(mesh_colours).is_some() {
            coloured += 1;
            for sm in m.section_materials.iter().flatten() {
                *mesh_switch.entry(switch_of(sm)).or_insert(0) += 1;
            }
        }
    }
    lines.push(format!(
        "vertex colour meshes: {decoded} decoded, {coloured} with a colour stream; their section materials' paint \
         switch {mesh_switch:?}"
    ));
    let (mut comps, mut matched) = (0usize, 0usize);
    let mut comp_switch: BTreeMap<&str, usize> = BTreeMap::new();
    for (key, light) in lighting.components.iter() {
        let Some(colours) = &light.override_colours else { continue };
        comps += 1;
        let Some(p) = scene.placements.get(key) else { continue };
        if let Some(MeshStatus::Decoded(a)) = scene.meshes.get(p.mesh.as_str()).map(|m| &m.status) {
            matched += usize::from(a.lods.first().map(|l| l.vertices.len()) == Some(colours.len()));
        }
        for m in scene.effective_materials(p).iter().flatten() {
            *comp_switch.entry(switch_of(m)).or_insert(0) += 1;
        }
    }
    for (key, p) in scene.placements.iter() {
        let painted = scene.effective_materials(p).iter().flatten().any(|m| switch_of(m) == "on");
        if !painted {
            continue;
        }
        let at = crate::draw::world_affine(&p.pose).map(|a| crate::draw::Instance::new(&a).world.apply([0.0, 0.0, 0.0, 1.0]));
        let has_override = lighting.components.get(key).is_some_and(|l| l.override_colours.is_some());
        let has_stream = matches!(scene.meshes.get(p.mesh.as_str()).map(|m| &m.status),
            Some(MeshStatus::Decoded(a)) if a.lods.first().and_then(mesh_colours).is_some());
        lines.push(format!(
            "vertex colour painted placement {} (mesh {}, colour stream {has_stream}, override {has_override}) at {:?}",
            p.path, p.mesh, at.map(|v| [v[0].round(), v[1].round(), v[2].round()])
        ));
    }
    lines.push(format!(
        "vertex colour overrides: {comps} components with override colours ({matched} match their mesh's vertex \
         count); their materials' paint switch {comp_switch:?}"
    ));
    lines
}

#[cfg(test)]
mod tests;
