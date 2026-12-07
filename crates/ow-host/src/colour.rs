//! Owner: lane V0-COLOUR. The host's colour pipeline: which colour space each texture is decoded in, how per-vertex
//! light map samples are decoded, and how the scene shader's linear output reaches the target (one sRGB encode, by
//! the hardware or by the shader, never two and never none).
//!
//! AI-assisted (Claude Code). BL2_MMO fork. Decision: `docs/decisions/2026-12/2026-12-06-*-colour-pipeline-*`.
//!
//! **Decode space of a texture** ([`decode_space`]), from the texture's own tags as its package serializes them
//! (`ow_assets::texture::TextureAsset::srgb`, `compression`), else from its class default:
//! - A texture whose `CompressionSettings` stores vectors ([`VECTOR_COMPRESSIONS`]: the normal-map and displacement
//!   settings) decodes **linear**, whatever its `SRGB` says. That a vector compression overrides the flag is public
//!   UE3 behaviour, **UNVERIFIED for BL2**; it decides 4 of Sanctuary's textures (`TC_Normalmap` with no `SRGB` tag)
//!   and 1 `TC_NormalmapAlpha` one, none of which the host samples yet (normal maps are lane V1-NORMAL's).
//! - Otherwise the `SRGB` tag when serialized: `False` decodes linear (Sanctuary: every `ShadowMapTexture2D`, every
//!   `TerrainWeightMapTexture`, the `_Nrm` normal maps, most `_Comp` masks, the UI textures), `True` sRGB.
//! - Otherwise the class default, [`class_default_srgb`]. Read from the installed `Engine.upk`: `Default__Texture`
//!   sets `SRGB` True, and none of `Default__Texture2D`, `Default__ShadowMapTexture2D` or
//!   `Default__TerrainWeightMapTexture` sets it, so all three inherit True (pinned by the installed test
//!   `colour::tests::class_defaults_match_the_installed_engine_package`). `LightMapTexture2D` has no class or default
//!   object in any package (an intrinsic class); its exports read as a `Texture2D`'s plus one word
//!   (`ow_assets::texture::LIGHTMAP_TRAILER`), so it is taken to inherit `Texture`'s default too: **UNVERIFIED** (a
//!   native constructor could set it; not read).
//!
//! What this changes against the code before it: texture light maps (coefficients 0 and 1, no `SRGB` tag on any of
//! Sanctuary's 136) were uploaded linear and are now sRGB; the sky's cloud texture (`Clouds_01`, no tag) was uploaded
//! linear as the retired UE5 host's sky record chose and is now sRGB; a diffuse candidate whose package says `SRGB`
//! False (some `_Comp` masks drawn as the diffuse fallback) is now linear. Diffuse textures with no tag stay sRGB and
//! shadow maps stay linear, now because their packages say so.
//!
//! **Per-vertex light maps** ([`VERTEX_LIGHT_MAP_SPACE`]) hold the same kind of `FColor` coefficients as the texture
//! light maps' texels, so they are decoded in the texture light maps' space (sRGB). **UNVERIFIED**: no package flag
//! covers vertex data.
//!
//! **Light map and shadow map scale and bias.** The packages store, per texture light map, a scale of three floats per
//! coefficient and the atlas `uv * scale + bias`; per shadow map, `CoordinateScale` and `CoordinateBias`
//! (`crate::lightmap`). The shader applies each to the decoded (linear) value or the UV as stored; no other bias is
//! serialized (the 832/46 layout fitted by lane H9 has none).
//!
//! **Lighting values** are linear already: light colours go through `crate::lighting::linear_color` (UE3's
//! `FLinearColor` from `FColor`, UNVERIFIED for BL2), and the sky strip and every sRGB texture are decoded by the
//! sampler before the shader multiplies them.
//!
//! **Output transform** ([`encodes_in_shader`], [`clear_colour`]). The shader works in linear colour. On an sRGB
//! target (the window asks for one, `crate::gpu`; the headless capture uses the same format) the hardware encodes
//! on write, and the shader does not. On a plain 8-bit target the shader applies the sRGB curve itself before writing
//! (before, it wrote linear values as is, a darker picture), and the clear colour is encoded the same way. Blending
//! on a plain target happens on the encoded values: an approximation, as such targets cannot blend linearly. No
//! tonemap, exposure curve or colour grading is applied here (lanes V5-CHAIN and V5-GRADE).

use ow_assets::texture::TextureAsset;

/// The colour space a texture's bytes are decoded from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Space {
    /// Bytes on the sRGB curve: the sampler decodes them to linear.
    Srgb,
    /// Bytes taken as linear values (vectors, masks, data).
    Linear,
}

impl Space {
    pub fn is_srgb(self) -> bool {
        self == Space::Srgb
    }
}

/// `TextureCompressionSettings` values whose texels store vectors, decoded linear whatever the `SRGB` tag says
/// (module documentation; UNVERIFIED for BL2).
pub const VECTOR_COMPRESSIONS: &[&str] = &[
    "TC_Normalmap",
    "TC_NormalmapAlpha",
    "TC_NormalmapUncompressed",
    "TC_NormalmapBC5",
    "TC_Displacementmap",
    "TC_VectorDisplacementmap",
];

/// `Default__Texture`'s `SRGB` in the installed `Engine.upk`.
pub const TEXTURE_DEFAULT_SRGB: bool = true;

/// The space per-vertex light map samples are decoded in: the texture light maps' (module documentation;
/// UNVERIFIED).
pub const VERTEX_LIGHT_MAP_SPACE: Space = Space::Srgb;

/// The texture classes the host decodes whose class default the installed test checks, with the package path of
/// each class (`None`: no package defines it).
pub const CLASSES: &[(&str, Option<&str>)] = &[
    ("Texture2D", Some("Engine.Texture2D")),
    ("ShadowMapTexture2D", Some("Engine.ShadowMapTexture2D")),
    ("TerrainWeightMapTexture", Some("Engine.TerrainWeightMapTexture")),
    ("LightMapTexture2D", None),
];

/// The `SRGB` a texture of class `class` has when its export serializes no `SRGB` tag. Every class the host reads
/// inherits `Texture`'s (module documentation); an unknown class does too.
pub fn class_default_srgb(_class: &str) -> bool {
    TEXTURE_DEFAULT_SRGB
}

/// The decode space of a texture of class `class` with `SRGB` tag `srgb` and `CompressionSettings` tag
/// `compression` (each `None` when not serialized).
pub fn decode_space(class: &str, srgb: Option<bool>, compression: Option<&str>) -> Space {
    if compression.is_some_and(|c| VECTOR_COMPRESSIONS.contains(&c)) {
        return Space::Linear;
    }
    if srgb.unwrap_or_else(|| class_default_srgb(class)) {
        Space::Srgb
    } else {
        Space::Linear
    }
}

/// [`decode_space`] of a decoded texture.
pub fn space_of(texture: &TextureAsset) -> Space {
    decode_space(
        &texture.class,
        texture.srgb,
        texture.compression.as_deref(),
    )
}

/// What a texture is, for the census: what its class, compression and `LODGroup` tags say (names only, no
/// guessing from the object name).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Role {
    /// A `LightMapTexture2D`.
    LightMap,
    /// A `ShadowMapTexture2D`.
    ShadowMap,
    /// A `TerrainWeightMapTexture`.
    WeightMap,
    /// A vector compression, or a normal-map `LODGroup`.
    Normal,
    /// Any other texture decoded linear (masks, data).
    Data,
    /// Any other texture decoded sRGB (diffuse, emissive and other colour).
    Colour,
}

/// The [`Role`] of `texture`.
pub fn role_of(texture: &TextureAsset) -> Role {
    match texture.class.as_str() {
        "LightMapTexture2D" => return Role::LightMap,
        "ShadowMapTexture2D" => return Role::ShadowMap,
        "TerrainWeightMapTexture" => return Role::WeightMap,
        _ => {}
    }
    let vector = texture
        .compression
        .as_deref()
        .is_some_and(|c| VECTOR_COMPRESSIONS.contains(&c));
    let normal_group = texture
        .lod_group
        .as_deref()
        .is_some_and(|g| g.ends_with("NormalMap"));
    if vector || normal_group {
        Role::Normal
    } else if space_of(texture).is_srgb() {
        Role::Colour
    } else {
        Role::Data
    }
}

/// What the renderer uploaded, by decode space and role.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ColourCensus {
    pub srgb: usize,
    pub linear: usize,
    /// Textures decoded linear because of a vector compression although their `SRGB` (tag or default) says sRGB.
    pub vector_override: usize,
    /// By [`Role`]: light map, shadow map, weight map, normal, data, colour.
    pub by_role: [usize; 6],
}

impl ColourCensus {
    /// Counts one uploaded texture.
    pub fn count(&mut self, texture: &TextureAsset) {
        let space = space_of(texture);
        match space {
            Space::Srgb => self.srgb += 1,
            Space::Linear => self.linear += 1,
        }
        let flag = texture
            .srgb
            .unwrap_or_else(|| class_default_srgb(&texture.class));
        if flag && !space.is_srgb() {
            self.vector_override += 1;
        }
        let at = match role_of(texture) {
            Role::LightMap => 0,
            Role::ShadowMap => 1,
            Role::WeightMap => 2,
            Role::Normal => 3,
            Role::Data => 4,
            Role::Colour => 5,
        };
        self.by_role[at] += 1;
    }
}

impl std::fmt::Display for ColourCensus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let r = &self.by_role;
        write!(
            f,
            "{} textures decoded sRGB, {} linear ({} by a vector compression); light maps {}, shadow maps {}, \
             weight maps {}, normal {}, other linear {}, other sRGB {}",
            self.srgb, self.linear, self.vector_override, r[0], r[1], r[2], r[3], r[4], r[5]
        )
    }
}

/// The sRGB curve, decode (IEC 61966-2-1).
pub fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ow_core::num::pow_f32((c + 0.055) / 1.055, 2.4)
    }
}

/// The sRGB curve, encode.
pub fn linear_to_srgb(c: f32) -> f32 {
    if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * ow_core::num::pow_f32(c, 1.0 / 2.4) - 0.055
    }
}

/// Whether the scene shader must encode its linear output itself: the target is not an sRGB format. Lane V5-CHAIN
/// hook: a floating-point target (the HDR scene target, `crate::post::chain::SCENE_FORMAT`) holds linear values and
/// is encoded once, by the chain's output pass.
pub fn encodes_in_shader(format: wgpu::TextureFormat) -> bool {
    use wgpu::TextureFormat as F;
    let float = matches!(format, F::Rgba16Float | F::Rgba32Float | F::Rg11b10Ufloat);
    !format.is_srgb() && !float
}

/// The clear colour `linear` as a target of `format` should be cleared to: as is on an sRGB target (the hardware
/// encodes it), sRGB-encoded on a plain one.
pub fn clear_colour(format: wgpu::TextureFormat, linear: wgpu::Color) -> wgpu::Color {
    if !encodes_in_shader(format) {
        return linear;
    }
    let e = |v: f64| f64::from(linear_to_srgb(v.clamp(0.0, 1.0) as f32));
    wgpu::Color {
        r: e(linear.r),
        g: e(linear.g),
        b: e(linear.b),
        a: linear.a,
    }
}

/// WGSL put in front of the scene shader for a `format` target: `colour_vertex_light` decodes a per-vertex light map
/// sample ([`VERTEX_LIGHT_MAP_SPACE`]), `colour_output` encodes the final colour when [`encodes_in_shader`].
pub fn shader_prelude(format: wgpu::TextureFormat) -> String {
    format!(
        "const COLOUR_ENCODE_OUTPUT: bool = {};\nconst COLOUR_VERTEX_LIGHT_SRGB: bool = {};\n{WGSL}",
        encodes_in_shader(format),
        VERTEX_LIGHT_MAP_SPACE.is_srgb()
    )
}

const WGSL: &str = r#"
fn colour_srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    let lo = c / 12.92;
    let hi = pow((c + vec3<f32>(0.055)) / 1.055, vec3<f32>(2.4));
    return select(hi, lo, c <= vec3<f32>(0.04045));
}

fn colour_linear_to_srgb(c: vec3<f32>) -> vec3<f32> {
    let k = clamp(c, vec3<f32>(0.0), vec3<f32>(1.0));
    let lo = k * 12.92;
    let hi = 1.055 * pow(k, vec3<f32>(1.0 / 2.4)) - vec3<f32>(0.055);
    return select(hi, lo, k <= vec3<f32>(0.0031308));
}

fn colour_vertex_light(c: vec3<f32>) -> vec3<f32> {
    if (COLOUR_VERTEX_LIGHT_SRGB) {
        return colour_srgb_to_linear(c);
    }
    return c;
}

fn colour_output(c: vec4<f32>) -> vec4<f32> {
    if (COLOUR_ENCODE_OUTPUT) {
        return vec4<f32>(colour_linear_to_srgb(c.rgb), c.a);
    }
    return c;
}
"#;

#[cfg(test)]
mod tests;
