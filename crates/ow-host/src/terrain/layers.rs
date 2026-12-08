//! Owner: lane V2-TERRAINLAYERS (BL2_MMO fork, visual parity plan). Terrain drawn with all its layers blended by
//! their weight maps, in the terrain's own shader pass, instead of its first layer's material alone.
//!
//! AI-assisted (Claude Code). Written from the wgpu 30 API and `tools/prepare_terrain.py`'s
//! `terrain_weighted_sum_v2` rule, not from any listing. Decision: `docs/decisions/2026-12/2026-12-06-*-terrain-layers-*`.
//!
//! **What is read** (`ow_assets::scene::TerrainActor`): every `Layers` entry with its setup's terrain materials (each
//! one's `Material` and `LocalToMapping`), and the cooked weighted materials after the height and flag arrays
//! (`ow_assets::terrain::read_weighted_maps`): per entry a terrain material, its weights on the weight grid
//! (`NumPatches x WeightmapTesselationLevel + 1` per axis) and the `TerrainWeightMapTexture` paired with it.
//!
//! **The plan** ([`plan_blend`]): one [`BlendLayer`] per weighted material whose terrain material is in a layer (the
//! first layer material with the same path), in the cooked order, up to [`MAX_LAYERS`]. Its colour is that layer
//! material's `Material` as a plan slot (its diffuse, picked as every other slot's is); its mapping is the
//! `LocalToMapping` rows (below).
//!
//! **The weights.** At upload each weight map texture is decoded (lane V0-COLOUR: `TerrainWeightMapTexture` decodes
//! linear) and its red channel cropped to the weight grid from texel (0, 0); where that equals the cooked bytes it is
//! used ("from the texture"), otherwise the cooked bytes are (counted). `tools/terrain_decode.py` found them equal on
//! all 31 Sanctuary weights; the game's own source of weights at draw time is **UNVERIFIED**.
//!
//! **The mapping.** Each layer's texel is sampled at `u = (x, y, z, 1) . U`, `v = (x, y, z, 1) . V`, the actor's local
//! position in patch units (`(h - 32768) / 128` for z). `U`, `V` come from the terrain material's cooked
//! `LocalToMapping` (`U = (XPlane.X, YPlane.X, ZPlane.X, WPlane.X)`, `V` the `.Y` entries) where it holds any non-zero
//! entry; on the installed Sanctuary terrains it is all zero (not cooked), so they come from the mapping properties
//! ([`property_rows`]: the `MappingType` plane, divided by `MappingScale`, turned by `MappingRotation`, panned). That
//! reading of the properties is the host's own and **UNVERIFIED**, and so is drawing `TMT_Auto` (every installed
//! Sanctuary layer) as the XY plane. The old single-layer path tiled once per patch (its scale came from the zero
//! matrix, so it fell back to 1).
//!
//! **The blend** (per pixel, [`TERRAIN_SHADER`] `fs_terrain`): weight sample `(i, j)` sits at patch
//! `(i, j) / tessellation` and is filtered bilinearly (the tool's `vertex_center` mapping); colour =
//! sum(weight_i x texel_i) / sum(weight_i) where the sum is above 0, else the first layer's texel. The division is a
//! host guard: on the installed Sanctuary terrains the cooked weights sum to 255 at all but 4 of 15,643 samples (254
//! or 256 there; [`weight_sums`] counts them per terrain). The game's normalisation, slope and height filters, noise,
//! and how it combines more than one material per layer are **UNVERIFIED**. The lighting is the scene shader's,
//! copied (keep in step with `render.rs` `fs_main`).
//! Lane V2-TERRAINHOLES: each layer's normal map, blended by the same weights, perturbs that lighting's normal
//! (`crate::terrain::holes`, "Layer normal maps").
//!
//! **Textures in arrays.** The layers' diffuse textures go into one sRGB 2D array at the largest decoded size (at most
//! [`MAX_ARRAY_SIZE`]); a smaller one is resampled bilinearly (wrapping), and the mips are 2 x 2 box averages of the
//! sRGB bytes (a host choice). A linear-tagged diffuse is re-encoded to sRGB first (counted).

use ow_assets::scene::TerrainActor;
use ow_assets::texture::TextureAsset;
use ow_core::DetMap;
use wgpu::util::DeviceExt;

use crate::draw::{DrawPlan, pick_from};

/// The most layers one terrain blends in one pass; further weighted materials are counted and not drawn.
pub const MAX_LAYERS: usize = 16;
/// The largest layer texture size the arrays take (each axis).
pub const MAX_ARRAY_SIZE: u32 = 1024;
/// The grey of a layer whose material has no texture that decodes (sRGB bytes), as the scene's untextured draws.
pub const GREY: [u8; 4] = crate::render::GREY;

/// One blended layer of a terrain.
#[derive(Debug, Clone, PartialEq)]
pub struct BlendLayer {
    /// The weighted material's terrain material path.
    pub terrain_material: String,
    /// The plan slot of its layer material's `Material`, `None` when that did not read (drawn grey).
    pub slot: Option<u32>,
    /// `u` and `v` as dot products with `(x, y, z, 1)` in local patch units (module notes).
    pub mapping: [[f32; 4]; 2],
    /// The paired weight map texture's path, and the cooked weights (`grid.0 x grid.1`, row-major).
    pub weight_texture: String,
    pub weights: Vec<u8>,
}

/// A terrain mesh's blend.
#[derive(Debug, Clone, PartialEq)]
pub struct TerrainBlend {
    /// The plan mesh it draws (`DrawPlan::meshes`).
    pub mesh: u32,
    pub tessellation: usize,
    /// The weight grid.
    pub grid: (usize, usize),
    pub layers: Vec<BlendLayer>,
}

/// What the plan read, blended and skipped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LayerStats {
    /// Terrain meshes drawn blended, and those drawn with their first layer only, because the weights did not read
    /// or none of them paired with a layer.
    pub blended: usize,
    pub single_layer: usize,
    /// Layers read across the terrains, and those with no material that reads.
    pub layers: usize,
    pub layers_without_material: usize,
    /// Weighted materials read; blended; whose terrain material is in no layer (not drawn); past [`MAX_LAYERS`].
    pub weights: usize,
    pub weights_blended: usize,
    pub weights_unpaired: usize,
    pub weights_over_limit: usize,
    /// Blended layers without a material slot (drawn grey).
    pub grey_layers: usize,
    /// Blended layers whose mapping is not a pure axis-aligned scale (rotated, panned or on another axis).
    pub general_mappings: usize,
    /// Blended layers mapped by a non-zero cooked `LocalToMapping` (the rest by their mapping properties), and those
    /// whose `MappingType` is none of `TMT_XY`, `TMT_XZ`, `TMT_YZ` (`TMT_Auto` on the installed maps, mapped as
    /// `TMT_XY`: UNVERIFIED).
    pub cooked_mappings: usize,
    pub auto_mappings: usize,
}

impl std::fmt::Display for LayerStats {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} terrains blended, {} single-layer; {} layers ({} without a material); {} weighted materials read, {} \
             blended, {} unpaired, {} past the limit; {} layers grey, {} with a general mapping, {} by a cooked matrix, \
             {} of type auto or unread (mapped XY)",
            self.blended,
            self.single_layer,
            self.layers,
            self.layers_without_material,
            self.weights,
            self.weights_blended,
            self.weights_unpaired,
            self.weights_over_limit,
            self.grey_layers,
            self.general_mappings,
            self.cooked_mappings,
            self.auto_mappings
        )
    }
}

/// The plan's terrain blends and what building them counted (a `DrawPlan` field).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PlanLayers {
    pub blends: Vec<TerrainBlend>,
    pub stats: LayerStats,
    /// Lane V2-TERRAINLIGHT hook: the blended terrains' baked lighting tables (crate::terrain::light).
    pub light: crate::terrain::light::PlanLight,
}

/// `u` and `v` rows of a `LocalToMapping` (rows `XPlane` .. `WPlane`): `u = x M[0][0] + y M[1][0] + z M[2][0] + M[3][0]`.
pub fn mapping_rows(m: &[[f64; 4]; 4]) -> [[f32; 4]; 2] {
    let col = |k: usize| [m[0][k] as f32, m[1][k] as f32, m[2][k] as f32, m[3][k] as f32];
    [col(0), col(1)]
}

/// `u` and `v` rows from a terrain material's mapping properties, the host's own reading of them (**UNVERIFIED**):
/// the plane `MappingType` names (`TMT_XZ`: local x and z; `TMT_YZ`: y and z; otherwise x and y), divided by
/// `MappingScale` (0 or unread: 1), turned by `MappingRotation` degrees, then panned by `MappingPanU` / `MappingPanV`.
pub fn property_rows(p: &ow_assets::scene::TerrainMapping) -> [[f32; 4]; 2] {
    let (a, b): ([f64; 4], [f64; 4]) = match p.kind.as_deref() {
        Some("TMT_XZ") => ([1.0, 0.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]),
        Some("TMT_YZ") => ([0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]),
        _ => ([1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0]),
    };
    let scale = f64::from(p.scale.unwrap_or(1.0));
    let inv = if scale == 0.0 { 1.0 } else { 1.0 / scale };
    let (sin, cos) = f64::from(p.rotation.unwrap_or(0.0)).to_radians().sin_cos();
    let mut u = [0f32; 4];
    let mut v = [0f32; 4];
    for k in 0..4 {
        u[k] = ((cos * a[k] - sin * b[k]) * inv) as f32;
        v[k] = ((sin * a[k] + cos * b[k]) * inv) as f32;
    }
    u[3] += p.pan_u.unwrap_or(0.0);
    v[3] += p.pan_v.unwrap_or(0.0);
    [u, v]
}

/// Whether `m` is a pure axis-aligned scale (the tool's `mapping_scale` case).
fn pure_scale(m: &[[f64; 4]; 4]) -> bool {
    let z = |v: f64| v.abs() <= 1e-9;
    z(m[0][1]) && z(m[0][2]) && z(m[0][3]) && z(m[1][0]) && z(m[1][2]) && z(m[1][3]) && z(m[2][0]) && z(m[2][1])
        && z(m[2][3]) && z(m[3][0]) && z(m[3][1]) && z(m[3][2]) && (m[3][3] - 1.0).abs() <= 1e-9
}

/// The blend of terrain `t` drawn as plan mesh `mesh`, `slot_for` giving the plan slot of a scene material path.
/// `None` (counted as single-layer) when its weights did not read or none pairs with a layer.
pub fn plan_blend(
    t: &TerrainActor,
    mesh: u32,
    slot_for: &mut dyn FnMut(&str) -> Option<u32>,
    stats: &mut LayerStats,
) -> Option<TerrainBlend> {
    stats.layers += t.layers.len();
    stats.layers_without_material += t.layers.iter().filter(|l| l.materials.iter().all(|m| m.material.is_none())).count();
    let Ok(w) = &t.weights else {
        stats.single_layer += 1;
        return None;
    };
    stats.weights += w.weights.len();
    let mut layers = Vec::new();
    for weight in &w.weights {
        let found = t.layers.iter().flat_map(|l| &l.materials).find(|m| m.terrain_material == weight.terrain_material);
        let Some(lm) = found else {
            stats.weights_unpaired += 1;
            continue;
        };
        if layers.len() == MAX_LAYERS {
            stats.weights_over_limit += 1;
            continue;
        }
        if weight.data.len() != w.width * w.height {
            stats.weights_unpaired += 1;
            continue;
        }
        // The cooked LocalToMapping where it holds anything; else the mapping properties (module notes).
        let mapping = match lm.local_to_mapping {
            Some(m) if m.iter().flatten().any(|v| *v != 0.0) => {
                stats.cooked_mappings += 1;
                stats.general_mappings += usize::from(!pure_scale(&m));
                mapping_rows(&m)
            }
            _ => {
                let p = &lm.mapping;
                let general = p.rotation.is_some_and(|r| r != 0.0)
                    || p.pan_u.is_some_and(|v| v != 0.0)
                    || p.pan_v.is_some_and(|v| v != 0.0)
                    || matches!(p.kind.as_deref(), Some("TMT_XZ" | "TMT_YZ"));
                stats.general_mappings += usize::from(general);
                stats.auto_mappings +=
                    usize::from(!matches!(p.kind.as_deref(), Some("TMT_XY" | "TMT_XZ" | "TMT_YZ")));
                property_rows(p)
            }
        };
        let slot = lm.material.as_deref().and_then(&mut *slot_for);
        stats.grey_layers += usize::from(slot.is_none());
        layers.push(BlendLayer {
            terrain_material: weight.terrain_material.clone(),
            slot,
            mapping,
            weight_texture: weight.texture.clone(),
            weights: weight.data.clone(),
        });
    }
    if layers.is_empty() {
        stats.single_layer += 1;
        return None;
    }
    stats.blended += 1;
    stats.weights_blended += layers.len();
    Some(TerrainBlend { mesh, tessellation: w.tessellation, grid: (w.width, w.height), layers })
}

/// The per-sample sum of a terrain's weights over its grid: (samples, summing to 255 exactly, within 255 +- 8, zero,
/// minimum, maximum).
pub fn weight_sums(blend: &TerrainBlend) -> (usize, usize, usize, usize, u32, u32) {
    let n = blend.grid.0 * blend.grid.1;
    let (mut exact, mut near, mut zero, mut lo, mut hi) = (0, 0, 0, u32::MAX, 0);
    for k in 0..n {
        let s: u32 = blend.layers.iter().map(|l| u32::from(l.weights.get(k).copied().unwrap_or(0))).sum();
        exact += usize::from(s == 255);
        near += usize::from(s.abs_diff(255) <= 8);
        zero += usize::from(s == 0);
        lo = lo.min(s);
        hi = hi.max(s);
    }
    (n, exact, near, zero, if n == 0 { 0 } else { lo }, hi)
}

/// The red channel of a decoded mip (`width x height` RGBA) cropped to `grid` from (0, 0), `None` when it does not
/// cover the grid.
pub fn weight_crop(width: u32, height: u32, rgba: &[u8], grid: (usize, usize)) -> Option<Vec<u8>> {
    let (w, h) = (width as usize, height as usize);
    if w < grid.0 || h < grid.1 || rgba.len() < w * h * 4 {
        return None;
    }
    Some((0..grid.1).flat_map(|y| (0..grid.0).map(move |x| rgba[(y * w + x) * 4])).collect())
}

/// `src` (`sw x sh` RGBA) resampled bilinearly, wrapping, to `dw x dh`.
pub fn resample(src: &[u8], sw: u32, sh: u32, dw: u32, dh: u32) -> Vec<u8> {
    if (sw, sh) == (dw, dh) {
        return src.to_vec();
    }
    let (sw, sh, dw, dh) = (sw as usize, sh as usize, dw as usize, dh as usize);
    let mut out = vec![0u8; dw * dh * 4];
    for y in 0..dh {
        let fy = (y as f64 + 0.5) * sh as f64 / dh as f64 - 0.5;
        let y0 = fy.floor();
        let ty = fy - y0;
        let ya = (y0 as i64).rem_euclid(sh as i64) as usize;
        let yb = (y0 as i64 + 1).rem_euclid(sh as i64) as usize;
        for x in 0..dw {
            let fx = (x as f64 + 0.5) * sw as f64 / dw as f64 - 0.5;
            let x0 = fx.floor();
            let tx = fx - x0;
            let xa = (x0 as i64).rem_euclid(sw as i64) as usize;
            let xb = (x0 as i64 + 1).rem_euclid(sw as i64) as usize;
            for c in 0..4 {
                let p = |xx: usize, yy: usize| f64::from(src[(yy * sw + xx) * 4 + c]);
                let top = p(xa, ya) * (1.0 - tx) + p(xb, ya) * tx;
                let bottom = p(xa, yb) * (1.0 - tx) + p(xb, yb) * tx;
                out[(y * dw + x) * 4 + c] = (top * (1.0 - ty) + bottom * ty).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    out
}

/// The mip chain of `top` (`w x h` RGBA): each level a 2 x 2 box average of the one before, down to 1 x 1.
pub fn box_mips(top: Vec<u8>, w: u32, h: u32) -> Vec<(u32, u32, Vec<u8>)> {
    let mut levels = vec![(w, h, top)];
    while let Some((pw, ph, prev)) = levels.last() {
        if (*pw, *ph) == (1, 1) {
            break;
        }
        let (nw, nh) = ((pw / 2).max(1), (ph / 2).max(1));
        let (pw, ph) = (*pw as usize, *ph as usize);
        let mut next = vec![0u8; nw as usize * nh as usize * 4];
        for y in 0..nh as usize {
            for x in 0..nw as usize {
                for c in 0..4 {
                    let mut sum = 0u32;
                    for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                        let (sx, sy) = ((2 * x + dx).min(pw - 1), (2 * y + dy).min(ph - 1));
                        sum += u32::from(prev[(sy * pw + sx) * 4 + c]);
                    }
                    next[(y * nw as usize + x) * 4 + c] = ((sum + 2) / 4) as u8;
                }
            }
        }
        levels.push((nw, nh, next));
    }
    levels
}

/// The terrain pass's WGSL, put after the colour prelude and the scene shader (it uses their structs, group 0 and 2
/// bindings and `vs_main`).
pub const TERRAIN_SHADER: &str = r#"
// Lane V2-TERRAINLAYERS: the terrain blend (crate::terrain::layers).
struct TerrainLayer {
    u: vec4<f32>,
    v: vec4<f32>,
    // rgb: a constant colour multiplier.
    colour: vec4<f32>,
};

struct TerrainBlend {
    // x tessellation, y grid width, z grid height, w layer count
    grid: vec4<f32>,
    layers: array<TerrainLayer, 16>,
};

@group(3) @binding(0) var terrain_colour: texture_2d_array<f32>;
@group(3) @binding(1) var terrain_weights: texture_2d_array<f32>;
@group(3) @binding(2) var terrain_sampler: sampler;
@group(3) @binding(3) var weight_sampler: sampler;
@group(3) @binding(4) var<uniform> terrain: TerrainBlend;

struct TerrainOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) local: vec3<f32>,
    @location(2) light_uv: vec2<f32>,
    @location(3) @interpolate(flat) l0: vec4<f32>,
    @location(4) @interpolate(flat) l1: vec4<f32>,
    @location(5) @interpolate(flat) l2: vec4<f32>,
    @location(6) @interpolate(flat) l3: vec4<f32>,
    @location(7) s0: vec3<f32>,
    @location(8) s1: vec3<f32>,
    // Lane V3-FOG hook: the world position, for the fog (crate::fog).
    @location(9) world: vec3<f32>,
    // Lane V2-TERRAINHOLES hook: the model's linear part, for the layers' tangents (crate::terrain::holes).
    @location(10) @interpolate(flat) m0: vec3<f32>,
    @location(11) @interpolate(flat) m1: vec3<f32>,
    @location(12) @interpolate(flat) m2: vec3<f32>,
};

// `vs_main`'s work (render.rs), copied as an entry point cannot call another: keep in step. Plus the local position.
@vertex
fn vs_terrain(v: VertexIn) -> TerrainOut {
    let model = mat4x4<f32>(v.m0, v.m1, v.m2, v.m3);
    var out: TerrainOut;
    let world = model * vec4<f32>(v.position, 1.0); // Lane V3-FOG hook
    out.clip = globals.view_proj * world;
    out.world = world.xyz;
    let normal_matrix = mat3x3<f32>(v.n0.xyz, v.n1.xyz, v.n2.xyz);
    out.normal = normal_matrix * v.normal;
    out.local = v.position;
    out.m0 = v.m0.xyz; // Lane V2-TERRAINHOLES hook
    out.m1 = v.m1.xyz;
    out.m2 = v.m2.xyz;
    // Lane V1-NORMAL hook: the light-map UVs are the second half of the vertex's UV attribute.
    out.light_uv = v.uvs.zw;
    out.l0 = v.l0;
    out.l1 = v.l1;
    out.l2 = v.l2;
    out.l3 = v.l3;
    out.s0 = colour_vertex_light(unpack4x8unorm(v.samples.x).zyx);
    out.s1 = colour_vertex_light(unpack4x8unorm(v.samples.y).zyx);
    return out;
}

@fragment
fn fs_terrain(in: TerrainOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    let coefficient_0 = textureSample(light_map_0, light_sampler, in.light_uv * in.l0.xy + in.l0.zw).rgb;
    let coefficient_1 = textureSample(light_map_1, light_sampler, in.light_uv * in.l0.xy + in.l0.zw).rgb;
    let shadow_texel = textureSample(shadow_map, light_sampler, in.light_uv * in.l1.xy + in.l1.zw).r;
    // Lane V2-TERRAINLIGHT hook: the fragment's component's light map and shadow map (crate::terrain::light), at the
    // top mip, as a component seam may lie inside a pixel quad.
    let tl = terrain_light_at(in.local.xy);
    let terrain_c0 = textureSampleLevel(light_map_0, light_sampler, tl.light_uv, 0.0).rgb;
    let terrain_c1 = textureSampleLevel(light_map_1, light_sampler, tl.light_uv, 0.0).rgb;
    let terrain_shadow = textureSampleLevel(shadow_map, light_sampler, tl.shadow_uv, 0.0).r;
    let p = vec4<f32>(in.local, 1.0);
    let wuv = (in.local.xy * terrain.grid.x + vec2<f32>(0.5, 0.5)) / terrain.grid.yz;
    let count = u32(terrain.grid.w);
    var sum = vec3<f32>(0.0, 0.0, 0.0);
    var total = 0.0;
    var first = vec3<f32>(0.0, 0.0, 0.0);
    // Lane V2-TERRAINHOLES hook: each layer's normal (its normal map's, else the surface's), blended by the weights.
    var geo = in.normal;
    if (!front) {
        geo = -geo;
    }
    let geo_len = length(geo);
    var geo_unit = vec3<f32>(0.0, 0.0, 1.0);
    if (geo_len > 0.0) {
        geo_unit = geo / geo_len;
    }
    let model3 = mat3x3<f32>(in.m0, in.m1, in.m2);
    var nsum = vec3<f32>(0.0, 0.0, 0.0);
    var nfirst = geo_unit;
    for (var i = 0u; i < 16u; i = i + 1u) {
        if (i >= count) {
            break;
        }
        let layer = terrain.layers[i];
        let w = textureSample(terrain_weights, weight_sampler, wuv, i).r;
        let uv = vec2<f32>(dot(p, layer.u), dot(p, layer.v));
        let texel = textureSample(terrain_colour, terrain_sampler, uv, i).rgb * layer.colour.rgb;
        let ninfo = terrain_normal_info[i];
        let ntexel = textureSample(terrain_normals, terrain_sampler, uv, i32(ninfo.y));
        let ln = terrain_layer_normal(geo_unit, model3, layer.u, layer.v, ntexel, ninfo.x);
        if (i == 0u) {
            first = texel;
            nfirst = ln;
        }
        nsum = nsum + ln * w;
        sum = sum + texel * w;
        total = total + w;
    }
    var base = first;
    if (total > 0.0) {
        base = sum / total;
    }
    // The scene shader's lighting (render.rs fs_main), copied: keep in step.
    var n = in.normal;
    if (!front) {
        n = -n;
    }
    let len = length(n);
    var unit = vec3<f32>(0.0, 0.0, 1.0);
    var sun = vec3<f32>(0.0, 0.0, 0.0);
    if (len > 0.0) {
        unit = n / len;
        // Lane V2-TERRAINHOLES hook: the blended layer normal replaces the surface's (fs_main's perturbed normal).
        unit = nfirst;
        if (total > 0.0 && length(nsum) > 1e-6) {
            unit = normalize(nsum);
        }
        sun = globals.sun.rgb * max(dot(unit, normalize(globals.sun_dir.xyz)), 0.0);
    }
    var indirect = mix(globals.sky_lower.rgb, globals.sky_upper.rgb, unit.z * 0.5 + 0.5);
    if (in.l2.w > 1.5) {
        indirect = coefficient_0 * in.l2.xyz + coefficient_1 * in.l3.xyz;
    } else if (in.l2.w > 0.5) {
        indirect = in.s0 * in.l2.xyz + in.s1 * in.l3.xyz;
    }
    // Lane V2-TERRAINLIGHT hook: fs_main's texture light map rule, with the component's scales.
    if (tl.modes.x > 1.5) {
        indirect = terrain_c0 * tl.scale0 + terrain_c1 * tl.scale1;
    }
    var visible = 1.0;
    if (in.l3.w > 1.5) {
        visible = smoothstep(0.5 - DISTANCE_FIELD_HALF_WIDTH, 0.5 + DISTANCE_FIELD_HALF_WIDTH, shadow_texel);
    } else if (in.l3.w > 0.5) {
        visible = shadow_texel;
    }
    // Lane V2-TERRAINLIGHT hook: fs_main's shadow map rule.
    if (tl.modes.y > 1.5) {
        visible = smoothstep(0.5 - DISTANCE_FIELD_HALF_WIDTH, 0.5 + DISTANCE_FIELD_HALF_WIDTH, terrain_shadow);
    } else if (tl.modes.y > 0.5) {
        visible = terrain_shadow;
    }
    // Lane V3-DYNLIGHTS hook: fs_main's run-time lights on world geometry (crate::lighting::dynamic); no specular,
    // as fs_terrain draws none.
    let rt_light = dynamic_lights(in.world, unit, globals.camera.xyz - in.world, false, vec4<f32>(0.0), vec3<f32>(0.0));
    // Lane V3-SHADOWS hook: fs_main's dynamic shadow (crate::lighting::shadows).
    let dyn_visible = dyn_shadow(in.world, n);
    visible = dyn_shadow_sun(visible, dyn_visible);
    let shadow_factor = dyn_shadow_modulate(dyn_visible, visible);
    let light = (indirect + sun * visible + rt_light.diffuse) * globals.params.x;
    // Lane V3-FOG hook: fs_main's fog term, opaque (crate::fog).
    return colour_output(vec4<f32>(fog_apply(base * light * shadow_factor, in.world, 0.0), 1.0));
}
"#;

/// Bytes of the blend uniform: the grid vector, then [`MAX_LAYERS`] layers of three vectors.
const BLEND_BYTES: usize = 16 + MAX_LAYERS * 48;

/// What the upload counted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LayerUpload {
    /// Terrains uploaded blended.
    pub terrains: usize,
    /// Layers whose diffuse decoded; drawn grey (no slot, no candidate, or none decoded); drawn in a constant colour.
    pub textured: usize,
    pub grey: usize,
    pub constant: usize,
    /// Layer diffuses resampled to the array's size; re-encoded from linear to sRGB.
    pub resampled: usize,
    pub reencoded: usize,
    /// Weight maps taken from their texture (equal to the cooked bytes); from the cooked bytes because the texture did
    /// not decode or cover the grid; from the cooked bytes because the texture differed.
    pub weights_from_texture: usize,
    pub weights_undecoded: usize,
    pub weights_differ: usize,
    /// Weight textures that decoded in a space other than linear (lane V0-COLOUR says linear).
    pub weights_not_linear: usize,
}

impl std::fmt::Display for LayerUpload {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} terrains; layers {} textured, {} grey, {} constant ({} resampled, {} re-encoded); weight maps {} from \
             the texture, {} cooked (texture undecoded), {} cooked (texture differs), {} not linear",
            self.terrains,
            self.textured,
            self.grey,
            self.constant,
            self.resampled,
            self.reencoded,
            self.weights_from_texture,
            self.weights_undecoded,
            self.weights_differ,
            self.weights_not_linear
        )
    }
}

/// The uploaded blends and the terrain pipelines.
pub struct TerrainLayersGpu {
    /// By (two-sided, mirrored).
    pipelines: DetMap<(bool, bool), wgpu::RenderPipeline>,
    /// By plan mesh.
    groups: DetMap<u32, wgpu::BindGroup>,
    pub upload: LayerUpload,
    /// Lane V2-TERRAINLIGHT hook: what the light tables drew (crate::terrain::light).
    pub light: crate::terrain::light::LightUpload,
    /// Lane V2-TERRAINHOLES hook: what the layer normals uploaded (crate::terrain::holes).
    pub normals: crate::terrain::holes::NormalUpload,
}

/// The scene renderer's parts the terrain pass shares.
pub struct Shared<'a> {
    pub format: wgpu::TextureFormat,
    /// The colour prelude and the scene shader, as the scene pipelines compile them.
    pub scene_source: &'a str,
    /// The scene's bind group layouts 0 (globals), 1 (material) and 2 (lighting).
    pub layouts: [&'a wgpu::BindGroupLayout; 3],
    /// The scene pipeline's vertex buffers (vertices, instances, per-vertex light).
    pub buffers: &'a [Option<wgpu::VertexBufferLayout<'a>>],
    pub front_face: (wgpu::FrontFace, wgpu::FrontFace),
    pub depth_format: wgpu::TextureFormat,
    /// Lane V2-TERRAINLIGHT hook: per plan lighting slot, whether its light map and shadow map atlases decoded.
    pub lighting_ok: &'a [(bool, bool)],
}

impl TerrainLayersGpu {
    /// Uploads `plan`'s terrain blends, decoding textures through `textures`; a terrain none of whose parts upload is
    /// left to the scene pipeline (its first layer).
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        shared: &Shared<'_>,
        plan: &DrawPlan,
        textures: &mut dyn FnMut(&str) -> Result<TextureAsset, String>,
    ) -> TerrainLayersGpu {
        let mut out = TerrainLayersGpu {
            pipelines: DetMap::new(),
            groups: DetMap::new(),
            upload: LayerUpload::default(),
            light: Default::default(),
            normals: Default::default(), // Lane V2-TERRAINHOLES hook
        };
        if plan.terrain_layers.blends.is_empty() {
            return out;
        }
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty,
            count: None,
        };
        let array = wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2Array,
            multisampled: false,
        };
        let filtering = wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering);
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("terrain layers"),
            entries: &[
                entry(0, array),
                entry(1, array),
                entry(2, filtering),
                entry(3, filtering),
                entry(
                    4,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
                // Lane V2-TERRAINLIGHT hook: the light table (crate::terrain::light).
                entry(
                    5,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
                // Lane V2-TERRAINHOLES hook: the layer normal array and its per-layer info (crate::terrain::holes).
                entry(6, array),
                entry(
                    7,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("terrain layers"),
            bind_group_layouts: &[
                Some(shared.layouts[0]),
                Some(shared.layouts[1]),
                Some(shared.layouts[2]),
                Some(&layout),
            ],
            immediate_size: 0,
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("terrain layers"),
            // Lane V2-TERRAINLIGHT hook: the light table's WGSL before the pass's.
            source: wgpu::ShaderSource::Wgsl(
                // Lane V2-TERRAINHOLES hook: the layer normals' WGSL too.
                format!("{}{}{}{TERRAIN_SHADER}", shared.scene_source, crate::terrain::light::SHADER, crate::terrain::holes::SHADER)
                    .into(),
            ),
        });
        for two_sided in [false, true] {
            for mirrored in [false, true] {
                let p = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("terrain layers"),
                    layout: Some(&pipeline_layout),
                    vertex: wgpu::VertexState {
                        module: &shader,
                        entry_point: Some("vs_terrain"),
                        compilation_options: Default::default(),
                        buffers: shared.buffers,
                    },
                    primitive: wgpu::PrimitiveState {
                        topology: wgpu::PrimitiveTopology::TriangleList,
                        front_face: if mirrored { shared.front_face.1 } else { shared.front_face.0 },
                        cull_mode: (!two_sided).then_some(wgpu::Face::Back),
                        ..Default::default()
                    },
                    depth_stencil: Some(wgpu::DepthStencilState {
                        format: shared.depth_format,
                        depth_write_enabled: Some(true),
                        depth_compare: Some(wgpu::CompareFunction::Greater),
                        stencil: Default::default(),
                        bias: Default::default(),
                    }),
                    multisample: Default::default(),
                    fragment: Some(wgpu::FragmentState {
                        module: &shader,
                        entry_point: Some("fs_terrain"),
                        compilation_options: Default::default(),
                        targets: &[Some(wgpu::ColorTargetState {
                            format: shared.format,
                            blend: Some(wgpu::BlendState::REPLACE),
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                    }),
                    multiview_mask: None,
                    cache: None,
                });
                out.pipelines.insert((two_sided, mirrored), p);
            }
        }
        let quality = crate::settings::sampler_quality(); // Lane R2-OPTIONS hook: anisotropy and texture quality
        let sampler = |label, mode| {
            let repeat = mode == wgpu::AddressMode::Repeat;
            device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some(label),
                address_mode_u: mode,
                address_mode_v: mode,
                address_mode_w: mode,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::MipmapFilterMode::Linear,
                anisotropy_clamp: if repeat { quality.anisotropy } else { 1 }, // Lane R2-OPTIONS hook
                lod_min_clamp: if repeat { quality.lod_min_clamp } else { 0.0 }, // Lane R2-OPTIONS hook: colour layers only
                ..Default::default()
            })
        };
        let colour_sampler = sampler("terrain colour", wgpu::AddressMode::Repeat);
        let weight_sampler = sampler("terrain weights", wgpu::AddressMode::ClampToEdge);
        let max_dimension = device.limits().max_texture_dimension_2d.min(MAX_ARRAY_SIZE);
        for blend in &plan.terrain_layers.blends {
            let n = blend.layers.len().min(MAX_LAYERS);
            if n == 0 {
                continue;
            }
            // Each layer's top decoded diffuse mip (sRGB bytes) and colour multiplier.
            let mut images: Vec<Option<(u32, u32, Vec<u8>)>> = Vec::with_capacity(n);
            let mut colours: Vec<[f32; 3]> = Vec::with_capacity(n);
            for layer in &blend.layers[..n] {
                let slot = layer.slot.and_then(|s| plan.slots.get(s as usize));
                if let Some(c) = slot.and_then(|s| s.constant) {
                    out.upload.constant += 1;
                    images.push(Some((1, 1, vec![255; 4])));
                    colours.push(c);
                    continue;
                }
                // Lane V1-PARAMS hook: the layer material's parameter tint (crate::material::params).
                colours.push(slot.map_or(crate::material::params::NO_TINT, |s| s.tint));
                let mut failed: Vec<String> = Vec::new();
                let decoded = slot.and_then(|s| loop {
                    let pick = pick_from(&s.diffuse, &|p| !failed.iter().any(|f| f == p))?;
                    let path = pick.path.clone();
                    match textures(&path) {
                        Ok(t) if t.mips.first().is_some_and(|m| m.width > 0 && m.height > 0) => break Some(t),
                        _ => failed.push(path),
                    }
                });
                match decoded {
                    Some(t) => {
                        out.upload.textured += 1;
                        let srgb = crate::colour::space_of(&t).is_srgb();
                        let mip = t.mips.into_iter().find(|m| m.width <= max_dimension && m.height <= max_dimension);
                        match mip {
                            Some(m) => {
                                let mut rgba = m.rgba;
                                if !srgb {
                                    out.upload.reencoded += 1;
                                    for px in rgba.chunks_exact_mut(4) {
                                        for c in &mut px[..3] {
                                            let v = crate::colour::linear_to_srgb(f32::from(*c) / 255.0);
                                            *c = (v * 255.0).round().clamp(0.0, 255.0) as u8;
                                        }
                                    }
                                }
                                images.push(Some((m.width, m.height, rgba)));
                            }
                            None => images.push(None),
                        }
                    }
                    None => {
                        out.upload.grey += 1;
                        images.push(None);
                    }
                }
            }
            let (aw, ah) = images
                .iter()
                .flatten()
                .fold((1u32, 1u32), |(w, h), (iw, ih, _)| (w.max(*iw), h.max(*ih)));
            let mut layers_rgba: Vec<Vec<(u32, u32, Vec<u8>)>> = Vec::with_capacity(n);
            for image in images {
                let top = match image {
                    Some((w, h, rgba)) => {
                        out.upload.resampled += usize::from((w, h) != (aw, ah));
                        resample(&rgba, w, h, aw, ah)
                    }
                    None => GREY.iter().copied().cycle().take(aw as usize * ah as usize * 4).collect(),
                };
                layers_rgba.push(box_mips(top, aw, ah));
            }
            let mip_count = layers_rgba[0].len() as u32;
            let colour = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("terrain colour"),
                size: wgpu::Extent3d { width: aw, height: ah, depth_or_array_layers: n as u32 },
                mip_level_count: mip_count,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            for (layer, levels) in layers_rgba.iter().enumerate() {
                for (level, (w, h, rgba)) in levels.iter().enumerate() {
                    queue.write_texture(
                        wgpu::TexelCopyTextureInfo {
                            texture: &colour,
                            mip_level: level as u32,
                            origin: wgpu::Origin3d { x: 0, y: 0, z: layer as u32 },
                            aspect: wgpu::TextureAspect::All,
                        },
                        rgba,
                        wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: Some(*h) },
                        wgpu::Extent3d { width: *w, height: *h, depth_or_array_layers: 1 },
                    );
                }
            }
            // The weights: from the texture where it equals the cooked bytes, else the cooked bytes.
            let (gw, gh) = blend.grid;
            let mut weight_bytes = Vec::with_capacity(gw * gh * n);
            for layer in &blend.layers[..n] {
                let decoded = textures(&layer.weight_texture).ok();
                if let Some(t) = &decoded
                    && crate::colour::space_of(t).is_srgb()
                {
                    out.upload.weights_not_linear += 1;
                }
                match decoded.as_ref().and_then(|t| t.mips.first()).and_then(|m| weight_crop(m.width, m.height, &m.rgba, blend.grid)) {
                    Some(crop) if crop == layer.weights => {
                        out.upload.weights_from_texture += 1;
                        weight_bytes.extend_from_slice(&crop);
                    }
                    Some(_) => {
                        out.upload.weights_differ += 1;
                        weight_bytes.extend_from_slice(&layer.weights);
                    }
                    None => {
                        out.upload.weights_undecoded += 1;
                        weight_bytes.extend_from_slice(&layer.weights);
                    }
                }
            }
            let weights = device.create_texture_with_data(
                queue,
                &wgpu::TextureDescriptor {
                    label: Some("terrain weights"),
                    size: wgpu::Extent3d { width: gw as u32, height: gh as u32, depth_or_array_layers: n as u32 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::R8Unorm,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                    view_formats: &[],
                },
                wgpu::util::TextureDataOrder::LayerMajor,
                &weight_bytes,
            );
            let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("terrain blend"),
                contents: &blend_bytes(blend, &colours),
                usage: wgpu::BufferUsages::UNIFORM,
            });
            let array_view = |t: &wgpu::Texture| {
                t.create_view(&wgpu::TextureViewDescriptor {
                    dimension: Some(wgpu::TextureViewDimension::D2Array),
                    ..Default::default()
                })
            };
            let (colour_view, weight_view) = (array_view(&colour), array_view(&weights));
            // Lane V2-TERRAINLIGHT hook: the terrain's light table, its maps dropped where its atlases did not decode.
            let light_plan = plan.terrain_layers.light.get(blend.mesh);
            let (light_ok, shadow_ok) = light_plan
                .and_then(|t| t.lighting)
                .and_then(|l| shared.lighting_ok.get(l as usize))
                .copied()
                .unwrap_or((false, false));
            let light_table = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("terrain light"),
                contents: &crate::terrain::light::table_bytes(light_plan, light_ok, shadow_ok, &mut out.light),
                usage: wgpu::BufferUsages::UNIFORM,
            });
            // Lane V2-TERRAINHOLES hook: the layers' normal maps (crate::terrain::holes).
            let normals = crate::terrain::holes::layer_normals(plan, blend, max_dimension, textures, &mut out.normals);
            let (normal_view, normal_info) = crate::terrain::holes::upload_normals(device, queue, &normals);
            drop(normals);
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("terrain layers"),
                layout: &layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&colour_view) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&weight_view) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&colour_sampler) },
                    wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&weight_sampler) },
                    wgpu::BindGroupEntry { binding: 4, resource: uniform.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 5, resource: light_table.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::TextureView(&normal_view) },
                    wgpu::BindGroupEntry { binding: 7, resource: normal_info.as_entire_binding() },
                ],
            });
            out.groups.insert(blend.mesh, group);
            out.upload.terrains += 1;
        }
        out
    }

    /// The pipeline and layer group for drawing plan mesh `mesh` blended, `None` when it is not a blended terrain.
    pub fn binding(&self, mesh: u32, two_sided: bool, mirrored: bool) -> Option<(&wgpu::RenderPipeline, &wgpu::BindGroup)> {
        let group = self.groups.get(&mesh)?;
        Some((self.pipelines.get(&(two_sided, mirrored))?, group))
    }
}

/// The blend uniform of `blend` with each layer's colour multiplier.
pub fn blend_bytes(blend: &TerrainBlend, colours: &[[f32; 3]]) -> Vec<u8> {
    let n = blend.layers.len().min(MAX_LAYERS);
    let mut v = vec![0f32; BLEND_BYTES / 4];
    v[0] = blend.tessellation as f32;
    v[1] = blend.grid.0 as f32;
    v[2] = blend.grid.1 as f32;
    v[3] = n as f32;
    for (i, layer) in blend.layers[..n].iter().enumerate() {
        let at = 4 + i * 12;
        v[at..at + 4].copy_from_slice(&layer.mapping[0]);
        v[at + 4..at + 8].copy_from_slice(&layer.mapping[1]);
        let c = colours.get(i).copied().unwrap_or([1.0; 3]);
        v[at + 8..at + 11].copy_from_slice(&c);
        v[at + 11] = 1.0;
    }
    v.iter().flat_map(|f| f.to_le_bytes()).collect()
}

/// One line per terrain for the capture survey: its path, world bounds (the height field's samples under its pose),
/// layers, and its blend's weight sums or why it is single-layer.
pub fn survey(scene: &ow_assets::scene::Scene, plan: &DrawPlan) -> Vec<String> {
    let mut out = Vec::new();
    let mut blends = plan.terrain_layers.blends.iter();
    for (key, t) in scene.terrains.iter() {
        let pose = crate::frame::Placement::new(t.pose.location, t.pose.rotation, t.pose.draw_scale, t.pose.draw_scale3d);
        let bounds = match (&t.field, pose.affine()) {
            (Ok(f), Some(a)) => {
                let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
                for y in 0..f.height {
                    for x in 0..f.width {
                        let w = a.point(f.local(x, y));
                        for k in 0..3 {
                            lo[k] = lo[k].min(w[k]);
                            hi[k] = hi[k].max(w[k]);
                        }
                    }
                }
                format!("[{:.0}, {:.0}, {:.0}] to [{:.0}, {:.0}, {:.0}]", lo[0], lo[1], lo[2], hi[0], hi[1], hi[2])
            }
            (Err(e), _) => format!("no field ({e})"),
            (_, None) => "no pose".to_string(),
        };
        let names: Vec<&str> = t.layers.iter().map(|l| l.name.as_str()).collect();
        let weights = match &t.weights {
            Ok(w) => format!("{} weighted, grid {}x{}, tessellation {}", w.weights.len(), w.width, w.height, w.tessellation),
            Err(e) => format!("weights not read ({e})"),
        };
        // Blends are in the plan's terrain order; a terrain without a mesh or blend has none.
        let sums = match blends.clone().next() {
            Some(b) if b.layers.first().is_some_and(|l| t.weights.as_ref().is_ok_and(|w| {
                w.weights.iter().any(|x| x.terrain_material == l.terrain_material && x.data == l.weights)
            })) => {
                blends.next();
                let (n, exact, near, zero, lo, hi) = weight_sums(b);
                format!("blended {} layers; weight sums: {exact} of {n} exactly 255, {near} within 8, {zero} zero, \
                         min {lo}, max {hi}", b.layers.len())
            }
            _ => "single-layer".to_string(),
        };
        out.push(format!("{}.{}: {bounds}; {} layers {:?}; {weights}; {sums}", scene.levels[key.level as usize].name, t.path, t.layers.len(), names));
    }
    out
}

#[cfg(test)]
mod tests;
