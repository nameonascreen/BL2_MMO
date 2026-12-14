//! Owner: lane V1-CHARMAT (BL2_MMO fork, visual parity plan). Character materials: what the skin shader
//! (`crate::anim::gpu`) draws on a pawn's or the first-person arms' section beyond its diffuse: a normal map, the
//! character colour zones, and a per-pawn status-effect override; plus the census of the pawns' masters and
//! parameters.
//!
//! AI-assisted (Claude Code). Written from the packages as the repo's readers decode them, the records named below and
//! public UE3 behaviour (named, UNVERIFIED for BL2). No listing, decompiler output or third-party code was used; no
//! bl-sdk live read and no REA decode were available (neither is installed here). Decision:
//! `docs/decisions/2026-12/*-character-materials-*`. **Everything here is "the host drew this"**: no real-game
//! reference capture of these pawns has been compared.
//!
//! **What is read** (per section material, [`choose`]): its master (lane V1-MASTERS' chain base), its chain's vector
//! and scalar parameters (lane V1-PARAMS: base defaults, nearer levels replacing a name), its texture parameters, the
//! drawn permutation's texture list and lookups (V1-MASTERS), and the normal map by lane V1-NORMAL's slot rule with
//! V1-MASTERS' permutation gate. The census ([`census_lines`]) adds each pawn's body class colour-parameter names and
//! its placed balance.
//!
//! **Rules applied:**
//! 1. *Normal map* (any master): the slot's normal texture by V1-NORMAL's rule, gated as V1-MASTERS gates the static
//!    meshes', decoded through the layer's cache and uploaded linear; perturbed with V1-NORMAL's `perturb_normal`. The
//!    tangent basis is the skeletal vertex buffer's packed bytes 0-7 (`ow_assets::skeletal_lods`, fitted:
//!    TangentX, TangentZ, byte 7 the sign; UNVERIFIED), skinned with the normal: binormal `cross(N, TangentX) x sign`
//!    (V1-NORMAL's public UE3 convention, UNVERIFIED). [`tangents_of`] checks the fit against the host's bind normals
//!    (the share of vertices whose packed Z lies on the same side), and the census prints it.
//! 2. *Colour zones* ([`ZoneRule`]), for a chain whose permutation samples a `p_Masks` texture at half width (below)
//!    and which carries at least one zone vector (`p_[ABC]Color{Shadow,Midtone,Hilight}`). The model is the one the earlier records
//!    give: `docs/verification/PHASELOCK_STOCK_DATA.md` ("Master_Creature's colour model", read locally from
//!    Master_Creature's compiled shader in our own words) and `SANCTUARY_AMBIENT_NPCS.md` round 3 (Master_NPC, by
//!    analogy). `p_Masks` holds two half-width maps: the left half a light/dark map (R highlight, G shadow, B an
//!    emissive amount), the right half the zone mask (R, G, B for zones A, B, C). The highlight and shadow amounts
//!    are the light/dark R and G times `p_HighlightsIntensity` and `p_ShadowsIntensity`, clamped to 0..1 (the
//!    shader reading, for Master_Creature); a zone's colour is `mix(mix(Midtone, Hilight, highlight), Shadow,
//!    shadow)`; the colour starts at `p_ColorD` (white without it: a host choice, UNVERIFIED, the records only call
//!    it "the base multiplier") and is mixed toward zone A, B, C by the mask's R, G, B; the diffuse is multiplied by
//!    it, the vectors used as stored (the shader reading: no gamma step). The split is taken only where the
//!    permutation has two lookups of U scale 0.5 on the mask's list index ([`layout_from_lookups`]; on Sanctuary the
//!    lookups name the base default's entry); one such lookup reads the zones from the right half alone. A permutation
//!    with no half-width lookup of the mask (the gun's `Master_Gun`, whose lookup halves V instead) is not taken as the
//!    character layout: no zones (counted). [`MaskLayout::Whole`] stays in the shader for completeness. The light/dark B times `p_EmissiveScale` adds
//!    the zoned diffuse as glow only on `Master_Creature` (the reading names that term for that master alone).
//!    **UNVERIFIED** for every master: the mix is the earlier host's model; only the sampler and constant lists of
//!    one master were checked against it.
//! 3. *Specular*: lane V1-SPEC's slot specular, as before (counted here).
//! 4. *Status effects* ([`StatusLook`]): a per-mesh override in the skin globals, a diffuse tint (`rgb`, weight `w`)
//!    and an added glow. [`status_from_parameters`] maps a coordinated effect's material parameters to it where the
//!    names map cleanly; `crate::particles::combat` reads the parameters (lane V4-COMBATFX's chain).
//!
//! Every other parameter is counted as not honoured, with its name, in the census.

use std::collections::BTreeMap;

use ow_assets::texture::TextureAsset;

use crate::anim::pawns::look::TextureCache;
use crate::draw::MaterialSlot;
use crate::material::MaterialLibrary;
use crate::material::masters::{ChainMaster, Lookup, sampled};
use crate::scene::Scene;

/// The mask texture parameter of the zone rule.
pub const MASK_PARAM: &str = "p_masks";
/// The zones and tones of the zone vectors (`p_AColorShadow` and so on), in the uniform's order.
pub const ZONES: [&str; 3] = ["a", "b", "c"];
pub const TONES: [&str; 3] = ["shadow", "midtone", "hilight"];
/// The base colour, the light/dark scales and the emissive scale.
pub const COLOR_D: &str = "p_colord";
pub const HIGHLIGHTS: &str = "p_highlightsintensity";
pub const SHADOWS: &str = "p_shadowsintensity";
pub const EMISSIVE_SCALE: &str = "p_emissivescale";
/// The one master whose compiled shader the records read (the emissive term is applied for it alone).
pub const CREATURE_MASTER: &str = "Master_Creature";
/// Floats of the section uniform's character block: four `vec4`s, nine zone colours, then the decal's four `vec4`s
/// (BL2_MMO fork, decision 2026-12-14-06).
pub const CHAR_FLOATS: usize = 68;
/// BL2_MMO fork (decision 2026-12-14-06): the decal layer's texture, vectors and scalar (folded), and the one master
/// whose compiled shader was read for it.
pub const DECAL_PARAM: &str = "p_decal";
pub const DECAL_COLOR: &str = "p_decalcolor";
pub const DECAL_PLACE: &str = "p_decalscaleposition";
pub const DECAL_CHANNELS: &str = "p_decalchannelscale";
pub const DECAL_INTENSITY: &str = "p_decalintensity";
pub const PLAYER_MASTER: &str = "Master_Player";
/// Bytes of the status block at the end of the skin globals: tint and glow.
pub const STATUS_BYTES: usize = 32;

/// The zone vector's name for zone `z` and tone `t` (`p_acolorshadow`, folded).
pub fn zone_name(z: usize, t: usize) -> String {
    format!("p_{}color{}", ZONES[z], TONES[t])
}

/// The rule a section is drawn with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum CharRule {
    /// Diffuse (and the other lanes' terms) only.
    #[default]
    Generic,
    /// The colour zones (module documentation, rule 2).
    Zones,
}

/// The zone rule's values ([`decide_zones`]).
#[derive(Debug, Clone, PartialEq)]
pub struct ZoneRule {
    /// Zones A, B, C, each shadow, midtone, hilight, linear RGBA as stored.
    pub zones: [[f32; 4]; 9],
    pub colour_d: [f32; 4],
    /// `p_HighlightsIntensity` and `p_ShadowsIntensity` (1.0 where the chain has none).
    pub intensities: [f32; 2],
    /// The emissive scale drawn (0 unless [`CREATURE_MASTER`]).
    pub emissive: f32,
    /// How the mask is read.
    pub layout: MaskLayout,
    /// The zone vectors the chain names (of 9).
    pub named: usize,
}

/// BL2_MMO fork (decision 2026-12-14-06): the decal layer of `Master_Player`, in our words from its compiled pixel
/// shader (read locally from the install's shader cache; the listing stays under ignored `local/`). After the zone
/// colour (and the pattern layer, which is off unless `p_PatternIntensity` is set, and is not drawn here), the
/// decal texture is read at UV set 1 placed by `p_DecalScalePosition` (`(uv1 + P.zw) x P.xy + (1 - P.xy) / 2`: scaled
/// about the centre and shifted). Its weight is `saturate(|zone mask x p_DecalChannelScale|^2 x p_DecalIntensity)`
/// times the decal's alpha, and the colour is mixed toward `p_DecalColor x decal` by it. UNVERIFIED against the
/// running game.
#[derive(Debug, Clone, PartialEq)]
pub struct DecalRule {
    pub colour: [f32; 4],
    pub place: [f32; 4],
    pub channels: [f32; 4],
    pub intensity: f32,
}

/// The decal rule of a chain, from its vectors and scalars; `None` unless its intensity is above zero and it names
/// the decal's colour, placement and channel scale (the master's defaults count).
pub fn decide_decal(vector: &dyn Fn(&str) -> Option<[f32; 4]>, scalar: &dyn Fn(&str) -> Option<f32>) -> Option<DecalRule> {
    let intensity = scalar(DECAL_INTENSITY).filter(|i| *i > 0.0)?;
    Some(DecalRule { colour: vector(DECAL_COLOR)?, place: vector(DECAL_PLACE)?, channels: vector(DECAL_CHANNELS)?, intensity })
}

/// What one section draws beyond its diffuse.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CharSection {
    pub master: Option<String>,
    pub rule: CharRule,
    pub zones: Option<ZoneRule>,
    /// BL2_MMO fork (decision 2026-12-14-06): the decal layer (with zones only) and its texture's index.
    pub decal: Option<DecalRule>,
    pub decal_texture: Option<usize>,
    pub decal_note: String,
    /// The mask's and the normal map's indices into the layer's decoded textures.
    pub mask: Option<usize>,
    pub normal: Option<usize>,
    /// The normal map's form (`crate::material::normal::NormalForm::shader_value`).
    pub normal_form: f32,
    /// The chain's nearest `p_Masks` texture, by path (drawn or not).
    pub mask_path: Option<String>,
    /// Why no normal map or no zones (empty when drawn).
    pub normal_note: String,
    pub zone_note: String,
    /// Parameter names honoured and not honoured (folded).
    pub honoured: Vec<String>,
    pub ignored: Vec<String>,
}

impl CharSection {
    /// The section uniform's character block ([`CHAR_FLOATS`] floats): normal (form), zone (mode, highlight and
    /// shadow scales, emissive scale), mask (split), `p_ColorD`, then the nine zone colours.
    pub fn floats(&self) -> [f32; CHAR_FLOATS] {
        let mut out = [0.0f32; CHAR_FLOATS];
        out[0] = if self.normal.is_some() { self.normal_form } else { 0.0 };
        if let (CharRule::Zones, Some(z), Some(_)) = (self.rule, &self.zones, self.mask) {
            out[4] = 1.0;
            out[5] = z.intensities[0];
            out[6] = z.intensities[1];
            out[7] = z.emissive;
            out[8] = z.layout.shader_value();
            out[12..16].copy_from_slice(&z.colour_d);
            for (k, c) in z.zones.iter().enumerate() {
                out[16 + 4 * k..20 + 4 * k].copy_from_slice(c);
            }
            if let (Some(d), Some(_)) = (&self.decal, self.decal_texture) {
                out[52..56].copy_from_slice(&d.colour);
                out[56..60].copy_from_slice(&d.place);
                out[60..64].copy_from_slice(&d.channels);
                out[64] = d.intensity;
                out[65] = 1.0;
            }
        } else {
            out[12..16].copy_from_slice(&[1.0; 4]);
        }
        out
    }
}

/// The skin shader's look of `c`, with `views` the layer's uploaded textures (a texture that did not upload is dropped,
/// and its rule with it).
pub fn char_look<'a>(c: &CharSection, views: &'a [Option<wgpu::TextureView>]) -> crate::anim::gpu::CharLook<'a> {
    let view = |i: Option<usize>| i.and_then(|i| views.get(i)).and_then(Option::as_ref);
    let mut section = c.clone();
    if view(c.normal).is_none() {
        section.normal = None;
    }
    if view(c.mask).is_none() {
        section.mask = None;
    }
    if view(c.decal_texture).is_none() {
        section.decal_texture = None;
    }
    crate::anim::gpu::CharLook {
        floats: section.floats(),
        normal: view(c.normal),
        mask: view(c.mask),
        decal: view(section.decal_texture),
    }
}

/// A chain's vector parameter `name` (case folded).
fn vector(library: &MaterialLibrary, path: &str, name: &str) -> Option<[f32; 4]> {
    let c = library.params.materials.get(path)?;
    c.vectors.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| *v)
}

/// Whether the permutation's lookups say the texture at list index `index` is sampled as two half-width maps: at least
/// one lookup of it on coordinate 0 with U scale 0.5, and none with another U scale (structural; that the offsets are
/// 0 and 0.5 is not in the record, UNVERIFIED).
pub fn layout_from_lookups(lookups: &[Lookup], index: usize) -> Option<MaskLayout> {
    let of: Vec<&Lookup> = lookups.iter().filter(|l| l.texcoord == 0 && usize::try_from(l.texture).ok() == Some(index)).collect();
    if of.is_empty() {
        return None;
    }
    if !of.iter().all(|l| (l.u_scale - 0.5).abs() < 1e-4) {
        return Some(MaskLayout::Whole);
    }
    Some(if of.len() >= 2 { MaskLayout::Split } else { MaskLayout::Half })
}

/// How the zone rule reads the mask ([`layout_from_lookups`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum MaskLayout {
    /// One full-width lookup (or none recorded): the whole texture is the zone mask, no light/dark map.
    #[default]
    Whole,
    /// One half-width lookup: the zone mask from the right half (which half is not in the record: UNVERIFIED), no
    /// light/dark map.
    Half,
    /// Two half-width lookups: light/dark map on the left half, zone mask on the right (the records' layout).
    Split,
}

impl MaskLayout {
    /// The shader's value (`char_mask.x`).
    pub fn shader_value(self) -> f32 {
        match self {
            MaskLayout::Whole => 0.0,
            MaskLayout::Split => 1.0,
            MaskLayout::Half => 2.0,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            MaskLayout::Whole => "whole as zones",
            MaskLayout::Half => "right half as zones",
            MaskLayout::Split => "split light/dark | zones",
        }
    }
}

/// How the chain's drawn permutation samples its `p_Masks`: the first `p_Masks` texture of the chain (its base default
/// first, then nearer values) that sits in the permutation's list at an index with lookups gives the layout
/// ([`layout_from_lookups`]); [`MaskLayout::Whole`] with none. On Sanctuary the lookups name the base default's list entry (a stub), not the
/// instance's own texture appended at the list's end (the census shows both indices).
pub fn mask_layout(material: &crate::scene::SceneMaterial, chain: &ChainMaster) -> MaskLayout {
    let mut entries: Vec<&crate::scene::MaterialTexture> =
        material.textures.iter().filter(|t| t.parameter.as_deref().is_some_and(|n| n.eq_ignore_ascii_case(MASK_PARAM))).collect();
    entries.sort_by_key(|t| std::cmp::Reverse(t.depth));
    entries
        .iter()
        .find_map(|t| {
            chain.textures.iter().enumerate().filter(|(_, x)| **x == t.path).find_map(|(i, _)| layout_from_lookups(&chain.lookups, i))
        })
        .unwrap_or_default()
}

/// The zone rule of a chain (module documentation, rule 2), from its vectors (`vector`), scalars (`scalar`) and
/// master; `None` when the chain names no zone vector.
pub fn decide_zones(
    vector: &dyn Fn(&str) -> Option<[f32; 4]>,
    scalar: &dyn Fn(&str) -> Option<f32>,
    master: Option<&str>,
    layout: MaskLayout,
) -> Option<ZoneRule> {
    let mut zones = [[0.0f32; 4]; 9];
    let mut named = 0;
    for z in 0..3 {
        for t in 0..3 {
            if let Some(v) = vector(&zone_name(z, t)) {
                zones[3 * z + t] = v;
                named += 1;
            }
        }
    }
    if named == 0 {
        return None;
    }
    // A zone whose midtone is named and whose other tones are not keeps the midtone across (so an unnamed tone does
    // not turn black): a host choice.
    for z in 0..3 {
        let named_tone = |t: usize| vector(&zone_name(z, t)).is_some();
        let mid = zones[3 * z + 1];
        if named_tone(1) {
            for t in [0, 2] {
                if !named_tone(t) {
                    zones[3 * z + t] = mid;
                }
            }
        }
    }
    let creature = master.is_some_and(|m| m.rsplit('.').next() == Some(CREATURE_MASTER));
    Some(ZoneRule {
        zones,
        colour_d: vector(COLOR_D).unwrap_or([1.0; 4]),
        intensities: [scalar(HIGHLIGHTS).unwrap_or(1.0), scalar(SHADOWS).unwrap_or(1.0)],
        emissive: if creature && layout == MaskLayout::Split { scalar(EMISSIVE_SCALE).unwrap_or(0.0) } else { 0.0 },
        layout,
        named,
    })
}

/// BL2_MMO fork (decision 2026-12-14-06): the zone values of `c` taken from the chain of the scene material `from`
/// (its zone vectors, `p_ColorD` and light/dark scales), keeping `c`'s own mask, layout and textures. `Master_Player`'s
/// head and body read the same parameters, so a skin's head material colours a head that keeps its own textures;
/// that the game combines them so is UNVERIFIED (its native was not read). No change where `c` draws no zones or
/// `from` names no zone vector; `zone_note` says which.
pub fn recolour(c: &mut CharSection, from: &str, library: &MaterialLibrary) {
    let (CharRule::Zones, Some(own)) = (c.rule, c.zones.as_ref()) else {
        c.zone_note = format!("{}; colours from {from} not applied (no zones drawn)", c.zone_note);
        return;
    };
    let scalar = |n: &str| library.materials.get(from).and_then(|i| i.scalar(n));
    match decide_zones(&|n| vector(library, from, n), &scalar, c.master.as_deref(), own.layout) {
        Some(mut z) => {
            z.emissive = own.emissive;
            c.zones = Some(z);
            c.honoured.push(format!("colours from {}", crate::material::masters::short(from)));
        }
        None => c.zone_note = format!("colours from {from} not applied (it names no zone vector)"),
    }
}

/// The parameter names the zone rule honours (folded).
fn zone_names() -> Vec<String> {
    let mut v: Vec<String> = (0..9).map(|k| zone_name(k / 3, k % 3)).collect();
    v.extend([COLOR_D, HIGHLIGHTS, SHADOWS, MASK_PARAM].map(String::from));
    v
}

/// The nearest texture of parameter `param` in the chain.
fn nearest(material: &crate::scene::SceneMaterial, param: &str) -> Option<String> {
    let mut best: Option<(u32, &str)> = None;
    for t in &material.textures {
        if t.parameter.as_deref().is_some_and(|n| n.eq_ignore_ascii_case(param)) && best.is_none_or(|(d, _)| t.depth < d) {
            best = Some((t.depth, t.path.as_str()));
        }
    }
    best.map(|(_, p)| p.to_string())
}

/// The character look of the section whose material is at `path` (its slot `slot`), its textures fetched through
/// `cache` and `decode` (module documentation).
pub fn choose(
    path: &str,
    slot: &MaterialSlot,
    scene: &Scene,
    library: &MaterialLibrary,
    cache: &mut TextureCache,
    decode: &mut dyn FnMut(&str) -> Result<TextureAsset, String>,
) -> CharSection {
    let mut out = CharSection::default();
    let Some(material) = scene.materials.get(path) else {
        out.normal_note = "material not read".into();
        out.zone_note = "material not read".into();
        return out;
    };
    let chain: ChainMaster = library.masters.materials.get(path).cloned().unwrap_or_default();
    out.master = chain.base.clone();
    // Rule 1: the normal map, by V1-NORMAL's slot rule and V1-MASTERS' gate.
    let mut normals = crate::material::normal::PlanNormals::build(scene, Some(library), std::slice::from_ref(slot), &[]);
    crate::material::masters::gate_normals(scene, Some(library), std::slice::from_ref(slot), &mut normals);
    let candidates = normals.slots.first().map(|s| s.candidates.clone()).unwrap_or_default();
    if candidates.is_empty() {
        out.normal_note = "no normal candidate (or not sampled by the permutation)".into();
    } else {
        let mut failed: Vec<String> = Vec::new();
        while let Some(pick) = crate::draw::pick_from(&candidates, &|p| !failed.iter().any(|f| f == p)) {
            let p = pick.path.clone();
            if crate::draw::is_stub(&p) {
                failed.push(p);
                continue;
            }
            match cache.fetch(&p, decode) {
                Some(i) => match cache.decoded.get(i).and_then(crate::material::normal::form_of) {
                    Some(form) => {
                        out.normal = Some(i);
                        out.normal_form = crate::material::normal::NormalForm::shader_value(Some(form));
                        cache.force_linear.insert(i);
                        break;
                    }
                    None => failed.push(p),
                },
                None => failed.push(p),
            }
        }
        if out.normal.is_none() {
            out.normal_note = "no normal candidate decoded with a vector form (stubs skipped)".into();
        }
    }
    // Rule 2: the colour zones.
    let mask_path = nearest(material, MASK_PARAM);
    out.mask_path = mask_path.clone();
    let mask_sampled = sampled(&chain, material, MASK_PARAM);
    let scalar = |n: &str| library.materials.get(path).and_then(|i| i.scalar(n));
    let layout = mask_layout(material, &chain);
    let rule = decide_zones(&|n| vector(library, path, n), &scalar, out.master.as_deref(), layout);
    match (&mask_path, mask_sampled, &rule) {
        (None, _, _) => out.zone_note = "no p_Masks texture".into(),
        (Some(_), _, _) if layout == MaskLayout::Whole => {
            out.zone_note = "p_Masks not looked up at half width (not the character mask layout)".into()
        }
        (Some(_), Some(false), _) => out.zone_note = "p_Masks not sampled by the drawn permutation".into(),
        (Some(_), _, None) => out.zone_note = "no zone vector".into(),
        (Some(m), _, Some(_)) if crate::draw::is_stub(m) => out.zone_note = "p_Masks is a stub".into(),
        (Some(m), _, Some(r)) => match cache.fetch(m, decode) {
            Some(i) => {
                out.mask = Some(i);
                out.rule = CharRule::Zones;
                out.zones = Some(r.clone());
            }
            None => out.zone_note = "p_Masks did not decode".into(),
        },
    }
    // BL2_MMO fork (decision 2026-12-14-06): the decal layer, on `Master_Player` only (the master whose shader was
    // read), with the zones drawn.
    let player = out.master.as_deref().is_some_and(|m| m.rsplit('.').next() == Some(PLAYER_MASTER));
    if out.rule != CharRule::Zones {
        out.decal_note = "no zones".into();
    } else if !player {
        out.decal_note = "not Master_Player (no compiled shader read for this master)".into();
    } else if sampled(&chain, material, DECAL_PARAM) == Some(false) {
        out.decal_note = "p_Decal not sampled by the drawn permutation".into();
    } else {
        match (decide_decal(&|n| vector(library, path, n), &scalar), nearest(material, DECAL_PARAM)) {
            (None, _) => out.decal_note = "decal off (p_DecalIntensity 0) or a decal vector unnamed".into(),
            (_, None) => out.decal_note = "no p_Decal texture".into(),
            (Some(_), Some(t)) if crate::draw::is_stub(&t) => out.decal_note = "p_Decal is a stub".into(),
            (Some(d), Some(t)) => match cache.fetch(&t, decode) {
                Some(i) => {
                    out.decal = Some(d);
                    out.decal_texture = Some(i);
                }
                None => out.decal_note = "p_Decal did not decode".into(),
            },
        }
    }
    // What is honoured and what is not.
    let mut honoured_names: Vec<String> = if out.rule == CharRule::Zones { zone_names() } else { Vec::new() };
    if out.decal.is_some() {
        honoured_names.extend([DECAL_PARAM, DECAL_COLOR, DECAL_PLACE, DECAL_CHANNELS, DECAL_INTENSITY].map(String::from));
    }
    let mut names: Vec<String> = Vec::new();
    if let Some(c) = library.params.materials.get(path) {
        names.extend(c.vectors.iter().map(|(n, _)| n.to_lowercase()));
    }
    if let Some(i) = library.materials.get(path) {
        names.extend(i.scalars.iter().map(|(n, _)| n.to_lowercase()));
    }
    names.extend(material.textures.iter().filter_map(|t| t.parameter.as_ref()).map(|n| n.to_lowercase()));
    names.sort();
    names.dedup();
    for n in names {
        if honoured_names.contains(&n) || (out.rule == CharRule::Zones && n == EMISSIVE_SCALE && out.zones.as_ref().is_some_and(|z| z.emissive > 0.0)) {
            out.honoured.push(n);
        } else {
            out.ignored.push(n);
        }
    }
    out
}

/// Lane V1-CHARMAT: each vertex's packed tangent `[x, y, z, sign]` (`ow_assets::skeletal_lods::LodVertex`), and how
/// many vertices' packed Z lies on the same side as `normals` (the host's bind normals) and how many have a zero
/// packed Z: the structural check of the fit that Z is the vertex normal. A zero TangentX gives a zero tangent (no
/// normal mapping there).
pub fn tangents_of(packed: &[[u8; 8]], normals: &[[f32; 3]]) -> (Vec<[f32; 4]>, TangentCheck) {
    let mut check = TangentCheck::default();
    let unpack = |b: u8| f32::from(b) / 127.5 - 1.0;
    let out = packed
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let x = [unpack(p[0]), unpack(p[1]), unpack(p[2])];
            let z = [unpack(p[4]), unpack(p[5]), unpack(p[6])];
            let len2 = |v: [f32; 3]| v[0] * v[0] + v[1] * v[1] + v[2] * v[2];
            check.vertices += 1;
            if len2(z) < 0.01 {
                check.zero_z += 1;
            } else if let Some(n) = normals.get(i).filter(|n| len2(**n) > 0.0) {
                if z[0] * n[0] + z[1] * n[1] + z[2] * n[2] > 0.0 {
                    check.agree += 1;
                } else {
                    check.disagree += 1;
                }
            }
            if len2(x) < 0.01 {
                check.zero_x += 1;
                return [0.0; 4];
            }
            [x[0], x[1], x[2], if p[7] >= 128 { 1.0 } else { -1.0 }]
        })
        .collect();
    (out, check)
}

/// [`tangents_of`]'s structural check.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TangentCheck {
    pub vertices: usize,
    pub agree: usize,
    pub disagree: usize,
    pub zero_z: usize,
    pub zero_x: usize,
}

impl TangentCheck {
    pub fn add(&mut self, o: &TangentCheck) {
        self.vertices += o.vertices;
        self.agree += o.agree;
        self.disagree += o.disagree;
        self.zero_z += o.zero_z;
        self.zero_x += o.zero_x;
    }

    pub fn line(&self) -> String {
        format!(
            "{} vertices: packed Z on the bind normal's side {}, opposite {}, zero Z {}, zero X {}",
            self.vertices, self.agree, self.disagree, self.zero_z, self.zero_x
        )
    }
}

// ------------------------------------------------------------------------------------------------ status effects

/// A per-mesh status-effect override (module documentation, rule 4): `tint.rgb` multiplies the diffuse, mixed in by
/// `tint.w`; `glow.rgb` is added (before the exposure). The default draws nothing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StatusLook {
    pub tint: [f32; 4],
    pub glow: [f32; 4],
}

impl Default for StatusLook {
    fn default() -> Self {
        StatusLook { tint: [1.0, 1.0, 1.0, 0.0], glow: [0.0; 4] }
    }
}

impl StatusLook {
    /// The globals' status block ([`STATUS_BYTES`]).
    pub fn bytes(&self) -> Vec<u8> {
        self.tint.iter().chain(self.glow.iter()).flat_map(|v| v.to_le_bytes()).collect()
    }

    pub fn is_none(&self) -> bool {
        *self == StatusLook::default()
    }
}

/// One material parameter a coordinated effect sets: its name and its value (a scalar, a linear colour, or a value over
/// time not decoded).
#[derive(Debug, Clone, PartialEq)]
pub enum StatusValue {
    Scalar(f32),
    Vector([f32; 4]),
    /// A value over time (a distribution struct) that is not decoded here.
    OverTime,
}

/// The status look of a coordinated effect's parameters, and the names it did not map. The mapping is by name
/// (UNVERIFIED: the masters' graphs that read these names are stripped). A name holding `death` is never mapped: on the
/// installed data the status effects' coordinated effects set only `P_DeathsValue` and `p_ElementalDeathColor` (both
/// `Master_Creature` parameters whose use is in the stripped graph), and their names tie them to the death effect, not
/// to a living pawn's status look, so the hook draws nothing for them (reported). Otherwise a vector whose name holds `color` or
/// `colour` is the glow colour, a scalar whose name holds `glow`, `emissive`, `intensity` or `brightness` scales it
/// (1 where none), and a vector whose name holds `tint` is the diffuse tint. Every other name is returned unmapped.
pub fn status_from_parameters(params: &[(String, StatusValue)]) -> (StatusLook, Vec<String>) {
    let mut look = StatusLook::default();
    let mut glow_colour: Option<[f32; 4]> = None;
    let mut glow_scale: Option<f32> = None;
    let mut unmapped = Vec::new();
    for (name, value) in params {
        let n = name.to_lowercase();
        if n.contains("death") {
            unmapped.push(name.clone());
            continue;
        }
        match value {
            StatusValue::Vector(v) if n.contains("tint") => look.tint = [v[0], v[1], v[2], 1.0],
            StatusValue::Vector(v) if n.contains("color") || n.contains("colour") => glow_colour = Some(*v),
            StatusValue::Scalar(s)
                if ["glow", "emissive", "intensity", "brightness"].iter().any(|k| n.contains(k)) =>
            {
                glow_scale = Some(glow_scale.map_or(*s, |g: f32| g.max(*s)));
            }
            _ => unmapped.push(name.clone()),
        }
    }
    if let Some(c) = glow_colour {
        let s = glow_scale.unwrap_or(1.0);
        look.glow = [c[0] * s, c[1] * s, c[2] * s, 1.0];
    }
    (look, unmapped)
}

// ------------------------------------------------------------------------------------------------ the census

/// One section of a pawn or the arms, for the census: who, which slot, and what was chosen.
pub struct CensusSection<'a> {
    pub owner: &'a str,
    pub material: Option<&'a str>,
    pub look: &'a crate::anim::pawns::look::SectionChoice,
}

/// The census lines (prefix-free): per master, the slots and rules; per section, what was honoured; the parameter
/// names by master with how many slots name them.
pub fn census_lines(sections: &[CensusSection<'_>], library: &MaterialLibrary) -> Vec<String> {
    let mut lines = Vec::new();
    let mut by_master: BTreeMap<String, (usize, usize, usize, usize, usize)> = BTreeMap::new();
    let mut params: BTreeMap<(String, String), usize> = BTreeMap::new();
    let mut switches: BTreeMap<(String, String, bool), usize> = BTreeMap::new();
    let mut notes: BTreeMap<String, usize> = BTreeMap::new();
    for s in sections {
        let c = &s.look.character;
        let master = c.master.clone().map(|m| crate::material::masters::short(&m).to_string()).unwrap_or_else(|| "<no master>".into());
        let e = by_master.entry(master.clone()).or_default();
        e.0 += 1;
        e.1 += usize::from(c.rule == CharRule::Zones);
        e.2 += usize::from(c.normal.is_some());
        e.3 += usize::from(s.look.specular[3] > 0.0 && s.look.specular[..3].iter().any(|v| *v > 0.0));
        e.4 += usize::from(c.rule == CharRule::Zones && c.zones.as_ref().is_some_and(|z| z.layout == MaskLayout::Split));
        let path = s.material.unwrap_or("");
        for n in c.honoured.iter().chain(c.ignored.iter()) {
            *params.entry((master.clone(), n.clone())).or_default() += 1;
        }
        if let Some(cp) = library.params.materials.get(path) {
            for (n, v) in &cp.switches {
                *switches.entry((master.clone(), n.clone(), *v)).or_default() += 1;
            }
        }
        if !c.zone_note.is_empty() {
            *notes.entry(format!("zones not drawn: {}", c.zone_note)).or_default() += 1;
        }
        if !c.normal_note.is_empty() {
            *notes.entry(format!("normal not drawn: {}", c.normal_note)).or_default() += 1;
        }
        let zones = match &c.zones {
            Some(z) if c.rule == CharRule::Zones => format!(
                "zones ({} of 9 vectors, mask {}, scales {:?}, ColorD {:?}, emissive {}; A midtone {:?})",
                z.named,
                z.layout.label(),
                z.intensities,
                z.colour_d,
                z.emissive,
                z.zones[1]
            ),
            _ => format!("no zones ({})", c.zone_note),
        };
        // BL2_MMO fork (decision 2026-12-14-06).
        let zones = match &c.decal {
            Some(d) => format!("{zones}; decal (intensity {})", d.intensity),
            None if c.rule == CharRule::Zones => format!("{zones}; no decal ({})", c.decal_note),
            None => zones,
        };
        // The permutation evidence for the mask: its list index and the lookups on it.
        let chain = library.masters.materials.get(path);
        let mask_evidence = chain.map_or_else(
            || "no permutation read".to_string(),
            |ch| {
                let mask = c.mask_path.clone();
                let index = mask.as_deref().and_then(|m| ch.textures.iter().position(|t| t == m));
                let lookups: Vec<String> =
                    ch.lookups.iter().map(|l| format!("{}@uv{} x{}/{}", l.texture, l.texcoord, l.u_scale, l.v_scale)).collect();
                format!(
                    "permutation {:?}, {} list textures, mask's own texture at {index:?}; lookups [{}]",
                    ch.source,
                    ch.textures.len(),
                    lookups.join(" ")
                )
            },
        );
        lines.push(format!(
            "charmat section {} [{}] {}: {}; {mask_evidence}; normal {}; specular {}; honoured [{}]; not honoured [{}]",
            s.owner,
            master,
            s.material.map(crate::material::masters::short).unwrap_or("-"),
            zones,
            if c.normal.is_some() { format!("form {}", c.normal_form) } else { format!("none ({})", c.normal_note) },
            if s.look.specular[3] > 0.0 { format!("{:?}", s.look.specular) } else { "none".into() },
            c.honoured.join(", "),
            c.ignored.join(", ")
        ));
    }
    for (m, (n, z, nm, sp, split)) in &by_master {
        lines.push(format!(
            "charmat master {m}: {n} sections; zones drawn {z} ({split} with the split light/dark map); normal-mapped {nm}; specular {sp}"
        ));
    }
    for ((m, p), n) in &params {
        if *n > 0 {
            lines.push(format!("charmat parameter {m}: {p} in {n} sections"));
        }
    }
    for ((m, s, v), n) in &switches {
        lines.push(format!("charmat switch {m}: {s} {} in {n} sections", if *v { "on" } else { "off" }));
    }
    for (why, n) in &notes {
        lines.push(format!("charmat {why}: {n} sections"));
    }
    let total = sections.len();
    let zones: usize = by_master.values().map(|v| v.1).sum();
    let normals: usize = by_master.values().map(|v| v.2).sum();
    lines.push(format!("charmat: {total} sections; colour zones drawn {zones}; normal-mapped {normals}"));
    lines
}

/// The body-composition and customisation census of pawns (`(archetype, placed actor path)`), prefix-free: the body
/// class's colour parameter names (set at run time by the game: drawn by none of the host's rules, counted), the
/// archetype's `MeshBodyCompositionIndex`, and the balance each placed actor and archetype names.
pub fn customisation_lines(
    defs: &mut ow_defs::DefStore,
    space: &mut ow_object::heap::ObjectSpace,
    pawns: &[(String, Option<String>)],
) -> Vec<String> {
    use crate::scene::{read, read_object};
    use ow_object::value::Value;
    let mut lines = Vec::new();
    let load = |defs: &mut ow_defs::DefStore, space: &mut ow_object::heap::ObjectSpace, path: &str| {
        let p = ow_core::ObjectPath::parse(path).ok()?;
        let o = defs.find(space, &p).ok().flatten()?;
        defs.ensure_loaded(space, o).ok()?;
        Some(o)
    };
    let text = |space: &ow_object::heap::ObjectSpace, v: Option<&Value>| -> String {
        match v {
            Some(Value::Name(n)) => space.names.text(*n).into_owned(),
            Some(Value::Int(i)) => i.to_string(),
            Some(Value::Byte(b)) => b.to_string(),
            Some(Value::Object(None)) | None => "-".into(),
            Some(Value::Object(Some(_))) => "an object".into(),
            Some(other) => other.kind_name().to_string(),
        }
    };
    let balance = |space: &ow_object::heap::ObjectSpace, defs: &ow_defs::DefStore, o: ow_object::ids::ObjRef| -> String {
        let Ok(Some(v)) = read(space, o, "BalanceDefinitionState") else { return "-".into() };
        match crate::scene::struct_field(space, v, "BalanceDefinition") {
            Some(Value::Object(Some(b))) => match space.heap.get(*b).map(|h| h.origin) {
                Ok(ow_object::heap::Origin::Export { package, index } | ow_object::heap::Origin::Resource { package, index }) => {
                    defs.packages().get(package).path_of(index).unwrap_or_else(|_| "?".into())
                }
                _ => "an object".into(),
            },
            _ => "-".into(),
        }
    };
    for (archetype, placed) in pawns {
        let Some(a) = load(defs, space, archetype) else {
            lines.push(format!("charmat customisation {archetype}: archetype not found"));
            continue;
        };
        let names = match read_object(space, a, "BodyClass").ok().flatten() {
            Some(b) if defs.ensure_loaded(space, b).is_ok() => [
                "PrimaryColorParameterName",
                "SecondaryColorParameterName",
                "ShieldColorParameterName",
                "ShieldEnabledParameterName",
            ]
            .iter()
            .map(|n| format!("{}={}", n.trim_end_matches("ParameterName"), text(space, read(space, b, n).ok().flatten())))
            .collect::<Vec<_>>()
            .join(", "),
            _ => "no body class".into(),
        };
        let composition = text(space, read(space, a, "MeshBodyCompositionIndex").ok().flatten());
        let own = balance(space, defs, a);
        let placed_balance = placed
            .as_deref()
            .and_then(|p| load(defs, space, p))
            .map_or_else(|| "-".to_string(), |o| balance(space, defs, o));
        lines.push(format!(
            "charmat customisation {}: body class colour parameters [{names}] (not drawn: set at run time); body composition index {composition}; balance: archetype {own}, placed {placed_balance}",
            archetype.rsplit('.').next().unwrap_or(archetype)
        ));
    }
    lines
}

#[cfg(test)]
mod tests;
