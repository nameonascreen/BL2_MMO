//! Owner: lane H2-DRAW (host track, stage 2). The scene renderer on wgpu: it uploads a [`DrawPlan`] once (LOD 0
//! vertex and index buffers, and lane V2-CULL's LODs past 0 as their own meshes, one instance buffer, the textures) and draws it: each opaque, masked or sky batch as one
//! instanced, indexed draw, each blended instance on its own (lane H8-MATERIALS, below). Nothing here claims BL2's
//! look (no normal maps, lightmaps, fog or shadows).
//!
//! AI-assisted (Claude Code). Written from the wgpu 30.0.1 API, not from any listing. Decision:
//! `docs/decisions/2026-11/2026-11-16-51-*`.
//!
//! **Depth** is reverse-Z with no far plane ([`crate::frame::perspective_reverse_z_infinite`]): a `Depth32Float`
//! buffer cleared to 0, compare `Greater`.
//!
//! **Front faces.** A draw whose world transform does not mirror uses [`FRONT_FACE`]; a mirroring one
//! ([`crate::frame::Affine::mirrors`]) the other face, `Cw`, as B2 did. [`FRONT_FACE`] is `Ccw`, settled by the drawn
//! test `a_known_triangle_renders_with_each_winding` (module `tests`): a triangle whose index order runs against its
//! stored normal, as the retired UE5 host's OBJ adapter read UE3's order, faces a camera on its normal's side when
//! drawn through the boundary's view and projection with `Ccw`. That UE3 meshes follow that order is the data side
//! of the question: the installed Sanctuary driver counts it (decision 51). One-sided materials cull back faces;
//! two-sided ones cull nothing and light the back side with the flipped normal.
//!
//! **Textures** are decoded one at a time through the source the caller gives (on the installed game,
//! [`crate::scene::Scene::decode_texture`], that is `ow-assets`) and uploaded with every resident mip that halves the
//! one before; the CPU copy is dropped at once. Each material's diffuse is the best of its candidates that decodes
//! ([`crate::draw::pick_from`]): a candidate that does not decode, or has no mip the device takes, is skipped for the
//! next, as the tool skips it; a material with none left is drawn with a plain grey texture. Both are counted.
//!
//! **Normal maps** (lane V1-NORMAL, `crate::material::normal`): group 1 binding 5 is the slot's normal map and vertex
//! buffer 3 the mesh's tangents; `fs_main` perturbs the normal before lighting.
//!
//! **Normals** go through each instance's normal matrix (the inverse transpose of its 3x3, computed on the CPU in
//! `f64`, [`crate::draw::normal_matrix`]), not the model matrix, so non-uniform scales light slanted faces correctly.
//!
//! **Materials and passes** (lane H8-MATERIALS). Each material slot of the plan has its own bind group: its colour
//! texture (the diffuse, or the sky's time-of-day strip), a data texture (the sky's clouds), and a
//! uniform with its constant colour, clip value, lit or unlit, blend and sky inputs. A frame draws the sky first
//! (no depth write, no depth test, unlit, so everything else covers it), then the opaque and masked batches (a
//! masked one discards where the diffuse alpha is under its clip value: the diffuse alpha as the opacity mask is the
//! old host's approximation, the graphs being stripped), then every translucent, additive and modulate instance on
//! its own, back to front by its origin, with the depth test and no depth write. Translucent blends by the diffuse
//! alpha, additive adds, modulate multiplies what is behind. A translucent material is drawn only where its opacity
//! has a source the host can read: one with no diffuse is left out of the plan
//! ([`crate::draw::PlanStats::blended_skipped`], which leaves out additive and modulate ones with no diffuse too),
//! one whose diffuse has alpha 255 everywhere (DXT1, say) is left out here
//! ([`UploadStats::translucent_without_alpha`]), and so is any blended one none of whose candidates decodes
//! ([`UploadStats::blended_undecoded`]). Drawn, the first two covered the scene opaquely (Sanctuary's water decals
//! in white, a cloud layer's DXT1 dust as a yellow and black band); their opacity is the stripped graph's.
//! UNVERIFIED: the game draws them, and their look waits for a graph reading. Lane V1-TRANSLUCENT
//! (`translucent`) now gives a blended material with no diffuse a source where the packages show one (a mask with a
//! colour, or the cooked list's sole texture), an opacity scalar, and sorts by each section's bounds centre; what it
//! cannot read stays out, counted with its reason. The sky strip is sampled through its
//! own clamped sampler; the other textures repeat.
//!
//! **Baked lighting** (lane H9-LIGHTMAPS). Group 2 binds a batch's light map atlases (coefficients 0 and 1) and its
//! shadow atlas, each in its package's colour space (`crate::colour`), with a clamped sampler; vertex buffer 2 holds a per-vertex light map's samples (a
//! zero buffer for every other draw). An instance with a light map takes it as its indirect light instead of the sky
//! term: `coefficient 0 x scale 0 + coefficient 1 x scale 1` (texels or vertex samples, each channel over 255). The
//! sun is then multiplied by the shadow map's visibility: the texel as is for a shadow-factor map, or for a distance
//! field a smooth step of width [`DISTANCE_FIELD_HALF_WIDTH`] around one half. **The decode is a fit, UNVERIFIED**:
//! how the game combines the coefficients and its shadow-map penumbra are not read; only the data path is (decision
//! `2026-11-16-65-*`). The coefficient textures' encoding is their packages' (lane V0-COLOUR, `crate::colour`: sRGB,
//! the class default, UNVERIFIED for the intrinsic `LightMapTexture2D`), and per-vertex samples are decoded the same
//! way.
//!
//! **Lighting** ([`Lighting`]) is the packages' when the caller reads them ([`Lighting::from_scene`]): the
//! dominant directional light along its direction, and the sky light as a hemisphere term (its lower colour facing
//! down, its upper colour facing up), the sum scaled by one exposure. Unlit materials take their colour as is.
//!
//! **Targets** are 8-bit RGBA or BGRA, sRGB or not ([`capture_order`]). The shader works in linear colour; on an
//! sRGB target the hardware encodes it, on a plain one the shader encodes it (lane V0-COLOUR, `crate::colour`), so
//! the curve is applied once either way. The window's surface asks for an sRGB format when the adapter offers one
//! (`crate::gpu`).
//!
//! **Textures' colour space** (lane V0-COLOUR): each texture is uploaded sRGB or linear as its own package tags and
//! class default say (`crate::colour::space_of`), whatever slot it fills.
//!
//! **No panic on the device's errors**: they go to the uncaptured-error handler of [`crate::gpu`] in a window run;
//! the headless context of the tests installs its own.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ow_assets::texture::TextureAsset;
use ow_core::DetMap;
use wgpu::util::DeviceExt;

use crate::camera::{Controls, FlyCamera};
use crate::draw::{
    BatchKey, DrawPlan, Instance, LightMode, MaterialSlot, ShadowMode, VERTEX_BYTES, back_to_front,
    pick_from,
};
use crate::frame::Mat4;
use crate::lighting::SceneLights;
use crate::material::{Blend, SKY_HORIZON_ROW};
use crate::post::outline;
use crate::post::chain::{PostChain, SCENE_FORMAT}; // Lane V5-CHAIN hook

/// The front face of a draw whose transform does not mirror (module documentation).
pub const FRONT_FACE: wgpu::FrontFace = wgpu::FrontFace::Ccw;
/// The front face of a mirroring draw.
pub const MIRRORED_FRONT_FACE: wgpu::FrontFace = wgpu::FrontFace::Cw;
/// The depth buffer's format.
pub const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// The clear colour (linear RGBA), a pale sky.
pub const CLEAR: wgpu::Color = wgpu::Color {
    r: 0.45,
    g: 0.6,
    b: 0.8,
    a: 1.0,
};
/// The direction toward the sun (Z-up, normalised in the shader): high, from the south-east.
pub const SUN_DIRECTION: [f32; 3] = [0.35, 0.45, 0.82];
/// Ambient and sun strengths (a viewer's choice, as B2's were).
pub const AMBIENT: f32 = 0.35;
pub const SUN: f32 = 0.75;
/// The grey of an untextured or undecoded draw (sRGB bytes).
pub const GREY: [u8; 4] = [180, 180, 180, 255];
/// Bytes of one instance: the column-major 4x4 world matrix, the normal matrix's three columns (each padded to four
/// floats), then the baked lighting (lane H9): the light map rectangle, the shadow map rectangle, coefficient 0's
/// scale with the light mode, coefficient 1's scale with the shadow mode.
const INSTANCE_BYTES: u64 = 176;
/// Bytes of one per-vertex light map sample in its vertex buffer: two `FColor`s. Lane V1-VCOLOR hook: then the
/// override colour and its flag (`crate::draw::vertex_colour::LIGHT_WORDS_BYTES`).
const VERTEX_LIGHT_BYTES: u64 = crate::draw::vertex_colour::LIGHT_WORDS_BYTES;
/// Half the width of the band around one half over which a distance-field shadow map goes from shadowed to lit
/// (a host choice: the game's penumbra scale is not read; UNVERIFIED).
pub const DISTANCE_FIELD_HALF_WIDTH: f32 = 0.05;
/// Bytes of the per-frame uniforms: view-projection, sun direction, sun, sky upper, sky lower, exposure.
/// Lane V1-SPEC hook: and the camera position (`crate::material::specular`).
/// Lane V3-FOG hook: then the fog (`crate::fog::FOG_BYTES`), last.
/// Lane V3-DYNLIGHTS hook: then the run-time lights (`crate::lighting::dynamic::DYNAMIC_BYTES`), after the fog.
/// Lane V3-SHADOWS hook: then the dynamic shadow (`crate::lighting::shadows::SHADOW_BYTES`), last.
const GLOBALS_BYTES: u64 = 160
    + crate::fog::FOG_BYTES as u64
    + crate::lighting::dynamic::DYNAMIC_BYTES as u64
    + crate::lighting::shadows::SHADOW_BYTES as u64;

const SHADER: &str = r#"
struct Globals {
    view_proj: mat4x4<f32>,
    sun_dir: vec4<f32>,
    sun: vec4<f32>,
    sky_upper: vec4<f32>,
    sky_lower: vec4<f32>,
    params: vec4<f32>,
    // Lane V1-SPEC hook: the camera position (crate::material::specular).
    camera: vec4<f32>,
    // Lane V3-FOG hook: the height fog (crate::fog).
    fog: array<vec4<f32>, 12>,
    // Lane V3-DYNLIGHTS hook (after the fog): the run-time lights (crate::lighting::dynamic).
    dyn_head: vec4<f32>,
    dyn_lights: array<vec4<f32>, 256>,
    // Lane V3-SHADOWS hook (after the run-time lights): the dynamic shadow (crate::lighting::shadows).
    shadow_vp: mat4x4<f32>,
    shadow_params: vec4<f32>,
    shadow_mod: vec4<f32>,
    shadow_extra: vec4<f32>,
};

struct Material {
    color: vec4<f32>,
    // x clip, y unlit, z masked, w alpha mode (0 opaque, 1 translucent, 2 additive, 3 modulate)
    params: vec4<f32>,
    // x strip column, y sky brightness, z cloud brightness, w cloud cap opacity
    sky: vec4<f32>,
    // x sky, y the strip row the clouds take their colour from; Lane V2-SKY hook: w 1 where the sky is fogged
    flags: vec4<f32>,
    // Lane V2-FOLIAGE hook: (amplitude, frequency, wavelength, kind) and (direction, secondary) (crate::foliage).
    wind: vec4<f32>,
    wind_dir: vec4<f32>,
    // Lane V1-PARAMS hook: rgb, the diffuse tint its parameters give (crate::material::params); w 1.
    tint: vec4<f32>,
    // Lane V1-EMISSIVE hook: (colour, mode) and the channel weights (crate::material::emissive).
    emissive: vec4<f32>,
    emissive_channel: vec4<f32>,
    // Lane V1-SPEC hook (keep last): rgb the specular colour, w the power; spec_flags.x 1 where binding 7 holds the
    // specular texture (crate::material::specular).
    spec: vec4<f32>,
    spec_flags: vec4<f32>,
    // Lane V1-TRANSLUCENT hook: (mode, opacity, opacity set, 0) (crate::render::translucent).
    translucent: vec4<f32>,
    // Lane V1-VCOLOR hook (after the specular): rgb the vertex paint colour multiplier, w 1 where binding 8 holds the
    // paint texture (crate::draw::vertex_colour).
    paint: vec4<f32>,
    // Lane V1-MASTERS hook (after the paint): (rule mode, diffuse U and V scale, 0), then the rule's values: UV scales
    // of bindings 9 and 10, two colours (w: snow amount / mask inverted; noise scale and offset), channel weights
    // (crate::material::masters).
    master: vec4<f32>,
    master_a: vec4<f32>,
    master_b: vec4<f32>,
    master_c: vec4<f32>,
    master_chan: vec4<f32>,
};

@group(0) @binding(0) var<uniform> globals: Globals;
@group(1) @binding(0) var colour: texture_2d<f32>;
@group(1) @binding(1) var colour_sampler: sampler;
@group(1) @binding(2) var data: texture_2d<f32>;
@group(1) @binding(3) var<uniform> material: Material;
// The sky strip's own sampler: clamped, so a column or row at the strip's edge does not blend with the other edge.
@group(1) @binding(4) var strip_sampler: sampler;
// Lane V1-NORMAL hook: the slot's normal map, linear (crate::material::normal); its form is material.flags.z.
@group(1) @binding(5) var normal_map: texture_2d<f32>;
// Lane V1-EMISSIVE hook: the slot's emissive texture, in its package's colour space (crate::material::emissive).
@group(1) @binding(6) var emissive_map: texture_2d<f32>;
// Lane V1-SPEC hook: the slot's specular texture (crate::material::specular); binding 6 is lane V1-EMISSIVE's.
@group(1) @binding(7) var spec_map: texture_2d<f32>;
// Lane V1-VCOLOR hook: the slot's vertex paint texture (crate::draw::vertex_colour).
@group(1) @binding(8) var paint_map: texture_2d<f32>;
// Lane V1-MASTERS hook: the rule's layer (snow) and mask (snow noise or colour mask) textures (crate::material::masters).
@group(1) @binding(9) var master_layer: texture_2d<f32>;
@group(1) @binding(10) var master_mask: texture_2d<f32>;
@group(2) @binding(0) var light_map_0: texture_2d<f32>;
@group(2) @binding(1) var light_map_1: texture_2d<f32>;
@group(2) @binding(2) var shadow_map: texture_2d<f32>;
@group(2) @binding(3) var light_sampler: sampler;

const DISTANCE_FIELD_HALF_WIDTH: f32 = 0.05;

struct VertexIn {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    // Lane V1-NORMAL hook: the UV set and the light-map UV set read as one attribute (same bytes), freeing location
    // 10 for the tangent (the default limit is 16 attributes).
    @location(2) uvs: vec4<f32>,
    @location(3) m0: vec4<f32>,
    @location(4) m1: vec4<f32>,
    @location(5) m2: vec4<f32>,
    @location(6) m3: vec4<f32>,
    @location(7) n0: vec4<f32>,
    @location(8) n1: vec4<f32>,
    @location(9) n2: vec4<f32>,
    // Lane V1-NORMAL hook: TangentX's bytes and the binormal sign byte, unorm (crate::material::normal). Lane
    // V1-VCOLOR hook: read as two words, the tangent's then the mesh's vertex colour (crate::draw::vertex_colour).
    @location(10) tangent: vec2<u32>,
    // Light map rectangle, shadow map rectangle, (scale 0, light mode), (scale 1, shadow mode).
    @location(11) l0: vec4<f32>,
    @location(12) l1: vec4<f32>,
    @location(13) l2: vec4<f32>,
    @location(14) l3: vec4<f32>,
    // A per-vertex light map's two samples, B G R A bytes each (one attribute: the default limit is 16). Lane
    // V1-VCOLOR hook: then the component's override colour and 1 where it has one (crate::draw::vertex_colour).
    @location(15) samples: vec4<u32>,
};

struct VertexOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) light_uv: vec2<f32>,
    @location(3) @interpolate(flat) l0: vec4<f32>,
    @location(4) @interpolate(flat) l1: vec4<f32>,
    @location(5) @interpolate(flat) l2: vec4<f32>,
    @location(6) @interpolate(flat) l3: vec4<f32>,
    @location(7) s0: vec3<f32>,
    @location(8) s1: vec3<f32>,
    // Lane V1-NORMAL hook: the tangent through the model matrix (w: 1 where the mesh has one), and the binormal.
    @location(9) tangent: vec4<f32>,
    @location(10) binormal: vec3<f32>,
    // Lane V1-SPEC hook: the world position, for the view direction.
    @location(11) world: vec3<f32>,
    // Lane V1-VCOLOR hook: the vertex colour, R G B A.
    @location(12) vcolour: vec4<f32>,
};

@vertex
fn vs_main(v: VertexIn) -> VertexOut {
    let model = mat4x4<f32>(v.m0, v.m1, v.m2, v.m3);
    var out: VertexOut;
    // Lane V2-FOLIAGE hook: the material's wind sway (crate::foliage), its height range in the normal columns' w.
    let world = foliage_wind(model, v.position, v.n0.w, v.n1.w);
    out.clip = globals.view_proj * world;
    // Lane V1-SPEC hook.
    out.world = world.xyz;
    let normal_matrix = mat3x3<f32>(v.n0.xyz, v.n1.xyz, v.n2.xyz);
    out.normal = normal_matrix * v.normal;
    out.uv = v.uvs.xy;
    out.light_uv = v.uvs.zw;
    // Lane V1-NORMAL hook: TangentY = cross(TangentZ, TangentX) * sign in the mesh's space, then both tangent-plane
    // vectors through the model matrix's 3x3 (crate::material::normal).
    let packed = unpack4x8unorm(v.tangent.x) * 2.0 - 1.0; // Lane V1-VCOLOR: the same bytes, one word
    let model3 = mat3x3<f32>(v.m0.xyz, v.m1.xyz, v.m2.xyz);
    let has_tangent = abs(packed.w) > 0.5 && length(packed.xyz) > 0.5;
    out.tangent = vec4<f32>(model3 * packed.xyz, select(0.0, 1.0, has_tangent));
    out.binormal = model3 * (cross(v.normal, packed.xyz) * sign(packed.w));
    out.l0 = v.l0;
    out.l1 = v.l1;
    out.l2 = v.l2;
    out.l3 = v.l3;
    // Lane V0-COLOUR hook: the samples decoded in the texture light maps' space (crate::colour).
    out.s0 = colour_vertex_light(unpack4x8unorm(v.samples.x).zyx);
    out.s1 = colour_vertex_light(unpack4x8unorm(v.samples.y).zyx);
    // Lane V1-VCOLOR hook: the component's override colour where it has one, else the mesh's (B G R A bytes).
    out.vcolour = select(unpack4x8unorm(v.tangent.y), unpack4x8unorm(v.samples.z), v.samples.w != 0u).zyxw;
    return out;
}

@fragment
fn fs_main(in: VertexOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    // Every sample first, in uniform control flow.
    // Lane V1-MASTERS hook: the diffuse at its permutation's lookup scale.
    let texel = textureSample(colour, colour_sampler, master_uv(in.uv));
    let strip_sky = textureSample(colour, strip_sampler, vec2<f32>(material.sky.x, in.uv.y));
    let strip_cloud = textureSample(colour, strip_sampler, vec2<f32>(material.sky.x, material.flags.y));
    let cloud = textureSample(data, colour_sampler, in.uv).r;
    let coefficient_0 = textureSample(light_map_0, light_sampler, in.light_uv * in.l0.xy + in.l0.zw).rgb;
    let coefficient_1 = textureSample(light_map_1, light_sampler, in.light_uv * in.l0.xy + in.l0.zw).rgb;
    let shadow_texel = textureSample(shadow_map, light_sampler, in.light_uv * in.l1.xy + in.l1.zw).r;
    // Lane V1-NORMAL hook.
    let normal_texel = textureSample(normal_map, colour_sampler, in.uv);
    // Lane V1-EMISSIVE hook.
    let emissive_texel = textureSample(emissive_map, colour_sampler, in.uv);
    // Lane V1-SPEC hook.
    let spec_texel = textureSample(spec_map, colour_sampler, in.uv);
    // Lane V1-VCOLOR hook.
    let paint_texel = textureSample(paint_map, colour_sampler, in.uv);
    // Lane V1-MASTERS hook.
    let master_layer_texel = textureSample(master_layer, colour_sampler, in.uv * material.master_a.xy);
    let master_mask_texel = textureSample(master_mask, colour_sampler, in.uv * material.master_a.zw);
    if (material.flags.x > 0.5) {
        // The sky record's formula (NATIVE_SKY_APPROXIMATION.md): the strip at the time-of-day column and the dome's
        // V, the clouds' colour from the strip's horizon row, mixed by the cloud texture's R times the cap opacity.
        let sky = strip_sky.rgb * material.sky.y;
        let cloud_colour = strip_cloud.rgb * material.sky.y * material.sky.z;
        let coverage = clamp(cloud * material.sky.w, 0.0, 1.0);
        // Lane V3-FOG hook: the sky dome is fogged as any mesh (crate::fog). Lane V2-SKY hook: unless its base sets
        // bAllowFog false (material.flags.w 0; crate::sky::SkyLook).
        let sky_rgb = mix(sky, cloud_colour, coverage);
        let fogged = fog_apply(sky_rgb, in.world, 0.0);
        return colour_output(vec4<f32>(select(sky_rgb, fogged, material.flags.w > 0.5), 1.0));
    }
    // Lane V1-PARAMS hook: the parameters' diffuse tint.
    let tinted0 = texel * material.color * vec4<f32>(material.tint.rgb, 1.0);
    // Lane V1-MASTERS hook: the per-master rule over the tinted diffuse; the geometric normal's world Z for "up".
    var geo = in.normal;
    if (!front) {
        geo = -geo;
    }
    let up = select(0.0, normalize(geo).z, length(geo) > 0.0);
    let tinted = vec4<f32>(master_rule(tinted0.rgb, master_layer_texel, master_mask_texel, up), tinted0.a);
    // Lane V1-VCOLOR hook: the vertex paint layer over the diffuse (by name, UNVERIFIED).
    let painted = vec4<f32>(vertex_paint(tinted.rgb, paint_texel, in.vcolour, material.paint), tinted.a);
    // Lane V1-TRANSLUCENT hook: a mask source's colour and alpha, and the opacity scalar.
    let base = translucent_base(painted, texel, material.translucent);
    if (material.params.z > 0.5 && base.a < material.params.x) {
        discard;
    }
    var light = vec3<f32>(1.0, 1.0, 1.0);
    var specular = vec3<f32>(0.0, 0.0, 0.0); // Lane V1-SPEC hook
    var shadow_factor = vec3<f32>(1.0, 1.0, 1.0); // Lane V3-SHADOWS hook
    if (material.params.y < 0.5) {
        var n = in.normal;
        if (!front) {
            n = -n;
        }
        let len = length(n);
        var unit = vec3<f32>(0.0, 0.0, 1.0);
        var sun = vec3<f32>(0.0, 0.0, 0.0);
        if (len > 0.0) {
            unit = n / len;
            // Lane V1-NORMAL hook: the normal map perturbs the normal before lighting.
            unit = perturb_normal(unit, in.tangent, in.binormal, normal_texel, material.flags.z);
            sun = globals.sun.rgb * max(dot(unit, normalize(globals.sun_dir.xyz)), 0.0);
        }
        // Lane V3-DYNLIGHTS hook: the run-time lights reaching world geometry, with their specular.
        let spec_mask = select(vec3<f32>(1.0), spec_texel.rgb, material.spec_flags.x > 0.5);
        let rt_light = dynamic_lights(in.world, unit, globals.camera.xyz - in.world, false, material.spec, spec_mask);
        var indirect = mix(globals.sky_lower.rgb, globals.sky_upper.rgb, unit.z * 0.5 + 0.5);
        if (in.l2.w > 1.5) {
            indirect = coefficient_0 * in.l2.xyz + coefficient_1 * in.l3.xyz;
        } else if (in.l2.w > 0.5) {
            indirect = in.s0 * in.l2.xyz + in.s1 * in.l3.xyz;
        }
        var visible = 1.0;
        if (in.l3.w > 1.5) {
            visible = smoothstep(0.5 - DISTANCE_FIELD_HALF_WIDTH, 0.5 + DISTANCE_FIELD_HALF_WIDTH, shadow_texel);
        } else if (in.l3.w > 0.5) {
            visible = shadow_texel;
        }
        // Lane V3-SHADOWS hook: the movers' and pawns' shadow, no deeper than the baked one (crate::lighting::shadows).
        let dyn_visible = dyn_shadow(in.world, n);
        visible = dyn_shadow_sun(visible, dyn_visible);
        shadow_factor = dyn_shadow_modulate(dyn_visible, visible);
        light = (indirect + sun * visible + rt_light.diffuse) * globals.params.x; // Lane V3-DYNLIGHTS hook
        // Lane V1-SPEC hook: the dominant light's highlight, shadowed as its diffuse is (crate::material::specular).
        let mask = select(vec3<f32>(1.0), spec_texel.rgb, material.spec_flags.x > 0.5);
        let to_eye = globals.camera.xyz - in.world;
        if (len > 0.0 && length(to_eye) > 0.0) {
            specular = specular_term(unit, normalize(globals.sun_dir.xyz), normalize(to_eye), globals.sun.rgb * visible,
                material.spec, mask) * globals.params.x;
        }
        specular = specular + rt_light.specular * globals.params.x; // Lane V3-DYNLIGHTS hook
    }
    // Lane V1-EMISSIVE hook: the emissive term after lighting, so light and shadow maps do not dim it; Lane V1-SPEC:
    // plus the specular term.
    let lit_rgb = (base.rgb * light + specular) * shadow_factor // Lane V3-SHADOWS hook
        + emissive_term(emissive_texel, material.emissive, material.emissive_channel);
    // Lane V3-FOG hook: the height fog over every pass, by its alpha mode (crate::fog).
    let rgb = fog_apply(lit_rgb, in.world, material.params.w);
    // Lane V0-COLOUR hook: colour_output encodes for a plain target (crate::colour).
    if (material.params.w > 0.5 && material.params.w < 1.5) {
        return colour_output(vec4<f32>(rgb, base.a));
    }
    return colour_output(vec4<f32>(rgb, 1.0));
}

// Lane V5-OUTLINE hook: the edge-detection opt-out mask (crate::post::outline). An opted-out opaque or masked
// material's visible pixels, drawn after the scene pass with the depth test GreaterEqual and no depth write; masked
// materials discard as fs_main does.
@fragment
fn fs_mask(in: VertexOut) -> @location(0) vec4<f32> {
    let base = textureSample(colour, colour_sampler, master_uv(in.uv)) * material.color; // Lane V1-MASTERS hook
    if (material.params.z > 0.5 && base.a < material.params.x) {
        discard;
    }
    return vec4<f32>(1.0, 0.0, 0.0, 1.0);
}
"#;

/// The 16 floats of a matrix, column by column.
fn matrix_bytes(m: &Mat4, out: &mut Vec<u8>) {
    for v in m.cols.iter().flatten() {
        out.extend_from_slice(&v.to_le_bytes());
    }
}

/// One instance as the instance buffer holds it ([`INSTANCE_BYTES`]).
/// `light`/`shadow` false drop the instance's light map or shadow map (their textures did not decode).
fn instance_bytes(i: &Instance, light: bool, shadow: bool, out: &mut Vec<u8>) {
    matrix_bytes(&i.world, out);
    // Lane V2-FOLIAGE hook: each column's padding carries the instance's wind range (crate::foliage).
    for (col, pad) in i.normal.iter().zip(i.wind) {
        for v in col.iter().chain(&[pad]) {
            out.extend_from_slice(&v.to_le_bytes());
        }
    }
    let l = &i.light;
    let mode = match l.mode {
        LightMode::Texture if light => 2.0,
        LightMode::Vertex if light => 1.0,
        _ => 0.0f32,
    };
    let shadowed = match l.shadow {
        ShadowMode::DistanceField if shadow => 2.0,
        ShadowMode::Factor if shadow => 1.0,
        _ => 0.0f32,
    };
    let (mode, shadowed) = ([mode], [shadowed]);
    let values = l
        .lightmap_rect
        .iter()
        .chain(&l.shadow_rect)
        .chain(&l.scales[0])
        .chain(&mode)
        .chain(&l.scales[1])
        .chain(&shadowed);
    for v in values {
        out.extend_from_slice(&v.to_le_bytes());
    }
}

/// Whether captured bytes of `format` come in RGBA order (`Some(false)`), BGRA order (`Some(true)`), or are a format
/// the capture does not convert (`None`).
pub fn capture_order(format: wgpu::TextureFormat) -> Option<bool> {
    match format {
        wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Rgba8UnormSrgb => Some(false),
        wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb => Some(true),
        _ => None,
    }
}

/// The per-frame uniforms for `view_proj` and `lighting`.
/// Lane V2-FOLIAGE hook: `params.y` is the renderer's time, seconds.
/// Lane V1-SPEC hook: `eye`, the camera position, last.
fn globals_bytes(view_proj: &Mat4, lighting: &Lighting, time: f32, eye: [f32; 3]) -> Vec<u8> {
    let mut out = Vec::with_capacity(GLOBALS_BYTES as usize);
    matrix_bytes(view_proj, &mut out);
    for v3 in [
        lighting.sun_direction,
        lighting.sun,
        lighting.sky_upper,
        lighting.sky_lower,
        [lighting.exposure, time, 0.0],
        eye,
    ] {
        for v in v3.iter().chain(&[0.0]) {
            out.extend_from_slice(&v.to_le_bytes());
        }
    }
    out.extend_from_slice(&lighting.fog.bytes()); // Lane V3-FOG hook
    out.extend_from_slice(&lighting.dynamic.bytes()); // Lane V3-DYNLIGHTS hook
    out.extend_from_slice(&lighting.shadow.bytes()); // Lane V3-SHADOWS hook
    out
}

/// The mips of `texture` the GPU can take as one chain: the first resident mip and each following one that halves
/// it (to at least 1), as long as the sizes fit `max_dimension`.
pub(crate) fn mip_chain(texture: &TextureAsset, max_dimension: u32) -> Vec<usize> {
    let mut chain = Vec::new();
    let mut expect: Option<(u32, u32)> = None;
    for (i, mip) in texture.mips.iter().enumerate() {
        let size = (mip.width, mip.height);
        match expect {
            None if size.0 <= max_dimension && size.1 <= max_dimension => {}
            None => continue,
            Some(e) if e == size => {}
            Some(_) => break,
        }
        chain.push(i);
        if size == (1, 1) {
            break;
        }
        expect = Some(((size.0 / 2).max(1), (size.1 / 2).max(1)));
    }
    chain
}

/// Where the renderer gets a decoded texture by object path.
pub type TextureSource = Box<dyn FnMut(&str) -> Result<TextureAsset, String>>;

/// What the upload counted.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct UploadStats {
    pub meshes: usize,
    pub vertex_bytes: u64,
    pub index_bytes: u64,
    pub instance_bytes: u64,
    /// Textures decoded and uploaded (a texture uploaded both as colour and as data counts twice).
    pub textures: usize,
    /// Candidate textures that did not decode, or had no mip the device takes (each skipped for the next).
    pub textures_failed: usize,
    /// Lane V0-TEXFMT hook: textures uploaded without their top mip (a streamed mip whose cache bytes could not be
    /// had; `ow-host --texture-census` lists why), counted among [`UploadStats::textures`].
    pub textures_lower_mip: usize,
    pub texture_bytes: u64,
    /// Lane R8-UPRENDER: textures uploaded as their BC1 / BC3 blocks ([`bc`]), counted among
    /// [`UploadStats::textures`].
    pub textures_bc: usize,
    /// Materials drawn with a later candidate because a better one failed.
    pub fallbacks: usize,
    /// Materials with candidates of which none decoded, drawn grey.
    pub grey_materials: usize,
    /// Material slots uploaded.
    pub slots: usize,
    /// Sky batches drawn with both their textures (the strip and the clouds); a sky batch missing one is drawn
    /// with grey in its place and not counted.
    pub sky_batches: usize,
    /// Translucent slots not drawn because their diffuse has no alpha below 255 (a DXT1 texture, say): the opacity
    /// comes from the stripped graph, and drawing the diffuse's alpha would draw the whole surface opaque.
    pub translucent_without_alpha: usize,
    /// Blended slots (translucent, additive, modulate) with diffuse candidates of which none decoded, not drawn:
    /// grey in their place would cover, veil or darken what is behind (they are in `grey_materials` too).
    pub blended_undecoded: usize,
    /// Section instances of the slots of `translucent_without_alpha` and `blended_undecoded`, not drawn.
    pub skipped_instances: usize,
    /// Lighting slots uploaded (lane H9), and those whose light map or shadow map textures did not all decode (their
    /// instances are drawn without the part that failed).
    pub lightings: usize,
    pub lighting_failed: usize,
    /// Bytes of per-vertex light map samples uploaded.
    pub vertex_light_bytes: u64,
    /// The uploaded textures by decode space and role (lane V0-COLOUR).
    pub colour: crate::colour::ColourCensus,
}

/// The scene's light as the shader takes it.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lighting {
    /// The direction toward the sun (normalised in the shader).
    pub sun_direction: [f32; 3],
    /// Linear colour times brightness.
    pub sun: [f32; 3],
    /// The sky light's upper and lower hemispheres, linear colour times brightness.
    pub sky_upper: [f32; 3],
    pub sky_lower: [f32; 3],
    /// What the lit sum is multiplied by.
    pub exposure: f32,
    /// Lane V3-FOG hook: the levels' fog (`crate::fog`); the default draws none.
    pub fog: crate::fog::FogUniform,
    /// Lane V3-DYNLIGHTS hook: the frame's run-time lights (`crate::lighting::dynamic`); the default draws none.
    pub dynamic: crate::lighting::dynamic::LightList,
    /// Lane V3-SHADOWS hook: the frame's dynamic shadow (`crate::lighting::shadows`); the default draws none.
    pub shadow: crate::lighting::shadows::ShadowFrame,
}

impl Lighting {
    /// Stage 2's viewer constants: [`SUN_DIRECTION`], [`SUN`] and [`AMBIENT`] in both hemispheres, exposure 1.
    pub fn viewer() -> Lighting {
        Lighting {
            sun_direction: SUN_DIRECTION,
            sun: [SUN; 3],
            sky_upper: [AMBIENT; 3],
            sky_lower: [AMBIENT; 3],
            exposure: 1.0,
            fog: Default::default(), // Lane V3-FOG hook
            dynamic: Default::default(), // Lane V3-DYNLIGHTS hook
            shadow: Default::default(), // Lane V3-SHADOWS hook
        }
    }

    /// From the packages' lights: the sun's colour times brightness along its direction, the sky light's two
    /// hemispheres. The exposure maps the brightest sum (the sun at full incidence plus the upper sky) to 1: a viewer
    /// choice, since how BL2 exposes and tonemaps them, and the lightmaps that carry its indirect light, are not read.
    /// [`Lighting::viewer`] when the scene has no directional light.
    pub fn from_scene(lights: &SceneLights) -> Lighting {
        let Some(sun) = &lights.sun else {
            return Lighting::viewer();
        };
        let scale = |c: [f32; 3], b: f32| c.map(|v| v * b);
        let (upper, lower) = match &lights.sky {
            Some(s) => (
                scale(s.color, s.brightness),
                scale(s.lower_color, s.lower_brightness),
            ),
            None => ([0.0; 3], [0.0; 3]),
        };
        let sun_light = scale(sun.color, sun.brightness);
        let peak = (0..3)
            .map(|k| sun_light[k] + upper[k])
            .fold(0.0f32, f32::max);
        Lighting {
            sun_direction: sun.toward(),
            sun: sun_light,
            sky_upper: upper,
            sky_lower: lower,
            exposure: if peak > 0.0 && peak.is_finite() {
                1.0 / peak
            } else {
                1.0
            },
            fog: Default::default(), // Lane V3-FOG hook: the caller sets the scene's (crate::fog::SceneFog)
            dynamic: Default::default(), // Lane V3-DYNLIGHTS hook: set per frame (crate::lighting::dynamic)
            shadow: Default::default(), // Lane V3-SHADOWS hook
        }
    }
}

/// How a batch is drawn, in frame order: the sky first, then opaque and masked with depth writes, then the blended
/// ones back to front.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Pass {
    Sky,
    Opaque,
    Translucent,
    Additive,
    Modulate,
}

impl Pass {
    fn of(slot: Option<&MaterialSlot>) -> Pass {
        match slot {
            Some(s) if s.sky.is_some() => Pass::Sky,
            Some(s) => match s.blend {
                Blend::Translucent => Pass::Translucent,
                Blend::Additive => Pass::Additive,
                Blend::Modulate => Pass::Modulate,
                _ => Pass::Opaque,
            },
            None => Pass::Opaque,
        }
    }

    fn blended(self) -> bool {
        matches!(self, Pass::Translucent | Pass::Additive | Pass::Modulate)
    }

    /// The shader's alpha mode: 0 opaque, 1 translucent (alpha kept), 2 additive, 3 modulate.
    fn alpha_mode(self) -> f32 {
        match self {
            Pass::Translucent => 1.0,
            Pass::Additive => 2.0,
            Pass::Modulate => 3.0,
            _ => 0.0,
        }
    }
}

/// Bytes of one material uniform: colour, parameters, sky inputs, flags, and (lane V2-FOLIAGE) the wind's two vec4s.
/// Lane V1-PARAMS hook: and the parameters' tint `vec4` (`crate::material::params`); Lane V1-EMISSIVE hook: plus
/// the emissive's two vec4s after it; Lane V1-SPEC hook: and the specular's two `vec4`s, last.
const MATERIAL_BYTES: u64 = 64
    + crate::foliage::WIND_BYTES as u64
    + crate::material::params::TINT_BYTES as u64
    + crate::material::emissive::EMISSIVE_BYTES as u64
    + crate::material::specular::SPEC_BYTES as u64
    + translucent::TRANSLUCENT_BYTES as u64 // Lane V1-TRANSLUCENT hook
    + crate::draw::vertex_colour::PAINT_BYTES as u64 // Lane V1-VCOLOR hook
    + crate::material::masters::MASTER_BYTES as u64; // Lane V1-MASTERS hook

/// A slot's uniform (the shader's `Material`).
fn material_bytes(slot: Option<&MaterialSlot>, pass: Pass) -> Vec<u8> {
    let mut v = [0f32; (MATERIAL_BYTES / 4) as usize];
    let color = slot.and_then(|s| s.constant).unwrap_or([1.0, 1.0, 1.0]);
    v[..3].copy_from_slice(&color);
    v[3] = 1.0;
    if let Some(s) = slot {
        v[4] = s.clip;
        v[5] = f32::from(u8::from(s.unlit || s.sky.is_some()));
        v[6] = f32::from(u8::from(s.blend == Blend::Masked));
        v[7] = pass.alpha_mode();
        if let Some(sky) = &s.sky {
            v[8] = sky.column();
            v[9] = sky.sky_brightness;
            v[10] = sky.cloud_brightness;
            v[11] = sky.cloud_cap_opacity;
            v[12] = 1.0;
            v[13] = SKY_HORIZON_ROW;
            // Lane V2-SKY hook: flags.w, 1 where height fog is drawn over the dome (crate::sky::SkyLook::fog).
            v[15] = f32::from(u8::from(sky.look.fog));
        }
    }
    let mut bytes: Vec<u8> = v.iter().flat_map(|f| f.to_le_bytes()).collect();
    // Lane V1-PARAMS hook: the slot's tint (none: white).
    crate::material::params::set_tint(&mut bytes, slot.map_or(crate::material::params::NO_TINT, |s| s.tint));
    // Lane V1-TRANSLUCENT hook: the slot's mode and opacity (none: as before).
    if let Some(s) = slot {
        translucent::set_uniform(&mut bytes, &s.translucent);
    }
    // Lane V1-MASTERS hook: the defaults (diffuse scale 1, generic); the upload sets the slot's rule.
    crate::material::masters::set_uniform(&mut bytes, None, false, false);
    bytes
}

/// BL2_MMO fork: where [`SceneRenderer::encode_batch`] records: a render pass (whose methods take resources of any
/// lifetime) or a render bundle encoder (which keeps them for `'a`).
trait DrawTarget<'a> {
    fn set_pipeline(&mut self, pipeline: &'a wgpu::RenderPipeline);
    fn set_bind_group(&mut self, index: u32, group: Option<&'a wgpu::BindGroup>, offsets: &[u32]);
    fn set_vertex_buffer(&mut self, slot: u32, slice: Option<wgpu::BufferSlice<'a>>);
    fn set_index_buffer(&mut self, slice: wgpu::BufferSlice<'a>, format: wgpu::IndexFormat);
    fn draw_indexed(&mut self, indices: std::ops::Range<u32>, base_vertex: i32, instances: std::ops::Range<u32>);
}

impl<'a> DrawTarget<'a> for wgpu::RenderPass<'_> {
    fn set_pipeline(&mut self, pipeline: &'a wgpu::RenderPipeline) {
        wgpu::RenderPass::set_pipeline(self, pipeline);
    }
    fn set_bind_group(&mut self, index: u32, group: Option<&'a wgpu::BindGroup>, offsets: &[u32]) {
        wgpu::RenderPass::set_bind_group(self, index, group, offsets);
    }
    fn set_vertex_buffer(&mut self, slot: u32, slice: Option<wgpu::BufferSlice<'a>>) {
        if let Some(slice) = slice {
            wgpu::RenderPass::set_vertex_buffer(self, slot, slice);
        }
    }
    fn set_index_buffer(&mut self, slice: wgpu::BufferSlice<'a>, format: wgpu::IndexFormat) {
        wgpu::RenderPass::set_index_buffer(self, slice, format);
    }
    fn draw_indexed(&mut self, indices: std::ops::Range<u32>, base_vertex: i32, instances: std::ops::Range<u32>) {
        wgpu::RenderPass::draw_indexed(self, indices, base_vertex, instances);
    }
}

impl<'a> DrawTarget<'a> for wgpu::RenderBundleEncoder<'a> {
    fn set_pipeline(&mut self, pipeline: &'a wgpu::RenderPipeline) {
        wgpu::RenderBundleEncoder::set_pipeline(self, pipeline);
    }
    fn set_bind_group(&mut self, index: u32, group: Option<&'a wgpu::BindGroup>, offsets: &[u32]) {
        wgpu::RenderBundleEncoder::set_bind_group(self, index, group, offsets);
    }
    fn set_vertex_buffer(&mut self, slot: u32, slice: Option<wgpu::BufferSlice<'a>>) {
        if let Some(slice) = slice {
            wgpu::RenderBundleEncoder::set_vertex_buffer(self, slot, slice);
        }
    }
    fn set_index_buffer(&mut self, slice: wgpu::BufferSlice<'a>, format: wgpu::IndexFormat) {
        wgpu::RenderBundleEncoder::set_index_buffer(self, slice, format);
    }
    fn draw_indexed(&mut self, indices: std::ops::Range<u32>, base_vertex: i32, instances: std::ops::Range<u32>) {
        wgpu::RenderBundleEncoder::draw_indexed(self, indices, base_vertex, instances);
    }
}

/// What a frame's render pass has bound so far: a draw sets only what differs.
#[derive(Default)]
struct Bound {
    pipeline: Option<(Pass, bool, bool)>,
    material: Option<Option<u32>>,
    lighting: Option<Option<u32>>,
    mesh: Option<u32>,
}

struct GpuMesh {
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
}

struct GpuBatch {
    key: BatchKey,
    pass: Pass,
    first_index: u32,
    index_count: u32,
    instance_offset: u64,
    instances: u32,
    /// Each instance's origin, for the back-to-front order of blended batches.
    origins: Vec<[f32; 3]>,
    /// Lane V1-TRANSLUCENT hook: the section's bounds centre in mesh space; `origins` hold it through each world.
    centre: [f32; 3],
}

/// The uploaded scene and the pipelines that draw it.
pub struct SceneRenderer {
    format: wgpu::TextureFormat,
    pipelines: DetMap<(Pass, bool, bool), wgpu::RenderPipeline>,
    globals: wgpu::Buffer,
    globals_group: wgpu::BindGroup,
    lighting: Lighting,
    material_groups: Vec<wgpu::BindGroup>,
    default_group: wgpu::BindGroup,
    lighting_groups: Vec<wgpu::BindGroup>,
    default_lighting: wgpu::BindGroup,
    /// By lighting slot: a per-vertex light map's samples.
    vertex_lights: Vec<Option<wgpu::Buffer>>,
    zero_light: wgpu::Buffer,
    meshes: Vec<GpuMesh>,
    instances: Option<wgpu::Buffer>,
    batches: Vec<GpuBatch>,
    depth: Option<(wgpu::TextureView, u32, u32)>,
    pub upload: UploadStats,
    /// Lane V1-TRANSLUCENT hook: by plan slot, why the upload left a blended slot out (`None`: kept).
    pub translucent_skipped: Vec<Option<&'static str>>,
    /// Lane V5-CHAIN hook: the post-process chain (crate::post::chain): the HDR scene target, the resolved
    /// settings, and its passes, the first ported one BL2's ink outlines (lane V5-OUTLINE).
    pub post: PostChain,
    /// Lane V5-BLOOM hook: the handle on the bloom pass installed in the chain's Uber slot (crate::post::bloom), for
    /// the capture's census.
    pub bloom: crate::post::bloom::BloomHandle,
    /// Lane V4-FLARES hook: the handle on the light shaft pass in the chain's Uber slot (crate::flares): the scene's
    /// source, the clock, and the last frame's values.
    pub shafts: crate::flares::ShaftHandle,
    /// Lane V5-AA hook: the handle on the FXAA pass in the chain's FXAA slot (crate::post::aa): the option.
    pub aa: crate::post::aa::AaHandle,
    /// Lane V5-DOF hook: the handle on the depth of field and ambient occlusion passes (crate::post::dof), for the
    /// capture's census.
    pub dof: crate::post::dof::DofHandle,
    // Lane V5-OUTLINE hook: the mask pipelines of opted-out batches by (two-sided, mirrored), and whether each
    // material slot opts out.
    mask_pipelines: DetMap<(bool, bool), wgpu::RenderPipeline>,
    edge_disabled: Vec<bool>,
    /// Lane V5-GRADE hook (joined with V5-CHAIN): the colour grade's inputs, its pass installed in the chain's Uber
    /// slot, or why it is not drawn (crate::post::grade).
    pub grade: Result<crate::post::grade::GradeInputs, String>,
    /// Lane V2-TERRAINLAYERS hook: the blended terrains (crate::terrain::layers).
    pub terrain_layers: crate::terrain::layers::TerrainLayersGpu,
    /// Lane V2-WATER hook: the water slots' pass (crate::water).
    pub water: crate::water::WaterGpu,
    /// Lane V1-NORMAL hook: normal maps by slot and tangent buffers by mesh (crate::material::normal).
    pub normals: crate::material::normal::NormalMaps,
    /// Lane V1-EMISSIVE hook: emissive textures and uniform values by slot (crate::material::emissive).
    pub emissive: crate::material::emissive::EmissiveMaps,
    /// Lane V2-CULL hook (it took over lane V2-FOLIAGE's foliage cull list): every placement's draw distance and LOD
    /// (crate::draw::cull). Lane V2-FOLIAGE hook: the clock the wind reads, seconds.
    pub cull: crate::draw::cull::CullGpu,
    /// BL2_MMO fork: the scene pass's opaque and masked draws recorded once as a render bundle and replayed every
    /// frame (their list never changes: culling and LODs rewrite the instance buffer, not the draws). `None` until the
    /// first frame records it; [`SceneRenderer::bundle_refused`] when a draw cannot go in one.
    opaque_bundle: Option<wgpu::RenderBundle>,
    bundle_refused: bool,
    time: f64,
    /// Lane V1-SPEC hook: what the specular upload drew (crate::material::specular).
    pub specular: crate::material::specular::SpecularUpload,
    /// Lane V1-VCOLOR hook: what the vertex colours uploaded (`crate::draw::vertex_colour`).
    pub vertex_colour: crate::draw::vertex_colour::ColourUpload,
    /// Lane V4-PSYSSIM hook: the live particles and their sprites (`crate::particles`), drawn after the blended
    /// meshes; the caller installs and steps them.
    pub particles: Option<crate::particles::ParticleLayer>,
    /// Lane V4-DECALS hook: the placed and spawned decals (`crate::decals`), projected over the opaque pass's depth
    /// before the caller's world objects; the caller installs them.
    pub decals: Option<crate::decals::DecalLayer>,
    /// Lane V1-ANIM hook: the animated material parameters and the slots' uniform buffers they write each frame
    /// (`crate::material::animated`).
    pub animated: crate::material::animated::AnimatedGpu,
    /// Lane V3-DYNLIGHTS hook: the scene's lights, tracks and toggles (`crate::lighting::dynamic`; the caller sets
    /// them, the default changes nothing), and what the last frame drew.
    pub dynamic_lights: crate::lighting::dynamic::DynamicLights,
    pub dynamic_frame: crate::lighting::dynamic::FrameStats,
    /// Lane V3-SHADOWS hook: the dynamic shadow map, its casters and settings (`crate::lighting::shadows`; the caller
    /// sets them with [`SceneRenderer::set_shadows`], the default draws none).
    pub shadows: crate::lighting::shadows::Shadows,
}

/// Texture views by object path, each decoded once in its own colour space (`crate::colour`, lane V0-COLOUR), with
/// whether every texel of the largest uploaded level has alpha 255: `None` when it failed.
type Uploaded = DetMap<String, Option<(wgpu::TextureView, bool)>>;

/// Staged upload bytes after which the renderer submits, so wgpu can free the staging copies (lane V0-COLOUR: with
/// none, every texture's staging copy lived until the first frame, which a software adapter could not hold).
const UPLOAD_FLUSH_BYTES: u64 = 256 * 1024 * 1024;

impl SceneRenderer {
    /// Uploads `plan` for drawing into `format` targets lit by `lighting`, decoding its textures through `textures`.
    /// `Err` for a target format the renderer does not draw into ([`capture_order`]), a buffer larger than the device
    /// allows, or more instances in a batch than a draw can count.
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        plan: &DrawPlan,
        lighting: Lighting,
        textures: &mut dyn FnMut(&str) -> Result<TextureAsset, String>,
    ) -> Result<SceneRenderer, String> {
        // Lane R8-UPRENDER: the source may keep PF_DXT1 / PF_DXT5 textures as blocks (`TextureAsset::blocks`).
        // `kept` gives them as they came, to the uploads that take blocks (`bc::upload_texture`); `textures` decodes
        // them for every other reader of pixels.
        let source = RefCell::new(textures);
        let mut kept = |p: &str| (source.borrow_mut())(p);
        let mut textures = |p: &str| (source.borrow_mut())(p).and_then(|t| bc::decoded(p, t));
        let textures = &mut textures;
        if capture_order(format).is_none() {
            return Err(format!(
                "the renderer draws into 8-bit RGBA or BGRA targets, not {format:?}"
            ));
        }
        let max_buffer = device.limits().max_buffer_size;
        let fits = |what: &str, bytes: u64| {
            if bytes > max_buffer {
                Err(format!(
                    "{what} of {bytes} bytes exceed the device's {max_buffer}-byte buffers"
                ))
            } else {
                Ok(())
            }
        };
        // Lane V5-CHAIN hook: the scene draws into the chain's HDR target; `format` is the output's.
        let output_format = format;
        let format = SCENE_FORMAT;
        // Lane V0-COLOUR hook: the colour prelude for this target format.
        // Lane V1-NORMAL hook: the normal perturbation function after the scene shader.
        let scene_source = format!(
            "{}{SHADER}{}{}{}{}{}{}{}{}",
            crate::colour::shader_prelude(format),
            crate::material::normal::SHADER,
            crate::foliage::SHADER, // Lane V2-FOLIAGE hook
            crate::material::emissive::SHADER, // Lane V1-EMISSIVE hook
            crate::material::specular::SHADER, // Lane V1-SPEC hook
            translucent::SHADER, // Lane V1-TRANSLUCENT hook
            crate::draw::vertex_colour::SHADER, // Lane V1-VCOLOR hook
            crate::fog::SHADER, // Lane V3-FOG hook
            crate::material::masters::SHADER // Lane V1-MASTERS hook
        ) + crate::lighting::dynamic::SHADER // Lane V3-DYNLIGHTS hook
            + crate::lighting::shadows::SHADER; // Lane V3-SHADOWS hook
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("scene shader"),
            source: wgpu::ShaderSource::Wgsl(scene_source.as_str().into()),
        });
        let uniform = |binding, visibility| wgpu::BindGroupLayoutEntry {
            binding,
            visibility,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let texture_entry = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        // Lane V3-SHADOWS hook: the dynamic shadow map and its comparison sampler at bindings 1 and 2.
        let [shadow_map_entry, shadow_sampler_entry] = crate::lighting::shadows::layout_entries();
        let globals_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("globals"),
            entries: &[uniform(0, wgpu::ShaderStages::VERTEX_FRAGMENT), shadow_map_entry, shadow_sampler_entry],
        });
        let shadows = crate::lighting::shadows::Shadows::new(device, VERTEX_BYTES as u64, INSTANCE_BYTES); // Lane V3-SHADOWS hook
        let material_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("material"),
            entries: &[
                texture_entry(0),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                texture_entry(2),
                // Lane V2-FOLIAGE hook: the vertex stage reads the material's wind.
                uniform(3, wgpu::ShaderStages::VERTEX_FRAGMENT),
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                // Lane V1-NORMAL hook.
                texture_entry(5),
                // Lane V1-EMISSIVE hook.
                texture_entry(6),
                // Lane V1-SPEC hook.
                texture_entry(7),
                // Lane V1-VCOLOR hook.
                texture_entry(8),
                // Lane V1-MASTERS hook.
                texture_entry(9),
                texture_entry(10),
            ],
        });
        let lighting_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("lighting"),
            entries: &[
                texture_entry(0),
                texture_entry(1),
                texture_entry(2),
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("scene"),
            bind_group_layouts: &[
                Some(&globals_layout),
                Some(&material_layout),
                Some(&lighting_layout),
            ],
            immediate_size: 0,
        });
        // The vertex buffers: vertices, instances, per-vertex light (lane V2-TERRAINLAYERS: shared with the terrain pass).
        // Lane V1-NORMAL hook: the two UV sets as one Float32x4 at the same offset; the tangent in buffer 3.
        let vertex_attributes = wgpu::vertex_attr_array![
            0 => Float32x3, 1 => Float32x3, 2 => Float32x4
        ];
        // Lane V1-VCOLOR hook: the tangent word and the vertex colour word (crate::draw::vertex_colour).
        let tangent_attributes = wgpu::vertex_attr_array![10 => Uint32x2];
        let instance_attributes = wgpu::vertex_attr_array![
            3 => Float32x4, 4 => Float32x4, 5 => Float32x4, 6 => Float32x4,
            7 => Float32x4, 8 => Float32x4, 9 => Float32x4,
            11 => Float32x4, 12 => Float32x4, 13 => Float32x4, 14 => Float32x4
        ];
        // Lane V1-VCOLOR hook: two samples, the override colour and its flag.
        let light_attributes = wgpu::vertex_attr_array![15 => Uint32x4];
        let vertex_buffers = [
            Some(wgpu::VertexBufferLayout {
                array_stride: VERTEX_BYTES as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &vertex_attributes,
            }),
            Some(wgpu::VertexBufferLayout {
                array_stride: INSTANCE_BYTES,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &instance_attributes,
            }),
            Some(wgpu::VertexBufferLayout {
                array_stride: VERTEX_LIGHT_BYTES,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &light_attributes,
            }),
            Some(wgpu::VertexBufferLayout {
                array_stride: crate::draw::vertex_colour::TANGENT_COLOUR_BYTES, // Lane V1-VCOLOR hook
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &tangent_attributes,
            }),
        ];
        // `mask` (lane V5-OUTLINE hook): the outline opt-out mask's variant, `fs_mask` into the mask format.
        let pipeline = |pass: Pass, two_sided: bool, mirrored: bool, mask: bool| {
            let front_face = if mirrored {
                MIRRORED_FRONT_FACE
            } else {
                FRONT_FACE
            };
            let cull_mode = (!two_sided && pass != Pass::Sky).then_some(wgpu::Face::Back);
            let blend = match pass {
                Pass::Sky | Pass::Opaque => wgpu::BlendState::REPLACE,
                Pass::Translucent => wgpu::BlendState::ALPHA_BLENDING,
                Pass::Additive => wgpu::BlendState {
                    color: wgpu::BlendComponent {
                        src_factor: wgpu::BlendFactor::One,
                        dst_factor: wgpu::BlendFactor::One,
                        operation: wgpu::BlendOperation::Add,
                    },
                    alpha: wgpu::BlendComponent::OVER,
                },
                Pass::Modulate => wgpu::BlendState {
                    color: wgpu::BlendComponent {
                        src_factor: wgpu::BlendFactor::Dst,
                        dst_factor: wgpu::BlendFactor::Zero,
                        operation: wgpu::BlendOperation::Add,
                    },
                    alpha: wgpu::BlendComponent::OVER,
                },
            };
            let (write, compare) = match pass {
                _ if mask => (false, wgpu::CompareFunction::GreaterEqual),
                Pass::Opaque => (true, wgpu::CompareFunction::Greater),
                Pass::Sky => (false, wgpu::CompareFunction::Always),
                _ => (false, wgpu::CompareFunction::Greater),
            };
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("scene"),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &vertex_buffers,
                },
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    front_face,
                    cull_mode,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(write),
                    depth_compare: Some(compare),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(if mask { "fs_mask" } else { "fs_main" }),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: if mask { outline::MASK_FORMAT } else { format },
                        blend: Some(if mask { wgpu::BlendState::REPLACE } else { blend }),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };

        let globals = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("globals"),
            size: GLOBALS_BYTES,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let globals_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("globals"),
            layout: &globals_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: globals.as_entire_binding(),
                },
                // Lane V3-SHADOWS hook.
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&shadows.view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&shadows.sampler) },
            ],
        });
        // Lane R2-OPTIONS hook: anisotropy and texture quality (mips dropped) from the options, when the renderer is
        // built (crate::settings::sampler_quality; 8x and every mip unless the settings file was loaded).
        let quality = crate::settings::sampler_quality();
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("material"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            address_mode_w: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            anisotropy_clamp: quality.anisotropy, // Lane R2-OPTIONS hook
            lod_min_clamp: quality.lod_min_clamp, // Lane R2-OPTIONS hook
            ..Default::default()
        });
        let strip_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("sky strip"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        // Lane V1-ANIM hook: every material uniform buffer `group` makes, kept for the per-frame animated writes.
        let anim_buffers: std::cell::RefCell<Vec<wgpu::Buffer>> = std::cell::RefCell::new(Vec::new());
        // Lane V1-NORMAL hook: `normal` is the slot's normal map (binding 5).
        // Lane V1-EMISSIVE hook: `emissive` is the slot's emissive texture (binding 6).
        let group = |colour: &wgpu::TextureView,
                     data: &wgpu::TextureView,
                     normal: &wgpu::TextureView,
                     emissive: &wgpu::TextureView,
                     spec: &wgpu::TextureView, // Lane V1-SPEC hook
                     paint: &wgpu::TextureView, // Lane V1-VCOLOR hook
                     masters: [&wgpu::TextureView; 2], // Lane V1-MASTERS hook
                     params: &[u8]| {
            let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("material"),
                contents: params,
                // Lane V1-ANIM hook: COPY_DST for the animated writes (crate::material::animated).
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            });
            anim_buffers.borrow_mut().push(buffer.clone()); // Lane V1-ANIM hook
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("material"),
                layout: &material_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(colour),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(data),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: wgpu::BindingResource::Sampler(&strip_sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 5,
                        resource: wgpu::BindingResource::TextureView(normal),
                    },
                    wgpu::BindGroupEntry {
                        binding: 6,
                        resource: wgpu::BindingResource::TextureView(emissive),
                    },
                    // Lane V1-SPEC hook.
                    wgpu::BindGroupEntry {
                        binding: 7,
                        resource: wgpu::BindingResource::TextureView(spec),
                    },
                    // Lane V1-VCOLOR hook.
                    wgpu::BindGroupEntry {
                        binding: 8,
                        resource: wgpu::BindingResource::TextureView(paint),
                    },
                    // Lane V1-MASTERS hook.
                    wgpu::BindGroupEntry {
                        binding: 9,
                        resource: wgpu::BindingResource::TextureView(masters[0]),
                    },
                    wgpu::BindGroupEntry {
                        binding: 10,
                        resource: wgpu::BindingResource::TextureView(masters[1]),
                    },
                ],
            })
        };

        let mut upload = UploadStats::default();
        let grey =
            upload_rgba(device, queue, &[(1, 1, &GREY[..])], true).create_view(&Default::default());
        let white = upload_rgba(device, queue, &[(1, 1, &[255, 255, 255, 255][..])], true)
            .create_view(&Default::default());
        let max_dimension = device.limits().max_texture_dimension_2d;
        // Lane V1-NORMAL hook: normal maps (linear) and tangent buffers, before the colour textures.
        let flat = upload_rgba(device, queue, &[(1, 1, &[128, 128, 255, 255][..])], false)
            .create_view(&Default::default());
        let normals = crate::material::normal::NormalMaps::new(
            device,
            plan,
            &mut kept, // Lane R8-UPRENDER hook: blocks kept
            &mut |t: &TextureAsset| {
                let up = bc::upload_texture(device, queue, t, false, max_dimension)?;
                Some(up.texture.create_view(&Default::default()))
            },
            flat,
        );
        // Lane V1-EMISSIVE hook: emissive textures, each in its package's colour space.
        let emissive_black = upload_rgba(device, queue, &[(1, 1, &[0, 0, 0, 255][..])], true)
            .create_view(&Default::default());
        let emissive = crate::material::emissive::EmissiveMaps::new(
            plan,
            &mut kept, // Lane R8-UPRENDER hook: blocks kept
            &mut |t: &TextureAsset, srgb: bool| {
                let up = bc::upload_texture(device, queue, t, srgb, max_dimension)?;
                Some(up.texture.create_view(&Default::default()))
            },
            emissive_black,
        );
        let default_group = group(
            &grey,
            &grey,
            &normals.flat,
            &emissive.black,
            &white, // Lane V1-SPEC hook
            &white, // Lane V1-VCOLOR hook
            [&white, &white], // Lane V1-MASTERS hook
            &material_bytes(None, Pass::Opaque),
        );
        anim_buffers.borrow_mut().clear(); // Lane V1-ANIM hook: the default group is not a slot
        let mut uploaded: Uploaded = DetMap::new();
        let mut staged = 0u64;
        // Decodes and uploads `path` once, in the colour space its package gives it (crate::colour); `None` when it
        // fails.
        let mut fetch = |path: &str, upload: &mut UploadStats| -> Option<(wgpu::TextureView, bool)> {
            let key = path.to_string();
            if let Some(view) = uploaded.get(&key) {
                return view.clone();
            }
            // Lane R8-UPRENDER hook: blocks kept, uploaded as BC where the device takes them (`bc::upload_texture`).
            let decoded = kept(path).ok();
            // Lane V0-COLOUR hook: the texture's own decode space.
            let up = decoded.as_ref().and_then(|t| {
                bc::upload_texture(device, queue, t, crate::colour::space_of(t).is_srgb(), max_dimension)
            });
            let view = match (&decoded, up) {
                (Some(t), Some(up)) => {
                    upload.texture_bytes += up.bytes;
                    upload.textures += 1;
                    upload.textures_bc += usize::from(up.bc); // Lane R8-UPRENDER hook
                    // Lane V0-TEXFMT hook: drawn from a lower mip than the texture's top one.
                    upload.textures_lower_mip += usize::from(!t.has_top_mip());
                    let opaque = up.opaque;
                    upload.colour.count(t); // Lane V0-COLOUR hook: counted
                    let view = up.texture.create_view(&Default::default());
                    staged += up.bytes;
                    if staged >= UPLOAD_FLUSH_BYTES {
                        queue.submit([]);
                        let _ = device.poll(wgpu::PollType::wait_indefinitely());
                        staged = 0;
                    }
                    Some((view, opaque))
                }
                // Decision 2026-12-13-20: a movie texture gets its writable texture, fed by the movie player.
                _ if let Some(info) = crate::movie_textures::info(path) => {
                    upload.textures += 1;
                    Some((crate::movie_textures::create(device, queue, &info), true))
                }
                _ => {
                    upload.textures_failed += 1;
                    None
                }
            };
            uploaded.insert(key, view.clone());
            view
        };
        let mut material_groups = Vec::with_capacity(plan.slots.len());
        let mut specular = crate::material::specular::SpecularUpload::default(); // Lane V1-SPEC hook
        let mut colour_upload = crate::draw::vertex_colour::ColourUpload::default(); // Lane V1-VCOLOR hook
        colour_upload.coloured_meshes = (0..plan.meshes.len()).filter(|&i| plan.vertex_colour.mesh(i).is_some()).count();
        let mut sky_complete = Vec::with_capacity(plan.slots.len());
        let mut skipped = vec![false; plan.slots.len()];
        // Lane V1-TRANSLUCENT hook: why each slot left out here was, for the census.
        let mut skipped_why: Vec<Option<&'static str>> = vec![None; plan.slots.len()];
        for (index, slot) in plan.slots.iter().enumerate() {
            let pass = Pass::of(Some(slot));
            let mut params = material_bytes(Some(slot), pass);
            // Lane V1-NORMAL hook: the slot's normal map and its form.
            let (normal, form) = normals.slot(index);
            crate::material::normal::set_form(&mut params, form);
            // Lane V1-EMISSIVE hook: the slot's emissive texture and uniform values.
            let (emissive_view, emissive_values) = emissive.slot(index);
            crate::material::emissive::set_uniform(&mut params, emissive_values);
            // Lane V2-FOLIAGE hook: the slot's wind.
            crate::foliage::set_wind(&mut params, plan.foliage.wind.get(index).and_then(Option::as_ref));
            // Lane V1-SPEC hook: the slot's specular texture (the best candidate that decodes, in its own colour
            // space) and its colour and power; white where it has none.
            let spec_view = if slot.specular.lit() {
                crate::material::specular::pick(&slot.specular, &mut |p| fetch(p, &mut upload).map(|v| v.0))
            } else {
                None
            };
            specular.count(&slot.specular, spec_view.is_some());
            crate::material::specular::set_specular(&mut params, &slot.specular, spec_view.is_some());
            let spec = spec_view.unwrap_or_else(|| white.clone());
            let spec = &spec;
            // Lane V1-VCOLOR hook: the slot's vertex paint texture (in its own colour space) and colour multiplier.
            let paint = plan.vertex_colour.paint(index);
            let paint_view = paint.and_then(|p| fetch(&p.texture, &mut upload).map(|v| v.0));
            colour_upload.painted += usize::from(paint_view.is_some());
            colour_upload.paint_failed += usize::from(paint.is_some() && paint_view.is_none());
            crate::draw::vertex_colour::set_paint(&mut params, paint, paint_view.is_some());
            let paint_view = paint_view.unwrap_or_else(|| white.clone());
            let paint_view = &paint_view;
            // Lane V1-MASTERS hook: the rule's layer and mask textures (each in its own colour space); a rule whose
            // texture does not decode is drawn generic.
            let master_layer = slot.master.layer.as_deref().and_then(|p| fetch(p, &mut upload).map(|v| v.0));
            let master_mask = slot.master.mask.as_deref().and_then(|p| fetch(p, &mut upload).map(|v| v.0));
            crate::material::masters::set_uniform(&mut params, Some(&slot.master), master_layer.is_some(), master_mask.is_some());
            let (master_layer, master_mask) = (master_layer.unwrap_or_else(|| white.clone()), master_mask.unwrap_or_else(|| white.clone()));
            let masters = [&master_layer, &master_mask];
            if let Some(sky) = &slot.sky {
                // Each in the space its package gives it (crate::colour): on Sanctuary both sRGB (no SRGB tag).
                let strip = fetch(&sky.strip, &mut upload);
                let clouds = fetch(&sky.clouds, &mut upload);
                sky_complete.push(strip.is_some() && clouds.is_some());
                let strip = strip.map_or_else(|| grey.clone(), |s| s.0);
                let clouds = clouds.map_or_else(|| grey.clone(), |c| c.0);
                material_groups.push(group(&strip, &clouds, normal, emissive_view, spec, paint_view, masters, &params));
                continue;
            }
            sky_complete.push(false);
            if slot.constant.is_some() {
                material_groups.push(group(&white, &grey, normal, emissive_view, spec, paint_view, masters, &params));
                continue;
            }
            if slot.diffuse.is_empty() {
                material_groups.push(group(&grey, &grey, normal, emissive_view, spec, paint_view, masters, &params));
                continue;
            }
            let best = pick_from(&slot.diffuse, &|_| true).map(|c| c.path.clone());
            let mut failed: Vec<String> = Vec::new();
            let chosen = loop {
                let Some(pick) = pick_from(&slot.diffuse, &|p| !failed.iter().any(|f| f == p))
                else {
                    break None;
                };
                let path = pick.path.clone();
                match fetch(&path, &mut upload) {
                    Some((view, opaque)) => break Some((path, view, opaque)),
                    None => failed.push(path),
                }
            };
            match chosen {
                Some((path, view, opaque)) => {
                    if best.as_deref() != Some(path.as_str()) {
                        upload.fallbacks += 1;
                    }
                    // Lane V1-TRANSLUCENT hook: a mask source's opacity is the texture's R, not its alpha.
                    // Lane V2-WATER hook: a water slot's alpha is the water pass's.
                    if opaque && pass == Pass::Translucent && !slot.translucent.masked() && slot.translucent.water.is_none() {
                        upload.translucent_without_alpha += 1;
                        if let Some(s) = skipped.get_mut(index) {
                            *s = true;
                        }
                        if let Some(w) = skipped_why.get_mut(index) {
                            *w = Some("translucent texture with no alpha, opacity stripped");
                        }
                    }
                    material_groups.push(group(&view, &grey, normal, emissive_view, spec, paint_view, masters, &params));
                }
                None => {
                    upload.grey_materials += 1;
                    if pass.blended() {
                        upload.blended_undecoded += 1;
                        if let Some(s) = skipped.get_mut(index) {
                            *s = true;
                        }
                        if let Some(w) = skipped_why.get_mut(index) {
                            *w = Some("no candidate decoded");
                        }
                    }
                    material_groups.push(group(&grey, &grey, normal, emissive_view, spec, paint_view, masters, &params));
                }
            }
        }
        upload.slots = material_groups.len();
        // Lane V1-ANIM hook: the slots' uniform buffers, aligned with `material_groups`.
        let anim_buffers = anim_buffers.into_inner();

        // Lighting (lane H9): one group per lighting slot, the atlases in their packages' space (lane V0-COLOUR:
        // light maps sRGB, shadow maps linear on Sanctuary); a per-vertex slot's samples in a
        // vertex buffer of its own, every other draw reading a zero buffer as long as the longest mesh.
        let light_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("lighting"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let black = upload_rgba(device, queue, &[(1, 1, &[0, 0, 0, 255][..])], false)
            .create_view(&Default::default());
        let lit = upload_rgba(device, queue, &[(1, 1, &[255, 255, 255, 255][..])], false)
            .create_view(&Default::default());
        let lighting_group =
            |c0: &wgpu::TextureView, c1: &wgpu::TextureView, shadow: &wgpu::TextureView| {
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("lighting"),
                    layout: &lighting_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(c0),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(c1),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::TextureView(shadow),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: wgpu::BindingResource::Sampler(&light_sampler),
                        },
                    ],
                })
            };
        let default_lighting = lighting_group(&black, &black, &lit);
        let mut lighting_groups = Vec::with_capacity(plan.lightings.len());
        // Per lighting slot: whether its light map and its shadow map are usable.
        let mut lighting_ok = Vec::with_capacity(plan.lightings.len());
        let mut vertex_lights = Vec::with_capacity(plan.lightings.len());
        for l in &plan.lightings {
            let mut fetch_lighting = |key: &Option<String>| match key {
                Some(k) => fetch(k, &mut upload)
                    .map(|(view, _)| Some(view))
                    .ok_or(()),
                None => Ok(None),
            };
            let c0 = fetch_lighting(&l.textures[0]);
            let c1 = fetch_lighting(&l.textures[1]);
            let shadow = fetch_lighting(&l.shadow);
            let light_ok = c0.is_ok() && c1.is_ok();
            let shadow_ok = shadow.is_ok();
            if !light_ok || !shadow_ok {
                upload.lighting_failed += 1;
            }
            let c0 = c0.ok().flatten().unwrap_or_else(|| black.clone());
            let c1 = c1.ok().flatten().unwrap_or_else(|| black.clone());
            let shadow = shadow.ok().flatten().unwrap_or_else(|| lit.clone());
            lighting_groups.push(lighting_group(&c0, &c1, &shadow));
            lighting_ok.push((light_ok, shadow_ok));
            // Lane V1-VCOLOR hook: the samples and the override colours (crate::draw::vertex_colour::light_words).
            colour_upload.override_slots += usize::from(l.colours.is_some());
            vertex_lights.push(crate::draw::vertex_colour::light_words(l.samples.as_deref(), l.colours.as_deref()).map(|bytes| {
                upload.vertex_light_bytes += bytes.len() as u64;
                device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("vertex light"),
                    contents: &bytes,
                    usage: wgpu::BufferUsages::VERTEX,
                })
            }));
        }
        upload.lightings = lighting_groups.len();
        // Lane V2-TERRAINLAYERS hook: the terrain layer blends and their pass (crate::terrain::layers).
        let terrain_layers = crate::terrain::layers::TerrainLayersGpu::new(
            device,
            queue,
            &crate::terrain::layers::Shared {
                format,
                scene_source: &scene_source,
                layouts: [&globals_layout, &material_layout, &lighting_layout],
                buffers: &vertex_buffers,
                front_face: (FRONT_FACE, MIRRORED_FRONT_FACE),
                depth_format: DEPTH_FORMAT,
                lighting_ok: &lighting_ok, // Lane V2-TERRAINLIGHT hook
            },
            plan,
            textures,
        );
        // Lane V2-WATER hook: the water pass, sharing the terrain pass's view of the scene pipeline.
        let water = crate::water::WaterGpu::new(
            device,
            queue,
            &crate::terrain::layers::Shared {
                format,
                scene_source: &scene_source,
                layouts: [&globals_layout, &material_layout, &lighting_layout],
                buffers: &vertex_buffers,
                front_face: (FRONT_FACE, MIRRORED_FRONT_FACE),
                depth_format: DEPTH_FORMAT,
                lighting_ok: &lighting_ok,
            },
            plan,
            textures,
        );
        let longest = plan
            .meshes
            .iter()
            .map(|m| m.vertices.len())
            .max()
            .unwrap_or(1)
            .max(1);
        let zero_bytes = (longest as u64)
            .checked_mul(VERTEX_LIGHT_BYTES)
            .ok_or("the zero light buffer's size overflows")?;
        fits("the zero light buffer", zero_bytes)?;
        let zero_light = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("no vertex light"),
            size: zero_bytes,
            usage: wgpu::BufferUsages::VERTEX,
            mapped_at_creation: false,
        });

        let mut meshes = Vec::with_capacity(plan.meshes.len());
        for m in &plan.meshes {
            let (vertices, indices) = (m.vertex_bytes(), m.index_bytes());
            fits("vertices", vertices.len() as u64)?;
            fits("indices", indices.len() as u64)?;
            upload.vertex_bytes += vertices.len() as u64;
            upload.index_bytes += indices.len() as u64;
            meshes.push(GpuMesh {
                vertices: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("vertices"),
                    contents: &vertices,
                    usage: wgpu::BufferUsages::VERTEX,
                }),
                indices: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("indices"),
                    contents: &indices,
                    usage: wgpu::BufferUsages::INDEX,
                }),
            });
        }
        upload.meshes = meshes.len();

        let mut instance_data = Vec::new();
        let mut batches = Vec::with_capacity(plan.batches.len());
        let mut pipelines = DetMap::new();
        let mut mask_pipelines = DetMap::new();
        for b in &plan.batches {
            let Some(range) = plan
                .meshes
                .get(b.key.mesh as usize)
                .and_then(|m| m.sections.get(b.key.section as usize))
            else {
                continue;
            };
            let slot = b.key.material.and_then(|m| plan.slots.get(m as usize));
            if b.key
                .material
                .and_then(|m| skipped.get(m as usize))
                .copied()
                .unwrap_or(false)
            {
                upload.skipped_instances += b.instances.len();
                continue;
            }
            let pass = Pass::of(slot);
            if pass == Pass::Sky
                && b.key
                    .material
                    .and_then(|m| sky_complete.get(m as usize))
                    .copied()
                    .unwrap_or(false)
            {
                upload.sky_batches += 1;
            }
            let pipeline_key = (pass, b.key.two_sided, b.key.mirrored);
            pipelines
                .entry(pipeline_key)
                .or_insert_with(|| pipeline(pass, b.key.two_sided, b.key.mirrored, false));
            // Lane V5-OUTLINE hook: a mask pipeline for an opted-out batch drawn before the outline pass.
            if pass == Pass::Opaque && slot.is_some_and(|s| plan.outline.is_disabled(&s.path)) {
                mask_pipelines
                    .entry((b.key.two_sided, b.key.mirrored))
                    .or_insert_with(|| pipeline(Pass::Opaque, b.key.two_sided, b.key.mirrored, true));
            }
            let instance_offset = instance_data.len() as u64;
            let centre = plan.meshes.get(b.key.mesh as usize).filter(|_| pass.blended()).map_or([0.0; 3], |m| {
                translucent::section_centre(m, range.first_index, range.index_count)
            });
            let (light_ok, shadow_ok) = b
                .key
                .lighting
                .and_then(|l| lighting_ok.get(l as usize))
                .copied()
                .unwrap_or((false, false));
            for i in &b.instances {
                instance_bytes(i, light_ok, shadow_ok, &mut instance_data);
            }
            batches.push(GpuBatch {
                key: b.key,
                pass,
                first_index: range.first_index,
                index_count: range.index_count,
                instance_offset,
                instances: u32::try_from(b.instances.len())
                    .map_err(|_| format!("a batch of {} instances", b.instances.len()))?,
                // Lane V1-TRANSLUCENT hook: each instance's section bounds centre, the sort point.
                origins: b.instances.iter().map(|i| translucent::world_point(&i.world, centre)).collect(),
                centre,
            });
        }
        // Frame order: sky, opaque (and masked), then the blended passes.
        batches.sort_by_key(|b| b.pass);
        upload.instance_bytes = instance_data.len() as u64;
        fits("instances", upload.instance_bytes)?;
        let instances = (!instance_data.is_empty()).then(|| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("instances"),
                contents: &instance_data,
                // Lane V2-MOVERS hook: COPY_DST, so a mover's instance can be rewritten (`write_instance`).
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            })
        });

        // Lane V2-CULL hook: the cull and LOD groups at their instance-buffer offsets.
        let cull = crate::draw::cull::CullGpu::new(&plan.cull, &|key, index| {
            let b = batches.iter().find(|b| b.key == *key)?;
            (index < b.instances).then(|| b.instance_offset + u64::from(index) * INSTANCE_BYTES)
        });

        // Lane V5-CHAIN hook: the post-process chain. Lane V5-BLOOM and V5-GRADE hooks: the Uber slot's passes, in
        // order (crate::post::chain::UBER_ORDER_*): bloom first, then the colour grade, which tone maps last.
        let mut post = PostChain::new(device, output_format, plan.post.clone(), &plan.outline);
        let (bloom_pass, bloom) = crate::post::bloom::BloomPass::new(device, post.effect(crate::post::chain::EntryKind::Uber).cloned());
        post.install_ordered(crate::post::chain::EntryKind::Uber, crate::post::chain::UBER_ORDER_BLOOM, Box::new(bloom_pass));
        // Lane V4-FLARES hook: the light shafts, before bloom (crate::flares::UBER_ORDER_SHAFTS).
        let (shaft_pass, shafts) = crate::flares::LightShaftPass::new(device);
        post.install_ordered(crate::post::chain::EntryKind::Uber, crate::flares::UBER_ORDER_SHAFTS, Box::new(shaft_pass));
        // Lane V5-AA hook: FXAA in the chain's own FXAA slot (crate::post::aa), the option from OW_FXAA and the entry.
        let aa_option = crate::post::aa::AaOption::from_env(post.effect(crate::post::chain::EntryKind::Fxaa));
        let (aa_pass, aa) = crate::post::aa::FxaaPass::new(device, &aa_option);
        post.install(crate::post::chain::EntryKind::Fxaa, Box::new(aa_pass));
        // Lane V5-DOF hook: depth of field in the Uber slot before bloom, ambient occlusion in its own slot; each is
        // skipped (costs nothing) on a frame its settings leave it off.
        let dof = crate::post::dof::DofHandle::default();
        let uber = post.effect(crate::post::chain::EntryKind::Uber).cloned();
        let dof_pass = crate::post::dof::DofPass::new(device, uber, plan.post.system.dof(), dof.clone());
        post.install_ordered(crate::post::chain::EntryKind::Uber, crate::post::chain::UBER_ORDER_DOF, Box::new(dof_pass));
        let ao_entry = post.effect(crate::post::chain::EntryKind::AmbientOcclusion).cloned();
        let ao_pass = crate::post::dof::AoPass::new(device, ao_entry, plan.post.system.ao(), dof.clone());
        post.install(crate::post::chain::EntryKind::AmbientOcclusion, Box::new(ao_pass));
        let grade = crate::post::grade::GradeInputs::of(&plan.post).map(|mut g| {
            g.decode_luts(&plan.post, textures);
            let pass = crate::post::grade::GradePass::new(device, queue, g.clone());
            post.install_ordered(
                crate::post::chain::EntryKind::Uber,
                crate::post::chain::UBER_ORDER_GRADE,
                Box::new(pass),
            );
            g
        });

        Ok(SceneRenderer {
            bloom, // Lane V5-BLOOM hook
            shafts, // Lane V4-FLARES hook
            aa, // Lane V5-AA hook
            dof,   // Lane V5-DOF hook
            cull, // Lane V2-CULL hook
            opaque_bundle: None,
            bundle_refused: false,
            time: 0.0,
            format: output_format, // Lane V5-CHAIN hook
            pipelines,
            globals,
            globals_group,
            lighting,
            material_groups,
            default_group,
            lighting_groups,
            default_lighting,
            vertex_lights,
            zero_light,
            meshes,
            instances,
            batches,
            depth: None,
            upload,
            translucent_skipped: skipped_why, // Lane V1-TRANSLUCENT hook
            post, // Lane V5-CHAIN hook
            mask_pipelines,
            edge_disabled: plan.slots.iter().map(|s| plan.outline.is_disabled(&s.path)).collect(),
            grade, // Lane V5-GRADE hook
            terrain_layers,
            water, // Lane V2-WATER hook
            normals,
            emissive, // Lane V1-EMISSIVE hook
            specular, // Lane V1-SPEC hook
            vertex_colour: colour_upload, // Lane V1-VCOLOR hook
            particles: None, // Lane V4-PSYSSIM hook
            decals: None, // Lane V4-DECALS hook
            animated: crate::material::animated::AnimatedGpu::new(plan.animated.clone(), anim_buffers), // Lane V1-ANIM hook
            dynamic_lights: Default::default(), // Lane V3-DYNLIGHTS hook
            dynamic_frame: Default::default(), // Lane V3-DYNLIGHTS hook
            shadows, // Lane V3-SHADOWS hook
        })
    }

    /// Lane V3-SHADOWS hook: the scene's shadow settings and mover casters, each matched to its uploaded batch
    /// (blended batches and batches not uploaded do not cast) (`crate::lighting::shadows`).
    pub fn set_shadows(&mut self, scene: &crate::lighting::shadows::SceneShadows) {
        self.shadows.settings = scene.settings.clone();
        self.shadows.pawn_casts = scene.pawns.clone();
        self.shadows.movers = scene
            .movers
            .iter()
            .map(|m| {
                let at = self.batches.iter().position(|b| b.key == m.batch && !b.pass.blended() && m.index < b.instances);
                (m.clone(), at)
            })
            .collect();
    }

    /// Lane V2-MOVERS hook: rewrites the world and normal matrices of instance `index` of the batch `key`
    /// (`crate::draw::movers`); its baked lighting is kept. `false` when the batch was not uploaded (a skipped slot) or
    /// the index is past it.
    pub fn write_instance(&mut self, queue: &wgpu::Queue, key: &BatchKey, index: u32, instance: &Instance) -> bool {
        let Some(buffer) = &self.instances else { return false };
        let Some(at) = self.batches.iter().position(|b| b.key == *key) else { return false };
        let b = &mut self.batches[at];
        if index >= b.instances {
            return false;
        }
        self.shadows.moved(at, index, &instance.world); // Lane V3-SHADOWS hook
        let mut bytes = Vec::with_capacity(64);
        matrix_bytes(&instance.world, &mut bytes);
        let at = b.instance_offset + u64::from(index) * INSTANCE_BYTES;
        // Lane V2-STREAMING hook: a culled or LOD-switched instance keeps its state (lane V2-CULL: `CullGpu::rewritten`).
        let world: [u8; 64] = bytes.as_slice().try_into().unwrap_or([0; 64]);
        queue.write_buffer(buffer, at, &self.cull.rewritten(at, world));
        // Lane V2-FOLIAGE hook: the normal columns without their padding, which keeps the uploaded wind range.
        for (k, col) in instance.normal.iter().enumerate() {
            let col: Vec<u8> = col.iter().flat_map(|v| v.to_le_bytes()).collect();
            queue.write_buffer(buffer, at + 64 + 16 * k as u64, &col);
        }
        let centre = b.centre;
        if let Some(o) = b.origins.get_mut(index as usize) {
            *o = translucent::world_point(&instance.world, centre); // Lane V1-TRANSLUCENT hook
        }
        true
    }

    /// Lane V3-DYNLIGHTS hook: the lighting a frame at the renderer's clock draws with, seen through `view_proj` from
    /// `eye`: the scene's, with the light and fog tracks applied and the run-time light list
    /// (`crate::lighting::dynamic::DynamicLights::apply`). Pawns drawn in the scene pass take the same.
    pub fn frame_lighting(&self, view_proj: &Mat4, eye: [f32; 3]) -> (Lighting, crate::lighting::dynamic::FrameStats) {
        let (mut lit, stats) = self.dynamic_lights.apply(&self.lighting, self.time, view_proj, eye);
        // BL2_MMO fork (decision 2026-12-13-05): while a cutscene's director camera is the view, the sun its Matinee's
        // property tracks drive (as the world's Kismet plays it: mission-started scenes, which the load-time tracks
        // above never see) wins. Ambient light Matinees outside cutscenes stay with the load-time tracks.
        if let Some(sun) = crate::world::cinematic::sun()
            && crate::world::cinematic::current_camera().is_some()
        {
            lit.sun = sun;
        }
        lit.shadow = self.shadows.frame(eye, lit.sun_direction).0; // Lane V3-SHADOWS hook
        (lit, stats)
    }

    /// Lane V3-LIGHTENV hook: the renderer's clock, seconds (the light environments' update rule reads it).
    pub fn clock(&self) -> f64 {
        self.time
    }

    /// Lane V2-FOLIAGE hook: sets the clock the wind reads, seconds (the capture's fixed frame step).
    pub fn set_time(&mut self, seconds: f64) {
        self.time = seconds;
    }

    /// Lane V2-FOLIAGE hook: advances the clock by a frame's interval, seconds (the play and viewer loops).
    pub fn advance_time(&mut self, seconds: f64) {
        if seconds.is_finite() && seconds > 0.0 {
            self.time += seconds;
        }
    }

    /// The number of instanced draws a frame issues for opaque, masked and sky batches; blended batches are drawn
    /// one instance at a time ([`SceneRenderer::blended_instances`]).
    pub fn draw_calls(&self) -> usize {
        self.batches.iter().filter(|b| !b.pass.blended()).count()
    }

    /// Lane V5-OUTLINE hook: whether the outline pass draws, and the opaque or masked batches drawn into its opt-out
    /// mask.
    pub fn outline_counts(&self) -> (bool, usize) {
        let masked = self
            .batches
            .iter()
            .filter(|b| {
                b.pass == Pass::Opaque
                    && b.key
                        .material
                        .and_then(|m| self.edge_disabled.get(m as usize))
                        .copied()
                        .unwrap_or(false)
            })
            .count();
        (self.post.outline.active(), masked)
    }

    /// Blended instances, each its own draw in back-to-front order.
    pub fn blended_instances(&self) -> usize {
        self.batches
            .iter()
            .filter(|b| b.pass.blended())
            .map(|b| b.instances as usize)
            .sum()
    }

    /// The depth buffer for a `width` x `height` target, made on first use and on a size change.
    fn depth_view(&mut self, device: &wgpu::Device, width: u32, height: u32) -> wgpu::TextureView {
        if let Some((view, w, h)) = &self.depth
            && (*w, *h) == (width, height)
        {
            return view.clone();
        }
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("depth"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            // TEXTURE_BINDING: read by the outline pass (lane V5-OUTLINE hook).
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        self.depth = Some((view.clone(), width, height));
        view
    }

    /// Encodes one frame into `target` (`width` x `height`, the renderer's format) seen through `view_proj` from
    /// `eye` (uu): the sky, the opaque and masked batches, then every blended instance back to front.
    #[allow(clippy::too_many_arguments)]
    pub fn encode(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        size: (u32, u32),
        view_proj: &Mat4,
        eye: [f32; 3],
    ) {
        self.encode_with(device, queue, encoder, target, size, view_proj, eye, &mut |_| {});
    }

    /// [`SceneRenderer::encode`] with `world` called inside the scene pass, after the opaque and masked batches and
    /// before the blended ones (lane H-PAWNS: skinned pawns drawn as world objects, depth-tested against the scene
    /// and under its translucency). `world` may set any pipeline, bind group and buffer whose layout fits the pass
    /// (this format, [`DEPTH_FORMAT`], one sample); the scene's own bindings are set again after it.
    #[allow(clippy::too_many_arguments)]
    pub fn encode_with(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        size: (u32, u32),
        view_proj: &Mat4,
        eye: [f32; 3],
        world: &mut dyn FnMut(&mut wgpu::RenderPass<'_>),
    ) {
        self.encode_with_foreground(device, queue, encoder, target, size, view_proj, eye, world, &mut |_, _| {});
    }

    /// One batch's draw (`range` of its instances) with only the state that differs from `bound` set; into a render
    /// pass or a render bundle.
    fn encode_batch<'a, E: DrawTarget<'a>>(
        &'a self,
        pass: &mut E,
        bound: &mut Bound,
        b: &GpuBatch,
        range: std::ops::Range<u32>,
    ) {
            let (Some(mesh), Some(pipeline)) = (
                self.meshes.get(b.key.mesh as usize),
                self.pipelines
                    .get(&(b.pass, b.key.two_sided, b.key.mirrored)),
            ) else {
                return;
            };
            let pipeline_key = (b.pass, b.key.two_sided, b.key.mirrored);
            // Lane V2-TERRAINLAYERS hook: a blended terrain draws with the terrain pass and its layer group.
            if let Some((terrain, layers)) =
                self.terrain_layers.binding(b.key.mesh, b.key.two_sided, b.key.mirrored)
            {
                pass.set_pipeline(terrain);
                pass.set_bind_group(3, Some(layers), &[]);
                bound.pipeline = None;
            } else if let Some((water, group)) =
                self.water.binding(b.key.material, b.key.two_sided, b.key.mirrored) // Lane V2-WATER hook
            {
                pass.set_pipeline(water);
                pass.set_bind_group(3, Some(group), &[]);
                bound.pipeline = None;
            } else if bound.pipeline != Some(pipeline_key) {
                pass.set_pipeline(pipeline);
                bound.pipeline = Some(pipeline_key);
            }
            if bound.material != Some(b.key.material) {
                let group = b
                    .key
                    .material
                    .and_then(|m| self.material_groups.get(m as usize))
                    .unwrap_or(&self.default_group);
                pass.set_bind_group(1, Some(group), &[]);
                bound.material = Some(b.key.material);
            }
            if bound.lighting != Some(b.key.lighting) {
                let lighting = b.key.lighting.map(|l| l as usize);
                let light_group = lighting
                    .and_then(|l| self.lighting_groups.get(l))
                    .unwrap_or(&self.default_lighting);
                pass.set_bind_group(2, Some(light_group), &[]);
                let vertex_light = lighting
                    .and_then(|l| self.vertex_lights.get(l))
                    .and_then(Option::as_ref)
                    .unwrap_or(&self.zero_light);
                pass.set_vertex_buffer(2, Some(vertex_light.slice(..)));
                bound.lighting = Some(b.key.lighting);
            }
            if bound.mesh != Some(b.key.mesh) {
                pass.set_vertex_buffer(0, Some(mesh.vertices.slice(..)));
                // Lane V1-NORMAL hook.
                pass.set_vertex_buffer(3, Some(self.normals.tangent_buffer(b.key.mesh).slice(..)));
                pass.set_index_buffer(mesh.indices.slice(..), wgpu::IndexFormat::Uint32);
                bound.mesh = Some(b.key.mesh);
            }
            let Ok(base) = u32::try_from(b.instance_offset / INSTANCE_BYTES) else {
                return;
            };
            let first = b.first_index;
            pass.draw_indexed(
                first..first + b.index_count,
                0,
                base + range.start..base + range.end,
            );
        
    }

    /// BL2_MMO fork: the scene pass's opaque and masked draws as a render bundle, in the order the pass draws them,
    /// or `None` when one of them draws with water's per-frame group (rebuilt every frame) or there is no instance
    /// buffer.
    fn record_opaque_bundle(&self, device: &wgpu::Device) -> Option<wgpu::RenderBundle> {
        let instances = self.instances.as_ref()?;
        for b in self.batches.iter().filter(|b| !b.pass.blended()) {
            if self.water.binding(b.key.material, b.key.two_sided, b.key.mirrored).is_some() {
                return None;
            }
        }
        let mut enc = device.create_render_bundle_encoder(&wgpu::RenderBundleEncoderDescriptor {
            label: Some("scene opaque draws"),
            color_formats: &[Some(SCENE_FORMAT)],
            depth_stencil: Some(wgpu::RenderBundleDepthStencil {
                format: DEPTH_FORMAT,
                depth_read_only: false,
                stencil_read_only: true,
            }),
            sample_count: 1,
            multiview: None,
        });
        enc.set_bind_group(0, &self.globals_group, &[]);
        enc.set_vertex_buffer(1, instances.slice(..));
        let mut bound = Bound::default();
        for b in self.batches.iter().filter(|b| !b.pass.blended()) {
            self.encode_batch(&mut enc, &mut bound, b, 0..b.instances);
        }
        Some(enc.finish(&wgpu::RenderBundleDescriptor { label: Some("scene opaque draws") }))
    }


    /// Lane V2-VIEWMODEL hook: [`SceneRenderer::encode_with`] with `foreground` called on the HDR scene image after the
    /// world (its ink, translucency and particles) and before the post-process chain's after-scene entries, so the
    /// first-person view model takes bloom and the grade (`crate::weapon::view`).
    #[allow(clippy::too_many_arguments)]
    pub fn encode_with_foreground(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        size: (u32, u32),
        view_proj: &Mat4,
        eye: [f32; 3],
        world: &mut dyn FnMut(&mut wgpu::RenderPass<'_>),
        foreground: &mut dyn FnMut(&mut wgpu::CommandEncoder, &wgpu::TextureView),
    ) {
        // Lane V3-DYNLIGHTS hook: the frame's lighting (tracks, toggles and run-time lights applied).
        let (frame_lighting, frame_stats) = self.frame_lighting(view_proj, eye);
        self.dynamic_frame = frame_stats;
        queue.write_buffer(&self.globals, 0, &globals_bytes(view_proj, &frame_lighting, self.time as f32, eye));
        crate::movie_textures::update(queue); // Decision 2026-12-13-20: the in-world movie textures
        {
            let _p = crate::profile::scope("scene: shadow map");
            self.encode_shadow_casters(queue, encoder, &frame_lighting.shadow, eye); // Lane V3-SHADOWS hook
        }
        // Lane V1-ANIM hook: the animated material parameters at this frame's clock, into the slots' uniforms.
        let emissive = &self.emissive;
        {
            let _p = crate::profile::scope("scene: animated materials");
            self.animated.write(queue, self.time, &|slot| emissive.slot(slot).1);
        }
        // Lane V2-CULL hook (lane V2-FOLIAGE's foliage cull, generalised): a placement beyond its draw distance from
        // `eye` is hidden, and each other one shows the LOD its screen size picks.
        if let Some(buffer) = &self.instances {
            {
                let _p = crate::profile::scope("scene: cull and LOD");
                self.cull.update(eye, view_proj, &mut |offset, bytes| queue.write_buffer(buffer, offset, bytes));
            }
        }
        let depth = self.depth_view(device, size.0, size.1);
        // Lane V2-WATER hook: the water slots' uniforms and depth-reading groups, bound only in the translucent pass.
        if !self.water.is_empty() {
            let frame = crate::water::FrameWater::new(view_proj, eye, self.time, size);
            {
                let _p = crate::profile::scope("scene: water prepare");
                self.water.prepare(device, queue, &depth, &frame);
            }
        }
        // Lane V5-OUTLINE hook: the outline's mask target and uniform for this frame (`None`: no ink is drawn).
        let mask = self.post.outline.prepare(device, queue, &depth, size, view_proj);
        // Lane V5-CHAIN hook: this frame's post-process settings, and the HDR target the scene draws into; `target`
        // is written by the chain's output pass at the end.
        let output = target;
        let hdr = self.post.begin(device, size, eye, self.time);
        let target = &hdr;
        // BL2_MMO fork: the opaque and masked draws in a render bundle, recorded on the first frame (see the field).
        if self.opaque_bundle.is_none() && !self.bundle_refused && self.instances.is_some() {
            self.opaque_bundle = self.record_opaque_bundle(device);
            self.bundle_refused = self.opaque_bundle.is_none();
        }
        // The scene pass: the sky, the opaque and masked batches, then the caller's world objects. The pass ends
        // there (lane V5-OUTLINE hook) so the outline can read its depth before the blended instances are drawn.
        let mut blended = Vec::new();
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("scene"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(crate::colour::clear_colour(SCENE_FORMAT, CLEAR)), // Lane V5-CHAIN hook
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(0.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            if let Some(instances) = &self.instances {
                pass.set_bind_group(0, &self.globals_group, &[]);
                // The instance buffer is bound once and each batch addressed by its first instance; the pipeline,
                // bind groups and mesh buffers are set only when they change from the previous draw (batches are
                // sorted by mesh, then material, then lighting, so consecutive draws often share them).
                pass.set_vertex_buffer(1, instances.slice(..));
                let mut bound = Bound::default();
                // BL2_MMO fork: with the bundle, the opaque draws are replayed from it (it binds what it needs).
                if let Some(bundle) = &self.opaque_bundle {
                    pass.execute_bundles(std::iter::once(bundle));
                }
                for (i, b) in self.batches.iter().enumerate() {
                    if b.pass.blended() {
                        for (k, origin) in b.origins.iter().enumerate() {
                            blended.push((i, u32::try_from(k).unwrap_or(u32::MAX), *origin));
                        }
                    } else if self.opaque_bundle.is_none() {
                        self.encode_batch(&mut pass, &mut bound, b, 0..b.instances);
                    }
                }
            }
            // The world objects drawn by the caller (encode_with). Lane V4-DECALS hook: with decals, after them.
            if self.decals.as_ref().is_none_or(|d| d.is_empty()) {
                world(&mut pass);
            }
        }
        // Lane V4-DECALS hook: the decals read the opaque depth (so the scene pass ends first), then the caller's world
        // objects draw in a pass of their own over them, so a pawn hides a decal (crate::decals).
        if let Some(decals) = self.decals.as_mut().filter(|d| !d.is_empty()) {
            {
                let _p = crate::profile::scope("scene: decals");
                decals.encode(device, queue, encoder, target, &depth, size, view_proj, eye, &self.lighting);
            }
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("scene world objects"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &depth,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            world(&mut pass);
        }
        // Lane V5-OUTLINE hook: the opted-out materials' mask, then the ink, before translucency (the effect's
        // SDPG_WorldPreAlphaPostProcess; crate::post::outline).
        if let Some(mask) = &mask {
            self.encode_outline_mask(encoder, mask, &depth);
            self.post.outline.encode(encoder, target);
        }
        // Lane V5-CHAIN hook: the translucency (when there is any), then the chain's passes and its output pass.
        if let Some(instances) = &self.instances
            && !blended.is_empty()
        {
            // The blended instances, back to front, over the scene and its ink, depth-tested against the scene's depth.
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("scene translucency"),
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
                    depth_ops: None,
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_bind_group(0, &self.globals_group, &[]);
            pass.set_vertex_buffer(1, instances.slice(..));
            let mut bound = Bound::default();
            for (i, k) in back_to_front(&blended, eye) {
                if let Some(b) = self.batches.get(i) {
                    self.encode_batch(&mut pass, &mut bound, b, k..k + 1);
                }
            }
        }
        // Lane V4-PSYSSIM hook: the particle sprites over the blended meshes, depth-tested (crate::particles).
        if let Some(particles) = &mut self.particles {
            {
                let _p = crate::profile::scope("scene: particles draw");
                particles.encode(device, queue, encoder, target, &depth, view_proj, eye);
            }
        }
        self.water.finish_frame(); // Lane V2-WATER hook
        {
            let _p = crate::profile::scope("scene: view model");
            // Lane V5-DOF hook: the world group's post entries (ambient occlusion) first; the view model draws on
            // the image they leave.
            let world_image = self.post.finish_world(device, queue, encoder, &depth, view_proj, eye);
            foreground(encoder, world_image.as_ref().unwrap_or(target)); // Lane V2-VIEWMODEL hook: the view model, on the HDR image
        }
        {
            let _p = crate::profile::scope("scene: post chain (bloom, grade, output)");
            self.shafts.set_time(self.time); // Lane V4-FLARES hook: the clock the shaft tracks read
            self.post.finish(device, queue, encoder, &depth, output, view_proj, eye);
        }
    }

    /// Lane V3-SHADOWS hook: the dynamic shadow map's pass (the movers near `eye` from the instance buffer, then the
    /// pawns), before the scene pass samples it.
    fn encode_shadow_casters(
        &mut self,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        frame: &crate::lighting::shadows::ShadowFrame,
        eye: [f32; 3],
    ) {
        let near = self.shadows.mover_draws(eye);
        let statics: Vec<crate::lighting::shadows::StaticDraw<'_>> = near
            .iter()
            .filter_map(|&(at, index)| {
                let b = self.batches.get(at)?;
                let mesh = self.meshes.get(b.key.mesh as usize)?;
                Some(crate::lighting::shadows::StaticDraw {
                    vertices: &mesh.vertices,
                    indices: &mesh.indices,
                    first_index: b.first_index,
                    index_count: b.index_count,
                    instance: u32::try_from(b.instance_offset / INSTANCE_BYTES).ok()? + index,
                })
            })
            .collect();
        self.shadows.encode(queue, encoder, frame, eye, self.instances.as_ref(), &statics);
    }

    /// Lane V5-CHAIN hook: the format of the scene pass's colour target, which pipelines drawn by `encode_with`'s
    /// `world` callback must target ([`crate::post::chain::SCENE_FORMAT`]).
    pub fn scene_format(&self) -> wgpu::TextureFormat {
        SCENE_FORMAT
    }

    /// Lane V5-OUTLINE hook: draws every opted-out opaque or masked batch into `mask` (cleared first), depth-tested
    /// against the frame's `depth` (read only), for the outline pass ([`crate::post::outline`]).
    fn encode_outline_mask(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        mask: &wgpu::TextureView,
        depth: &wgpu::TextureView,
    ) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("outline mask"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: mask,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: depth,
                depth_ops: None,
                stencil_ops: None,
            }),
            ..Default::default()
        });
        let Some(instances) = &self.instances else {
            return;
        };
        if self.mask_pipelines.is_empty() {
            return;
        }
        pass.set_bind_group(0, &self.globals_group, &[]);
        pass.set_vertex_buffer(1, instances.slice(..));
        for b in &self.batches {
            let Some(material) = b.key.material.map(|m| m as usize) else {
                continue;
            };
            if b.pass != Pass::Opaque || !self.edge_disabled.get(material).copied().unwrap_or(false) {
                continue;
            }
            let (Some(mesh), Some(pipeline), Some(group), Ok(base)) = (
                self.meshes.get(b.key.mesh as usize),
                self.mask_pipelines.get(&(b.key.two_sided, b.key.mirrored)),
                self.material_groups.get(material),
                u32::try_from(b.instance_offset / INSTANCE_BYTES),
            ) else {
                continue;
            };
            let lighting = b.key.lighting.map(|l| l as usize);
            pass.set_pipeline(pipeline);
            pass.set_bind_group(1, group, &[]);
            pass.set_bind_group(
                2,
                lighting
                    .and_then(|l| self.lighting_groups.get(l))
                    .unwrap_or(&self.default_lighting),
                &[],
            );
            let vertex_light = lighting
                .and_then(|l| self.vertex_lights.get(l))
                .and_then(Option::as_ref)
                .unwrap_or(&self.zero_light);
            pass.set_vertex_buffer(2, vertex_light.slice(..));
            pass.set_vertex_buffer(0, mesh.vertices.slice(..));
            // Lane V1-NORMAL hook.
            pass.set_vertex_buffer(3, self.normals.tangent_buffer(b.key.mesh).slice(..));
            pass.set_index_buffer(mesh.indices.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(
                b.first_index..b.first_index + b.index_count,
                0,
                base..base + b.instances,
            );
        }
    }

    /// Draws one frame into a texture of its own and reads it back: `width` x `height` RGBA bytes, rows top first.
    pub fn capture(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        size: (u32, u32),
        view_proj: &Mat4,
        eye: [f32; 3],
    ) -> Result<Vec<u8>, String> {
        let (width, height) = size;
        let bgra = capture_order(self.format)
            .ok_or_else(|| format!("no capture conversion for {:?}", self.format))?;
        let target = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("capture"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = target.create_view(&Default::default());
        let row = u64::from(width) * 4;
        let align = u64::from(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let padded = row.div_ceil(align) * align;
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("capture readback"),
            size: padded * u64::from(height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("capture"),
        });
        self.encode(device, queue, &mut encoder, &view, size, view_proj, eye);
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &target,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(u32::try_from(padded).map_err(|e| e.to_string())?),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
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
        let outcome = mapped
            .lock()
            .map_err(|_| "the capture callback panicked")?
            .take();
        match outcome {
            Some(Ok(())) => {}
            Some(Err(e)) => return Err(e.to_string()),
            None => return Err("the capture buffer was not mapped".into()),
        }
        let data = slice.get_mapped_range().map_err(|e| e.to_string())?;
        let mut out = Vec::with_capacity((row * u64::from(height)) as usize);
        for y in 0..u64::from(height) {
            let start = (y * padded) as usize;
            for px in data[start..start + row as usize].chunks_exact(4) {
                if bgra {
                    out.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
                } else {
                    out.extend_from_slice(px);
                }
            }
        }
        drop(data);
        readback.unmap();
        Ok(out)
    }
}

/// An RGBA texture with the given mip levels (largest first), sRGB for colour or linear for data.
pub(crate) fn upload_rgba(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    levels: &[(u32, u32, &[u8])],
    srgb: bool,
) -> wgpu::Texture {
    let (width, height) = levels.first().map_or((1, 1), |l| (l.0, l.1));
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("diffuse"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: u32::try_from(levels.len().max(1)).unwrap_or(1),
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: if srgb {
            wgpu::TextureFormat::Rgba8UnormSrgb
        } else {
            wgpu::TextureFormat::Rgba8Unorm
        },
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    for (level, (w, h, rgba)) in levels.iter().enumerate() {
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: u32::try_from(level).unwrap_or(0),
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(w * 4),
                rows_per_image: Some(*h),
            },
            wgpu::Extent3d {
                width: *w,
                height: *h,
                depth_or_array_layers: 1,
            },
        );
    }
    texture
}

// ----------------------------------------------------------------------------------------------- the window hook

/// What a renderer plugged into the frame loop of [`crate::app`] does. The loop calls [`Drawer::attach`] once the
/// device exists, [`Drawer::encode`] for each frame instead of its clear, and passes window and mouse events on.
pub trait Drawer {
    /// The window's inner size in physical pixels, when the drawer wants one (a timing run at 1920 x 1080).
    fn window_size(&self) -> Option<(u32, u32)> {
        None
    }
    fn attach(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
    ) -> Result<(), String>;
    fn window_event(&mut self, event: &winit::event::WindowEvent);
    /// The simulation's snapshot of this frame, before [`Drawer::encode`] (lane H4-PLAY: the play mode's view comes
    /// this way). The default ignores it.
    fn snapshot(&mut self, _snapshot: &crate::sim::Snapshot) {}
    /// Raw mouse motion in pixels (right and down positive).
    fn mouse_motion(&mut self, dx: f64, dy: f64);
    /// Encodes the frame into `target` of `size`, `dt` after the last one.
    fn encode(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        size: (u32, u32),
        dt: Duration,
    ) -> Result<(), String>;
    /// After each presented frame.
    fn presented(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) -> Result<(), String>;
}

/// What a [`SceneDrawer`] measured, shared with the caller through an `Rc`.
#[non_exhaustive]
#[derive(Debug, Clone, Default)]
pub struct DrawReport {
    /// From `attach` start to the end of the upload.
    pub upload_time: Duration,
    pub upload: UploadStats,
    pub draw_calls: usize,
    /// Blended instances, each drawn on its own in back-to-front order.
    pub blended_instances: usize,
    /// Intervals between successive presents.
    pub intervals: Vec<Duration>,
    /// Where a screenshot was written, or why it was not.
    pub screenshot: Option<Result<PathBuf, String>>,
    pub size: Option<(u32, u32)>,
}

impl DrawReport {
    /// The `q`-quantile (0..=1) of the intervals by the nearest-rank rule, or `None` with no interval.
    pub fn quantile(&self, q: f64) -> Option<Duration> {
        let mut sorted = self.intervals.clone();
        sorted.sort_unstable();
        if sorted.is_empty() || !(0.0..=1.0).contains(&q) {
            return None;
        }
        let rank = ow_core::num::trunc_i32_f64(q * sorted.len() as f64 + 0.999_999);
        let index = usize::try_from(rank).unwrap_or(0).clamp(1, sorted.len()) - 1;
        sorted.get(index).copied()
    }
}

/// A [`DrawPlan`] in the window, seen by a [`FlyCamera`].
pub struct SceneDrawer {
    plan: Option<DrawPlan>,
    lighting: Lighting,
    textures: TextureSource,
    renderer: Option<SceneRenderer>,
    camera: FlyCamera,
    controls: Controls,
    size: Option<(u32, u32)>,
    /// The window size asked for.
    window: Option<(u32, u32)>,
    /// Write a screenshot after this many presented frames, to this file.
    screenshot: Option<(u64, PathBuf)>,
    presented: u64,
    last_present: Option<Instant>,
    report: Rc<RefCell<DrawReport>>,
}

impl SceneDrawer {
    pub fn new(
        plan: DrawPlan,
        lighting: Lighting,
        textures: TextureSource,
        camera: FlyCamera,
        window: Option<(u32, u32)>,
        screenshot: Option<(u64, PathBuf)>,
        report: Rc<RefCell<DrawReport>>,
    ) -> SceneDrawer {
        SceneDrawer {
            plan: Some(plan),
            lighting,
            textures,
            renderer: None,
            camera,
            controls: Controls::default(),
            size: None,
            window,
            screenshot,
            presented: 0,
            last_present: None,
            report,
        }
    }

    fn key(&mut self, code: winit::keyboard::KeyCode, down: bool) {
        use winit::keyboard::KeyCode;
        let c = &mut self.controls;
        match code {
            KeyCode::KeyW => c.forward = down,
            KeyCode::KeyS => c.back = down,
            KeyCode::KeyA => c.left = down,
            KeyCode::KeyD => c.right = down,
            KeyCode::KeyQ => c.down = down,
            KeyCode::KeyE => c.up = down,
            KeyCode::ShiftLeft | KeyCode::ShiftRight => c.fast = down,
            _ => {}
        }
    }
}

impl Drawer for SceneDrawer {
    fn window_size(&self) -> Option<(u32, u32)> {
        self.window
    }

    fn attach(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
    ) -> Result<(), String> {
        let started = Instant::now();
        let plan = self.plan.take().ok_or("the scene is attached already")?;
        let renderer = SceneRenderer::new(
            device,
            queue,
            format,
            &plan,
            self.lighting,
            &mut self.textures,
        )?;
        let mut report = self.report.borrow_mut();
        report.upload_time = started.elapsed();
        report.upload = renderer.upload;
        report.draw_calls = renderer.draw_calls();
        report.blended_instances = renderer.blended_instances();
        self.renderer = Some(renderer);
        Ok(())
    }

    fn window_event(&mut self, event: &winit::event::WindowEvent) {
        use winit::event::{ElementState, MouseButton, WindowEvent};
        use winit::keyboard::PhysicalKey;
        match event {
            WindowEvent::KeyboardInput { event, .. } => {
                if let PhysicalKey::Code(code) = event.physical_key {
                    self.key(code, event.state == ElementState::Pressed);
                }
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Right,
                ..
            } => self.controls.look = *state == ElementState::Pressed,
            WindowEvent::Focused(false) => self.controls = Controls::default(),
            _ => {}
        }
    }

    fn mouse_motion(&mut self, dx: f64, dy: f64) {
        self.camera.turn(&self.controls, dx, dy);
    }

    fn encode(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        size: (u32, u32),
        dt: Duration,
    ) -> Result<(), String> {
        self.camera.advance(&self.controls, dt.as_secs_f32());
        self.size = Some(size);
        let view_proj = self
            .camera
            .view_projection(size.0, size.1)
            .ok_or("the camera's matrices are not finite")?;
        let renderer = self.renderer.as_mut().ok_or("the scene is not attached")?;
        renderer.advance_time(dt.as_secs_f64()); // Lane V2-FOLIAGE hook: the wind's clock
        renderer.encode(
            device,
            queue,
            encoder,
            target,
            size,
            &view_proj,
            self.camera.position,
        );
        Ok(())
    }

    fn presented(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) -> Result<(), String> {
        let now = Instant::now();
        self.presented += 1;
        let mut report = self.report.borrow_mut();
        if let Some(last) = self.last_present {
            report.intervals.push(now.duration_since(last));
        }
        self.last_present = Some(now);
        report.size = self.size;
        if let (Some((frame, path)), Some(size)) = (&self.screenshot, self.size)
            && *frame == self.presented
        {
            let result = self
                .camera
                .view_projection(size.0, size.1)
                .ok_or_else(|| "the camera's matrices are not finite".to_string())
                .and_then(|vp| {
                    let renderer = self.renderer.as_mut().ok_or("the scene is not attached")?;
                    renderer.capture(device, queue, size, &vp, self.camera.position)
                })
                .and_then(|rgba| {
                    ow_assets::png::encode(size.0, size.1, &rgba).map_err(|e| e.to_string())
                })
                .and_then(|png| {
                    if let Some(parent) = path.parent() {
                        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                    }
                    std::fs::write(path, png).map_err(|e| e.to_string())?;
                    Ok(path.clone())
                });
            report.screenshot = Some(result);
        }
        Ok(())
    }
}

// Lane V1-TRANSLUCENT hook: what blended materials show, and their census (crate::render::translucent).
pub mod translucent;
// Lane R8-UPRENDER: block-compressed texture upload (from upstream 4ddaf5ef).
pub mod bc;
pub use bc::bc_features;

#[cfg(test)]
mod tests;
