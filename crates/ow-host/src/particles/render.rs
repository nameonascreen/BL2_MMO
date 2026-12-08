//! Owner: lane V4-PSYSSIM (BL2_MMO fork, visual parity plan). Sprite particles on the GPU: each emitter material's
//! look (picked by the static meshes' rules), camera-facing quads built on the CPU from the simulation each frame, and
//! one pass after the scene's blended meshes, depth-tested against the scene's depth with no depth write.
//!
//! AI-assisted (Claude Code). Written from the wgpu 30 API and the project's own readers. Decision:
//! `docs/decisions/2026-12/*-particle-simulation-and-sprites*`. **UNVERIFIED as the game's look** ("the host
//! drew this").
//!
//! **Look** ([`LookSet::choose`]): the emitter's `Material` read into the scene (`Scene::add_material`) and given a
//! [`MaterialSlot`] as a static mesh's section is: its blend mode, the diffuse candidates in the tool's order and
//! lane V0-GREY's rules, lane V1-PARAMS's tint, lane V1-TRANSLUCENT's mask-and-colour source and opacity scalar. The
//! colour texture is the first diffuse candidate that decodes; with none, the material's emissive texture candidates
//! (lane V1-EMISSIVE), drawn in the emissive colour; with none, a texture under a name in [`COLOUR_PARAMETERS`] (the
//! FX master shaders' `Emissive_GP`). A texture under a name in [`OPACITY_PARAMETERS`] (`Opc_GP`, `SubUV_Alpha`) is
//! the opacity texture, its R the alpha. With no texture at all, a diffuse constant or an emissive colour is drawn
//! untextured; else the emitter is not drawn, with the reason (several cooked textures and none named; no texture,
//! the stripped graph drawing it; and so on). **A translucent material whose only texture has no alpha channel
//! takes its opacity from that texture's R** (smoke and dust sheets cooked without alpha; lane V1-TRANSLUCENT
//! instead leaves such a mesh out). Name-based and channel readings of a stripped graph: UNVERIFIED, each counted.
//!
//! **Colour** (the material graph is stripped, so how BL2's particle materials use the particle colour is not read):
//! texel times the look's colour times the particle colour, alpha (as above) times particle alpha times the opacity
//! scalar. Translucent: alpha over. Additive: the colour times its alpha, added (so alpha-over-life fades an additive
//! sprite out). Modulate: what is behind times `lerp(1, colour, alpha)`. Masked and opaque: alpha tested against the
//! clip value, drawn without blending. Unlit: no scene light, no fog, no exposure (the host's exposure applies to lit
//! surfaces only). All UNVERIFIED readings of a stripped graph.
//!
//! **Quads** ([`build`]): a sprite of size `S` is a quad `S.x` wide and (rectangle and velocity facing) `S.y` tall,
//! times the component's scale, centred on the particle, turned by its rotation in the screen plane (UE3's sprite
//! factory as understood, UNVERIFIED: the full size, not the half). The camera's right and up are rows 0 and 1 of the
//! view-projection matrix (a perspective with no skew), so the renderer needs nothing but the matrix and the eye.
//! Sub-UV images run left to right, then top to bottom; the blend modes sample the next image too. Systems draw
//! farthest first by their origin; a system's emitters in template order; an emitter's particles by its `SortMode`.
//! A system beyond its template's `MaxDrawDistance` is not drawn (counted).

use std::collections::BTreeMap;

use ow_core::DetMap;

use super::sim::{EmitterInstance, Facing, ParticleWorld, SortMode, SubUvMethod};
use crate::draw::{MaterialSlot, pick_from};
use crate::frame::Mat4;
use crate::material::{Blend, MaterialLibrary};
use crate::scene::Scene;

/// How a look draws (the shader's mode).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Mode {
    Translucent,
    Additive,
    Modulate,
    /// Masked or opaque: alpha-tested, not blended.
    Tested,
}

impl Mode {
    pub fn of(blend: Blend) -> Mode {
        match blend {
            Blend::Translucent => Mode::Translucent,
            Blend::Additive => Mode::Additive,
            Blend::Modulate => Mode::Modulate,
            Blend::Masked | Blend::Opaque => Mode::Tested,
        }
    }
    fn index(self) -> f32 {
        match self {
            Mode::Translucent => 0.0,
            Mode::Additive => 1.0,
            Mode::Modulate => 2.0,
            Mode::Tested => 3.0,
        }
    }
}

/// Where a look's alpha comes from (the shader's `flags.z`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlphaFrom {
    /// The colour texture's alpha (1 when untextured).
    Colour,
    /// The opacity texture's R.
    OpacityR,
    /// The colour texture's R: a translucent material whose only texture has no alpha channel (UNVERIFIED reading
    /// of a stripped graph; counted).
    ColourR,
}

impl AlphaFrom {
    fn index(self) -> f32 {
        match self {
            AlphaFrom::Colour => 0.0,
            AlphaFrom::OpacityR => 1.0,
            AlphaFrom::ColourR => 2.0,
        }
    }
}

/// One material's look.
#[derive(Debug, Clone, PartialEq)]
pub struct Look {
    pub mode: Mode,
    /// Index into [`LookSet::decoded`]; `None` draws the colour untextured.
    pub texture: Option<usize>,
    /// Index into [`LookSet::decoded`] of a separate opacity texture.
    pub opacity: Option<usize>,
    pub alpha: AlphaFrom,
    /// RGB multiplier and the opacity scalar.
    pub colour: [f32; 4],
    pub clip: f32,
    /// Lane V4-MAPFX: alpha times a round falloff from the quad's centre (the shader's `flags.w`): a host stand-in
    /// for the mask a stripped graph applies, for a look with no texture or an opaque tiling texture
    /// (`placed::needs_falloff`). UNVERIFIED.
    pub falloff: bool,
    /// What it draws from, or why not.
    pub outcome: Result<&'static str, String>,
}

impl Look {
    pub fn refused(why: &str) -> Look {
        Look {
            mode: Mode::Translucent,
            texture: None,
            opacity: None,
            alpha: AlphaFrom::Colour,
            colour: [1.0; 4],
            clip: 0.0,
            falloff: false,
            outcome: Err(why.to_string()),
        }
    }
}

/// Texture parameters read as a particle material's opacity texture (folded names: the FX master shaders'
/// `Opc_GP`, a `SubUV_Alpha` sheet, lane V1-TRANSLUCENT's mask names). Name-based, UNVERIFIED.
pub const OPACITY_PARAMETERS: &[&str] = &["opc_gp", "subuv_alpha", "mask", "p_opacity", "opacitymask", "opacity"];
/// Texture parameters read as a particle material's colour texture when the diffuse and emissive rules name none
/// (folded names: the FX master shaders' `Emissive_GP`). Name-based, UNVERIFIED.
pub const COLOUR_PARAMETERS: &[&str] = &["emissive_gp"];

/// The looks of every emitter material, and the textures they decoded.
#[derive(Default)]
pub struct LookSet {
    pub looks: BTreeMap<String, Look>,
    pub decoded: Vec<ow_assets::texture::TextureAsset>,
    by_path: DetMap<String, Option<usize>>,
    pub textures_failed: usize,
    /// Lane V4-MAPFX hook: by emitter material key, the SubUV grid (horizontal, vertical images) of an emitter that
    /// draws it, for `placed::pick_unnamed`; and the grid of the material being chosen.
    pub grids: BTreeMap<String, (u32, u32)>,
    grid: Option<(u32, u32)>,
    /// Lane V4-PSYSTYPES hook: mesh emitters' meshes by the reader's path (`types::ParticleMesh`).
    pub meshes: BTreeMap<String, std::sync::Arc<super::types::ParticleMesh>>,
}

fn opaque(t: &ow_assets::texture::TextureAsset) -> bool {
    t.mips.iter().find(|m| m.width > 0).is_some_and(|m| m.rgba.chunks_exact(4).all(|p| p[3] == 255))
}

impl LookSet {
    fn fetch(
        &mut self,
        path: &str,
        decode: &mut dyn FnMut(&str) -> Result<ow_assets::texture::TextureAsset, String>,
    ) -> Option<usize> {
        if let Some(hit) = self.by_path.get(path) {
            return *hit;
        }
        let got = match decode(path) {
            Ok(t) if t.mips.iter().any(|m| m.width > 0 && m.height > 0) => {
                self.decoded.push(t);
                Some(self.decoded.len() - 1)
            }
            _ => {
                self.textures_failed += 1;
                None
            }
        };
        self.by_path.insert(path.to_string(), got);
        got
    }

    /// Picks the look of each of `materials` (module documentation): `(key, scene path)`, the key the emitter names
    /// (its `Material` as the particle reader gives it) and the material's path in `scene` (`None`: not read into it).
    /// Call while the store and scene are alive.
    pub fn choose(
        &mut self,
        materials: &[(String, Option<String>)],
        scene: &Scene,
        library: &MaterialLibrary,
        decode: &mut dyn FnMut(&str) -> Result<ow_assets::texture::TextureAsset, String>,
    ) {
        for (key, path) in materials {
            if self.looks.contains_key(key) {
                continue;
            }
            self.grid = self.grids.get(key).copied(); // Lane V4-MAPFX hook
            let look = match path {
                Some(path) => self.one(path, scene, library, decode),
                None => Look::refused("material not found in the store"),
            };
            self.looks.insert(key.clone(), look);
        }
    }

    fn first_named(
        &mut self,
        read: &crate::scene::SceneMaterial,
        names: &[&str],
        decode: &mut dyn FnMut(&str) -> Result<ow_assets::texture::TextureAsset, String>,
    ) -> Option<usize> {
        let mut named: Vec<&crate::scene::MaterialTexture> = read
            .textures
            .iter()
            .filter(|t| !t.path.to_lowercase().contains("common_textures.stub."))
            .filter(|t| t.parameter.as_deref().is_some_and(|p| names.contains(&p.to_lowercase().as_str())))
            .collect();
        named.sort_by_key(|t| t.depth);
        named.into_iter().map(|t| t.path.clone()).collect::<Vec<_>>().into_iter().find_map(|p| self.fetch(&p, decode))
    }

    fn one(
        &mut self,
        path: &str,
        scene: &Scene,
        library: &MaterialLibrary,
        decode: &mut dyn FnMut(&str) -> Result<ow_assets::texture::TextureAsset, String>,
    ) -> Look {
        use crate::material::emissive::EmissiveSource;
        let Some(read) = scene.materials.get(path) else {
            return Look::refused("material not read into the scene");
        };
        let slot = MaterialSlot::of(path, read, Some(library));
        let mut look = Look::refused("");
        look.mode = Mode::of(slot.blend);
        look.clip = slot.clip;
        look.colour[3] = slot.translucent.opacity.unwrap_or(1.0);
        // Lane V1-TRANSLUCENT's mask-and-colour source: the colour, with the mask's R as alpha.
        if slot.translucent.masked() {
            if let Some(i) = slot.translucent.source.as_ref().and_then(|s| s.texture()).and_then(|t| self.fetch(t, decode)) {
                look.opacity = Some(i);
                look.alpha = AlphaFrom::OpacityR;
                look.colour[..3].copy_from_slice(&slot.translucent.colour().unwrap_or([1.0; 3]));
                look.outcome = Ok("material colour with a mask texture");
                return look;
            }
        }
        // The colour texture: the diffuse rules, then the emissive candidates, then the named colour parameters.
        let mut colour_from = "";
        let mut failed: Vec<String> = Vec::new();
        while let Some(pick) = pick_from(&slot.diffuse, &|p| !failed.iter().any(|f| f == p)) {
            let pick = pick.path.clone();
            match self.fetch(&pick, decode) {
                Some(i) => {
                    look.texture = Some(i);
                    look.colour[..3].copy_from_slice(&slot.tint);
                    colour_from = "diffuse texture";
                    break;
                }
                None => failed.push(pick),
            }
        }
        let source = crate::material::emissive::slot_source(scene, Some(library), path);
        if look.texture.is_none() {
            let mut failed: Vec<String> = Vec::new();
            while let Some(pick) = pick_from(source.candidates(), &|p| !failed.iter().any(|f| f == p)) {
                let pick = pick.path.clone();
                match self.fetch(&pick, decode) {
                    Some(i) => {
                        look.texture = Some(i);
                        if let EmissiveSource::Texture { colour, .. } = &source {
                            look.colour[..3].copy_from_slice(colour);
                        }
                        colour_from = "emissive texture";
                        break;
                    }
                    None => failed.push(pick),
                }
            }
        }
        if look.texture.is_none()
            && let Some(i) = self.first_named(read, COLOUR_PARAMETERS, decode)
        {
            look.texture = Some(i);
            colour_from = "named colour texture";
        }
        // The opacity texture, when a parameter names one apart from the colour texture.
        let opacity = self.first_named(read, OPACITY_PARAMETERS, decode).filter(|o| Some(*o) != look.texture);
        let colour_has_alpha = look.texture.and_then(|i| self.decoded.get(i)).is_some_and(|t| !opaque(t));
        match (look.texture, opacity) {
            (Some(_), Some(o)) => {
                look.opacity = Some(o);
                look.alpha = AlphaFrom::OpacityR;
                look.outcome = Ok(match colour_from {
                    "diffuse texture" => "diffuse texture with a named opacity texture",
                    "emissive texture" => "emissive texture with a named opacity texture",
                    _ => "named colour and opacity textures",
                });
            }
            (None, Some(o)) => {
                look.opacity = Some(o);
                look.alpha = AlphaFrom::OpacityR;
                look.outcome = Ok("named opacity texture in the material colour");
            }
            (Some(_), None) if colour_has_alpha || look.mode != Mode::Translucent => {
                look.outcome = Ok(match colour_from {
                    "diffuse texture" => "diffuse texture",
                    "emissive texture" => "emissive texture",
                    _ => "named colour texture",
                });
            }
            (Some(_), None) => {
                look.alpha = AlphaFrom::ColourR;
                look.outcome = Ok("texture with no alpha channel, opacity from its R");
            }
            (None, None) => match (&source, slot.constant) {
                (_, Some(c)) => {
                    look.colour[..3].copy_from_slice(&c);
                    look.outcome = Ok("diffuse constant, untextured");
                }
                (EmissiveSource::Constant(c) | EmissiveSource::Vector(_, c), None) => {
                    look.colour[..3].copy_from_slice(c);
                    look.outcome = Ok("emissive colour, untextured");
                }
                // Lane V4-MAPFX hook: a material with no named colour texture, picked from package evidence
                // (`placed::pick_unnamed`; UNVERIFIED, counted by rule).
                _ if let Some(pick) = super::placed::pick_unnamed(
                    &read.textures.iter().map(|t| (t.parameter.clone().unwrap_or_default(), t.path.clone())).collect::<Vec<_>>(),
                    library.materials.get(path).map_or(&[][..], |i| i.cooked_textures.as_slice()),
                    &library.materials.get(path).map_or(Vec::new(), |i| i.expression_classes.clone()),
                    self.grid,
                ) =>
                {
                    match pick.texture().map(|t| t.to_string()) {
                        Some(t) => match self.fetch(&t, decode) {
                            Some(i) => {
                                look.texture = Some(i);
                                let has_alpha = self.decoded.get(i).is_some_and(|t| !opaque(t));
                                if look.mode == Mode::Translucent && !has_alpha {
                                    look.alpha = AlphaFrom::ColourR;
                                }
                                look.falloff = super::placed::needs_falloff(Some(&t), has_alpha);
                                look.outcome = Ok(pick.label());
                            }
                            None => look.outcome = Err("unnamed pick did not decode".into()),
                        },
                        None => {
                            look.falloff = true;
                            look.outcome = Ok(pick.label());
                        }
                    }
                }
                _ => {
                    let cooked = library.materials.get(path).map_or(0, |i| i.cooked_textures.len());
                    look.outcome = Err(if !slot.diffuse.is_empty() || !source.candidates().is_empty() {
                        "no candidate decoded".into()
                    } else if cooked > 1 {
                        "several cooked textures, none named".into()
                    } else if read.textures.iter().all(|t| t.path.to_lowercase().contains("common_textures.stub.")) && cooked == 0 {
                        "no texture (the stripped graph draws it)".into()
                    } else {
                        "no texture candidate".into()
                    });
                }
            },
        }
        look
    }

    /// Looks by outcome, for the census.
    pub fn census(&self) -> BTreeMap<String, usize> {
        let mut out = BTreeMap::new();
        for l in self.looks.values() {
            let key = match &l.outcome {
                Ok(s) => format!("drawn {:?}: {s}", l.mode),
                Err(e) => format!("not drawn: {e}"),
            };
            *out.entry(key).or_default() += 1;
        }
        out
    }

    pub fn drawable(&self, material: Option<&str>) -> Option<&Look> {
        self.looks.get(material?).filter(|l| l.outcome.is_ok())
    }
}

/// One vertex: position (uu, world), the sub-UV coordinates of this image and the next, the particle colour, and
/// the blend between the two images.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Vertex {
    pub position: [f32; 3],
    pub uv: [f32; 2],
    pub uv_next: [f32; 2],
    pub colour: [f32; 4],
    pub blend: f32,
}

pub const VERTEX_BYTES: usize = 12 * 4;

impl Vertex {
    fn bytes(&self, out: &mut Vec<u8>) {
        for v in self.position.iter().chain(&self.uv).chain(&self.uv_next).chain(&self.colour).chain([&self.blend]) {
            out.extend_from_slice(&v.to_le_bytes());
        }
    }
}

/// One draw: a look and a range of quads.
#[derive(Debug, Clone, PartialEq)]
pub struct Range {
    pub material: String,
    pub first_quad: u32,
    pub quads: u32,
}

/// What a frame's build drew and left out.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FrameCounts {
    pub systems_drawn: usize,
    pub systems_culled: usize,
    pub particles_alive: usize,
    pub particles_drawn: usize,
    /// Particles of emitters with no drawable look.
    pub particles_no_look: usize,
    /// Particles beyond an emitter's `MaxDrawCount`.
    pub particles_over_max_draw: usize,
    /// Lane V4-PSYSTYPES hook: what mesh, beam and trail emitters drew.
    pub types: super::types::TypeCounts,
}

/// Lane V4-PSYSTYPES hook: the frame's vertex stream as typed emitters append to it.
#[derive(Debug, Default)]
pub struct FrameDraw {
    pub vertices: Vec<Vertex>,
    pub ranges: Vec<Range>,
    pub types: super::types::TypeCounts,
}

impl FrameDraw {
    pub fn quads(&self) -> u32 {
        (self.vertices.len() / 4) as u32
    }
    /// Closes a range of look `key` from quad `first` to the end (merged into the last range when it continues it).
    pub fn push_range(&mut self, key: &str, first: u32) {
        let quads = self.quads() - first;
        if quads == 0 {
            return;
        }
        match self.ranges.last_mut() {
            Some(last) if last.material == key && last.first_quad + last.quads == first => last.quads += quads,
            _ => self.ranges.push(Range { material: key.to_string(), first_quad: first, quads }),
        }
    }
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn norm(a: [f32; 3]) -> Option<[f32; 3]> {
    let l = dot(a, a).sqrt();
    (l > 1e-6).then(|| [a[0] / l, a[1] / l, a[2] / l])
}
fn madd(a: [f32; 3], b: [f32; 3], s: f32) -> [f32; 3] {
    [a[0] + b[0] * s, a[1] + b[1] * s, a[2] + b[2] * s]
}

/// The camera's right and up in world space: rows 0 and 1 of `view_proj`, normalised (module documentation).
pub fn camera_axes(view_proj: &Mat4) -> ([f32; 3], [f32; 3]) {
    let c = &view_proj.cols;
    let row = |r: usize| [c[0][r], c[1][r], c[2][r]];
    (norm(row(0)).unwrap_or([0.0, 1.0, 0.0]), norm(row(1)).unwrap_or([0.0, 0.0, 1.0]))
}

/// The sub-UV rectangle of image `index` of an `h` x `v` sheet: (u0, v0, du, dv).
pub fn image_rect(index: u32, h: u32, v: u32) -> [f32; 4] {
    let (h, v) = (h.max(1), v.max(1));
    let i = index.min(h * v - 1);
    [(i % h) as f32 / h as f32, (i / h) as f32 / v as f32, 1.0 / h as f32, 1.0 / v as f32]
}

/// The order an emitter's particles draw in, by its sort mode (`MaxDrawCount` applied first, in array order).
fn order(e: &EmitterInstance, eye: [f32; 3], world: &dyn Fn([f32; 3]) -> [f32; 3], max: usize) -> Vec<usize> {
    let n = e.particles.len().min(max);
    let mut idx: Vec<usize> = (0..n).collect();
    match e.program.sort {
        SortMode::None => {}
        SortMode::BackToFront => {
            let d: Vec<f32> = idx
                .iter()
                .map(|&i| {
                    let p = sub(world(e.particles[i].location), eye);
                    dot(p, p)
                })
                .collect();
            idx.sort_by(|a, b| d[*b].total_cmp(&d[*a]).then(a.cmp(b)));
        }
        SortMode::OldestFirst => idx.sort_by(|a, b| e.particles[*b].age.total_cmp(&e.particles[*a].age).then(a.cmp(b))),
        SortMode::NewestFirst => idx.sort_by(|a, b| e.particles[*a].age.total_cmp(&e.particles[*b].age).then(a.cmp(b))),
    }
    idx
}

/// Builds every drawable particle's quad for a camera at `eye` with `view_proj` (module documentation): vertices
/// (four per quad: top left, top right, bottom right, bottom left) and the draw ranges, in draw order.
pub fn build(world: &ParticleWorld, looks: &LookSet, view_proj: &Mat4, eye: [f32; 3]) -> (Vec<Vertex>, Vec<Range>, FrameCounts) {
    let (cam_right, cam_up) = camera_axes(view_proj);
    let mut counts = FrameCounts::default();
    let mut order_sys: Vec<(f32, usize)> = Vec::new();
    for (i, s) in world.systems.iter().enumerate() {
        let alive: usize = s.emitters.iter().map(|e| e.particles.len()).sum();
        counts.particles_alive += alive;
        let d = sub(s.at.origin(), eye);
        let d2 = dot(d, d);
        if s.max_draw_distance > 0.0 && d2 > s.max_draw_distance * s.max_draw_distance {
            if alive > 0 {
                counts.systems_culled += 1;
            }
            continue;
        }
        if alive > 0 {
            order_sys.push((d2, i));
        }
    }
    order_sys.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    let mut vertices = Vec::new();
    let mut ranges: Vec<Range> = Vec::new();
    for (_, si) in order_sys {
        let s = &world.systems[si];
        counts.systems_drawn += 1;
        let at = s.at;
        let comp_scale = at.scale();
        for e in &s.emitters {
            let p = &e.program;
            // Lane V4-PSYSTYPES hook: mesh, beam and trail emitters draw through `types::build_emitter`.
            if p.types.typed() {
                let mut d = FrameDraw { vertices: std::mem::take(&mut vertices), ranges: std::mem::take(&mut ranges), types: std::mem::take(&mut counts.types) };
                super::types::build_emitter(e, s, looks, eye, &mut d);
                (vertices, ranges, counts.types) = (d.vertices, d.ranges, d.types);
                continue;
            }
            let Some(look_material) = p.material.as_deref().filter(|m| looks.drawable(Some(m)).is_some()) else {
                counts.particles_no_look += e.particles.len();
                continue;
            };
            let local = p.local_space;
            let to_world = |l: [f32; 3]| if local { at.point(l) } else { l };
            let max = p.max_draw.map_or(usize::MAX, |m| m as usize);
            counts.particles_over_max_draw += e.particles.len().saturating_sub(max);
            let idx = order(e, eye, &to_world, max);
            let first = (vertices.len() / 4) as u32;
            let [h, v] = p.sub_images;
            let images = h * v;
            let use_sub = p.sub_uv != SubUvMethod::None && images > 1;
            for i in idx {
                let q = &e.particles[i];
                let centre = to_world(q.location);
                let sx = q.size[0] * comp_scale[0];
                let sy = match p.facing {
                    Facing::Square => q.size[0] * comp_scale[0],
                    _ => q.size[1] * comp_scale[1],
                };
                let (mut right, mut up) = (cam_right, cam_up);
                let mut rotate = true;
                match p.facing {
                    Facing::Velocity => {
                        let vel = if local { at.direction(q.velocity) } else { q.velocity };
                        let to_eye = sub(eye, centre);
                        if let (Some(u), Some(_)) = (norm(vel), norm(to_eye))
                            && let Some(r) = norm(cross(u, to_eye))
                        {
                            up = u;
                            right = r;
                            rotate = false;
                        }
                    }
                    Facing::Axis { axis, negative } => {
                        let (r, u) = match axis {
                            0 => ([0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
                            1 => ([1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
                            _ => ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
                        };
                        let r = if negative { [-r[0], -r[1], -r[2]] } else { r };
                        right = norm(at.rotate(r)).unwrap_or(r);
                        up = norm(at.rotate(u)).unwrap_or(u);
                    }
                    Facing::Square | Facing::Rectangle => {}
                }
                if rotate && q.rotation != 0.0 {
                    let (sn, cs) = q.rotation.sin_cos();
                    let r2 = [0, 1, 2].map(|k| right[k] * cs + up[k] * sn);
                    let u2 = [0, 1, 2].map(|k| up[k] * cs - right[k] * sn);
                    right = r2;
                    up = u2;
                }
                let (rect, next, blend) = if use_sub {
                    let image = q.image.max(0.0);
                    let base = image.floor() as u32;
                    let blend = match p.sub_uv {
                        SubUvMethod::LinearBlend => image.fract(),
                        _ => 0.0,
                    };
                    (image_rect(base, h, v), image_rect((base + 1).min(images - 1), h, v), blend)
                } else {
                    ([0.0, 0.0, 1.0, 1.0], [0.0, 0.0, 1.0, 1.0], 0.0)
                };
                for (cx, cy) in [(-0.5f32, 0.5f32), (0.5, 0.5), (0.5, -0.5), (-0.5, -0.5)] {
                    let pos = madd(madd(centre, right, cx * sx), up, cy * sy);
                    let (u, w) = (cx + 0.5, 0.5 - cy);
                    vertices.push(Vertex {
                        position: pos,
                        uv: [rect[0] + u * rect[2], rect[1] + w * rect[3]],
                        uv_next: [next[0] + u * next[2], next[1] + w * next[3]],
                        colour: q.colour,
                        blend,
                    });
                }
                counts.particles_drawn += 1;
            }
            let quads = (vertices.len() / 4) as u32 - first;
            if quads > 0 {
                match ranges.last_mut() {
                    Some(last) if last.material == look_material && last.first_quad + last.quads == first => last.quads += quads,
                    _ => ranges.push(Range { material: look_material.to_string(), first_quad: first, quads }),
                }
            }
        }
    }
    (vertices, ranges, counts)
}

/// The sprite shader.
pub const SHADER: &str = r#"
struct Globals { view_proj: mat4x4<f32> };
@group(0) @binding(0) var<uniform> globals: Globals;
// colour: rgb multiplier and opacity; flags: (mode, clip, alpha source, 0). Modes: 0 translucent, 1 additive,
// 2 modulate, 3 alpha-tested. Alpha sources: 0 the colour texture's alpha, 1 the opacity texture's R, 2 the colour
// texture's R.
struct Look { colour: vec4<f32>, flags: vec4<f32> };
@group(1) @binding(0) var sprite: texture_2d<f32>;
@group(1) @binding(1) var sprite_sampler: sampler;
@group(1) @binding(2) var<uniform> look: Look;
@group(1) @binding(3) var sprite_opacity: texture_2d<f32>;

struct VIn {
    @location(0) position: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) uv_next: vec2<f32>,
    @location(3) colour: vec4<f32>,
    @location(4) blend: f32,
};
struct VOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) uv_next: vec2<f32>,
    @location(2) colour: vec4<f32>,
    @location(3) blend: f32,
    // Lane V4-MAPFX: the corner's place on its quad (0..1), for the falloff.
    @location(4) quad: vec2<f32>,
};

@vertex
fn vs_sprite(v: VIn, @builtin(vertex_index) index: u32) -> VOut {
    var out: VOut;
    // Lane V4-MAPFX: corners are written (0,0), (1,0), (1,1), (0,1) per quad (`build`).
    let corner = index % 4u;
    out.quad = vec2<f32>(select(0.0, 1.0, corner == 1u || corner == 2u), select(0.0, 1.0, corner >= 2u));
    out.clip = globals.view_proj * vec4<f32>(v.position, 1.0);
    out.uv = v.uv;
    out.uv_next = v.uv_next;
    out.colour = v.colour;
    out.blend = v.blend;
    return out;
}

@fragment
fn fs_sprite(in: VOut) -> @location(0) vec4<f32> {
    let a = textureSample(sprite, sprite_sampler, in.uv);
    let b = textureSample(sprite, sprite_sampler, in.uv_next);
    let t = mix(a, b, in.blend);
    let o = mix(textureSample(sprite_opacity, sprite_sampler, in.uv), textureSample(sprite_opacity, sprite_sampler, in.uv_next), in.blend);
    var alpha = t.a;
    if (look.flags.z > 1.5) {
        alpha = t.r;
    } else if (look.flags.z > 0.5) {
        alpha = o.r;
    }
    if (look.flags.w > 0.5) {
        // Lane V4-MAPFX: the round falloff stand-in, over the quad.
        let r = clamp(1.0 - length(in.quad * 2.0 - vec2<f32>(1.0)), 0.0, 1.0);
        alpha = alpha * r * r;
    }
    var c = vec4<f32>(t.rgb * look.colour.rgb, alpha) * in.colour;
    c.a = clamp(c.a * look.colour.a, 0.0, 1.0);
    let mode = look.flags.x;
    if (mode > 2.5) {
        if (c.a < look.flags.y) {
            discard;
        }
        return vec4<f32>(max(c.rgb, vec3<f32>(0.0)), 1.0);
    }
    if (mode > 1.5) {
        return vec4<f32>(mix(vec3<f32>(1.0), max(c.rgb, vec3<f32>(0.0)), c.a), 1.0);
    }
    if (mode > 0.5) {
        return vec4<f32>(max(c.rgb, vec3<f32>(0.0)) * c.a, 0.0);
    }
    return vec4<f32>(max(c.rgb, vec3<f32>(0.0)), c.a);
}
"#;

/// The GPU side: pipelines by mode, one bind group per drawable look, and the frame's vertex and index buffers.
pub struct ParticleGpu {
    pipelines: BTreeMap<Mode, wgpu::RenderPipeline>,
    /// Lane V4-PSYSTYPES hook: alpha-tested typed draws (mesh particles) write depth.
    tested_depth: Option<wgpu::RenderPipeline>,
    globals: wgpu::Buffer,
    globals_group: wgpu::BindGroup,
    /// By look key: its mode, its bind group, and whether it is a typed draw (lane V4-PSYSTYPES).
    groups: BTreeMap<String, (Mode, wgpu::BindGroup, bool)>,
    vertices: Option<(wgpu::Buffer, u64)>,
    indices: Option<(wgpu::Buffer, u32)>,
    /// BL2_MMO fork: the vertex bytes' buffer, kept between frames so it is not reallocated each frame.
    scratch: Vec<u8>,
    /// Textures that did not upload (no mip fits the device).
    pub textures_not_uploaded: usize,
}

impl ParticleGpu {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, looks: &mut LookSet) -> ParticleGpu {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("particle sprites"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let uniform = |binding, visibility| wgpu::BindGroupLayoutEntry {
            binding,
            visibility,
            ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
            count: None,
        };
        let globals_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("particle globals"),
            entries: &[uniform(0, wgpu::ShaderStages::VERTEX)],
        });
        let look_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("particle look"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                uniform(2, wgpu::ShaderStages::FRAGMENT),
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("particle sprites"),
            bind_group_layouts: &[Some(&globals_layout), Some(&look_layout)],
            immediate_size: 0,
        });
        let attributes = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2, 2 => Float32x2, 3 => Float32x4, 4 => Float32];
        let buffers = [Some(wgpu::VertexBufferLayout {
            array_stride: VERTEX_BYTES as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &attributes,
        })];
        let mut pipelines = BTreeMap::new();
        let mut tested_depth = None;
        // Lane V4-PSYSTYPES hook: a fifth pass, alpha-tested with depth write, for typed draws.
        for (mode, write_depth) in [(Mode::Translucent, false), (Mode::Additive, false), (Mode::Modulate, false), (Mode::Tested, false), (Mode::Tested, true)] {
            let colour = |src, dst| wgpu::BlendComponent { src_factor: src, dst_factor: dst, operation: wgpu::BlendOperation::Add };
            let blend = match mode {
                Mode::Translucent => wgpu::BlendState::ALPHA_BLENDING,
                Mode::Additive => wgpu::BlendState {
                    color: colour(wgpu::BlendFactor::One, wgpu::BlendFactor::One),
                    alpha: colour(wgpu::BlendFactor::Zero, wgpu::BlendFactor::One),
                },
                Mode::Modulate => wgpu::BlendState {
                    color: colour(wgpu::BlendFactor::Dst, wgpu::BlendFactor::Zero),
                    alpha: colour(wgpu::BlendFactor::Zero, wgpu::BlendFactor::One),
                },
                Mode::Tested => wgpu::BlendState::REPLACE,
            };
            let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("particle sprites"),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_sprite"),
                    compilation_options: Default::default(),
                    buffers: &buffers,
                },
                primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleList, cull_mode: None, ..Default::default() },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: crate::render::DEPTH_FORMAT,
                    depth_write_enabled: Some(write_depth),
                    // Reverse-Z, as the scene's blended passes.
                    depth_compare: Some(wgpu::CompareFunction::Greater),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_sprite"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: crate::post::chain::SCENE_FORMAT,
                        blend: Some(blend),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            });
            if write_depth {
                tested_depth = Some(pipeline);
            } else {
                pipelines.insert(mode, pipeline);
            }
        }
        let globals = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("particle globals"),
            size: 64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let globals_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("particle globals"),
            layout: &globals_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() }],
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("particle sprite"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        // Lane V4-PSYSTYPES hook: typed draws (mesh UVs, tiled beams and trails) sample with a repeating address.
        let repeat_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("particle typed"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            address_mode_w: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let max = device.limits().max_texture_dimension_2d;
        let mut not_uploaded = 0usize;
        let views: Vec<Option<wgpu::TextureView>> = looks
            .decoded
            .iter()
            .map(|t| {
                let chain = crate::render::mip_chain(t, max);
                if chain.is_empty() {
                    not_uploaded += 1;
                    return None;
                }
                let levels: Vec<(u32, u32, &[u8])> =
                    chain.iter().map(|&i| (t.mips[i].width, t.mips[i].height, t.mips[i].rgba.as_slice())).collect();
                let srgb = crate::colour::space_of(t).is_srgb();
                Some(crate::render::upload_rgba(device, queue, &levels, srgb).create_view(&Default::default()))
            })
            .collect();
        // The decoded copies are on the GPU now.
        looks.decoded.iter_mut().for_each(|t| t.mips.clear());
        let white = crate::render::upload_rgba(device, queue, &[(1, 1, &[255, 255, 255, 255][..])], false)
            .create_view(&Default::default());
        let mut groups = BTreeMap::new();
        for (path, look) in &mut looks.looks {
            if look.outcome.is_err() {
                continue;
            }
            let view_of = |t: Option<usize>| match t {
                Some(i) => views.get(i).and_then(Option::as_ref),
                None => Some(&white),
            };
            let (Some(view), Some(opacity_view)) = (view_of(look.texture), view_of(look.opacity)) else {
                look.outcome = Err("texture did not upload".into());
                continue;
            };
            let mut bytes = Vec::with_capacity(32);
            for v in look.colour.into_iter().chain([look.mode.index(), look.clip, look.alpha.index(), if look.falloff { 1.0 } else { 0.0 }]) {
                bytes.extend_from_slice(&v.to_le_bytes());
            }
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("particle look"),
                size: 32,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            queue.write_buffer(&buffer, 0, &bytes);
            let typed = path.starts_with(super::types::TYPED_KEY);
            let sampler = if typed { &repeat_sampler } else { &sampler };
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("particle look"),
                layout: &look_layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(view) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(sampler) },
                    wgpu::BindGroupEntry { binding: 2, resource: buffer.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(opacity_view) },
                ],
            });
            groups.insert(path.clone(), (look.mode, group, typed));
        }
        ParticleGpu { pipelines, tested_depth, globals, globals_group, groups, vertices: None, indices: None, scratch: Vec::new(), textures_not_uploaded: not_uploaded }
    }

    /// Draws `vertices` by `ranges` into `target` (the scene's HDR colour) against `depth` (read only).
    #[allow(clippy::too_many_arguments)]
    pub fn encode(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        depth: &wgpu::TextureView,
        view_proj: &Mat4,
        vertices: &[Vertex],
        ranges: &[Range],
    ) {
        if vertices.is_empty() || ranges.is_empty() {
            return;
        }
        let mut m = Vec::with_capacity(64);
        for c in &view_proj.cols {
            for v in c {
                m.extend_from_slice(&v.to_le_bytes());
            }
        }
        queue.write_buffer(&self.globals, 0, &m);
        let mut bytes = std::mem::take(&mut self.scratch);
        bytes.clear();
        bytes.reserve(vertices.len() * VERTEX_BYTES);
        for v in vertices {
            v.bytes(&mut bytes);
        }
        let need = bytes.len() as u64;
        if self.vertices.as_ref().is_none_or(|(_, cap)| *cap < need) {
            let cap = need.next_power_of_two().max(4096);
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("particle vertices"),
                size: cap,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.vertices = Some((buffer, cap));
        }
        let quads = (vertices.len() / 4) as u32;
        if self.indices.as_ref().is_none_or(|(_, cap)| *cap < quads) {
            let cap = quads.next_power_of_two().max(256);
            let mut idx = Vec::with_capacity(cap as usize * 6 * 4);
            for q in 0..cap {
                let b = q * 4;
                for i in [b, b + 1, b + 2, b, b + 2, b + 3] {
                    idx.extend_from_slice(&i.to_le_bytes());
                }
            }
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("particle indices"),
                size: idx.len() as u64,
                usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            queue.write_buffer(&buffer, 0, &idx);
            self.indices = Some((buffer, cap));
        }
        let (Some((vbuf, _)), Some((ibuf, _))) = (&self.vertices, &self.indices) else {
            self.scratch = bytes;
            return;
        };
        queue.write_buffer(vbuf, 0, &bytes);
        self.scratch = bytes;
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("particle sprites"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
            })],
            // Lane V4-PSYSTYPES hook: depth loaded and stored, so alpha-tested mesh particles can write it (the sprite
            // pipelines still do not).
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: depth,
                depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        pass.set_bind_group(0, &self.globals_group, &[]);
        pass.set_vertex_buffer(0, vbuf.slice(..));
        pass.set_index_buffer(ibuf.slice(..), wgpu::IndexFormat::Uint32);
        let mut bound: Option<(Mode, bool)> = None;
        for r in ranges {
            let Some((mode, group, typed)) = self.groups.get(&r.material) else { continue };
            // Lane V4-PSYSTYPES hook: alpha-tested typed draws take the depth-writing pipeline.
            let depth = *typed && *mode == Mode::Tested;
            let pipeline = if depth { self.tested_depth.as_ref() } else { self.pipelines.get(mode) };
            let Some(pipeline) = pipeline else { continue };
            if bound != Some((*mode, depth)) {
                pass.set_pipeline(pipeline);
                bound = Some((*mode, depth));
            }
            pass.set_bind_group(1, group, &[]);
            pass.draw_indexed(r.first_quad * 6..(r.first_quad + r.quads) * 6, 0, 0..1);
        }
    }
}
