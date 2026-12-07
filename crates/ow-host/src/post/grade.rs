//! Owner: lane V5-GRADE (BL2_MMO fork, visual parity plan). Colour grading: the scene-colour fields of the game's
//! post-process chain's Uber entry and of the levels' post-process settings, read from the packages, and the host's
//! full-screen pass that applies them after the scene (and its ink and translucency) and before the output encode.
//!
//! AI-assisted (Claude Code). Written from the packages as the repo's readers decode them, from the public UDK
//! documentation (`docs.unrealengine.com/udk/Three/PostProcessEffectReference.html`, `ColorGrading.html`,
//! `PostProcessTechnicalGuide.html`) and from the wgpu 30 API; not from any listing, shader dump or engine source.
//! Decision: `docs/decisions/2026-12/2026-12-06-*-colour-grading-*`.
//!
//! **What the packages say** (read with `ow-package --exports` / `--properties` on the installed game, 2026-12-06,
//! every object consuming its bytes exactly):
//! - [`CHAIN`]'s last entry is an `Engine.UberPostProcessEffect`. It serializes `bUseWorldSettings` True, the
//!   Customizable tonemapper (`TonemapperRange` 14, `TonemapperToeFactor` 0, `TonemapperScale` 1.1), scene shadows
//!   (0, 0, 0) and desaturation 0, and a vignette; the rest comes from `Default__UberPostProcessEffect` (highlights
//!   0.8, midtones 1.3, desaturation 0.4 there are overridden or unused, see below). [`UberGrade::read`] reads every
//!   property the effect's class chain declares, class defaults applied, for the census.
//! - `bUseWorldSettings` True: UDK documents that such an effect takes its settings from the post-process volume the
//!   viewer is in, else from the world's `WorldInfo.DefaultPostProcessSettings`. So the scene tone (shadows,
//!   highlights, midtones, desaturation, colorize) and the tonemapper scale come from the level settings; the
//!   tonemapper's type, range and toe factor, which `PostProcessSettings` does not declare, from the effect.
//! - `Engine.PostProcessSettings` (BL2's) declares `bEnableSceneEffect`, `Scene_Shadows`, `Scene_HighLights`,
//!   `Scene_MidTones`, `Scene_Desaturation`, `Scene_Colorize`, `Scene_TonemapperScale`, `Scene_ImageGrainScale`,
//!   `Scene_InterpolationDuration`, `ColorGrading_LookupTable`, `ColorGradingLUT`, each with a `bOverride_` flag.
//!   `Default__PostProcessVolume` sets the overrides of the enable flag, shadows, highlights, midtones and
//!   desaturation True and those of colorize, tonemapper scale and the lookup table False.
//!
//! **How the settings at a viewpoint are resolved** ([`SceneGrade::settings_at`]; UE3's public description, the
//! details **UNVERIFIED for BL2**): the persistent level's `WorldInfo` settings are the base (a streamed level's
//! `WorldInfo` is not the world's); of the enabled `PostProcessVolume`s whose brush holds the point, the one with the
//! highest `Priority` replaces each field whose `bOverride_` flag it sets. Volume blending over
//! `Scene_InterpolationDuration` is not modelled (a capture is a still); the target values are drawn at once.
//!
//! **What the pass does** (host reading of the public formulas, **UNVERIFIED for BL2**: the game's uber shader is
//! native and was not read; no bl-sdk live read and no REA decode were available to this lane):
//! 1. The scene is drawn into the pass's own target (the renderer's format), read back as linear colour.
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
//!    No test map sets one (Frost's volumes override the table to none).
//! 5. Back to linear and through the renderer's output transform (`crate::colour`).
//!
//! **Exposure.** The host has no HDR target: the scene shader writes its lit sum times the host's exposure (the
//! normalisation of the sun and sky peak to 1, `crate::render::Lighting::from_scene`) into an 8-bit target, clamped.
//! The tonemapper here therefore runs on that normalised, clamped colour, not on the game's HDR scene colour, and
//! `TonemapperScale` multiplies the normalised value. The game's tonemapper takes HDR values in the lights' own units,
//! the units the fog's inscattered colour is in: lane V3-FOG drew fog without the exposure because with it Sanctuary's
//! haze was too dark. In the game's terms the fog's choice is the consistent one and the host exposure is the odd one
//! out; this pass grades both alike and does not reconcile them. Doing so needs an HDR scene target with no host
//! exposure, the scene colour times `TonemapperScale` fed to the curve (lane V5-CHAIN's framework is the place).
//!
//! Status: the host drew this; it is not claimed to look like the game until a real-game reference capture
//! (lane V0) is compared.

use ow_core::ObjectPath;
use ow_defs::DefStore;
use ow_object::heap::{ObjectSpace, Origin};
use ow_object::ids::ObjRef;
use ow_object::layout::PropKind;
use ow_object::prefix::PropertyPrefix;
use ow_object::value::Value;
use ow_assets::movement::Brush;

use crate::scene::{Scene, read, read_bool, read_float, read_objects, struct_field};

/// The post-process chain the Uber entry is read from (lane V5-OUTLINE's).
pub const CHAIN: &str = crate::post::outline::CHAIN;
/// The Uber effect class.
pub const UBER_CLASS: &str = "Engine.UberPostProcessEffect";
/// The base post-process effect class (the top of the chain of classes whose properties the census lists).
const EFFECT_BASE_CLASS: &str = "Engine.PostProcessEffect";
/// The post-process volume class.
pub const VOLUME_CLASS: &str = "PostProcessVolume";
/// UDK's documented filmic tonemapper: `x / (x + FILMIC_A) * FILMIC_B`.
pub const FILMIC_A: f32 = 0.187;
pub const FILMIC_B: f32 = 1.035;
/// Host choice: the luminance weights of the desaturation. UNVERIFIED.
pub const LUMINANCE: [f32; 3] = [0.3, 0.59, 0.11];
/// Bytes of the pass's uniform: six `vec4`s.
const PARAMS_BYTES: u64 = 96;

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

/// The scene-colour fields of one `PostProcessSettings` value, with their override flags.
#[derive(Debug, Clone, PartialEq)]
pub struct PpSettings {
    pub enable_scene_effect: bool,
    pub tone: SceneTone,
    pub tonemapper_scale: f32,
    /// `ColorGrading_LookupTable`'s object path, `None` for no table.
    pub lut: Option<String>,
    /// `bOverride_` of: enable, shadows, highlights, midtones, desaturation, colorize, tonemapper scale, table.
    pub overrides: [bool; 8],
}

/// The fields of [`PpSettings`], in `overrides` order, as the packages name them.
pub const SETTINGS_FIELDS: [&str; 8] = [
    "EnableSceneEffect",
    "Scene_Shadows",
    "Scene_HighLights",
    "Scene_MidTones",
    "Scene_Desaturation",
    "Scene_Colorize",
    "Scene_TonemapperScale",
    "Scene_ColorGradingLUT",
];

impl Default for PpSettings {
    /// The engine's defaults, as `Default__WorldInfo` sets them; no override.
    fn default() -> PpSettings {
        PpSettings {
            enable_scene_effect: true,
            tone: SceneTone::NEUTRAL,
            tonemapper_scale: 1.0,
            lut: None,
            overrides: [false; 8],
        }
    }
}

impl PpSettings {
    /// `self` with each field `over` sets an override for replaced by `over`'s.
    pub fn overridden_by(&self, over: &PpSettings) -> PpSettings {
        let o = over.overrides;
        let mut s = self.clone();
        if o[0] {
            s.enable_scene_effect = over.enable_scene_effect;
        }
        if o[1] {
            s.tone.shadows = over.tone.shadows;
        }
        if o[2] {
            s.tone.highlights = over.tone.highlights;
        }
        if o[3] {
            s.tone.midtones = over.tone.midtones;
        }
        if o[4] {
            s.tone.desaturation = over.tone.desaturation;
        }
        if o[5] {
            s.tone.colorize = over.tone.colorize;
        }
        if o[6] {
            s.tonemapper_scale = over.tonemapper_scale;
        }
        if o[7] {
            s.lut = over.lut.clone();
        }
        s
    }

    /// Reads the fields from struct value `v` (a `PostProcessSettings`).
    fn read(defs: &DefStore, space: &ObjectSpace, v: &Value) -> Result<PpSettings, String> {
        let field = |n: &str| struct_field(space, v, n).ok_or_else(|| format!("no field {n}"));
        let float = |n: &str| match field(n)? {
            Value::Float(f) => Ok(*f),
            other => Err(format!("{n} is a {}", other.kind_name())),
        };
        let boolean = |n: &str| match field(n)? {
            Value::Bool(b) => Ok(*b),
            other => Err(format!("{n} is a {}", other.kind_name())),
        };
        let vector = |n: &str| -> Result<[f32; 3], String> {
            let s = field(n)?;
            let mut out = [0f32; 3];
            for (slot, axis) in out.iter_mut().zip(["X", "Y", "Z"]) {
                *slot = match struct_field(space, s, axis) {
                    Some(Value::Float(f)) => *f,
                    _ => return Err(format!("{n}.{axis} is not a float")),
                };
            }
            Ok(out)
        };
        let lut = match field("ColorGrading_LookupTable")? {
            Value::Object(Some(r)) => Some(object_path(defs, space, *r)),
            Value::Object(None) => None,
            other => return Err(format!("ColorGrading_LookupTable is a {}", other.kind_name())),
        };
        let mut overrides = [false; 8];
        for (slot, name) in overrides.iter_mut().zip(SETTINGS_FIELDS) {
            *slot = boolean(&format!("bOverride_{name}"))?;
        }
        Ok(PpSettings {
            enable_scene_effect: boolean("bEnableSceneEffect")?,
            tone: SceneTone {
                shadows: vector("Scene_Shadows")?,
                highlights: vector("Scene_HighLights")?,
                midtones: vector("Scene_MidTones")?,
                desaturation: float("Scene_Desaturation")?,
                colorize: vector("Scene_Colorize")?,
            },
            tonemapper_scale: float("Scene_TonemapperScale")?,
            lut,
            overrides,
        })
    }

    fn summary(&self) -> String {
        let on: Vec<&str> = SETTINGS_FIELDS
            .iter()
            .zip(self.overrides)
            .filter(|(_, o)| *o)
            .map(|(n, _)| *n)
            .collect();
        format!(
            "scene effect {}, {}, tonemapper scale {}, lookup table {}; overrides: {}",
            self.enable_scene_effect,
            self.tone,
            self.tonemapper_scale,
            self.lut.as_deref().unwrap_or("None"),
            if on.is_empty() { String::from("none") } else { on.join(" ") }
        )
    }
}

/// The Uber entry of [`CHAIN`]: what the grade uses, and every value its class chain declares for the census.
#[derive(Debug, Clone, PartialEq)]
pub struct UberGrade {
    pub path: String,
    pub use_world_settings: bool,
    pub tone: SceneTone,
    pub tonemapper: Tonemapper,
    pub range: f32,
    pub toe: f32,
    pub scale: f32,
    /// Every property declared from [`EFFECT_BASE_CLASS`] down to the effect's class, with its value.
    pub values: Vec<(String, String)>,
}

impl UberGrade {
    /// The values the installed game's entry gave on 2026-12-06 (class defaults applied), used only when the
    /// packages were not read (the tests' renderers).
    pub const RECORDED: UberGrade = UberGrade {
        path: String::new(),
        use_world_settings: true,
        tone: SceneTone {
            shadows: [0.0; 3],
            highlights: [0.8; 3],
            midtones: [1.3; 3],
            desaturation: 0.0,
            colorize: [1.0; 3],
        },
        tonemapper: Tonemapper::Customizable,
        range: 14.0,
        toe: 0.0,
        scale: 1.1,
        values: Vec::new(),
    };

    /// The Uber entry of [`CHAIN`]'s `Effects`, through `defs`; `Ok(None)` when the chain holds none.
    pub fn read(defs: &mut DefStore, space: &mut ObjectSpace) -> Result<Option<UberGrade>, String> {
        let uber_class = defs.class_id(space, UBER_CLASS).map_err(|e| e.to_string())?;
        let base_class = defs.class_id(space, EFFECT_BASE_CLASS).map_err(|e| e.to_string())?;
        let path = ObjectPath::parse(CHAIN).map_err(|e| e.to_string())?;
        let chain = defs
            .find(space, &path)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| format!("{CHAIN} is not in the packages"))?;
        defs.ensure_loaded(space, chain).map_err(|e| e.to_string())?;
        for effect in read_objects(space, chain, "Effects")?.into_iter().flatten() {
            defs.ensure_loaded(space, effect).map_err(|e| e.to_string())?;
            let class = space.heap.get(effect).map_err(|e| e.to_string())?.class;
            if !space.classes.is_child_of(class, uber_class) {
                continue;
            }
            let f = |name| read_float(space, effect, name);
            let v = |name| crate::scene::read_vector(space, effect, name);
            let tonemapper = enum_name(space, effect, "TonemapperType")
                .ok_or("TonemapperType is not a declared enum byte")?;
            let mut values = Vec::new();
            let props = space.classes.props(class).map_err(|e| e.to_string())?;
            for (p, decl) in props {
                if !space.classes.is_child_of(p.declared_in, base_class) {
                    continue;
                }
                let name = space.names.text(decl.name).to_string();
                let shown = match read(space, effect, &name) {
                    Ok(Some(value)) => show(defs, space, &decl.kind, value, effect, &name),
                    Ok(None) => continue,
                    Err(e) => format!("not read ({e})"),
                };
                values.push((name, shown));
            }
            return Ok(Some(UberGrade {
                path: object_path(defs, space, effect),
                use_world_settings: read_bool(space, effect, "bUseWorldSettings")?,
                tone: SceneTone {
                    shadows: v("SceneShadows")?,
                    highlights: v("SceneHighLights")?,
                    midtones: v("SceneMidTones")?,
                    desaturation: f("SceneDesaturation")?,
                    colorize: v("SceneColorize")?,
                },
                tonemapper: Tonemapper::from_name(&tonemapper)
                    .ok_or_else(|| format!("TonemapperType {tonemapper} is not known"))?,
                range: f("TonemapperRange")?,
                toe: f("TonemapperToeFactor")?,
                scale: f("TonemapperScale")?,
                values,
            }));
        }
        Ok(None)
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

    /// From the Uber entry and the level settings at the viewpoint (module documentation).
    pub fn combine(uber: &UberGrade, world: &PpSettings) -> GradeSettings {
        let (tone, scale) = if uber.use_world_settings {
            let tone = if world.enable_scene_effect { world.tone } else { SceneTone::NEUTRAL };
            (tone, world.tonemapper_scale)
        } else {
            (uber.tone, uber.scale)
        };
        GradeSettings {
            tone,
            tonemapper: uber.tonemapper,
            range: uber.range,
            toe: uber.toe,
            scale,
            lut_path: if uber.use_world_settings { world.lut.clone() } else { None },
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

/// One placed post-process volume.
#[derive(Debug, Clone, PartialEq)]
pub struct GradeVolume {
    pub level: String,
    pub path: String,
    pub priority: f32,
    pub enabled: bool,
    pub settings: PpSettings,
    /// Its brush in world space, or why it was not read (a volume without one holds no point).
    pub brushes: Result<Vec<Brush>, String>,
}

impl GradeVolume {
    /// Whether world point `p` (uu) is inside the volume's brush.
    pub fn contains(&self, p: [f32; 3]) -> bool {
        let p = p.map(f64::from);
        self.brushes.as_ref().is_ok_and(|bs| {
            bs.iter().any(|b| b.planes.iter().all(|pl| pl.n[0] * p[0] + pl.n[1] * p[1] + pl.n[2] * p[2] <= pl.d + 1e-3))
        })
    }
}

/// The scene's grading inputs: the Uber entry, the world settings, every post-process volume.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SceneGrade {
    pub map: String,
    /// `None`: not read (the reason in `errors`), [`UberGrade::RECORDED`] is used.
    pub uber: Option<UberGrade>,
    /// The chain holds no Uber entry: no grade.
    pub no_uber: bool,
    /// The persistent level's `WorldInfo` settings (`None`: not read, the engine defaults are used).
    pub world: Option<PpSettings>,
    /// Every level's `WorldInfo`: `(level, path, whether it is the persistent one, its settings or why not read)`.
    pub world_infos: Vec<(String, String, bool, Result<PpSettings, String>)>,
    pub volumes: Vec<GradeVolume>,
    /// Tables by path: decoded, or why not.
    pub luts: Vec<(String, Result<Lut, String>)>,
    pub errors: Vec<String>,
}

impl SceneGrade {
    /// Reads the grading inputs of `scene` through `defs` and `space` (the store and space the scene was loaded with).
    pub fn read(defs: &mut DefStore, space: &mut ObjectSpace, scene: &Scene) -> SceneGrade {
        let mut g = SceneGrade { map: scene.map.clone(), ..SceneGrade::default() };
        match UberGrade::read(defs, space) {
            Ok(Some(u)) => g.uber = Some(u),
            Ok(None) => g.no_uber = true,
            Err(e) => g.errors.push(format!("{CHAIN} Uber entry: {e}")),
        }
        for (li, level) in scene.levels.iter().enumerate() {
            let package = level.package;
            let count = defs.packages().get(package).exports.len();
            for index in 1..=i32::try_from(count).unwrap_or(i32::MAX) {
                let (class, path) = {
                    let pkg = defs.packages().get(package);
                    let Ok(entry) = pkg.object(index) else { continue };
                    if entry.class == 0 {
                        continue;
                    }
                    (pkg.path_of(entry.class).unwrap_or_default(), pkg.path_of(index).unwrap_or_default())
                };
                let short = class.rsplit('.').next().unwrap_or(&class).to_string();
                let Some(rest) = path.strip_prefix("TheWorld.PersistentLevel.") else { continue };
                if rest.contains('.') {
                    continue;
                }
                let is_world_info = short.starts_with("WorldInfo") || short == "WillowWorldInfo";
                let is_volume = short.contains(VOLUME_CLASS);
                if !is_world_info && !is_volume {
                    continue;
                }
                let actor = match defs.load_export(space, package, index, PropertyPrefix::PlacedActor) {
                    Ok(o) => o,
                    Err(e) => {
                        g.errors.push(format!("{}:{path}: {e}", level.name));
                        continue;
                    }
                };
                if is_world_info {
                    let settings = read(space, actor, "DefaultPostProcessSettings")
                        .and_then(|v| v.ok_or_else(|| String::from("no DefaultPostProcessSettings")))
                        .and_then(|v| PpSettings::read(defs, space, v));
                    // The first level is the persistent one (`Scene::levels`).
                    let persistent = li == 0;
                    if persistent && let Ok(s) = &settings {
                        g.world = Some(s.clone());
                    }
                    g.world_infos.push((level.name.clone(), path, persistent, settings));
                } else {
                    let settings = read(space, actor, "Settings")
                        .and_then(|v| v.ok_or_else(|| String::from("no Settings")))
                        .and_then(|v| PpSettings::read(defs, space, v));
                    let settings = match settings {
                        Ok(s) => s,
                        Err(e) => {
                            g.errors.push(format!("{}:{path}: {e}", level.name));
                            continue;
                        }
                    };
                    g.volumes.push(GradeVolume {
                        level: level.name.clone(),
                        path,
                        priority: read_float(space, actor, "Priority").unwrap_or(0.0),
                        enabled: read_bool(space, actor, "bEnabled").unwrap_or(true),
                        settings,
                        brushes: volume_brushes(defs, space, package, index, actor),
                    });
                }
            }
        }
        g
    }

    /// Every table path the settings name.
    pub fn lut_paths(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let all = self.world.iter().chain(self.volumes.iter().map(|v| &v.settings));
        for p in all.filter_map(|s| s.lut.clone()) {
            if !out.contains(&p) {
                out.push(p);
            }
        }
        out
    }

    /// The level settings at world point `p`, and the volume that applied (its index in `volumes`).
    pub fn world_at(&self, p: [f32; 3]) -> (PpSettings, Option<usize>) {
        let base = self.world.clone().unwrap_or_default();
        let mut best: Option<usize> = None;
        for (i, v) in self.volumes.iter().enumerate() {
            if v.enabled && v.contains(p) && best.is_none_or(|b| v.priority > self.volumes[b].priority) {
                best = Some(i);
            }
        }
        match best {
            Some(i) => (base.overridden_by(&self.volumes[i].settings), Some(i)),
            None => (base, None),
        }
    }

    /// What the pass draws with at world point `p`: `None` for no grade (the chain has no Uber entry).
    pub fn settings_at(&self, p: [f32; 3]) -> Option<GradeSettings> {
        if self.no_uber {
            return None;
        }
        let recorded = UberGrade::RECORDED;
        let uber = self.uber.as_ref().unwrap_or(&recorded);
        let (world, _) = self.world_at(p);
        let mut s = GradeSettings::combine(uber, &world);
        if let Some(path) = &s.lut_path {
            s.lut = self.luts.iter().find(|(q, _)| q == path).and_then(|(_, r)| r.as_ref().ok()).cloned();
        }
        Some(s)
    }

    /// One line for viewpoint `name` at `p`: the volume that applied and the values drawn.
    pub fn view_line(&self, name: &str, p: [f32; 3]) -> String {
        let (_, volume) = self.world_at(p);
        let inside: Vec<String> = self
            .volumes
            .iter()
            .filter(|v| v.contains(p))
            .map(|v| format!("{}:{} (priority {})", v.level, short_path(&v.path), v.priority))
            .collect();
        let applied = volume.map_or(String::from("world settings only"), |i| {
            let v = &self.volumes[i];
            format!("{}:{} applied", v.level, short_path(&v.path))
        });
        let drawn = self.settings_at(p).map_or(String::from("no grade"), |s| s.summary());
        format!(
            "grade view {name} at [{:.0}, {:.0}, {:.0}]: inside {}; {applied}; drawn: {drawn}",
            p[0],
            p[1],
            p[2],
            if inside.is_empty() { String::from("no volume") } else { inside.join(", ") }
        )
    }

    /// The census, one line each: the Uber values, the world settings, the volumes, the tables, what is not drawn.
    pub fn census(&self) -> Vec<String> {
        let mut out = Vec::new();
        match (&self.uber, self.no_uber) {
            (Some(u), _) => {
                out.push(format!(
                    "grade uber {}: bUseWorldSettings {}, tonemapper {:?} range {} toe {} scale {}; own tone {}",
                    u.path, u.use_world_settings, u.tonemapper, u.range, u.toe, u.scale, u.tone
                ));
                let values: Vec<String> = u.values.iter().map(|(n, v)| format!("{n}={v}")).collect();
                out.push(format!("grade uber values ({}): {}", values.len(), values.join(" ")));
            }
            (None, true) => out.push(format!("grade uber: {CHAIN} has no Uber entry: no grade")),
            (None, false) => out.push(String::from("grade uber: not read, the recorded values are used")),
        }
        for (level, path, persistent, s) in &self.world_infos {
            match s {
                Ok(s) => out.push(format!(
                    "grade world {level}:{} ({}): {}",
                    short_path(path),
                    if *persistent { "persistent, used" } else { "streamed level, not used" },
                    s.summary()
                )),
                Err(e) => out.push(format!("grade world {level}:{}: not read: {e}", short_path(path))),
            }
        }
        let mut by_level: Vec<(String, usize)> = Vec::new();
        for v in &self.volumes {
            match by_level.iter_mut().find(|(l, _)| *l == v.level) {
                Some(row) => row.1 += 1,
                None => by_level.push((v.level.clone(), 1)),
            }
        }
        let levels: Vec<String> = by_level.iter().map(|(l, n)| format!("{l} {n}")).collect();
        out.push(format!(
            "grade volumes {}: {} post-process volumes ({})",
            self.map,
            self.volumes.len(),
            if levels.is_empty() { String::from("none") } else { levels.join(", ") }
        ));
        for v in &self.volumes {
            let brush = match &v.brushes {
                Ok(b) => {
                    let lo = b.iter().fold([f64::INFINITY; 3], |a, x| [0, 1, 2].map(|k| a[k].min(x.lo[k])));
                    let hi = b.iter().fold([f64::NEG_INFINITY; 3], |a, x| [0, 1, 2].map(|k| a[k].max(x.hi[k])));
                    format!(
                        "{} hulls, bounds [{:.0}, {:.0}, {:.0}]..[{:.0}, {:.0}, {:.0}]",
                        b.len(),
                        lo[0],
                        lo[1],
                        lo[2],
                        hi[0],
                        hi[1],
                        hi[2]
                    )
                }
                Err(e) => format!("brush not read ({e}): holds no point"),
            };
            out.push(format!(
                "grade volume {}:{} priority {} enabled {}; {brush}; {}",
                v.level,
                short_path(&v.path),
                v.priority,
                v.enabled,
                v.settings.summary()
            ));
        }
        if self.lut_paths().is_empty() {
            out.push(String::from("grade lookup tables: none named"));
        }
        for (p, r) in &self.luts {
            match r {
                Ok(l) => out.push(format!("grade lookup table {p}: decoded, {} cube", l.size)),
                Err(e) => out.push(format!("grade lookup table {p}: not decoded ({e}), drawn without it")),
            }
        }
        if let Some(u) = &self.uber {
            let vignette = u.values.iter().any(|(n, v)| n == "VignetteEnabled" && v == "true");
            out.push(format!(
                "grade not drawn by this lane: the Uber entry's bloom, depth of field, motion blur and image grain \
                 (other lanes), and its vignette (enabled {vignette}; no public formula, not ported)"
            ));
        }
        for e in &self.errors {
            out.push(format!("grade refused {e}"));
        }
        out
    }
}

/// The last part of an export path.
fn short_path(path: &str) -> &str {
    path.rsplit('.').next().unwrap_or(path)
}

/// The object path of package object `o` (its export's path in its package), or `?`.
fn object_path(defs: &DefStore, space: &ObjectSpace, o: ObjRef) -> String {
    let Ok(object) = space.heap.get(o) else { return String::from("?") };
    match object.origin {
        Origin::Export { package, index } | Origin::Resource { package, index } => {
            defs.packages().get(package).path_of(index).unwrap_or_else(|_| String::from("?"))
        }
        _ => String::from("?"),
    }
}

/// The value name of enum property `name` of `o`.
fn enum_name(space: &ObjectSpace, o: ObjRef, name: &str) -> Option<String> {
    let class = space.heap.get(o).ok()?.class;
    let p = space.prop(class, name)?;
    let Ok(Some(Value::Byte(n))) = read(space, o, name) else { return None };
    let Some(PropKind::Byte { enum_: Some(e) }) = space.classes.decl(p).map(|d| &d.kind) else {
        return None;
    };
    let value = space.classes.enum_layout(*e)?.values().get(usize::from(*n))?;
    Some(space.names.text(*value).to_string())
}

/// A value as the census shows it.
fn show(defs: &DefStore, space: &ObjectSpace, kind: &PropKind, v: &Value, o: ObjRef, name: &str) -> String {
    match v {
        Value::Float(f) => format!("{f}"),
        Value::Int(i) => format!("{i}"),
        Value::Bool(b) => format!("{b}"),
        Value::Byte(b) => enum_name(space, o, name).unwrap_or_else(|| format!("{b}")),
        Value::Name(n) => space.names.text(*n).to_string(),
        Value::Str(s) => format!("{s:?}"),
        Value::Object(r) => r.map_or(String::from("None"), |r| object_path(defs, space, r)),
        Value::Array(items) => format!("[{} items]", items.len()),
        Value::Struct(s) => {
            let PropKind::Struct(id) = kind else { return String::from("(struct)") };
            let Some(layout) = space.classes.struct_layout(*id) else { return String::from("(struct)") };
            let fields: Vec<String> = layout
                .fields()
                .filter_map(|(entry, d)| {
                    let f = s.fields.get(entry as usize)?;
                    let text = match f {
                        Value::Float(x) => format!("{x}"),
                        Value::Int(x) => format!("{x}"),
                        Value::Byte(x) => format!("{x}"),
                        Value::Bool(x) => format!("{x}"),
                        _ => return None,
                    };
                    Some(format!("{}:{text}", space.names.text(d.name)))
                })
                .collect();
            format!("({})", fields.join(","))
        }
        other => format!("({})", other.kind_name()),
    }
}

/// A volume's brush in world space: its brush component's aggregate hulls at its `Location`. A volume that tags a
/// rotation, a draw scale or a pre-pivot is refused (as the host's blocking volumes are: the brush transform's order
/// is not read).
fn volume_brushes(
    defs: &mut DefStore,
    space: &ObjectSpace,
    package: ow_package::PackageId,
    index: i32,
    actor: ObjRef,
) -> Result<Vec<Brush>, String> {
    use ow_package::props::{self, NoArrayTypes, PropValue};
    let tagged = {
        let pkg = defs.code_mut().1.get(package);
        props::read_tagged(pkg, index, PropertyPrefix::PlacedActor.bytes(), &NoArrayTypes).map_err(|e| e.to_string())?
    };
    for name in ["Rotation", "DrawScale", "DrawScale3D", "PrePivot"] {
        if tagged.entries.iter().any(|e| e.name == name) {
            return Err(format!("an unsupported volume transform field: {name}"));
        }
    }
    let location = crate::scene::read_vector(space, actor, "Location")?;
    let component = ["BrushComponent", "CollisionComponent"]
        .iter()
        .find_map(|n| match tagged.entries.iter().find(|e| e.name == *n).map(|e| &e.value) {
            Some(PropValue::Object(i)) if *i > 0 => Some(*i),
            _ => None,
        })
        .ok_or("no brush component")?;
    let body = {
        let pkg = defs.code_mut().1.get(package);
        ow_assets::collision::read_brush_aggregate(pkg, component).map_err(|e| e.to_string())?
    };
    if body.hulls.is_empty() {
        return Err(String::from("an aggregate with no convex hull"));
    }
    body.hulls
        .iter()
        .map(|h| {
            let points: Vec<[f64; 3]> = h
                .vertices
                .iter()
                .map(|v| [0, 1, 2].map(|k| v[k] + f64::from(location[k])))
                .collect();
            Brush::from_hull(&points, &h.triangles, u32::MAX).map_err(|e| e.to_string())
        })
        .collect()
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
    let texel = textureLoad(scene_tex, vec2<i32>(pos.xy), 0);
    // The scene target holds encoded values on a plain format (the scene shader encoded them), linear on an sRGB one
    // (the hardware decodes on load).
    var linear = texel.rgb;
    if (COLOUR_ENCODE_OUTPUT) {
        linear = colour_srgb_to_linear(texel.rgb);
    }
    let g = tonemap(linear * p.midtones.w);
    let k = pow(max((g - p.shadows.xyz) / select(p.highlights.xyz, vec3<f32>(1.0e-6), abs(p.highlights.xyz) <= vec3<f32>(1.0e-6)), vec3<f32>(0.0)), p.midtones.xyz);
    let lum = dot(k, vec3<f32>(0.3, 0.59, 0.11));
    var c = clamp(mix(k, vec3<f32>(lum), p.shadows.w) * p.colorize.xyz, vec3<f32>(0.0), vec3<f32>(1.0));
    if (p.extra.y > 0.5) {
        c = lut_at(c);
    }
    return colour_output(vec4<f32>(colour_srgb_to_linear(c), texel.a));
}
"#;

/// The GPU side: the pass's pipeline, its uniform, its scene target and the table.
pub struct GradePass {
    format: wgpu::TextureFormat,
    /// `None`: no grade (the scene draws straight into the caller's target).
    settings: Option<GradeSettings>,
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    params: wgpu::Buffer,
    lut: wgpu::TextureView,
    /// The scene target and the bind group, with the size they were made for.
    target: Option<(wgpu::TextureView, wgpu::BindGroup, (u32, u32))>,
}

impl GradePass {
    /// The pass for `format` targets; it draws nothing until [`GradePass::set`] gives it settings.
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> GradePass {
        let source = format!("{}\n{SHADER}", crate::colour::shader_prelude(format));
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
                    format,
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
        let lut = crate::render::upload_rgba(device, queue, &[(1, 1, &[0, 0, 0, 255][..])], false)
            .create_view(&Default::default());
        GradePass { format, settings: None, pipeline, layout, params, lut, target: None }
    }

    /// Sets what the pass draws with (`None`: no grade). A table is uploaded when it differs from the current one.
    pub fn set(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, settings: Option<&GradeSettings>) {
        let new_lut = settings.and_then(|s| s.lut.as_ref());
        let old_lut = self.settings.as_ref().and_then(|s| s.lut.as_ref());
        if new_lut != old_lut {
            let (w, h, rgba) = match new_lut {
                Some(l) => (l.size * l.size, l.size, l.rgba.as_slice()),
                None => (1, 1, &[0u8, 0, 0, 255][..]),
            };
            self.lut = crate::render::upload_rgba(device, queue, &[(w, h, rgba)], false).create_view(&Default::default());
            self.target = None;
        }
        if let Some(s) = settings {
            queue.write_buffer(&self.params, 0, &s.bytes());
        }
        self.settings = settings.cloned();
    }

    /// Whether the pass draws.
    pub fn active(&self) -> bool {
        self.settings.is_some()
    }

    /// The settings drawn with.
    pub fn settings(&self) -> Option<&GradeSettings> {
        self.settings.as_ref()
    }

    /// The target the scene draws into for a `size` frame (made on first use and on a size change); `None` when
    /// the pass is off, and the scene draws into the caller's target.
    pub fn scene_target(&mut self, device: &wgpu::Device, size: (u32, u32)) -> Option<wgpu::TextureView> {
        self.settings.as_ref()?;
        if let Some((view, _, s)) = &self.target
            && *s == size
        {
            return Some(view.clone());
        }
        let view = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("grade scene"),
                size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: self.format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&Default::default());
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("grade"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 1, resource: self.params.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&self.lut) },
            ],
        });
        self.target = Some((view.clone(), group, size));
        Some(view)
    }

    /// Draws the graded scene from [`GradePass::scene_target`] into `target`.
    pub fn encode(&self, encoder: &mut wgpu::CommandEncoder, target: &wgpu::TextureView) {
        let (Some(_), Some((_, group, _))) = (&self.settings, &self.target) else {
            return;
        };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("grade"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, group, &[]);
        pass.draw(0..3, 0..1);
    }
}

#[cfg(test)]
mod tests;
