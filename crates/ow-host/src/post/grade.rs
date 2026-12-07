//! Owner: lane V5-GRADE (BL2_MMO fork, visual parity plan), joined with lane V5-CHAIN. Colour grading: the
//! scene-colour values the game's post-process chain's Uber entry draws with, taken from lane V5-CHAIN's resolved
//! settings ([`crate::post::chain`]), and the full-screen pass that applies them in the chain's Uber slot, on the HDR
//! scene image, before the chain's output pass.
//!
//! AI-assisted (Claude Code). Written from the packages as the repo's readers decode them, from the public UDK
//! documentation (`docs.unrealengine.com/udk/Three/PostProcessEffectReference.html`, `ColorGrading.html`,
//! `PostProcessTechnicalGuide.html`) and from the wgpu 30 API; not from any listing, shader dump or engine source.
//! Decisions: `docs/decisions/2026-12/2026-12-06-*-colour-grading-*` and the join's
//! `2026-12-06-*-colour-grade-joined-to-the-post-process-chain*`.
//!
//! **What the packages say** (census of 2026-12-06): [`crate::post::outline::CHAIN`]'s last entry is an
//! `Engine.UberPostProcessEffect` with `bUseWorldSettings` True, the Customizable tonemapper (`TonemapperRange` 14,
//! `TonemapperToeFactor` 0, `TonemapperScale` 1.1), its own scene tone, and a vignette. `Engine.PostProcessSettings`
//! declares the scene tone fields, `Scene_TonemapperScale` and `ColorGrading_LookupTable`, each with a `bOverride_`
//! flag; it declares no tonemapper type, range or toe factor, so those always come from the effect ([`UberGrade`]).
//! The effect declares no lookup table of its own.
//!
//! **Where the values come from** (the join; every rule **UNVERIFIED for BL2**): lane V5-CHAIN reads the chain, the
//! WorldInfo defaults and the volumes, and resolves the settings at the camera each frame (the winning volume's
//! settings replace the defaults whole, floats blended over `<Category>_InterpolationDuration`). The tone and the
//! tonemapper scale are [`crate::post::chain::SceneColour::of`]: the resolved value where the effect takes the world
//! settings and the field's `bOverride_` flag is set, the effect's own property otherwise
//! ([`crate::post::chain::effective`]). The lookup table is the resolved `ColorGrading_LookupTable` where the effect
//! takes the world settings and `bOverride_Scene_ColorGradingLUT` is set ([`lookup_table`]); otherwise none.
//! `bEnableSceneEffect` False makes the tone neutral. V5-GRADE's own reading of the WorldInfo and the volumes (field
//! by field over the world settings, no blending) was removed at the join; the decision file says why.
//!
//! **What the pass does** (host reading of the public formulas, **UNVERIFIED for BL2**: the game's uber shader is
//! native and was not read; no bl-sdk live read and no REA decode were available):
//! 1. It reads the chain's HDR image (linear, values above 1 kept) and writes the next one ([`GradePass`], a
//!    [`PostPass`] installed at [`crate::post::chain::UBER_ORDER_GRADE`], after the slot's bloom).
//! 2. Tonemapper, on linear `x = colour * scale`: `Off` sRGB-encodes the clamped colour; `Filmic` is UDK's
//!    documented `x / (x + 0.187) * 1.035`, whose output is already gamma colour; `Customizable` (no public formula:
//!    UDK only says it blends the curve's bottom part with a linear mapping, by the toe factor) is the host's
//!    `mix(L, S, mix(toe, 1, S))` with `S = filmic(x) / filmic(range)` (the range taken as the input mapped to
//!    white) and `L` the sRGB encode of the clamped colour, so toe 1 gives the filmic curve and toe 0 keeps the darks
//!    linear ([`tonemap`]).
//! 3. Scene tone, in gamma space, UDK's documented `c = ((g - shadows) / highlights) ^ midtones`, then
//!    `c = mix(c, luminance(c), desaturation)`, then the host's reading of colorize as a multiply. The luminance
//!    weights (0.3, 0.59, 0.11) are a host choice.
//! 4. A colour lookup table, when the settings name one that decodes: UDK documents a 16x16x16 table unwrapped to a
//!    256x16 texture; the host reads it with blue choosing the slice and interpolates the eight nearest entries.
//!    No test map sets one.
//! 5. Back to linear; the chain's output pass applies lane V0-COLOUR's output transform.
//!
//! **Exposure (a known mismatch, kept).** The HDR image is not in one unit. Lit surfaces are the scene shader's lit
//! sum times the host's exposure (`crate::render::Lighting::exposure`, the sun-and-sky peak normalised to 1; 0.14 on
//! Sanctuary), so they reach the curve at about 0..1 times `TonemapperScale`; the sky dome, unlit and emissive
//! materials and lane V3-FOG's inscattered colour are in the lights' own units, without it. The game's tonemapper
//! takes scene colour in the lights' units (a `TonemapperRange` of 14 only means something for inputs well above 1),
//! so in the game's terms the exposure is the odd one out. It was not removed at the join: with it removed (one
//! line, tried on 2026-12-06, captures under `local/visual/v5-grade-join/no-exposure-experiment/`) the lit surfaces
//! reach the host's invented Customizable curve at up to about 7x and Sanctuary draws washed out to near white. The
//! fix waits on the game's real tone curve (bl-sdk or REA); until then the grade runs on the exposed image.
//!
//! Status: the host drew this; it is not claimed to look like the game until a real-game reference capture
//! (lane V0) is compared.

use crate::post::chain::{
    ChainEffect, EntryKind, Field, PostChain, PostFrame, PostInputs, PostPass, SCENE_FORMAT, SceneColour, Settings,
};

/// UDK's documented filmic tonemapper: `x / (x + FILMIC_A) * FILMIC_B`.
pub const FILMIC_A: f32 = 0.187;
pub const FILMIC_B: f32 = 1.035;
/// Host choice: the luminance weights of the desaturation. UNVERIFIED.
pub const LUMINANCE: [f32; 3] = [0.3, 0.59, 0.11];
/// Bytes of the pass's uniform: six `vec4`s.
const PARAMS_BYTES: u64 = 96;
/// The settings field naming the table, and its override flag (names from the census).
pub const LUT_FIELD: &str = "ColorGrading_LookupTable";
pub const LUT_OVERRIDE: &str = "bOverride_Scene_ColorGradingLUT";

/// The tonemapper the Uber effect names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tonemapper {
    #[default]
    Off,
    Filmic,
    Customizable,
}

impl Tonemapper {
    /// From an `ETonemapperType` value name.
    pub fn from_name(name: &str) -> Option<Tonemapper> {
        match name {
            "Tonemapper_Off" => Some(Tonemapper::Off),
            "Tonemapper_Filmic" => Some(Tonemapper::Filmic),
            "Tonemapper_Customizable" => Some(Tonemapper::Customizable),
            _ => None,
        }
    }
    fn code(self) -> f32 {
        match self {
            Tonemapper::Off => 0.0,
            Tonemapper::Filmic => 1.0,
            Tonemapper::Customizable => 2.0,
        }
    }
}

/// The scene tone: shadows, highlights, midtones, desaturation, colorize.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SceneTone {
    pub shadows: [f32; 3],
    pub highlights: [f32; 3],
    pub midtones: [f32; 3],
    pub desaturation: f32,
    pub colorize: [f32; 3],
}

impl SceneTone {
    /// The tone that changes nothing.
    pub const NEUTRAL: SceneTone = SceneTone {
        shadows: [0.0; 3],
        highlights: [1.0; 3],
        midtones: [1.0; 3],
        desaturation: 0.0,
        colorize: [1.0; 3],
    };
}

impl std::fmt::Display for SceneTone {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "shadows {:?} highlights {:?} midtones {:?} desaturation {} colorize {:?}",
            self.shadows, self.highlights, self.midtones, self.desaturation, self.colorize
        )
    }
}

/// What the grade takes from the Uber entry itself: the tonemapper, which `PostProcessSettings` does not declare.
#[derive(Debug, Clone, PartialEq)]
pub struct UberGrade {
    pub path: String,
    /// `bUseWorldSettings` (`None`: unread, taken as true, as [`crate::post::chain::effective`] does).
    pub use_world_settings: Option<bool>,
    pub tonemapper: Tonemapper,
    pub range: f32,
    pub toe: f32,
}

impl UberGrade {
    /// From the chain's Uber entry as lane V5-CHAIN read it (its class's properties, class defaults applied).
    pub fn of(effect: &ChainEffect) -> Result<UberGrade, String> {
        let value = |name: &str| {
            effect
                .values
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case(name))
                .map(|(_, f)| f)
                .ok_or_else(|| format!("{} declares no {name}", effect.path))
        };
        let float = |name: &str| match value(name)? {
            Field::Float(f) => Ok(*f),
            other => Err(format!("{name} is not a float ({other:?})")),
        };
        let tonemapper = match value("TonemapperType")? {
            Field::Byte(_, Some(n)) => {
                Tonemapper::from_name(n).ok_or_else(|| format!("TonemapperType {n} is not known"))?
            }
            other => return Err(format!("TonemapperType is not a declared enum byte ({other:?})")),
        };
        Ok(UberGrade {
            path: effect.path.clone(),
            use_world_settings: effect.use_world_settings,
            tonemapper,
            range: float("TonemapperRange")?,
            toe: float("TonemapperToeFactor")?,
        })
    }
}

/// The lookup table the Uber entry draws with under `settings` (module documentation): `None` for none.
pub fn lookup_table(settings: &Settings, uber: &ChainEffect) -> Option<String> {
    let world = uber.use_world_settings != Some(false);
    let overridden = settings.bool(LUT_OVERRIDE).unwrap_or(true);
    let path = settings.text(LUT_FIELD)?;
    (world && overridden && path != "None").then(|| path.to_string())
}

/// The grade's inputs for one map: the Uber entry as the chain read it, its tonemapper, and the tables the settings
/// name, decoded or not.
#[derive(Debug, Clone, PartialEq)]
pub struct GradeInputs {
    pub uber: ChainEffect,
    pub tonemap: UberGrade,
    pub luts: Vec<(String, Result<Lut, String>)>,
}

impl GradeInputs {
    /// From the chain's inputs: `Err` (why) when the grade is not drawn: the chain was not read from the packages
    /// (the recorded order carries no values, and the host draws no invented ones), it holds no Uber entry, or the
    /// entry's tonemapper does not read.
    pub fn of(inputs: &PostInputs) -> Result<GradeInputs, String> {
        let effects = match &inputs.chain {
            Some(Ok(e)) => e,
            Some(Err(e)) => return Err(format!("the chain was not read ({e})")),
            None => return Err("the chain was not read".into()),
        };
        let uber = effects
            .iter()
            .find(|e| e.kind == EntryKind::Uber)
            .ok_or("the chain holds no Uber entry")?
            .clone();
        let tonemap = UberGrade::of(&uber)?;
        Ok(GradeInputs { uber, tonemap, luts: Vec::new() })
    }

    /// Every table the world defaults and the volumes would draw with, once each.
    pub fn lut_paths(&self, inputs: &PostInputs) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let all = inputs.world.iter().map(|(_, s)| s).chain(inputs.volumes.iter().map(|v| &v.settings));
        for p in all.filter_map(|s| lookup_table(s, &self.uber)) {
            if !out.contains(&p) {
                out.push(p);
            }
        }
        out
    }

    /// Decodes the tables of [`GradeInputs::lut_paths`] through `textures`.
    pub fn decode_luts(
        &mut self,
        inputs: &PostInputs,
        textures: &mut dyn FnMut(&str) -> Result<ow_assets::texture::TextureAsset, String>,
    ) {
        for path in self.lut_paths(inputs) {
            let lut = textures(&path).and_then(|t| Lut::from_texture(&t));
            self.luts.push((path, lut));
        }
    }

    /// What the pass draws with under resolved `settings`; `Err` when the scene colour values do not read.
    pub fn settings(&self, settings: &Settings) -> Result<GradeSettings, String> {
        let c = SceneColour::of(settings, Some(&self.uber)).ok_or("the scene colour values do not read")?;
        let tone = if c.enabled {
            SceneTone {
                shadows: c.shadows,
                highlights: c.highlights,
                midtones: c.midtones,
                desaturation: c.desaturation,
                colorize: c.colorize,
            }
        } else {
            SceneTone::NEUTRAL
        };
        let lut_path = lookup_table(settings, &self.uber);
        let lut = lut_path
            .as_ref()
            .and_then(|p| self.luts.iter().find(|(q, _)| q == p))
            .and_then(|(_, r)| r.as_ref().ok())
            .cloned();
        Ok(GradeSettings {
            tone,
            tonemapper: self.tonemap.tonemapper,
            range: self.tonemap.range,
            toe: self.tonemap.toe,
            scale: c.tonemapper_scale,
            lut_path,
            lut,
        })
    }

    fn drawn(&self, settings: &Settings) -> String {
        match self.settings(settings) {
            Ok(s) => s.summary(),
            Err(e) => format!("neutral ({e})"),
        }
    }

    /// The census, one line each: the tonemapper, what the world defaults and each volume draw, the tables, and
    /// what the grade does not draw. The chain's census lists every value of the entry and of the settings.
    pub fn census(&self, inputs: &PostInputs) -> Vec<String> {
        let t = &self.tonemap;
        let mut out = vec![format!(
            "grade uber {}: bUseWorldSettings {}, tonemapper {:?} range {} toe {}; drawn in the Uber slot at order {}",
            t.path,
            t.use_world_settings.map_or("unread".into(), |b| b.to_string()),
            t.tonemapper,
            t.range,
            t.toe,
            crate::post::chain::UBER_ORDER_GRADE
        )];
        match &inputs.world {
            Some((path, s)) => out.push(format!("grade world {path}: drawn {}", self.drawn(s))),
            None => out.push("grade world: not read".into()),
        }
        for v in &inputs.volumes {
            out.push(format!("grade volume {} priority {}: drawn {}", v.path, v.priority, self.drawn(&v.settings)));
        }
        if self.luts.is_empty() {
            out.push("grade lookup tables: none named".into());
        }
        for (p, r) in &self.luts {
            match r {
                Ok(l) => out.push(format!("grade lookup table {p}: decoded, {} cube", l.size)),
                Err(e) => out.push(format!("grade lookup table {p}: not decoded ({e}), drawn without it")),
            }
        }
        let vignette = self.uber.values.iter().any(|(n, v)| n == "VignetteEnabled" && *v == Field::Bool(true));
        out.push(format!(
            "grade not drawn by this pass: the Uber entry's bloom, depth of field, motion blur and image grain \
             (other lanes), and its vignette (enabled {vignette}; no public formula, not ported)"
        ));
        out
    }

    /// One line for viewpoint `name`: the settings source the chain resolved this frame and the values drawn.
    pub fn view_line(&self, name: &str, chain: &PostChain) -> String {
        let Some(r) = chain.settings() else { return format!("grade view {name}: not resolved yet") };
        let source = match r.volume.and_then(|i| chain.inputs.volumes.get(i)) {
            Some(v) => format!("volume {} (Priority {})", v.path, v.priority),
            None => "world defaults".into(),
        };
        format!(
            "grade view {name}: {source}{}; drawn: {}",
            if r.settled { "" } else { ", blending" },
            self.drawn(&r.settings)
        )
    }
}

/// A lookup table as the pass takes it: `size`^3 entries unwrapped to a `size * size` by `size` RGBA8 image, blue
/// choosing the `size`-wide slice.
#[derive(Debug, Clone, PartialEq)]
pub struct Lut {
    pub size: u32,
    pub rgba: Vec<u8>,
}

impl Lut {
    /// From a decoded texture's top mip; refused unless it is `n * n` wide and `n` high (UDK's 256x16 layout for 16).
    pub fn from_texture(t: &ow_assets::texture::TextureAsset) -> Result<Lut, String> {
        let mip = t.mips.first().ok_or("no decoded mip")?;
        let n = mip.height;
        if n < 2 || mip.width != n * n || mip.rgba.len() != (mip.width * n * 4) as usize {
            return Err(format!("a {}x{} top mip is not an unwrapped cube", mip.width, mip.height));
        }
        Ok(Lut { size: n, rgba: mip.rgba.clone() })
    }

    /// The table at gamma colour `c` (0..1), interpolating the eight nearest entries (the shader's `lut_at`).
    pub fn sample(&self, c: [f32; 3]) -> [f32; 3] {
        let n = self.size as f32 - 1.0;
        let at = |x: u32, y: u32, z: u32| -> [f32; 3] {
            let i = ((y * self.size * self.size + z * self.size + x) * 4) as usize;
            [0, 1, 2].map(|k| f32::from(self.rgba[i + k]) / 255.0)
        };
        let p = c.map(|v| v.clamp(0.0, 1.0) * n);
        let lo = p.map(|v| v.floor() as u32);
        let hi = lo.map(|v| (v + 1).min(self.size - 1));
        let t = [p[0] - lo[0] as f32, p[1] - lo[1] as f32, p[2] - lo[2] as f32];
        let mut out = [0f32; 3];
        for (corner, w) in (0..8u32).map(|k| {
            let pick = |axis: usize| (k >> axis) & 1 == 1;
            let w = (0..3).map(|a| if pick(a) { t[a] } else { 1.0 - t[a] }).product::<f32>();
            ([0, 1, 2].map(|a| if pick(a) { hi[a] } else { lo[a] }), w)
        }) {
            let v = at(corner[0], corner[1], corner[2]);
            for k in 0..3 {
                out[k] += v[k] * w;
            }
        }
        out
    }
}

/// What the pass draws with at one viewpoint.
#[derive(Debug, Clone, PartialEq)]
pub struct GradeSettings {
    /// The scene tone (neutral when the scene effect is off).
    pub tone: SceneTone,
    pub tonemapper: Tonemapper,
    pub range: f32,
    pub toe: f32,
    pub scale: f32,
    /// The table's path, and the table when it decoded.
    pub lut_path: Option<String>,
    pub lut: Option<Lut>,
}

impl GradeSettings {
    /// The settings that change nothing (no tonemapper, neutral tone, no table).
    pub fn neutral() -> GradeSettings {
        GradeSettings {
            tone: SceneTone::NEUTRAL,
            tonemapper: Tonemapper::Off,
            range: 1.0,
            toe: 1.0,
            scale: 1.0,
            lut_path: None,
            lut: None,
        }
    }

    /// The pass's uniform: shadows + desaturation; highlights + tonemapper code; midtones + scale; colorize + toe;
    /// range, table on, table size, 0; 0.
    pub fn bytes(&self) -> Vec<u8> {
        let t = &self.tone;
        let lut = self.lut.as_ref();
        let v: [f32; 24] = [
            t.shadows[0], t.shadows[1], t.shadows[2], t.desaturation,
            t.highlights[0], t.highlights[1], t.highlights[2], self.tonemapper.code(),
            t.midtones[0], t.midtones[1], t.midtones[2], self.scale,
            t.colorize[0], t.colorize[1], t.colorize[2], self.toe,
            self.range, f32::from(u8::from(lut.is_some())), lut.map_or(0.0, |l| l.size as f32), 0.0,
            0.0, 0.0, 0.0, 0.0,
        ];
        v.iter().flat_map(|f| f.to_le_bytes()).collect()
    }

    /// The grade of linear colour `c`, the CPU twin of the shader (for tests and the census).
    pub fn apply(&self, c: [f32; 3]) -> [f32; 3] {
        let g = tonemap(self.tonemapper, c.map(|v| v * self.scale), self.range, self.toe);
        let t = &self.tone;
        let mut k = [0f32; 3];
        for i in 0..3 {
            let d = if t.highlights[i].abs() > 1.0e-6 { t.highlights[i] } else { 1.0e-6 };
            k[i] = ((g[i] - t.shadows[i]) / d).max(0.0).powf(t.midtones[i]);
        }
        let lum = k[0] * LUMINANCE[0] + k[1] * LUMINANCE[1] + k[2] * LUMINANCE[2];
        let mut out = [0f32; 3];
        for i in 0..3 {
            out[i] = ((k[i] + (lum - k[i]) * t.desaturation) * t.colorize[i]).clamp(0.0, 1.0);
        }
        if let Some(l) = &self.lut {
            out = l.sample(out);
        }
        out.map(crate::colour::srgb_to_linear)
    }

    /// One line for a run's log.
    pub fn summary(&self) -> String {
        format!(
            "tonemapper {:?} (range {}, toe {}, scale {}), {}, lookup table {}",
            self.tonemapper,
            self.range,
            self.toe,
            self.scale,
            self.tone,
            match (&self.lut_path, &self.lut) {
                (None, _) => String::from("none"),
                (Some(p), Some(l)) => format!("{p} ({} cube)", l.size),
                (Some(p), None) => format!("{p} (not decoded: drawn without it)"),
            }
        )
    }
}

/// UDK's filmic curve (module documentation): gamma colour from linear `x`.
pub fn filmic(x: f32) -> f32 {
    let x = x.max(0.0);
    x / (x + FILMIC_A) * FILMIC_B
}

/// The tonemapper on linear `x` (already scaled), giving gamma colour in 0..1 (module documentation).
pub fn tonemap(kind: Tonemapper, x: [f32; 3], range: f32, toe: f32) -> [f32; 3] {
    let linear = |v: f32| crate::colour::linear_to_srgb(v.clamp(0.0, 1.0));
    match kind {
        Tonemapper::Off => x.map(linear),
        Tonemapper::Filmic => x.map(|v| filmic(v).clamp(0.0, 1.0)),
        Tonemapper::Customizable => {
            let white = filmic(range.max(1.0e-3)).max(1.0e-6);
            x.map(|v| {
                let s = (filmic(v) / white).clamp(0.0, 1.0);
                let w = (toe + (1.0 - toe) * s).clamp(0.0, 1.0);
                (linear(v) + (s - linear(v)) * w).clamp(0.0, 1.0)
            })
        }
    }
}

const SHADER: &str = r#"
struct Params {
    // Scene_Shadows, Scene_Desaturation
    shadows: vec4<f32>,
    // Scene_HighLights, tonemapper (0 off, 1 filmic, 2 customizable)
    highlights: vec4<f32>,
    // Scene_MidTones, tonemapper scale
    midtones: vec4<f32>,
    // Scene_Colorize, toe factor
    colorize: vec4<f32>,
    // range, table on, table size, 0
    extra: vec4<f32>,
    pad: vec4<f32>,
};

@group(0) @binding(0) var scene_tex: texture_2d<f32>;
@group(0) @binding(1) var<uniform> p: Params;
@group(0) @binding(2) var lut_tex: texture_2d<f32>;

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    return vec4<f32>(x * 2.0 - 1.0, y * 2.0 - 1.0, 0.0, 1.0);
}

fn filmic(x: vec3<f32>) -> vec3<f32> {
    let v = max(x, vec3<f32>(0.0));
    return v / (v + vec3<f32>(0.187)) * 1.035;
}

fn tonemap(x: vec3<f32>) -> vec3<f32> {
    let lin = colour_linear_to_srgb(clamp(x, vec3<f32>(0.0), vec3<f32>(1.0)));
    let kind = p.highlights.w;
    if (kind < 0.5) {
        return lin;
    }
    if (kind < 1.5) {
        return clamp(filmic(x), vec3<f32>(0.0), vec3<f32>(1.0));
    }
    let white = max(filmic(vec3<f32>(max(p.extra.x, 1.0e-3))).x, 1.0e-6);
    let s = clamp(filmic(x) / white, vec3<f32>(0.0), vec3<f32>(1.0));
    let w = clamp(vec3<f32>(p.colorize.w) + (1.0 - p.colorize.w) * s, vec3<f32>(0.0), vec3<f32>(1.0));
    return clamp(mix(lin, s, w), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn lut_entry(x: u32, y: u32, z: u32, n: u32) -> vec3<f32> {
    return textureLoad(lut_tex, vec2<i32>(i32(z * n + x), i32(y)), 0).rgb;
}

fn lut_at(c: vec3<f32>) -> vec3<f32> {
    let n = u32(p.extra.z);
    let q = clamp(c, vec3<f32>(0.0), vec3<f32>(1.0)) * f32(n - 1u);
    let lo = vec3<u32>(floor(q));
    let hi = min(lo + vec3<u32>(1u), vec3<u32>(n - 1u));
    let t = q - floor(q);
    var out = vec3<f32>(0.0);
    for (var k = 0u; k < 8u; k = k + 1u) {
        let pick = vec3<bool>((k & 1u) != 0u, (k & 2u) != 0u, (k & 4u) != 0u);
        let at = select(lo, hi, pick);
        let wv = select(vec3<f32>(1.0) - t, t, pick);
        out = out + lut_entry(at.x, at.y, at.z, n) * (wv.x * wv.y * wv.z);
    }
    return out;
}

@fragment
fn fs_main(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    // The chain's HDR image: linear colour, values above 1 kept (crate::post::chain::SCENE_FORMAT).
    let texel = textureLoad(scene_tex, vec2<i32>(pos.xy), 0);
    let g = tonemap(max(texel.rgb, vec3<f32>(0.0)) * p.midtones.w);
    let k = pow(max((g - p.shadows.xyz) / select(p.highlights.xyz, vec3<f32>(1.0e-6), abs(p.highlights.xyz) <= vec3<f32>(1.0e-6)), vec3<f32>(0.0)), p.midtones.xyz);
    let lum = dot(k, vec3<f32>(0.3, 0.59, 0.11));
    var c = clamp(mix(k, vec3<f32>(lum), p.shadows.w) * p.colorize.xyz, vec3<f32>(0.0), vec3<f32>(1.0));
    if (p.extra.y > 0.5) {
        c = lut_at(c);
    }
    // Back to linear for the next pass; the chain's output pass encodes for the target (lane V0-COLOUR).
    return vec4<f32>(colour_srgb_to_linear(c), texel.a);
}
"#;

/// The GPU side: the pass's pipeline and uniform, and the decoded tables uploaded.
pub struct GradePass {
    inputs: GradeInputs,
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    params: wgpu::Buffer,
    /// The decoded tables by path, and the 1x1 stand-in bound when none applies.
    luts: Vec<(String, wgpu::TextureView)>,
    blank: wgpu::TextureView,
}

impl GradePass {
    /// The pass for the chain's HDR image ([`SCENE_FORMAT`]), its tables uploaded.
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, inputs: GradeInputs) -> GradePass {
        let source = format!("{}\n{SHADER}", crate::colour::shader_prelude(SCENE_FORMAT));
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("grade shader"),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });
        let texture_entry = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: false },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("grade"),
            entries: &[
                texture_entry(0),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                texture_entry(2),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("grade"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("grade"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: SCENE_FORMAT,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("grade params"),
            size: PARAMS_BYTES,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let upload = |w: u32, h: u32, rgba: &[u8]| {
            crate::render::upload_rgba(device, queue, &[(w, h, rgba)], false).create_view(&Default::default())
        };
        let blank = upload(1, 1, &[0, 0, 0, 255]);
        let luts = inputs
            .luts
            .iter()
            .filter_map(|(p, r)| r.as_ref().ok().map(|l| (p.clone(), upload(l.size * l.size, l.size, &l.rgba))))
            .collect();
        GradePass { inputs, pipeline, layout, params, luts, blank }
    }
}

impl PostPass for GradePass {
    fn encode(
        &mut self,
        frame: &PostFrame<'_>,
        encoder: &mut wgpu::CommandEncoder,
        input: &wgpu::TextureView,
        output: &wgpu::TextureView,
    ) {
        // Settings that do not read draw neutral (no tone curve: the image only clamped to display range).
        let s = self.inputs.settings(&frame.settings.settings).unwrap_or_else(|_| GradeSettings::neutral());
        frame.queue.write_buffer(&self.params, 0, &s.bytes());
        let lut = s
            .lut
            .as_ref()
            .and(s.lut_path.as_ref())
            .and_then(|p| self.luts.iter().find(|(q, _)| q == p))
            .map_or(&self.blank, |(_, v)| v);
        let group = frame.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("grade"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(input) },
                wgpu::BindGroupEntry { binding: 1, resource: self.params.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(lut) },
            ],
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("grade"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: output,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.draw(0..3, 0..1);
    }
}

#[cfg(test)]
mod tests;
