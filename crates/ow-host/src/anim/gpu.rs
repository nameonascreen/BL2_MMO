//! Owner: lane H6-SKIN (H6 stage 2). GPU skinning: our own WGSL, a bone palette, and a draw of the skinned mesh.
//!
//! AI-assisted (Claude Code). Written from the wgpu 30.0.1 API. Decision: `docs/decisions/2026-11/2026-11-16-64-*`.
//!
//! **Two steps, one buffer.** A compute pass skins every vertex into a buffer (`cs_main`: each vertex's position
//! and normal through its up to four bones' palette matrices, weighted as stored, the same linear blend as the CPU
//! reference `crate::anim::skin`). The draw then reads that very buffer as its vertex buffer. So the readback the
//! tests compare with the CPU reference ([`SkinnedMesh::read_back`]) is the data that is drawn, not a second path.
//!
//! **The palette** is one 4 x 4 matrix per bone, column-major, as `crate::frame::Affine::to_engine` gives it (the
//! one conversion point, H3): each bone's skin matrix, in the mesh's own (model) space. The skinned vertex is then
//! placed in the world by one more matrix, the placement, after the weighted sum. Skinning in model space keeps a
//! weight sum a little off 1 (`ow_assets::skeletal` allows 1e-3) from scaling the world position: off by 0.001 at
//! 170 uu from the mesh's origin is 0.17 uu, where at 3,600 uu out in the world it would be 3.6 uu. The weights are
//! used as stored, as in the CPU reference; nothing is renormalised. The shader multiplies column vectors (`m * p`),
//! as the scene shader does.
//!
//! **Normals.** An ActorX mesh has none, so [`bind_normals`] builds them at the bind pose: the area-weighted face
//! normals summed per welded point, with the face orientation of UE3's index order (`crate::render`: the order runs
//! against the outward normal). Skinned with the palette's 3 x 3 part, which is a rotation here (no scale).
//!
//! **Look.** Plain diffuse: one flat colour lit by the scene's own [`Lighting`] (H8) with the scene shader's rule:
//! the sun along its direction plus the sky's two hemispheres by the normal's height, times the exposure. Both faces
//! are drawn (the back face lit with the flipped normal). Lane V2-PAWNS adds sections: each draws its index range
//! with its own diffuse texture (sampled with UV set 0, which is not skinned and sits in its own vertex buffer), a
//! tint and an opacity-mask clip ([`SectionLook`]); the colour is multiplied by both. Without sections set, one
//! untextured section covers the mesh, so the arms look as before. The output goes through the colour prelude
//! (`crate::colour`), as the scene shader's does.
//!
//! **Depth.** Its own reverse-Z depth buffer, cleared before the mesh is drawn over the scene's colour. The game's
//! first-person depth handling is not read; drawing the arms over the world (they are never hidden by a wall) is a
//! host choice, UNVERIFIED.

use std::sync::{Arc, Mutex};

use ow_assets::skeletal::SkeletalMesh;
use wgpu::util::DeviceExt;

use crate::frame::Mat4;
use crate::render::{DEPTH_FORMAT, Lighting};

/// Most bones the palette holds (the installed arms have 47, the body 27).
pub const MAX_BONES: usize = 256;
/// Compute workgroup size (vertices per group).
pub const WORKGROUP: u32 = 64;
/// The arms' flat colour, linear RGB (a host choice: a neutral skin tone).
pub const SKIN_COLOR: [f32; 3] = [0.55, 0.42, 0.36];
/// Bytes of one skinned vertex in the output buffer: position (vec4) and normal (vec4). Lane V1-CHARMAT hook: then
/// the skinned tangent (vec4: TangentX, w its sign; `crate::anim::materials`).
pub const OUT_VERTEX_BYTES: u64 = 48;
/// BL2_MMO fork (decision 2026-12-14-06): the UV buffer's stride: UV set 0 then UV set 1.
pub const UV_VERTEX_BYTES: u64 = 16;
/// Bytes of the compute uniform: the placement (mat4) and the vertex count (vec4<u32>).
const PARAMS_BYTES: u64 = 80;
/// Bytes of the draw uniform: view-projection, sun direction, sun, sky upper, sky lower, exposure, colour.
/// Lane V1-SPEC hook: and the camera position (`crate::material::specular`).
/// Lane V3-FOG hook: then the fog (`crate::fog::FOG_BYTES`), last.
/// Lane V3-DYNLIGHTS hook: then the run-time lights (`crate::lighting::dynamic::DYNAMIC_BYTES`), after the fog.
/// Lane V3-LIGHTENV hook: then the pawn's light environment (`crate::lighting::environment::ENV_BYTES`); Lane
/// V3-SHADOWS hook: then the dynamic shadow (`crate::lighting::shadows::SHADOW_BYTES`). Lane V1-CHARMAT hook: then
/// the status-effect override (`crate::anim::materials::STATUS_BYTES`), last.
const GLOBALS_BYTES: u64 = 176
    + crate::fog::FOG_BYTES as u64
    + crate::lighting::dynamic::DYNAMIC_BYTES as u64
    + crate::lighting::environment::ENV_BYTES as u64
    + crate::lighting::shadows::SHADOW_BYTES as u64
    + crate::anim::materials::STATUS_BYTES as u64;
/// Lane V1-CHARMAT hook: bytes of the section uniform: tint, flags, specular, then the character block.
const SECTION_BYTES: usize = 48 + 4 * crate::anim::materials::CHAR_FLOATS;

const SHADER: &str = r#"
struct Params {
    place: mat4x4<f32>,
    count: vec4<u32>,
};

@group(0) @binding(0) var<storage, read> src: array<vec4<f32>>;
@group(0) @binding(1) var<storage, read> bones: array<vec4<u32>>;
@group(0) @binding(2) var<storage, read> palette: array<mat4x4<f32>>;
@group(0) @binding(3) var<storage, read_write> dst: array<vec4<f32>>;
@group(0) @binding(4) var<uniform> params: Params;
// Lane V1-CHARMAT hook: each vertex's packed tangent (xyz TangentX, w its sign; zero where none).
@group(0) @binding(5) var<storage, read> tangents: array<vec4<f32>>;

// Each source vertex is three vec4s: (position, 1), (normal, 0), (weights). Its four bone indices are one vec4<u32>.
@compute @workgroup_size(64)
fn cs_main(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if (i >= params.count.x) {
        return;
    }
    let p = vec4<f32>(src[3u * i].xyz, 1.0);
    let n = vec4<f32>(src[3u * i + 1u].xyz, 0.0);
    let w = src[3u * i + 2u];
    let b = bones[i];
    var sp = vec4<f32>(0.0);
    var sn = vec4<f32>(0.0);
    let t = tangents[i]; // Lane V1-CHARMAT hook
    var st = vec4<f32>(0.0);
    for (var k = 0u; k < 4u; k = k + 1u) {
        if (w[k] != 0.0) {
            let m = palette[b[k]];
            sp = sp + w[k] * (m * p);
            sn = sn + w[k] * (m * n);
            st = st + w[k] * (m * vec4<f32>(t.xyz, 0.0)); // Lane V1-CHARMAT hook
        }
    }
    // Skinned in model space; then placed (module notes).
    dst[3u * i] = params.place * vec4<f32>(sp.xyz, 1.0);
    dst[3u * i + 1u] = params.place * vec4<f32>(sn.xyz, 0.0);
    // Lane V1-CHARMAT hook: the tangent, skinned as the normal is; w keeps the binormal's sign.
    dst[3u * i + 2u] = vec4<f32>((params.place * vec4<f32>(st.xyz, 0.0)).xyz, t.w);
}

struct Globals {
    view_proj: mat4x4<f32>,
    sun_dir: vec4<f32>,
    sun: vec4<f32>,
    sky_upper: vec4<f32>,
    sky_lower: vec4<f32>,
    params: vec4<f32>,
    color: vec4<f32>,
    // Lane V1-SPEC hook: the camera position (crate::material::specular).
    camera: vec4<f32>,
    // Lane V3-FOG hook: the height fog (crate::fog).
    fog: array<vec4<f32>, 12>,
    // Lane V3-DYNLIGHTS hook (after the fog): the run-time lights (crate::lighting::dynamic).
    dyn_head: vec4<f32>,
    dyn_lights: array<vec4<f32>, 256>,
    // Lane V3-LIGHTENV hook (after the run-time lights): the pawn's light environment (crate::lighting::environment).
    env: array<vec4<f32>, 4>,
    // Lane V3-SHADOWS hook (after the run-time lights): the dynamic shadow (crate::lighting::shadows).
    shadow_vp: mat4x4<f32>,
    shadow_params: vec4<f32>,
    shadow_mod: vec4<f32>,
    shadow_extra: vec4<f32>,
    // Lane V1-CHARMAT hook (last): the status-effect override (crate::anim::materials::StatusLook).
    status_tint: vec4<f32>,
    status_glow: vec4<f32>,
};

@group(0) @binding(0) var<uniform> globals: Globals;

// Lane V2-PAWNS: each section's diffuse texture, its tint (rgb) and its opacity-mask clip (w; 0 for none).
@group(1) @binding(0) var section_texture: texture_2d<f32>;
@group(1) @binding(1) var section_sampler: sampler;
@group(1) @binding(2) var<uniform> section: Section;
// Lane V1-SPEC hook: the section's specular texture (white without one).
@group(1) @binding(3) var section_spec: texture_2d<f32>;
// Lane V1-CHARMAT hook: the section's normal map and colour-zone mask (white placeholders without).
@group(1) @binding(4) var section_normal: texture_2d<f32>;
@group(1) @binding(5) var section_mask: texture_2d<f32>;
@group(1) @binding(6) var section_decal: texture_2d<f32>; // BL2_MMO fork (decision 2026-12-14-06)

struct Section {
    tint: vec4<f32>,
    // x: 1 when the section has a texture; y: the opacity-mask clip (0 for none); z: 1 for an unlit material
    // (BL2_MMO fork, decision 2026-12-13-03).
    flags: vec4<f32>,
    // Lane V1-SPEC hook: rgb the specular colour, w the power (crate::material::specular).
    spec: vec4<f32>,
    // Lane V1-CHARMAT hook (crate::anim::materials::CharSection::floats): x the normal map's form; zone mode,
    // highlight and shadow scales, emissive scale; x the mask layout (MaskLayout); p_ColorD; zones A, B, C x shadow,
    // midtone, hilight.
    char_normal: vec4<f32>,
    char_zone: vec4<f32>,
    char_mask: vec4<f32>,
    char_colour_d: vec4<f32>,
    char_zones: array<vec4<f32>, 9>,
    // BL2_MMO fork (decision 2026-12-14-06): the decal's colour, placement, channel scale, (intensity, on).
    char_decal_colour: vec4<f32>,
    char_decal_place: vec4<f32>,
    char_decal_channels: vec4<f32>,
    char_decal: vec4<f32>,
};

struct VertexOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) uv: vec2<f32>,
    // Lane V1-SPEC hook: the world position.
    @location(2) world: vec3<f32>,
    // Lane V1-CHARMAT hook: the skinned tangent.
    @location(3) tangent: vec4<f32>,
    @location(4) uv1: vec2<f32>, // BL2_MMO fork (decision 2026-12-14-06): UV set 1 (set 0 where the mesh has one)
};

@vertex
fn vs_main(@location(0) position: vec4<f32>, @location(1) normal: vec4<f32>, @location(2) uv: vec2<f32>,
    @location(3) tangent: vec4<f32>, @location(4) uv1: vec2<f32>) -> VertexOut {
    var out: VertexOut;
    out.clip = globals.view_proj * vec4<f32>(position.xyz, 1.0);
    out.normal = normal.xyz;
    out.uv = uv;
    out.world = position.xyz; // Lane V1-SPEC hook
    out.tangent = tangent; // Lane V1-CHARMAT hook
    out.uv1 = uv1;
    return out;
}

// Lane V1-CHARMAT: the colour-zone multiplier (rgb) and emissive amount (a) at `uv` (crate::anim::materials,
// rule 2; the earlier host's model, UNVERIFIED).
fn char_zone_colour(uv: vec2<f32>, uv1: vec2<f32>) -> vec4<f32> {
    // char_mask.x: 0 the whole mask is the zone mask; 1 split (light/dark left half, zones right half); 2 the zones
    // from the right half alone.
    let split = section.char_mask.x > 0.5 && section.char_mask.x < 1.5;
    var zuv = uv;
    if (section.char_mask.x > 0.5) {
        zuv = vec2<f32>(uv.x * 0.5 + 0.5, uv.y);
    }
    let ld_raw = textureSample(section_mask, section_sampler, vec2<f32>(uv.x * 0.5, uv.y));
    let zm = textureSample(section_mask, section_sampler, zuv);
    if (section.char_zone.x < 0.5) {
        return vec4<f32>(1.0, 1.0, 1.0, 0.0);
    }
    var ld = vec4<f32>(0.0);
    if (split) {
        ld = ld_raw;
    }
    let hl = clamp(ld.r * section.char_zone.y, 0.0, 1.0);
    let sh = clamp(ld.g * section.char_zone.z, 0.0, 1.0);
    var c = section.char_colour_d.rgb;
    var mask = array<f32, 3>(zm.r, zm.g, zm.b);
    for (var z = 0u; z < 3u; z = z + 1u) {
        let zone = mix(mix(section.char_zones[3u * z + 1u].rgb, section.char_zones[3u * z + 2u].rgb, hl),
            section.char_zones[3u * z].rgb, sh);
        c = mix(c, zone, mask[z]);
    }
    // BL2_MMO fork (decision 2026-12-14-06): Master_Player's decal layer (crate::anim::materials::DecalRule), its
    // texture clamped at the edge texels (the decal textures read are TA_Clamp).
    if (section.char_decal.y > 0.5) {
        let p = section.char_decal_place;
        let size = vec2<f32>(textureDimensions(section_decal));
        let duv = clamp((uv1 + p.zw) * p.xy + (vec2<f32>(1.0) - p.xy) * 0.5, 0.5 / size, vec2<f32>(1.0) - 0.5 / size);
        let decal = textureSampleLevel(section_decal, section_sampler, duv, 0.0);
        let m = zm.rgb * section.char_decal_channels.rgb;
        let w = clamp(dot(m, m) * section.char_decal.x, 0.0, 1.0) * decal.a;
        c = mix(c, section.char_decal_colour.rgb * decal.rgb, w);
    }
    return vec4<f32>(c, ld.b * section.char_zone.w);
}

@fragment
fn fs_main(in: VertexOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    var texel = textureSample(section_texture, section_sampler, in.uv);
    let spec_texel = textureSample(section_spec, section_sampler, in.uv); // Lane V1-SPEC hook
    let normal_texel = textureSample(section_normal, section_sampler, in.uv); // Lane V1-CHARMAT hook
    let zone = char_zone_colour(in.uv, in.uv1); // Lane V1-CHARMAT hook
    if (section.flags.x == 0.0) {
        texel = vec4<f32>(1.0);
    }
    if (section.flags.y > 0.0 && texel.a < section.flags.y) {
        discard;
    }
    var n = in.normal;
    if (!front) {
        n = -n;
    }
    // The scene shader's lit rule (crate::render, H8).
    let len = length(n);
    var unit = vec3<f32>(0.0, 0.0, 1.0);
    var sun = vec3<f32>(0.0, 0.0, 0.0);
    if (len > 0.0) {
        unit = n / len;
        // Lane V1-CHARMAT hook: the normal map, through the skinned packed tangent (binormal N x T x sign).
        let t = in.tangent.xyz;
        let has_t = select(0.0, 1.0, length(t) > 0.5);
        unit = perturb_normal(unit, vec4<f32>(t, has_t), cross(unit, t) * in.tangent.w, normal_texel, section.char_normal.x);
        sun = globals.sun.rgb * max(dot(unit, normalize(globals.sun_dir.xyz)), 0.0);
    }
    let sky = mix(globals.sky_lower.rgb, globals.sky_upper.rgb, unit.z * 0.5 + 0.5);
    // Lane V3-DYNLIGHTS hook: the lights that reach pawns (dynamic primitives), with their specular.
    let rt_light = dynamic_lights(in.world, unit, globals.camera.xyz - in.world, true, section.spec, spec_texel.rgb);
    // Lane V3-SHADOWS hook: the dynamic shadow on the sun term (pawns have no baked shadow) (crate::lighting::shadows).
    let dyn_visible = dyn_shadow(in.world, n);
    let sun_visible = dyn_shadow_sun(1.0, dyn_visible);
    let shadow_factor = dyn_shadow_modulate(dyn_visible, 1.0);
    // Lane V3-LIGHTENV hook: the light environment's SH term and AmbientGlow (zero when none is set).
    let light = (sky + sun * sun_visible + rt_light.diffuse + light_environment(unit)) * globals.params.x;
    // Lane V1-SPEC hook: the scene shader's specular term from the sun (no shadow map here).
    var specular = vec3<f32>(0.0);
    let to_eye = globals.camera.xyz - in.world;
    if (len > 0.0 && length(to_eye) > 0.0) {
        specular = specular_term(unit, normalize(globals.sun_dir.xyz), normalize(to_eye), globals.sun.rgb * sun_visible, section.spec,
            spec_texel.rgb) * globals.params.x;
    }
    specular = specular + rt_light.specular * globals.params.x; // Lane V3-DYNLIGHTS hook
    // Lane V3-FOG hook: the scene's fog term, opaque (crate::fog).
    // Lane V1-CHARMAT hook: the zone colour and the status tint multiply the diffuse; the zone's emissive amount and
    // the status glow are added (times the exposure, as the lit terms).
    let base = globals.color.rgb * section.tint.rgb * texel.rgb * zone.rgb
        * mix(vec3<f32>(1.0), globals.status_tint.rgb, globals.status_tint.w);
    // BL2_MMO fork (decision 2026-12-13-03): an unlit material's colour is its output, as the scene shader draws
    // one (light 1, no exposure, fog applied).
    if (section.flags.z > 0.5) {
        return colour_output(vec4<f32>(fog_apply(base, in.world, 0.0), 1.0));
    }
    let glow = (base * zone.a + globals.status_glow.rgb) * globals.params.x;
    let lit = (base * light + specular) * shadow_factor + glow; // Lane V3-SHADOWS hook
    return colour_output(vec4<f32>(fog_apply(lit, in.world, 0.0), 1.0));
}
"#;

/// Lane V1-WEAPMAT hook: the skin shader's whole source for `format` targets (the colour prelude, [`SHADER`] and the
/// lighting modules it calls), so `crate::weapon::material` can add its gun entry points to the same module.
pub(crate) fn skin_shader_source(format: wgpu::TextureFormat) -> String {
    format!("{}\n{SHADER}{}", crate::colour::shader_prelude(format), crate::material::specular::SHADER)
        + crate::fog::SHADER // Lane V3-FOG hook
        + crate::lighting::dynamic::SHADER // Lane V3-DYNLIGHTS hook
        + crate::lighting::environment::SHADER // Lane V3-LIGHTENV hook
        + crate::lighting::shadows::SHADER // Lane V3-SHADOWS hook
        + crate::material::normal::SHADER // Lane V1-CHARMAT hook: perturb_normal
}

/// Lane V3-SHADOWS hook: the skin's globals group: the uniform, the shadow map and its sampler.
fn skin_globals_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    globals: &wgpu::Buffer,
    view: &wgpu::TextureView,
    sampler: &wgpu::Sampler,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("skin globals"),
        layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(view) },
            wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(sampler) },
        ],
    })
}

/// Lane V2-PAWNS: how one section of the mesh is drawn: its index range, its diffuse texture (none: white), a
/// tint multiplied in (linear RGB) and the opacity-mask clip of a masked material (0 for none).
pub struct SectionLook<'a> {
    pub first_index: u32,
    pub index_count: u32,
    pub texture: Option<&'a wgpu::TextureView>,
    pub tint: [f32; 3],
    pub clip: f32,
    /// Lane V1-SPEC hook: the specular colour (RGB, zero for none) and power (A), and the specular texture (none:
    /// white) (`crate::material::specular`).
    pub specular: [f32; 4],
    pub specular_texture: Option<&'a wgpu::TextureView>,
    /// Lane V1-CHARMAT hook: the character block (normal map, colour zones) and its textures (`None`: none).
    pub character: Option<CharLook<'a>>,
    /// BL2_MMO fork (decision 2026-12-13-03): an unlit material: drawn in its colour without lighting.
    pub unlit: bool,
}

/// Lane V1-CHARMAT hook: a section's character look (`crate::anim::materials::CharSection::floats` and the uploaded
/// normal map and mask).
pub struct CharLook<'a> {
    pub floats: [f32; crate::anim::materials::CHAR_FLOATS],
    pub normal: Option<&'a wgpu::TextureView>,
    pub mask: Option<&'a wgpu::TextureView>,
    /// BL2_MMO fork (decision 2026-12-14-06): the decal texture.
    pub decal: Option<&'a wgpu::TextureView>,
}

/// Lane V1-CHARMAT hook: a fragment texture entry of the section layout.
fn char_texture_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

/// One section's draw: its index range and its bind group (texture, sampler, tint).
struct GpuSection {
    first: u32,
    count: u32,
    group: wgpu::BindGroup,
    _tint: wgpu::Buffer,
}

/// Bind-pose normals per vertex (see the module notes). A vertex whose faces cancel gets a zero normal (lit by the
/// ambient term only).
pub fn bind_normals(mesh: &SkeletalMesh) -> Vec<[f32; 3]> {
    let mut by_point = vec![[0.0f64; 3]; mesh.point_count.max(1)];
    for tri in mesh.indices.chunks_exact(3) {
        let v = |k: usize| mesh.vertices.get(tri[k] as usize);
        let (Some(a), Some(b), Some(c)) = (v(0), v(1), v(2)) else {
            continue;
        };
        let p = |x: &ow_assets::skeletal::SkinVertex| x.position.map(f64::from);
        let (pa, pb, pc) = (p(a), p(b), p(c));
        let e1 = [pb[0] - pa[0], pb[1] - pa[1], pb[2] - pa[2]];
        let e2 = [pc[0] - pa[0], pc[1] - pa[1], pc[2] - pa[2]];
        // UE3's index order runs against the outward normal: the outward normal is the negated cross product.
        let n = [
            -(e1[1] * e2[2] - e1[2] * e2[1]),
            -(e1[2] * e2[0] - e1[0] * e2[2]),
            -(e1[0] * e2[1] - e1[1] * e2[0]),
        ];
        for x in [a, b, c] {
            if let Some(acc) = by_point.get_mut(x.point) {
                for k in 0..3 {
                    acc[k] += n[k];
                }
            }
        }
    }
    mesh.vertices
        .iter()
        .map(|v| {
            let n = by_point.get(v.point).copied().unwrap_or([0.0; 3]);
            let len = ow_core::num::sqrt_f64(n[0] * n[0] + n[1] * n[1] + n[2] * n[2]);
            if len > 0.0 && len.is_finite() {
                // Unit vectors fit f32; float-to-float `as` rounds.
                n.map(|c| (c / len) as f32)
            } else {
                [0.0; 3]
            }
        })
        .collect()
}

/// The palette's bytes: the matrices' 16 floats each, column by column.
fn palette_bytes(palette: &[Mat4]) -> Vec<u8> {
    palette
        .iter()
        .flat_map(|m| m.cols.iter().flatten().flat_map(|v| v.to_le_bytes()))
        .collect()
}

fn floats(values: &[f32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

/// A skeletal mesh on the GPU: its bind vertices, the palette, the skinned output, and the two pipelines.
pub struct SkinnedMesh {
    vertex_count: u32,
    index_count: u32,
    bone_count: usize,
    palette: wgpu::Buffer,
    out: wgpu::Buffer,
    indices: wgpu::Buffer,
    /// Kept with the mesh; the compute bind group reads it.
    params: wgpu::Buffer,
    /// Lane V1-CHARMAT hook: the packed tangents the compute pass skins, and the status-effect override drawn.
    tangents: wgpu::Buffer,
    status: crate::anim::materials::StatusLook,
    compute: wgpu::ComputePipeline,
    compute_group: wgpu::BindGroup,
    draw: wgpu::RenderPipeline,
    globals: wgpu::Buffer,
    globals_group: wgpu::BindGroup,
    /// Lane V3-SHADOWS hook: the globals layout (to bind a scene's shadow map), and whether one is bound.
    globals_layout: wgpu::BindGroupLayout,
    shadow_map: bool,
    depth: Option<(wgpu::TextureView, u32, u32)>,
    color: [f32; 3],
    /// Lane V2-PAWNS: the UV of each vertex (vertex buffer 1), the section layout, sampler and white texture, and the
    /// sections drawn (one white, untinted section over every index unless [`SkinnedMesh::set_sections`] is called).
    uvs: wgpu::Buffer,
    section_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    white: wgpu::TextureView,
    sections: Vec<GpuSection>,
    /// BL2_MMO fork: the palette and placement the last [`SkinnedMesh::skin`] wrote (the skinned buffer holds their
    /// result until the next write).
    last_skin: std::cell::RefCell<Option<(Vec<Mat4>, Mat4)>>,
}

impl SkinnedMesh {
    /// Uploads `mesh` (with its bind `normals`) for drawing into `format` targets. Refuses a mesh with more than
    /// [`MAX_BONES`] bones, no vertices, or a vertex naming a bone it does not have.
    pub fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        mesh: &SkeletalMesh,
        normals: &[[f32; 3]],
    ) -> Result<SkinnedMesh, String> {
        let bone_count = mesh.bones.len();
        if bone_count == 0 || bone_count > MAX_BONES {
            return Err(format!(
                "{bone_count} bones: the palette holds 1 to {MAX_BONES}"
            ));
        }
        if mesh.vertices.is_empty() || normals.len() != mesh.vertices.len() {
            return Err("no vertices, or not one normal per vertex".into());
        }
        let vertex_count = u32::try_from(mesh.vertices.len()).map_err(|_| "too many vertices")?;
        let index_count = u32::try_from(mesh.indices.len()).map_err(|_| "too many indices")?;
        let mut src = Vec::with_capacity(mesh.vertices.len() * 12);
        let mut bones = Vec::with_capacity(mesh.vertices.len() * 4);
        for (v, n) in mesh.vertices.iter().zip(normals) {
            if v.influences.len() > 4 || v.influences.iter().any(|i| i.bone >= bone_count) {
                return Err(
                    "a vertex has more than four influences or names a missing bone".into(),
                );
            }
            let mut w = [0.0f32; 4];
            let mut b = [0u32; 4];
            for (k, inf) in v.influences.iter().enumerate() {
                w[k] = inf.weight;
                b[k] = u32::try_from(inf.bone).map_err(|_| "bone index")?;
            }
            src.extend_from_slice(&[
                v.position[0],
                v.position[1],
                v.position[2],
                1.0,
                n[0],
                n[1],
                n[2],
                0.0,
            ]);
            src.extend_from_slice(&w);
            bones.extend_from_slice(&b);
        }
        if mesh.indices.iter().any(|i| *i >= vertex_count) {
            return Err("an index points past the vertices".into());
        }
        let src = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("skin source"),
            contents: &floats(&src),
            usage: wgpu::BufferUsages::STORAGE,
        });
        let bones = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("skin bones"),
            contents: &bones
                .iter()
                .flat_map(|b| b.to_le_bytes())
                .collect::<Vec<u8>>(),
            usage: wgpu::BufferUsages::STORAGE,
        });
        let palette = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("skin palette"),
            size: (bone_count * 64) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let out = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("skinned vertices"),
            size: u64::from(vertex_count) * OUT_VERTEX_BYTES,
            usage: wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::VERTEX
                | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let indices = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("skin indices"),
            contents: &mesh
                .indices
                .iter()
                .flat_map(|i| i.to_le_bytes())
                .collect::<Vec<u8>>(),
            usage: wgpu::BufferUsages::INDEX,
        });
        // Lane V1-CHARMAT hook: the packed tangents (zero, no normal mapping, until `SkinnedMesh::set_tangents`).
        let tangents = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("skin tangents"),
            size: u64::from(vertex_count) * 16,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("skin params"),
            size: PARAMS_BYTES,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        // Lane V2-PAWNS: the colour prelude, so the output is encoded as the scene shader encodes it.
        // Lane V1-SPEC hook: the specular term after the shader.
        let source = skin_shader_source(format); // Lane V1-WEAPMAT hook: the composition moved to a function
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("skin shader"),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });
        let storage = |binding: u32, read_only: bool| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let compute_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("skin compute"),
            entries: &[
                storage(0, true),
                storage(1, true),
                storage(2, true),
                storage(3, false),
                storage(5, true), // Lane V1-CHARMAT hook: the tangents
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let compute_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("skin compute"),
            layout: &compute_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: src.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: bones.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: palette.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: out.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: params.as_entire_binding(),
                },
                // Lane V1-CHARMAT hook.
                wgpu::BindGroupEntry { binding: 5, resource: tangents.as_entire_binding() },
            ],
        });
        let compute_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("skin compute"),
                bind_group_layouts: &[Some(&compute_layout)],
                immediate_size: 0,
            });
        let compute = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("skin compute"),
            layout: Some(&compute_pipeline_layout),
            module: &shader,
            entry_point: Some("cs_main"),
            compilation_options: Default::default(),
            cache: None,
        });
        let globals = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("skin globals"),
            size: GLOBALS_BYTES,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        // Lane V3-SHADOWS hook: the dynamic shadow map and its sampler at bindings 1 and 2 (a placeholder until
        // `SkinnedMesh::set_shadow_map`).
        let [shadow_map_entry, shadow_sampler_entry] = crate::lighting::shadows::layout_entries();
        let globals_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("skin globals"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                shadow_map_entry,
                shadow_sampler_entry,
            ],
        });
        let (shadow_view, shadow_sampler) = crate::lighting::shadows::placeholder(device);
        let globals_group = skin_globals_group(device, &globals_layout, &globals, &shadow_view, &shadow_sampler);
        // Lane V2-PAWNS: the section group and the UV buffer.
        let section_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("skin section"),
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
                // Lane V1-SPEC hook: the section's specular texture.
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
                // Lane V1-CHARMAT hook: the normal map and the colour-zone mask.
                char_texture_entry(4),
                char_texture_entry(5),
                char_texture_entry(6), // BL2_MMO fork (decision 2026-12-14-06): the decal
            ],
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("skin section"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            address_mode_w: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        // Bound where a section has no texture; never sampled then (the section's flag says so).
        let white = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("skin no texture"),
                size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&Default::default());
        // BL2_MMO fork (decision 2026-12-14-06): UV set 0 then UV set 1 (set 0 again where the mesh has no set 1).
        let has_uv1 = mesh.uv1.len() == mesh.vertices.len();
        let uv_floats: Vec<f32> = mesh
            .vertices
            .iter()
            .enumerate()
            .flat_map(|(i, v)| {
                let uv1 = if has_uv1 { mesh.uv1[i] } else { v.uv };
                [v.uv[0], v.uv[1], uv1[0], uv1[1]]
            })
            .collect();
        let uvs = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("skin uvs"),
            contents: &floats(&uv_floats),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let draw_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("skin draw"),
            bind_group_layouts: &[Some(&globals_layout), Some(&section_layout)],
            immediate_size: 0,
        });
        let draw = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("skin draw"),
            layout: Some(&draw_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[
                    Some(wgpu::VertexBufferLayout {
                        array_stride: OUT_VERTEX_BYTES,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        // Lane V1-CHARMAT hook: the skinned tangent at location 3.
                        attributes: &wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 3 => Float32x4],
                    }),
                    Some(wgpu::VertexBufferLayout {
                        array_stride: UV_VERTEX_BYTES,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &wgpu::vertex_attr_array![2 => Float32x2, 4 => Float32x2],
                    }),
                ],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                front_face: crate::render::FRONT_FACE,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Greater),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let mut mesh = SkinnedMesh {
            last_skin: std::cell::RefCell::new(None),
            vertex_count,
            index_count,
            bone_count,
            palette,
            out,
            indices,
            params,
            tangents, // Lane V1-CHARMAT hook
            status: crate::anim::materials::StatusLook::default(), // Lane V1-CHARMAT hook
            compute,
            compute_group,
            draw,
            globals,
            globals_group,
            globals_layout, // Lane V3-SHADOWS hook
            shadow_map: false, // Lane V3-SHADOWS hook
            depth: None,
            color: SKIN_COLOR,
            uvs,
            section_layout,
            sampler,
            white,
            sections: Vec::new(),
        };
        mesh.set_sections(
            device,
            &[SectionLook { first_index: 0, index_count, texture: None, tint: [1.0; 3], clip: 0.0, specular: [0.0; 4], specular_texture: None, character: None, unlit: false }],
        )?;
        Ok(mesh)
    }

    /// Lane V2-PAWNS: replaces the sections drawn ([`SectionLook`]). Refuses a range past the indices.
    pub fn set_sections(&mut self, device: &wgpu::Device, looks: &[SectionLook<'_>]) -> Result<(), String> {
        let mut sections = Vec::with_capacity(looks.len());
        for look in looks {
            let end = look.first_index.checked_add(look.index_count);
            if end.is_none_or(|e| e > self.index_count) {
                return Err(format!("a section of {} indices from {} is past the mesh", look.index_count, look.first_index));
            }
            // Lane V1-CHARMAT hook: the character block after the specular (generic where none).
            let generic = crate::anim::materials::CharSection::default().floats();
            let char_floats = look.character.as_ref().map_or(generic, |c| c.floats);
            let mut values: Vec<f32> = vec![
                    look.tint[0],
                    look.tint[1],
                    look.tint[2],
                    1.0,
                    if look.texture.is_some() { 1.0 } else { 0.0 },
                    look.clip,
                    if look.unlit { 1.0 } else { 0.0 },
                    0.0,
                    // Lane V1-SPEC hook.
                    look.specular[0],
                    look.specular[1],
                    look.specular[2],
                    look.specular[3],
                ];
            values.extend_from_slice(&char_floats);
            debug_assert_eq!(values.len() * 4, SECTION_BYTES);
            let tint = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("skin section tint"),
                contents: &floats(&values),
                usage: wgpu::BufferUsages::UNIFORM,
            });
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("skin section"),
                layout: &self.section_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(look.texture.unwrap_or(&self.white)),
                    },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                    wgpu::BindGroupEntry { binding: 2, resource: tint.as_entire_binding() },
                    // Lane V1-SPEC hook.
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(look.specular_texture.unwrap_or(&self.white)),
                    },
                    // Lane V1-CHARMAT hook.
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: wgpu::BindingResource::TextureView(
                            look.character.as_ref().and_then(|c| c.normal).unwrap_or(&self.white),
                        ),
                    },
                    wgpu::BindGroupEntry {
                        binding: 5,
                        resource: wgpu::BindingResource::TextureView(
                            look.character.as_ref().and_then(|c| c.mask).unwrap_or(&self.white),
                        ),
                    },
                    wgpu::BindGroupEntry {
                        binding: 6,
                        resource: wgpu::BindingResource::TextureView(
                            look.character.as_ref().and_then(|c| c.decal).unwrap_or(&self.white),
                        ),
                    },
                ],
            });
            sections.push(GpuSection { first: look.first_index, count: look.index_count, group, _tint: tint });
        }
        self.sections = sections;
        Ok(())
    }

    pub fn bone_count(&self) -> usize {
        self.bone_count
    }

    /// Writes the palette (one model-space matrix per bone) and the placement, and records the skinning pass.
    /// Refuses a palette of another length, or a palette or placement with a non-finite entry.
    pub fn skin(
        &self,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        palette: &[Mat4],
        place: &Mat4,
    ) -> Result<(), String> {
        if palette.len() != self.bone_count {
            return Err(format!(
                "a palette of {} matrices for {} bones",
                palette.len(),
                self.bone_count
            ));
        }
        if !palette.iter().all(Mat4::is_finite) {
            return Err("a palette matrix is not finite".into());
        }
        if !place.is_finite() {
            return Err("the placement is not finite".into());
        }
        // BL2_MMO fork: the same palette and placement as the last write: the skinned buffer already holds this result
        // (nothing else writes it), so neither the upload nor the pass is repeated.
        if let Ok(last) = self.last_skin.try_borrow()
            && last.as_ref().is_some_and(|(p, at)| p.as_slice() == palette && at == place)
        {
            return Ok(());
        }
        if let Ok(mut last) = self.last_skin.try_borrow_mut() {
            *last = Some((palette.to_vec(), *place));
        }
        queue.write_buffer(&self.palette, 0, &palette_bytes(palette));
        let mut params = palette_bytes(std::slice::from_ref(place));
        for v in [self.vertex_count, 0, 0, 0] {
            params.extend_from_slice(&v.to_le_bytes());
        }
        queue.write_buffer(&self.params, 0, &params);
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("skin"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&self.compute);
        pass.set_bind_group(0, &self.compute_group, &[]);
        pass.dispatch_workgroups(self.vertex_count.div_ceil(WORKGROUP), 1, 1);
        Ok(())
    }

    fn depth_view(&mut self, device: &wgpu::Device, width: u32, height: u32) -> wgpu::TextureView {
        if let Some((view, w, h)) = &self.depth
            && *w == width
            && *h == height
        {
            return view.clone();
        }
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("skin depth"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        self.depth = Some((view.clone(), width, height));
        view
    }

    /// Records the draw of the skinned vertices over `target` (its colour kept, a fresh depth buffer), seen through
    /// `view_proj` and lit by `lighting`. Call after [`SkinnedMesh::skin`] in the same encoder.
    // The frame's parts, as `crate::render::SceneRenderer::encode` takes them (the same allow there).
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        size: (u32, u32),
        view_proj: &Mat4,
        lighting: &Lighting,
    ) {
        self.set_view(queue, view_proj, lighting);
        let depth = self.depth_view(device, size.0, size.1);
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("skin draw"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &depth,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(0.0),
                    store: wgpu::StoreOp::Discard,
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        self.draw_in(&mut pass);
    }

    /// The draw's colour, linear RGB ([`SKIN_COLOR`] unless set): a flat stand-in for the mesh's material (H8 owns
    /// materials).
    pub fn set_color(&mut self, color: [f32; 3]) {
        self.color = color;
    }

    /// Writes the draw's view-projection, lighting and colour, for [`SkinnedMesh::draw_in`] (call before the pass).
    pub fn set_view(&self, queue: &wgpu::Queue, view_proj: &Mat4, lighting: &Lighting) {
        self.set_view_env(queue, view_proj, lighting, None);
    }

    /// Lane V3-LIGHTENV hook: [`SkinnedMesh::set_view`] with a pawn's light environment, whose per-pawn light list
    /// replaces `lighting.dynamic` and whose SH term is drawn (`None`: the camera list and no term).
    pub fn set_view_env(
        &self,
        queue: &wgpu::Queue,
        view_proj: &Mat4,
        lighting: &Lighting,
        env: Option<&crate::lighting::environment::EnvResult>,
    ) {
        let mut globals = palette_bytes(std::slice::from_ref(view_proj));
        for v3 in [
            lighting.sun_direction,
            lighting.sun,
            lighting.sky_upper,
            lighting.sky_lower,
        ] {
            globals.extend(floats(&[v3[0], v3[1], v3[2], 0.0]));
        }
        globals.extend(floats(&[lighting.exposure, 0.0, 0.0, 0.0]));
        globals.extend(floats(&[self.color[0], self.color[1], self.color[2], 1.0]));
        // Lane V1-SPEC hook: the camera position, solved from the view-projection.
        let eye = crate::material::specular::camera_position(view_proj).unwrap_or([0.0; 3]);
        globals.extend(floats(&[eye[0], eye[1], eye[2], 1.0]));
        globals.extend(lighting.fog.bytes()); // Lane V3-FOG hook
        // Lane V3-DYNLIGHTS hook; lane V3-LIGHTENV hook: a pawn's own list where it has an environment.
        globals.extend(env.map_or(&lighting.dynamic, |e| &e.list).bytes());
        globals.extend(env.map_or_else(|| vec![0u8; crate::lighting::environment::ENV_BYTES], |e| e.bytes()));
        // Lane V3-SHADOWS hook: the frame's shadow only where a scene's map is bound (the placeholder draws none).
        let none = crate::lighting::shadows::ShadowFrame::default();
        globals.extend(if self.shadow_map { &lighting.shadow } else { &none }.bytes());
        globals.extend(self.status.bytes()); // Lane V1-CHARMAT hook
        queue.write_buffer(&self.globals, 0, &globals);
    }

    /// Lane V1-CHARMAT hook: each vertex's packed tangent (`crate::anim::materials::tangents_of`). Refuses a list of
    /// another length.
    pub fn set_tangents(&self, queue: &wgpu::Queue, tangents: &[[f32; 4]]) -> Result<(), String> {
        if tangents.len() != self.vertex_count as usize {
            return Err(format!("{} tangents for {} vertices", tangents.len(), self.vertex_count));
        }
        let flat: Vec<f32> = tangents.iter().flatten().copied().collect();
        queue.write_buffer(&self.tangents, 0, &floats(&flat));
        Ok(())
    }

    /// Lane V1-CHARMAT hook: the status-effect override drawn from the next [`SkinnedMesh::set_view_env`].
    pub fn set_status(&mut self, status: crate::anim::materials::StatusLook) {
        self.status = status;
    }

    /// Lane V3-SHADOWS hook: binds the scene's dynamic shadow map (`crate::lighting::shadows::Shadows`) for the
    /// receiving side.
    pub fn set_shadow_map(&mut self, device: &wgpu::Device, view: &wgpu::TextureView, sampler: &wgpu::Sampler) {
        self.globals_group = skin_globals_group(device, &self.globals_layout, &self.globals, view, sampler);
        self.shadow_map = true;
    }

    /// Lane V3-SHADOWS hook: the skinned vertex buffer, the index buffer and the index count, for the shadow casters.
    pub fn shadow_buffers(&self) -> (&wgpu::Buffer, &wgpu::Buffer, u32) {
        (&self.out, &self.indices, self.index_count)
    }

    /// Lane V1-WEAPMAT hook: what another pipeline needs to draw this mesh's skinned vertices with the same globals
    /// (`crate::weapon::material`): the globals layout and group, the skinned vertex buffer, the UV buffer and the
    /// index buffer with its count.
    pub(crate) fn draw_parts(&self) -> (&wgpu::BindGroupLayout, &wgpu::BindGroup, &wgpu::Buffer, &wgpu::Buffer, &wgpu::Buffer, u32) {
        (&self.globals_layout, &self.globals_group, &self.out, &self.uvs, &self.indices, self.index_count)
    }

    /// Draws the skinned vertices into a pass the caller owns, which must have this mesh's target format and a
    /// [`DEPTH_FORMAT`] depth attachment (the scene pass of `crate::render::SceneRenderer::encode_with` does). Call
    /// after [`SkinnedMesh::skin`] and [`SkinnedMesh::set_view`], before the pass begins.
    pub fn draw_in(&self, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_pipeline(&self.draw);
        pass.set_bind_group(0, &self.globals_group, &[]);
        pass.set_vertex_buffer(0, self.out.slice(..));
        pass.set_vertex_buffer(1, self.uvs.slice(..));
        pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
        // Lane V2-PAWNS: one draw per section, each with its own texture and tint.
        for s in &self.sections {
            pass.set_bind_group(1, &s.group, &[]);
            pass.draw_indexed(s.first..s.first + s.count, 0, 0..1);
        }
    }

    /// Skins with `palette` and `place` and reads the skinned positions back (blocking): one `[x, y, z]` per vertex.
    /// For tests.
    pub fn read_back(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        palette: &[Mat4],
        place: &Mat4,
    ) -> Result<Vec<[f32; 3]>, String> {
        let bytes = u64::from(self.vertex_count) * OUT_VERTEX_BYTES;
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("skin readback"),
            size: bytes,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("skin readback"),
        });
        self.skin(queue, &mut encoder, palette, place)?;
        encoder.copy_buffer_to_buffer(&self.out, 0, &readback, 0, bytes);
        queue.submit([encoder.finish()]);
        let slice = readback.slice(..);
        // wgpu wants a Send callback; a Mutex in an Arc carries the outcome back to this thread.
        let mapped = Arc::new(Mutex::new(None));
        let done = Arc::clone(&mapped);
        slice.map_async(wgpu::MapMode::Read, move |r| {
            if let Ok(mut slot) = done.lock() {
                *slot = Some(r);
            }
        });
        device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|e| e.to_string())?;
        match mapped
            .lock()
            .map_err(|_| "the readback callback panicked")?
            .take()
        {
            Some(Ok(())) => {}
            Some(Err(e)) => return Err(e.to_string()),
            None => return Err("the readback buffer was not mapped".into()),
        }
        let data = slice.get_mapped_range().map_err(|e| e.to_string())?;
        let out = data
            .chunks_exact(OUT_VERTEX_BYTES as usize) // Lane V1-CHARMAT hook: the vertex grew a tangent
            .map(|v| {
                let f = |k: usize| f32::from_le_bytes([v[k], v[k + 1], v[k + 2], v[k + 3]]);
                [f(0), f(4), f(8)]
            })
            .collect();
        drop(data);
        readback.unmap();
        Ok(out)
    }
}

#[cfg(test)]
pub(crate) mod tests;
