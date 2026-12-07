//! Owner: lane V1-TRANSLUCENT (BL2_MMO fork, visual parity plan). Translucency: what the blended materials
//! (translucent, additive, modulate) show, how they are ordered, and the census of what is drawn and skipped.
//!
//! AI-assisted (Claude Code). Written from the wgpu 30 API and the project's own package readers, not from any
//! listing. Decision: `docs/decisions/2026-12/2026-12-06-*-v1-translucent-*`.
//!
//! **Blend modes** (`render.rs`'s passes, lane H8-MATERIALS, kept): `BLEND_Translucent` is alpha over (source alpha,
//! one minus source alpha), `BLEND_Additive` adds the colour (one, one), `BLEND_Modulate` multiplies what is behind
//! (destination colour, zero). These are UE3's public definitions, UNVERIFIED for BL2's renderer. Sanctuary's base
//! materials use only opaque, masked, translucent, additive and modulate ([`base_census`]); no `BLEND_AlphaComposite`
//! or other name occurs, so none is mapped. Blended instances draw after the opaque pass and after lane V5-OUTLINE's
//! ink, with the depth test and no depth write, one at a time, farthest first by the distance from the eye to the
//! centre of each instance's section bounds ([`section_centre`], [`world_point`]), re-sorted every frame.
//!
//! **What the packages show** ([`BlendedMaterial`], read from the base `Material`'s own tag stream): the
//! `DiffuseColor`, `EmissiveColor`, `Opacity` and `OpacityMask` inputs, each absent (unconnected, class default),
//! unconnected with a serialized constant, connected to a stripped expression (an explicit null, lane V1-EMISSIVE's
//! structural reading, UNVERIFIED), or connected to a surviving parameter expression.
//!
//! **What a blended material with no diffuse shows** ([`decide`]), in order:
//! 1. [`Source::ColourMask`]: a translucent material with a chain texture parameter named as a mask
//!    ([`MASK_PARAMETERS`]) and a colour: the `EmissiveColor` input's vector parameter when it is one, else a vector
//!    named in [`COLOUR_VECTORS`]. Drawn in that colour (times lane V1-PARAMS's tint), with the mask's R channel times
//!    the opacity scalar as alpha. On Sanctuary: the town's water sheets (`Mask` and `p_WaterColorB`). **Name-based,
//!    UNVERIFIED**: the graph is stripped; its cube-map reflection and depth-biased fade are not drawn.
//! 2. [`Source::CookedSole`]: the base's cooked texture list holds exactly one `Texture2D` that is not a stub: the only
//!    texture the stripped graph samples, drawn as the colour (and, translucent, its alpha as opacity). On Sanctuary a
//!    modulate decal. UNVERIFIED as the graph's use of it (channel, tint).
//! 3. Otherwise skipped, with the reason ([`Skip`]): an unlit material with no emissive and no diffuse input emits
//!    nothing; a material with no texture at all whose opacity runs through stripped expressions (the fog sheets:
//!    a drawn sheet would be a solid colour where the game fades it, their `DepthBias` scalars suggesting a
//!    depth-biased alpha that is not ported); a material with several cooked textures and nothing naming one.
//!
//! **Opacity scalar** ([`opacity_scalar`]): a translucent material whose `Opacity` input is connected (stripped or
//! through a switch) and whose chain has a scalar named `Opacity` multiplies its alpha by it. Name-based, UNVERIFIED.
//!
//! Status: UNVERIFIED as the game's look ("the host drew this").

use std::collections::BTreeMap;

use ow_core::{ObjectPath, OrderedMap};
use ow_defs::DefStore;
use ow_object::heap::{ObjectSpace, Origin};
use ow_object::prefix::PropertyPrefix;
use ow_package::package::Package;
use ow_package::props::{self, NoArrayTypes, PropEntry, PropValue};

use crate::draw::{DiffuseCandidate, MaterialSlot, diffuse_candidates};
use crate::material::{Blend, DiffuseSource, MaterialInfo, MaterialLibrary};
use crate::scene::{self, Scene, SceneMaterial};

/// What one of the base material's inputs holds.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum Input {
    /// The base was not reached or its tags did not read.
    #[default]
    Unread,
    /// The base serializes no tag for the input: unconnected, with the class default.
    Absent,
    /// A tag with no `Expression` field: unconnected; its constant (a scalar input's float, a colour input's RGB
    /// bytes over 255) when serialized.
    Unconnected(Option<[f32; 3]>),
    /// A tag whose `Expression` is an explicit null: connected to a stripped expression (lane V1-EMISSIVE's reading).
    Stripped,
    /// Connected to a surviving expression: its class (last part) and `ParameterName`.
    Connected { class: String, parameter: Option<String> },
}

impl Input {
    pub fn label(&self) -> String {
        match self {
            Input::Unread => "unread".into(),
            Input::Absent => "absent".into(),
            Input::Unconnected(None) => "unconnected".into(),
            Input::Unconnected(Some(c)) => format!("unconnected [{:.2}, {:.2}, {:.2}]", c[0], c[1], c[2]),
            Input::Stripped => "stripped".into(),
            Input::Connected { class, parameter } => {
                format!("{class}({})", parameter.as_deref().unwrap_or("-"))
            }
        }
    }
}

/// The inputs this lane reads from a blended base material's own tag stream.
pub const INPUTS: [&str; 4] = ["DiffuseColor", "EmissiveColor", "Opacity", "OpacityMask"];

/// What the packages say about one blended material.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct BlendedMaterial {
    /// [`INPUTS`] in order.
    pub inputs: [Input; 4],
    /// The base's own tag names (for the census).
    pub tags: Vec<String>,
    /// What the material shows when it has no diffuse ([`decide`]); `None` for one with a diffuse, a constant or
    /// the sky's inputs.
    pub source: Option<Source>,
    /// [`opacity_scalar`].
    pub opacity: Option<f32>,
}

/// Every blended scene material's [`BlendedMaterial`].
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TranslucentInputs {
    pub materials: OrderedMap<String, BlendedMaterial>,
}

fn own_tags(package: &Package, index: i32) -> Option<Vec<PropEntry>> {
    props::read_tagged(package, index, PropertyPrefix::Ordinary.bytes(), &NoArrayTypes).ok().map(|t| t.entries)
}

fn class_name(package: &Package, index: i32) -> String {
    match package.object(index).map(|e| e.class) {
        Ok(c) if c != 0 => package.path_of(c).unwrap_or_default().rsplit('.').next().unwrap_or("").to_string(),
        _ => String::new(),
    }
}

/// The input of a material input struct's fields (lane V1-EMISSIVE's `input_of`, for scalar and colour inputs).
pub fn input_of(fields: &[PropEntry], expression: &dyn Fn(i32) -> (String, Option<String>)) -> Input {
    match fields.iter().find(|f| f.name == "Expression").map(|f| &f.value) {
        Some(PropValue::Object(0)) => Input::Stripped,
        Some(PropValue::Object(r)) => {
            let (class, parameter) = expression(*r);
            Input::Connected { class, parameter }
        }
        Some(_) => Input::Unread,
        None => Input::Unconnected(fields.iter().find(|f| f.name == "Constant").and_then(|f| match &f.value {
            PropValue::Float(v) => Some([*v; 3]),
            PropValue::Struct { fields: c, .. } => {
                let ch = |n: &str| {
                    c.iter().find(|x| x.name == n).and_then(|x| match x.value {
                        PropValue::Byte(b) => Some(f32::from(b) / 255.0),
                        _ => None,
                    })
                };
                Some([ch("R")?, ch("G")?, ch("B")?])
            }
            _ => None,
        })),
    }
}

impl TranslucentInputs {
    /// Reads every blended material of `library` (the store and space the scene was loaded with).
    pub fn read(defs: &mut DefStore, space: &mut ObjectSpace, scene: &Scene, library: &MaterialLibrary) -> TranslucentInputs {
        let mut out = TranslucentInputs::default();
        let class_of = |t: &str| library.texture(scene, t).map(|t| t.class);
        for (path, info) in library.materials.iter() {
            if info.blend.writes_depth() {
                continue;
            }
            let mut m = read_base(defs, space, info);
            let vectors = library.emissive.materials.get(path).map(|e| e.vectors.clone()).unwrap_or_default();
            if let Some(material) = scene.materials.get(path) {
                m.source = decide(material, info, &m, &vectors, &class_of);
            }
            m.opacity = opacity_scalar(info, &m);
            out.materials.insert(path.clone(), m);
        }
        out
    }

    /// The source of material `path`, if it is blended with no diffuse.
    pub fn source(&self, path: &str) -> Option<&Source> {
        self.materials.get(path).and_then(|m| m.source.as_ref())
    }
}

fn read_base(defs: &mut DefStore, space: &mut ObjectSpace, info: &MaterialInfo) -> BlendedMaterial {
    let mut m = BlendedMaterial::default();
    let Some(base) = info.base.as_deref().and_then(|b| ObjectPath::parse(b).ok()) else { return m };
    let Ok(Some(o)) = defs.find(space, &base) else { return m };
    if defs.ensure_loaded(space, o).is_err() {
        return m;
    }
    let (package, index) = match space.heap.get(o).map(|h| h.origin) {
        Ok(Origin::Export { package, index }) => (package, index),
        _ => return m,
    };
    let pkg = defs.packages().get(package);
    let Some(tags) = own_tags(pkg, index) else { return m };
    m.tags = tags.iter().map(|e| e.name.clone()).collect();
    for (slot, name) in m.inputs.iter_mut().zip(INPUTS) {
        *slot = match tags.iter().find(|e| e.name == name) {
            None => Input::Absent,
            Some(PropEntry { value: PropValue::Struct { fields, .. }, .. }) => input_of(fields, &|r| {
                let parameter = (r > 0)
                    .then(|| own_tags(pkg, r))
                    .flatten()
                    .and_then(|t| t.into_iter().find(|e| e.name == "ParameterName"))
                    .and_then(|e| match e.value {
                        PropValue::Name(n) => scene::parameter_name(&n),
                        _ => None,
                    });
                (class_name(pkg, r), parameter)
            }),
            Some(_) => Input::Unread,
        };
    }
    m
}


/// Texture parameters read as a translucent material's opacity mask (folded names; UNVERIFIED readings of names).
pub const MASK_PARAMETERS: &[&str] = &["mask", "p_opacity", "opacitymask"];
/// Vector parameters read as a blended material's colour when its `EmissiveColor` input names none (folded names;
/// UNVERIFIED readings of names).
pub const COLOUR_VECTORS: &[&str] = &["color", "p_watercolorb", "p_watercolor"];

/// Why a blended material with no diffuse is not drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Skip {
    /// Unlit, with neither an emissive nor a diffuse input: it emits nothing.
    EmitsNothing,
    /// No texture at all, and the opacity runs through stripped expressions.
    NoTexture,
    /// Several cooked textures and no parameter naming which one it shows.
    SeveralTextures,
    /// A mask but no colour parameter, or a colour but no mask, and no sole cooked texture.
    Unpaired,
}

impl Skip {
    pub fn label(self) -> &'static str {
        match self {
            Skip::EmitsNothing => "unlit with no emissive or diffuse input (emits nothing)",
            Skip::NoTexture => "no texture, opacity through stripped expressions",
            Skip::SeveralTextures => "several cooked textures, none named",
            Skip::Unpaired => "no mask-and-colour pair and no sole cooked texture",
        }
    }
}

/// What a blended material with no diffuse shows (module documentation).
#[derive(Debug, Clone, PartialEq)]
pub enum Source {
    /// A colour, with a mask texture's R channel as opacity.
    ColourMask { colour: [f32; 3], mask: String },
    /// The cooked list's sole `Texture2D`, drawn as the colour.
    CookedSole(String),
    Skipped(Skip),
}

impl Source {
    pub fn label(&self) -> &'static str {
        match self {
            Source::ColourMask { .. } => "colour with a mask texture",
            Source::CookedSole(_) => "sole cooked texture",
            Source::Skipped(s) => s.label(),
        }
    }

    /// The texture drawn, if any.
    pub fn texture(&self) -> Option<&str> {
        match self {
            Source::ColourMask { mask, .. } => Some(mask),
            Source::CookedSole(t) => Some(t),
            Source::Skipped(_) => None,
        }
    }
}

fn stub(path: &str) -> bool {
    path.to_lowercase().contains("common_textures.stub.")
}

fn find_vector(vectors: &[(String, [f32; 4])], name: &str) -> Option<[f32; 3]> {
    let folded = name.to_lowercase();
    vectors.iter().find(|(n, _)| n.to_lowercase() == folded).map(|(_, c)| [c[0], c[1], c[2]])
}

/// What blended `material` shows (module documentation), or `None` when it has a diffuse, a constant or the sky's
/// inputs (it is drawn by them). `vectors` are the chain's vector parameters (lane V1-EMISSIVE's read).
pub fn decide(
    material: &SceneMaterial,
    info: &MaterialInfo,
    ev: &BlendedMaterial,
    vectors: &[(String, [f32; 4])],
    class_of: &dyn Fn(&str) -> Option<String>,
) -> Option<Source> {
    if info.blend.writes_depth()
        || info.sky.is_some()
        || !diffuse_candidates(material).is_empty()
        || info.diffuse.texture().is_some()
        || matches!(info.diffuse, DiffuseSource::Constant(_))
    {
        return None;
    }
    // Rule 1: a mask and a colour (translucent only).
    if info.blend == Blend::Translucent {
        let mask = material
            .textures
            .iter()
            .filter(|t| !stub(&t.path))
            .filter(|t| t.parameter.as_deref().is_some_and(|p| MASK_PARAMETERS.contains(&p.to_lowercase().as_str())))
            .min_by_key(|t| t.depth)
            .map(|t| t.path.clone());
        let colour = match &ev.inputs[1] {
            Input::Connected { class, parameter: Some(p) } if class == "MaterialExpressionVectorParameter" => {
                find_vector(vectors, p)
            }
            _ => COLOUR_VECTORS.iter().find_map(|n| find_vector(vectors, n)),
        };
        if let (Some(mask), Some(colour)) = (mask, colour) {
            return Some(Source::ColourMask { colour, mask });
        }
    }
    // Rule 2: the cooked list's sole Texture2D.
    let mut cooked: Vec<&str> = info
        .cooked_textures
        .iter()
        .map(String::as_str)
        .filter(|t| class_of(t).as_deref() == Some("Engine.Texture2D") && !stub(t))
        .collect();
    cooked.sort_unstable();
    cooked.dedup();
    if let [only] = cooked.as_slice() {
        return Some(Source::CookedSole((*only).to_string()));
    }
    let emits = !matches!(ev.inputs[1], Input::Absent | Input::Unconnected(None))
        && ev.inputs[1] != Input::Unconnected(Some([0.0; 3]));
    let has_diffuse_input = !matches!(ev.inputs[0], Input::Absent | Input::Unread);
    Some(Source::Skipped(if info.unlit() && !emits && !has_diffuse_input && ev.inputs[1] != Input::Unread {
        Skip::EmitsNothing
    } else if cooked.is_empty() && material.textures.iter().all(|t| stub(&t.path)) {
        Skip::NoTexture
    } else if cooked.len() > 1 {
        Skip::SeveralTextures
    } else {
        Skip::Unpaired
    }))
}

/// The chain's scalar named `Opacity`, for a translucent material whose `Opacity` input is connected (stripped, or
/// to a surviving expression); clamped to 0..1.
pub fn opacity_scalar(info: &MaterialInfo, ev: &BlendedMaterial) -> Option<f32> {
    if info.blend != Blend::Translucent || !matches!(ev.inputs[2], Input::Stripped | Input::Connected { .. }) {
        return None;
    }
    info.scalar("Opacity").map(|v| v.clamp(0.0, 1.0))
}

/// One slot's translucency, part of [`MaterialSlot`].
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SlotTranslucent {
    /// What a blended slot with no diffuse shows; `None` for any other slot.
    pub source: Option<Source>,
    /// The alpha multiplier ([`opacity_scalar`]); `None` draws 1.
    pub opacity: Option<f32>,
    /// Section instances the plan left out because the slot draws nothing (counted by `DrawPlan::build`).
    pub skipped_instances: usize,
    /// Lane V2-WATER hook: the slot's water rules, drawn by the water pass (`crate::water`).
    pub water: Option<crate::water::SlotWater>,
}

impl SlotTranslucent {
    /// The slot's translucency read from `library`.
    pub fn of(path: &str, library: Option<&MaterialLibrary>) -> SlotTranslucent {
        let m = library.and_then(|l| l.translucent.materials.get(path));
        SlotTranslucent {
            source: m.and_then(|m| m.source.clone()),
            opacity: m.and_then(|m| m.opacity),
            skipped_instances: 0,
            water: library.and_then(|l| l.water.get(path)).cloned(), // Lane V2-WATER hook
        }
    }

    /// Fills `slot`'s diffuse from the source (a slot with no diffuse only).
    pub fn apply(&self, slot: &mut MaterialSlot) {
        if !slot.diffuse.is_empty() || slot.constant.is_some() {
            return;
        }
        if let Some(t) = self.source.as_ref().and_then(Source::texture) {
            slot.diffuse.push(DiffuseCandidate { path: t.to_string(), priority: 0, stub: false });
        }
    }

    /// Whether the slot's opacity is a mask's R channel (so a texture with no alpha is fine).
    pub fn masked(&self) -> bool {
        matches!(self.source, Some(Source::ColourMask { .. }))
    }

    /// The shader's `translucent` vec4: (mode, opacity, opacity set, 0); mode 1 draws the uniform colour with the
    /// texture's R as alpha.
    pub fn uniform(&self) -> [f32; 4] {
        [
            f32::from(u8::from(self.masked())),
            self.opacity.unwrap_or(1.0),
            f32::from(u8::from(self.opacity.is_some())),
            0.0,
        ]
    }

    /// The colour a mask source draws in.
    pub fn colour(&self) -> Option<[f32; 3]> {
        match &self.source {
            Some(Source::ColourMask { colour, .. }) => Some(*colour),
            _ => None,
        }
    }
}

/// Bytes the lane adds to the material uniform: one vec4 after lane V1-EMISSIVE's.
pub const TRANSLUCENT_BYTES: usize = 16;
/// Where it starts: after the last field this branch has (lane V1-EMISSIVE's). Integration note: on a tree with lane
/// V1-SPEC's specular `vec4`s (144..176, `SPEC_OFFSET`), this goes after them, at 176, and the shader's `translucent`
/// field after `Material`'s specular fields. The term only changes `base` (colour and alpha) before lighting, so a
/// blended pass keeps the emissive and specular terms added after it.
// Merged after V1-SPEC: at 176, after the specular vec4s (the shader's field follows them too).
pub const TRANSLUCENT_OFFSET: usize =
    crate::material::specular::SPEC_OFFSET + crate::material::specular::SPEC_BYTES;

/// Writes the slot's vec4 (and a mask source's colour over the uniform's colour) into a material uniform's bytes.
pub fn set_uniform(params: &mut [u8], slot: &SlotTranslucent) {
    if let Some(bytes) = params.get_mut(TRANSLUCENT_OFFSET..TRANSLUCENT_OFFSET + TRANSLUCENT_BYTES) {
        for (chunk, v) in bytes.chunks_exact_mut(4).zip(slot.uniform()) {
            chunk.copy_from_slice(&v.to_le_bytes());
        }
    }
    if let (Some(c), Some(bytes)) = (slot.colour(), params.get_mut(0..12)) {
        for (chunk, v) in bytes.chunks_exact_mut(4).zip(c) {
            chunk.copy_from_slice(&v.to_le_bytes());
        }
    }
}

/// The shader's use of the vec4 (in `fs_main`, after the tint): a mask source's colour with the texture's R as
/// alpha, then the opacity scalar.
pub const SHADER: &str = r#"
fn translucent_base(base: vec4<f32>, texel: vec4<f32>, t: vec4<f32>) -> vec4<f32> {
    var out = base;
    if (t.x > 0.5) {
        out = vec4<f32>(material.color.rgb * material.tint.rgb, texel.r);
    }
    if (t.z > 0.5) {
        out.a = out.a * t.y;
    }
    return out;
}
"#;

/// The centre of the bounds of `mesh`'s vertices that `first_index..first_index + count` names (the sort point of a
/// blended section, in the mesh's space); the origin for an empty range.
pub fn section_centre(mesh: &crate::draw::MeshData, first_index: u32, count: u32) -> [f32; 3] {
    let mut lo = [f32::INFINITY; 3];
    let mut hi = [f32::NEG_INFINITY; 3];
    let start = first_index as usize;
    let end = start.saturating_add(count as usize).min(mesh.indices.len());
    for &i in mesh.indices.get(start..end).unwrap_or(&[]) {
        if let Some(v) = mesh.vertices.get(i as usize) {
            for k in 0..3 {
                lo[k] = lo[k].min(v.position[k]);
                hi[k] = hi[k].max(v.position[k]);
            }
        }
    }
    if lo[0] > hi[0] {
        return [0.0; 3];
    }
    [0, 1, 2].map(|k| (lo[k] + hi[k]) * 0.5)
}

/// `p` through a column-major world matrix.
pub fn world_point(world: &crate::frame::Mat4, p: [f32; 3]) -> [f32; 3] {
    let c = &world.cols;
    [0, 1, 2].map(|r| c[0][r] * p[0] + c[1][r] * p[1] + c[2][r] * p[2] + c[3][r])
}

/// Base materials by blend mode name, each counted once (the census's first line).
pub fn base_census(library: &MaterialLibrary) -> BTreeMap<String, usize> {
    let mut seen: BTreeMap<String, String> = BTreeMap::new();
    for info in library.materials.values() {
        if let Some(base) = &info.base {
            seen.entry(base.clone()).or_insert_with(|| info.blend_name.clone().unwrap_or_else(|| "(none)".into()));
        }
    }
    let mut out = BTreeMap::new();
    for mode in seen.values() {
        *out.entry(mode.clone()).or_default() += 1;
    }
    out
}

/// The census: base materials by mode, then the plan's blended slots (drawn, skipped, why) and one line per slot.
/// `instances` gives a slot's batched section instances; `upload_skipped` whether the renderer left it out.
pub fn census(
    library: &MaterialLibrary,
    slots: &[MaterialSlot],
    instances: &dyn Fn(usize) -> usize,
    upload_skipped: &dyn Fn(usize) -> Option<&'static str>,
) -> Vec<String> {
    let mut out = vec![format!("translucent base materials by mode: {:?}", base_census(library))];
    let mut drawn: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    let mut skipped: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    let mut by_mode: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    let mut details = Vec::new();
    for (i, s) in slots.iter().enumerate() {
        if s.blend.writes_depth() || s.sky.is_some() {
            continue;
        }
        let batched = instances(i);
        let mode = format!("{:?}", s.blend);
        let mut source = s.translucent.source.as_ref().map_or("diffuse", Source::label);
        if s.translucent.water.is_some() {
            source = "water pass"; // Lane V2-WATER hook
        }
        let (state, n, list) = match (&s.translucent.source, upload_skipped(i)) {
            (Some(Source::Skipped(_)), None) if s.translucent.water.is_some() => ("drawn", batched, &mut drawn),
            (Some(Source::Skipped(_)), _) => ("skipped", s.translucent.skipped_instances, &mut skipped),
            (_, Some(why)) => (why, batched, &mut skipped),
            _ => ("drawn", batched, &mut drawn),
        };
        let key = if state == "drawn" || state == "skipped" { source.to_string() } else { state.to_string() };
        let e = list.entry(key).or_default();
        e.0 += 1;
        e.1 += n;
        let m = by_mode.entry(mode.clone()).or_default();
        if state == "drawn" {
            m.0 += n;
        } else {
            m.1 += n;
        }
        details.push(format!(
            "translucent slot {}: {mode}, {}{}; {n} section instances {}",
            s.path,
            if state == "drawn" || state == "skipped" { source } else { state },
            s.translucent.opacity.map_or(String::new(), |o| format!(", opacity {o}")),
            if state == "drawn" { "drawn" } else { "not drawn" },
        ));
    }
    let fmt = |m: &BTreeMap<String, (usize, usize)>| {
        m.iter().map(|(k, (s, n))| format!("{k}: {s} slots, {n} instances")).collect::<Vec<_>>().join("; ")
    };
    out.push(format!(
        "translucent instances by mode (drawn, not drawn): {}",
        by_mode.iter().map(|(k, (d, n))| format!("{k} {d}/{n}")).collect::<Vec<_>>().join(", ")
    ));
    out.push(format!("translucent drawn: {}", fmt(&drawn)));
    out.push(format!("translucent skipped: {}", fmt(&skipped)));
    out.extend(details);
    out
}

/// One line per blended library material with its evidence (`OW_TRANSLUCENT_DETAILS=1`).
pub fn evidence(scene: &Scene, library: &MaterialLibrary) -> Vec<String> {
    let mut out = Vec::new();
    for (path, info) in library.materials.iter() {
        let Some(ev) = library.translucent.materials.get(path) else { continue };
        let inputs: Vec<String> = INPUTS.iter().zip(&ev.inputs).map(|(n, i)| format!("{n}={}", i.label())).collect();
        let textures: Vec<String> = scene
            .materials
            .get(path)
            .map(|m| m.textures.iter().map(|t| format!("{}:{}", t.parameter.as_deref().unwrap_or("-"), t.path)).collect())
            .unwrap_or_default();
        out.push(format!(
            "translucent evidence {path}: base {} {:?} {}; {}; textures [{}]; cooked [{}]; source {:?}",
            info.base.as_deref().unwrap_or("-"),
            info.blend,
            info.lighting_model.as_deref().unwrap_or("-"),
            inputs.join(", "),
            textures.join(", "),
            info.cooked_textures.join(", "),
            ev.source,
        ));
    }
    out
}

#[cfg(test)]
mod tests;
