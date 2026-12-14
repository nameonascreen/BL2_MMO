//! Owner: lane V1-WEAPMAT (BL2_MMO fork, visual parity plan). The first-person gun's material: the weapon material
//! `WillowWeapon.BuildWeaponMaterial` builds, painted with the recorded reading of the `Master_Gun` shader.
//!
//! AI-assisted (Claude Code). Written from the packages as the repo's readers decode them, the records named below and
//! the project's own paint reading (`tools/weapon_paint_model.py`); no listing, decompiler output or third-party code
//! was used. No bl-sdk live read and no REA decode were available (neither is installed here). Decision:
//! `docs/decisions/2026-12/*-weapon-materials-on-the-view-model*`. **Everything here is "the host drew this"**: no
//! real-game reference capture of this host's frames has been compared.
//!
//! **Which material** (NATIVE_WEAPON_VISUALS.md section 1, a native reading, UNVERIFIED in the running game): the
//! weapon material is a new instance whose parent is the Material part's `Material` (else the mesh's slot 0
//! material), with each part's `MaterialVectorParameterValues` set on it in the native slot order ([`PART_ORDER`]),
//! a later part replacing an earlier one's value of the same name, unchanged and linear. The script then sets that one
//! instance on **material slot 0** of the gun's mesh. So the paint goes on every drawn fragment whose gestalt
//! `MaterialIndex` is 0 ([`painted_sections`]); a fragment of another slot keeps its mesh material and the generic
//! look. The census counts both.
//!
//! **What is read** ([`PaintDef::read`]): the chain from the material up to its base, each level's texture,
//! scalar and vector parameters (through the scene and [`MaterialLibrary`], nearest level winning), and the static
//! component masks of the nearest instance with a static permutation resource (`params::static_parameter_set`, the
//! layout `tools/material_static_parameters.py` recovered and checked by exact consumption).
//!
//! **The paint** ([`SHADER`]'s `fs_gun`) is the reading recorded in `tools/weapon_paint_model.py` (recovered from the
//! compiled `Master_Gun` shaders of the install's shader cache, UNVERIFIED): `p_Masks` holds a light/dark map (upper
//! half, UV0) and the zone mask (lower half); zone colours `p_[ABC]Color{Shadow,Midtone,Hilight}` blended over
//! `p_DColor`; the pattern (`p_Pattern`, UV1 at `p_PatternScalePosition`) and the decal (`p_Decal`, UV1 shifted,
//! rotated and scaled by `p_DecalScalePosition` / `p_DecalRotate`) multiply or replace by squared mask weights; times
//! the `p_Diffuse` detail atlas channel picked by the static mask `p_WeapClassSelect`; plus the environment term
//! (`P_SimpleReflect` at the tangent-space reflection's x and y, no per-object offset, times `p_ReflectColor`), all
//! before lighting, and times [`DIFFUSE_SCALE`]. The material has no specular of its own (the reading: its specular
//! input compiled to zero). Elemental glow: `p_EmissiveColor` times the blue channel of `p_NormalScopesEmissive`, added
//! after lighting and clamped to 4 (WEAPON_VISUALS.md section 3, UNVERIFIED). The normal is `p_NormalScopesEmissive`'s
//! red and green (z rebuilt, scaled by 0.8 as the record's reading says), in a tangent frame the host builds per pixel
//! from the screen derivatives of position and UV0 (a public technique; the gun's packed vertex tangents are fitted
//! only and not used; the green direction follows the DirectX convention, UNVERIFIED for BL2).
//!
//! **Why the gun showed a rainbow.** The generic look picks a diffuse by the static meshes' rule, and on a
//! `Master_Gun` chain that rule's best candidate is a packed mask texture (the census prints which, and why), whose
//! red, green and blue are separate masks drawn as colours: a wrong pick, not the missing `Textures.tfc` (a texture
//! here decodes from its resident mips, smaller but the same picture). The paint replaces that pick.
//!
//! **Name-based parts, UNVERIFIED:** the detail channel falls back to the record's table by texture and weapon type
//! name ([`detail_channel_by_name`]) only when the chain has no `p_WeapClassSelect`; the texture address of the pattern
//! and decal reads `AddressX` / `AddressY` as UE3's public `TextureAddress` order (wrap, clamp, mirror).

use ow_core::ObjectPath;
use ow_defs::DefStore;
use ow_object::heap::ObjectSpace;
use ow_object::value::Value;
use wgpu::util::DeviceExt;

use crate::anim::gpu::SkinnedMesh;
use crate::anim::pawns::look::TextureCache;
use crate::material::MaterialLibrary;
use crate::render::DEPTH_FORMAT;
use crate::scene::{self, Scene};

/// The part slots in the order the native weapon-material builder walks them (NATIVE_WEAPON_VISUALS.md section 1).
pub const PART_ORDER: [&str; 9] = ["Body", "Grip", "Barrel", "Sight", "Stock", "Elemental", "Accessory1", "Accessory2", "Material"];
/// The paint's texture parameters, in [`PaintDef::textures`]' and the shader's order.
pub const PAINT_TEXTURES: [&str; 6] = ["p_Masks", "p_Diffuse", "p_NormalScopesEmissive", "p_Pattern", "p_Decal", "P_SimpleReflect"];
/// The material colour factor of the lit passes (the paint reading: 0.4 in the instruction applying the engine's
/// diffuse override, which most other cached shaders apply with no factor). UNVERIFIED.
pub const DIFFUSE_SCALE: f32 = 0.4;
/// The emissive term's clamp (WEAPON_VISUALS.md section 3).
pub const EMISSIVE_CLAMP: f32 = 4.0;
/// The normal map's z factor (WEAPON_VISUALS.md section 4: "z scaled by 0.8 as the shader does").
pub const NORMAL_Z: f32 = 0.8;
/// Vec4s in the paint uniform.
pub const PAINT_VEC4S: usize = 26;
const ZONE_TONES: [&str; 3] = ["Shadow", "Midtone", "Hilight"];
const PATTERN_VECTORS: [&str; 3] = ["p_PatternColor", "p_PatternChannelScale", "p_PatternScalePosition"];
const DECAL_VECTORS: [&str; 3] = ["p_DecalColor", "p_DecalChannel", "p_DecalScalePosition"];
const DECAL_SCALARS: [&str; 3] = ["p_DecalRotate", "p_UseFullColorDecal", "p_ReplaceDecal"];
const REFLECT_VECTORS: [&str; 2] = ["p_ReflectColor", "p_ReflectionChannelScale"];
const MAX_CHAIN: usize = 32;

// ------------------------------------------------------------------------------------------------- what is read

/// One weapon material, as read.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PaintDef {
    /// The parent instance (the Material part's `Material`, or the mesh's slot 0 material).
    pub material: String,
    /// The chain from the material to its base, by path.
    pub chain: Vec<String>,
    pub base: Option<String>,
    /// Each texture parameter the chain names, nearest level first (parameter, texture path).
    pub textures: Vec<(String, String)>,
    pub scalars: Vec<(String, f32)>,
    /// The chain's vectors with the parts' values applied ([`apply_part_vectors`]).
    pub vectors: Vec<(String, [f32; 4])>,
    pub switches: Vec<(String, bool)>,
    /// The static component masks (name, R G B A) and where they were read.
    pub masks: Vec<(String, [bool; 4])>,
    pub mask_source: String,
    /// The parts' vector parameters applied, in order: (slot, part, name, value).
    pub part_vectors: Vec<(String, String, String, [f32; 4])>,
    /// The pattern's and decal's texture address (`AddressX`, `AddressY`; 0 wrap, 1 clamp, 2 mirror).
    pub addresses: Vec<(String, [u8; 2])>,
    pub notes: Vec<String>,
}

impl PaintDef {
    pub fn texture(&self, name: &str) -> Option<&str> {
        self.textures.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, p)| p.as_str())
    }
    pub fn scalar(&self, name: &str) -> Option<f32> {
        self.scalars.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|&(_, v)| v)
    }
    pub fn vector(&self, name: &str) -> Option<[f32; 4]> {
        self.vectors.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|&(_, v)| v)
    }
    pub fn mask(&self, name: &str) -> Option<[bool; 4]> {
        self.masks.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|&(_, v)| v)
    }

    /// Reads the weapon material whose parent is `material` (a path the scene holds, read by `Scene::add_material`)
    /// through `defs`, `space`, `scene` and `library`; `parts` are (slot, part path, its vector parameters).
    pub fn read(
        defs: &mut DefStore,
        space: &mut ObjectSpace,
        scene: &Scene,
        library: &MaterialLibrary,
        material: &str,
        parts: &[(String, String, Vec<(String, [f32; 4])>)],
    ) -> PaintDef {
        let mut out = PaintDef { material: material.to_string(), ..PaintDef::default() };
        // The chain and the static masks of the nearest instance with a static permutation.
        match ObjectPath::parse(material).ok().and_then(|p| defs.find(space, &p).ok().flatten()) {
            Some(mut cursor) => {
                for _ in 0..MAX_CHAIN {
                    if defs.ensure_loaded(space, cursor).is_err() {
                        out.notes.push("a chain level did not load".into());
                        break;
                    }
                    out.chain.push(object_path(defs, space, cursor));
                    if out.mask_source.is_empty()
                        && matches!(scene::read(space, cursor, "bHasStaticPermutationResource"), Ok(Some(Value::Bool(true))))
                    {
                        let at = out.chain.last().cloned().unwrap_or_default();
                        let decoded = match defs.raw_tail(cursor) {
                            Some(tail) => crate::material::params::static_parameter_set(
                                tail.bytes(),
                                &defs.packages().get(tail.package).names,
                            ),
                            None => Err("no untagged tail".into()),
                        };
                        match decoded {
                            Ok((_, masks)) => {
                                out.masks = masks;
                                out.mask_source = format!("the static parameter set of {at}");
                            }
                            Err(e) => out.mask_source = format!("REFUSED at {at}: {e}"),
                        }
                    }
                    match scene::read_object(space, cursor, "Parent") {
                        Ok(Some(p)) => cursor = p,
                        _ => break,
                    }
                }
            }
            None => out.notes.push(format!("{material}: not found")),
        }
        if out.mask_source.is_empty() {
            out.mask_source = "none (no instance of the chain has a static permutation)".into();
        }
        // Textures: nearest level first.
        if let Some(m) = scene.materials.get(material) {
            let mut list: Vec<_> = m.textures.iter().filter(|t| t.parameter.is_some()).collect();
            list.sort_by_key(|t| t.depth);
            for t in list {
                let name = t.parameter.clone().unwrap_or_default();
                if !out.textures.iter().any(|(n, _)| n.eq_ignore_ascii_case(&name)) {
                    out.textures.push((name, t.path.clone()));
                }
            }
        } else {
            out.notes.push(format!("{material}: not in the scene's materials"));
        }
        if let Some(info) = library.materials.get(material) {
            out.base = info.base.clone();
            out.scalars = info.scalars.clone();
        }
        if let Some(chain) = library.params.materials.get(material) {
            out.vectors = chain.vectors.clone();
            out.switches = chain.switches.clone();
        }
        out.part_vectors = apply_part_vectors(&mut out.vectors, parts);
        // The pattern's and decal's address modes.
        for name in ["p_Pattern", "p_Decal"] {
            let Some(path) = out.texture(name).map(str::to_string) else { continue };
            let Some(o) = ObjectPath::parse(&path).ok().and_then(|p| defs.find(space, &p).ok().flatten()) else { continue };
            if defs.ensure_loaded(space, o).is_err() {
                continue;
            }
            let mode = |f: &str| match scene::read(space, o, f) {
                Ok(Some(Value::Byte(b))) => *b,
                _ => 0,
            };
            out.addresses.push((name.to_string(), [mode("AddressX"), mode("AddressY")]));
        }
        out
    }
}

/// An object's path: its handle's, else its export's (as `weapon::view`'s reader names objects).
fn object_path(defs: &DefStore, space: &ObjectSpace, o: ow_object::ids::ObjRef) -> String {
    if let Some(p) = defs.handle_path(o) {
        return p;
    }
    match space.heap.get(o).ok().map(|h| h.origin) {
        Some(ow_object::heap::Origin::Export { package, index } | ow_object::heap::Origin::Resource { package, index }) => {
            ow_defs::identity::full_path(defs.packages().get(package), index).unwrap_or_else(|_| format!("{o:?}"))
        }
        _ => format!("{o:?}"),
    }
}

/// Applies the parts' `MaterialVectorParameterValues` to `vectors` in [`PART_ORDER`] (a later part replacing an
/// earlier one's value; a name the chain lacks is appended), and returns what was applied, in order. Parts in a slot
/// outside the order are not walked (the name parts).
pub fn apply_part_vectors(
    vectors: &mut Vec<(String, [f32; 4])>,
    parts: &[(String, String, Vec<(String, [f32; 4])>)],
) -> Vec<(String, String, String, [f32; 4])> {
    let mut applied = Vec::new();
    for slot in PART_ORDER {
        for (s, path, values) in parts.iter().filter(|(s, _, _)| s.eq_ignore_ascii_case(slot)) {
            for (name, value) in values {
                match vectors.iter_mut().find(|(n, _)| n.eq_ignore_ascii_case(name)) {
                    Some(v) => v.1 = *value,
                    None => vectors.push((name.clone(), *value)),
                }
                applied.push((s.clone(), path.clone(), name.clone(), *value));
            }
        }
    }
    applied
}

/// The sections of `fragment_slots` (each drawn fragment's gestalt material index) the weapon material covers: slot 0
/// (module notes).
pub fn painted_sections(fragment_slots: &[usize]) -> Vec<usize> {
    fragment_slots.iter().enumerate().filter(|(_, s)| **s == 0).map(|(i, _)| i).collect()
}

/// The record's detail channel table (`tools/render_weapon_previews.py` `DETAIL_CHANNELS`, a guess by names, used
/// only when the chain has no `p_WeapClassSelect` mask): the atlas texture's name and the weapon type's.
pub fn detail_channel_by_name(detail_texture: &str, weapon_type: &str) -> Option<usize> {
    let t = weapon_type.to_lowercase();
    let class = [("pistol", "pistol"), ("shotgun", "shotgun"), ("launcher", "launcher"), ("assault", "assaultrifle"), ("smg", "smg"), ("sniper", "sniper")]
        .iter()
        .find(|(k, _)| t.contains(k))
        .map(|(_, c)| *c)?;
    let atlas = detail_texture.rsplit('.').next().unwrap_or(detail_texture);
    match (atlas, class) {
        ("Weap_LauncherShotgunPistol_Comp", "pistol") | ("Weap_AssaultSubSniper_Comp", "sniper") => Some(2),
        ("Weap_LauncherShotgunPistol_Comp", "shotgun") | ("Weap_AssaultSubSniper_Comp", "smg") => Some(1),
        ("Weap_LauncherShotgunPistol_Comp", "launcher") | ("Weap_AssaultSubSniper_Comp", "assaultrifle") => Some(0),
        _ => None,
    }
}

fn mask_f(m: [bool; 4]) -> [f32; 4] {
    m.map(|b| if b { 1.0 } else { 0.0 })
}

/// Which optional terms the uniform turns on, given which textures decoded.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Available {
    pub detail: bool,
    pub normal: bool,
    pub pattern: bool,
    pub decal: bool,
    pub reflect: bool,
    pub uv1: bool,
}

/// The paint uniform ([`PAINT_VEC4S`] vec4s, the layout [`SHADER`]'s `GunPaint` documents), the terms it turns on,
/// and how the detail channel was chosen.
pub fn paint_uniform(def: &PaintDef, have: Available, detail_by_name: Option<usize>) -> ([[f32; 4]; PAINT_VEC4S], Available, String) {
    let mut v = [[0f32; 4]; PAINT_VEC4S];
    let white = [1.0f32; 4];
    v[0] = def.vector("p_DColor").unwrap_or(white);
    for (z, zone) in ["A", "B", "C"].iter().enumerate() {
        for (k, tone) in ZONE_TONES.iter().enumerate() {
            v[1 + z * 3 + k] = def.vector(&format!("p_{zone}Color{tone}")).unwrap_or(white);
        }
    }
    v[10] = [def.scalar("p_HighlightsIntensity").unwrap_or(0.0), def.scalar("p_ShadowsIntensity").unwrap_or(0.0), 0.0, 0.0];
    let (detail_mask, detail_how) = match def.mask("p_WeapClassSelect") {
        Some(m) => (mask_f(m), format!("p_WeapClassSelect {}", channels(m))),
        None => match detail_by_name {
            Some(c) => {
                let mut m = [0.0; 4];
                m[c] = 1.0;
                (m, format!("channel {c} by name (UNVERIFIED; no p_WeapClassSelect)"))
            }
            None => ([0.0, 0.0, 1.0, 0.0], "channel 2, the record's default (UNVERIFIED; no mask, no name match)".into()),
        },
    };
    v[11] = detail_mask;
    let mut on = have;
    let all_v = |names: &[&str]| names.iter().all(|n| def.vector(n).is_some());
    let all_s = |names: &[&str]| names.iter().all(|n| def.scalar(n).is_some());
    on.pattern = have.pattern && have.uv1 && all_v(&PATTERN_VECTORS) && def.scalar("p_ReplacePattern").is_some();
    on.decal = have.decal && have.uv1 && all_v(&DECAL_VECTORS) && all_s(&DECAL_SCALARS);
    on.reflect = have.reflect && all_v(&REFLECT_VECTORS) && def.scalar("p_ReflectColorScale").is_some();
    v[12] = def.vector("p_PatternColor").unwrap_or(white);
    v[13] = def.vector("p_PatternChannelScale").unwrap_or([0.0; 4]);
    v[14] = def.vector("p_PatternScalePosition").unwrap_or([1.0, 1.0, 0.0, 0.0]);
    let pm = def.mask("p_PatternChannel").map_or([1.0, 1.0, 1.0, 0.0], mask_f);
    v[15] = [pm[0], pm[1], pm[2], def.scalar("p_ReplacePattern").unwrap_or(0.0)];
    v[16] = def.vector("p_DecalColor").unwrap_or(white);
    v[17] = def.vector("p_DecalChannel").unwrap_or([0.0; 4]);
    v[18] = def.vector("p_DecalScalePosition").unwrap_or([1.0, 1.0, 0.0, 0.0]);
    let dm = def.mask("p_DecalChannel").map_or([1.0, 1.0, 1.0, 0.0], mask_f);
    v[19] = [dm[0], dm[1], dm[2], def.scalar("p_ReplaceDecal").unwrap_or(0.0)];
    let flag = |b: bool| if b { 1.0 } else { 0.0 };
    v[20] = [def.scalar("p_DecalRotate").unwrap_or(0.0), def.scalar("p_UseFullColorDecal").unwrap_or(0.0), flag(on.pattern), flag(on.decal)];
    v[21] = def.vector("p_ReflectColor").unwrap_or([0.0; 4]);
    v[22] = def.vector("p_ReflectionChannelScale").unwrap_or([0.0; 4]);
    v[23] = [def.scalar("p_ReflectColorScale").unwrap_or(0.0), flag(on.reflect), DIFFUSE_SCALE, flag(on.normal)];
    let e = def.vector("p_EmissiveColor");
    let emissive_on = e.is_some() && on.normal;
    let e = e.unwrap_or([0.0; 4]);
    v[24] = [e[0], e[1], e[2], flag(emissive_on)];
    v[25] = [flag(on.detail), EMISSIVE_CLAMP, NORMAL_Z, 0.0];
    (v, on, detail_how)
}

fn channels(m: [bool; 4]) -> String {
    let s: String = "RGBA".chars().zip(m).filter(|(_, b)| *b).map(|(c, _)| c).collect();
    if s.is_empty() { "none".into() } else { s }
}

// ------------------------------------------------------------------------------------------------- the view model

/// The gun's paint for the view model: what was read, which gun sections it covers, its textures (indices into the
/// view model's texture cache) and uniform.
#[derive(Debug, Clone, Default)]
pub struct GunPaint {
    pub def: PaintDef,
    /// Indices into the gun piece's sections drawn with the paint.
    pub sections: Vec<usize>,
    /// The fragments of another slot (generic look), by name.
    pub other_slots: Vec<String>,
    /// Per [`PAINT_TEXTURES`], the cache index of the decoded texture.
    pub textures: [Option<usize>; 6],
    pub uniform: Vec<[f32; 4]>,
    pub on: Available,
    pub detail_how: String,
    /// Each painted section's generic diffuse pick (what the look before this lane drew), as "path (parameter)".
    pub generic_picks: Vec<String>,
    /// UV set 1 per vertex (empty when the mesh has none).
    pub uv1: Vec<[f32; 2]>,
    /// Why the paint is not drawn, when it is not (the sections keep the generic look).
    pub refused: Option<String>,
    /// Per [`PAINT_TEXTURES`], the decoded texture's largest mip (width, height), its serialized mip count and the
    /// mips that could not be had (the missing texture caches here).
    pub sizes: [Option<(u32, u32, usize, usize)>; 6],
}

impl GunPaint {
    /// Builds the paint for a gun whose drawn fragments have `fragment_slots` (gestalt material index, one per gun
    /// section) and names `fragment_names`; `material` is the weapon material's parent path; `parts` as
    /// [`PaintDef::read`]; `weapon_type` names the type (the detail fallback). Decodes the textures into `cache`.
    #[allow(clippy::too_many_arguments)]
    pub fn build(
        def: PaintDef,
        fragment_slots: &[usize],
        fragment_names: &[String],
        scene: &Scene,
        library: &MaterialLibrary,
        weapon_type: &str,
        uv1: Vec<[f32; 2]>,
        cache: &mut TextureCache,
        decode: &mut dyn FnMut(&str) -> Result<ow_assets::texture::TextureAsset, String>,
    ) -> GunPaint {
        let mut out = GunPaint { sections: painted_sections(fragment_slots), uv1, ..GunPaint::default() };
        out.other_slots = fragment_slots
            .iter()
            .zip(fragment_names)
            .filter(|(s, _)| **s != 0)
            .map(|(s, n)| format!("{n} (slot {s})"))
            .collect();
        // What the generic look picks on this material (the "rainbow" diagnosis).
        if let Some(read) = scene.materials.get(def.material.as_str()) {
            let slot = crate::draw::MaterialSlot::of(&def.material, read, Some(library));
            let pick = crate::draw::pick_from(&slot.diffuse, &|_| true).map(|c| c.path.clone());
            let param = |p: &str| read.textures.iter().find(|t| t.path == p).and_then(|t| t.parameter.clone());
            let text = match pick {
                Some(p) => format!("{} ({})", p, param(&p).unwrap_or_else(|| "no parameter".into())),
                None => "no candidate".into(),
            };
            out.generic_picks = vec![text; out.sections.len().min(1)];
        }
        for (i, name) in PAINT_TEXTURES.iter().enumerate() {
            out.textures[i] = def.texture(name).and_then(|p| cache.fetch(p, decode));
            out.sizes[i] = out.textures[i].and_then(|k| cache.decoded.get(k)).map(|t| {
                let (w, h) = t.mips.iter().map(|m| (m.width, m.height)).max().unwrap_or((0, 0));
                (w, h, t.serialized_mip_count, t.unavailable.len())
            });
        }
        let have = Available {
            detail: out.textures[1].is_some(),
            normal: out.textures[2].is_some(),
            pattern: out.textures[3].is_some(),
            decal: out.textures[4].is_some(),
            reflect: out.textures[5].is_some(),
            uv1: !out.uv1.is_empty(),
        };
        let by_name = def.texture("p_Diffuse").and_then(|d| detail_channel_by_name(d, weapon_type));
        let (uniform, on, how) = paint_uniform(&def, have, by_name);
        out.uniform = uniform.to_vec();
        out.on = on;
        out.detail_how = how;
        if def.texture("p_Masks").is_none() {
            out.refused = Some("the chain names no p_Masks (not a Master_Gun paint)".into());
        } else if out.textures[0].is_none() {
            out.refused = Some("p_Masks did not decode".into());
        }
        out.def = def;
        out
    }

    /// Whether the paint draws (else the painted sections keep the generic look).
    pub fn drawn(&self) -> bool {
        self.refused.is_none() && !self.sections.is_empty()
    }

    /// The census lines (module notes).
    pub fn census_lines(&self) -> Vec<String> {
        let d = &self.def;
        let mut lines = vec![format!(
            "weapon material: parent {} (chain {}; base {}); {} painted sections, other slots {:?}; drawn: {}",
            d.material,
            d.chain.join(" -> "),
            d.base.as_deref().unwrap_or("not reached"),
            self.sections.len(),
            self.other_slots,
            match &self.refused {
                None if self.sections.is_empty() => "no (no fragment of slot 0)".to_string(),
                None => "yes (the Master_Gun paint)".to_string(),
                Some(why) => format!("no, generic look ({why})"),
            }
        )];
        lines.push(format!(
            "weapon material textures: {}",
            PAINT_TEXTURES
                .iter()
                .enumerate()
                .map(|(i, n)| format!(
                    "{n} {} [{}]",
                    d.texture(n).unwrap_or("not named"),
                    match (self.sizes[i], d.texture(n)) {
                        (Some((w, h, m, u)), _) => format!("decoded, largest mip read {w}x{h}, {u} of {m} mips not available"),
                        (None, Some(_)) => "NOT DECODED".to_string(),
                        (None, None) => "-".to_string(),
                    }
                ))
                .collect::<Vec<_>>()
                .join(", ")
        ));
        let others: Vec<String> = d
            .textures
            .iter()
            .filter(|(n, _)| !PAINT_TEXTURES.iter().any(|p| p.eq_ignore_ascii_case(n)))
            .map(|(n, p)| format!("{n} {p}"))
            .collect();
        lines.push(format!("weapon material other texture parameters: {}", if others.is_empty() { "none".into() } else { others.join(", ") }));
        lines.push(format!(
            "weapon material static: masks from {}: {}; switches {}",
            d.mask_source,
            if d.masks.is_empty() { "none".into() } else { d.masks.iter().map(|(n, m)| format!("{n} {}", channels(*m))).collect::<Vec<_>>().join(", ") },
            if d.switches.is_empty() { "none".into() } else { d.switches.iter().map(|(n, b)| format!("{n} {b}")).collect::<Vec<_>>().join(", ") }
        ));
        lines.push(format!(
            "weapon material scalars: {}",
            d.scalars.iter().map(|(n, v)| format!("{n} {v}")).collect::<Vec<_>>().join(", ")
        ));
        lines.push(format!(
            "weapon material vectors: {}",
            d.vectors
                .iter()
                .map(|(n, v)| format!("{n} ({:.3}, {:.3}, {:.3}, {:.3})", v[0], v[1], v[2], v[3]))
                .collect::<Vec<_>>()
                .join(", ")
        ));
        lines.push(format!(
            "weapon material part parameters (slot order): {}",
            if d.part_vectors.is_empty() {
                "none".to_string()
            } else {
                d.part_vectors
                    .iter()
                    .map(|(s, p, n, v)| format!("{s} {p}: {n} ({:.3}, {:.3}, {:.3}, {:.3})", v[0], v[1], v[2], v[3]))
                    .collect::<Vec<_>>()
                    .join("; ")
            }
        ));
        lines.push(format!(
            "weapon material terms: detail {} ({}), normal {}, pattern {}, decal {}, reflection {}, emissive {}; UV set 1 {}; \
             addresses {:?}",
            self.on.detail,
            self.detail_how,
            self.on.normal,
            self.on.pattern,
            self.on.decal,
            self.on.reflect,
            self.uniform.get(24).is_some_and(|e| e[3] > 0.5),
            if self.uv1.is_empty() { "absent".to_string() } else { format!("{} vertices", self.uv1.len()) },
            d.addresses
        ));
        lines.push(format!(
            "weapon material generic pick (the look before the paint, on the painted sections): {}",
            self.generic_picks.first().map_or("none", String::as_str)
        ));
        for n in d.notes.iter().take(6) {
            lines.push(format!("weapon material note: {n}"));
        }
        lines
    }
}

// --------------------------------------------------------------------------------------------------- the census

/// `--weapon-material-census`'s arguments.
#[derive(Debug, Clone, PartialEq)]
pub struct CensusArgs {
    pub game: std::path::PathBuf,
    /// Weapon balances (their first part of each enabled slot, as the capture's stand-in takes them).
    pub balances: Vec<String>,
}

/// Parses `--game DIR --weapon-material-census [BALANCE]...` (none: the capture's stand-in balance).
pub fn parse_args(args: &[std::ffi::OsString]) -> Result<CensusArgs, String> {
    let (mut game, mut balances, mut on) = (None, Vec::new(), false);
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let text = arg.to_str().ok_or_else(|| format!("unknown argument {}", arg.to_string_lossy()))?;
        match text {
            "--game" => {
                let v = it.next().and_then(|v| v.to_str()).ok_or("--game needs a folder")?;
                if game.replace(std::path::PathBuf::from(v)).is_some() {
                    return Err("--game given twice".into());
                }
            }
            "--weapon-material-census" => on = true,
            flag if flag.starts_with("--") => return Err(format!("--weapon-material-census takes --game and balances, not {flag}")),
            b if on => balances.push(b.to_string()),
            other => return Err(format!("unknown argument {other}")),
        }
    }
    if balances.is_empty() {
        balances.push(crate::weapon::view::VIEW_BALANCE.to_string());
    }
    Ok(CensusArgs { game: game.ok_or("--game is required")?, balances })
}

/// `--weapon-material-census`: per balance, the stand-in parts, the drawn fragments and their slots, and the weapon
/// material's census (no GPU, no map).
pub fn run(args: &CensusArgs) -> std::process::ExitCode {
    let mut code = std::process::ExitCode::SUCCESS;
    for b in &args.balances {
        match census_balance(args, b) {
            Ok(lines) => lines.iter().for_each(|l| println!("weapon census {b}: {l}")),
            Err(e) => {
                eprintln!("ow-host --weapon-material-census: {b}: {e}");
                code = std::process::ExitCode::from(1);
            }
        }
    }
    code
}

fn census_balance(args: &CensusArgs, balance: &str) -> Result<Vec<String>, String> {
    use crate::weapon::view;
    use ow_core::ParityMode;
    use ow_defs::identity::IdentityPolicy;
    let install = crate::find_install(&args.game).map_err(|e| e.to_string())?;
    let mut defs = DefStore::open(install.cooked.clone(), IdentityPolicy::FirstInScanOrder, ParityMode::Off).map_err(|e| e.to_string())?;
    let mut space = ObjectSpace::new();
    // `BALANCE:SLOT=PART,...` adds or replaces parts of the stand-in (an elemental part, say).
    let (balance, extra) = balance.split_once(':').unwrap_or((balance, ""));
    let mut sources = view::ViewSources { body_class: view::BODY_CLASS.to_string(), balance: Some(balance.to_string()), ..Default::default() };
    let mut vd = view::ViewDefs::read(&mut defs, &mut space, &sources);
    if !extra.is_empty() {
        let mut parts: Vec<(String, String)> = vd.parts.iter().map(|p| (p.slot.clone(), p.path.clone())).collect();
        for item in extra.split(',') {
            let (slot, part) = item.split_once('=').ok_or_else(|| format!("{item}: not SLOT=PART"))?;
            parts.retain(|(s, _)| s != slot);
            parts.push((slot.to_string(), part.to_string()));
        }
        sources.parts = parts;
        vd = view::ViewDefs::read(&mut defs, &mut space, &sources);
    }
    let mut lines = vec![format!(
        "type {}; parts {}",
        vd.weapon_type.as_deref().unwrap_or("none"),
        vd.parts
            .iter()
            .map(|p| format!("{} {} (material {}; {} vectors)", p.slot, p.path, p.material.as_deref().unwrap_or("-"), p.vectors.len()))
            .collect::<Vec<_>>()
            .join(", ")
    )];
    let mesh = vd.gestalt_mesh.ok_or("no gestalt mesh")?;
    let material_part = vd.parts.iter().find_map(|p| p.material.clone());
    let over = material_part.as_deref().and_then(|m| ObjectPath::parse(m).ok()).and_then(|p| defs.find(&mut space, &p).ok().flatten());
    let read = crate::anim::pawns::mesh::read_package_mesh(&mut defs, &mut space, mesh, &[over])?;
    let (frags, missing) = view::drawn_fragments(&vd.parts, &vd.fragments);
    let mut slots: std::collections::BTreeMap<usize, usize> = Default::default();
    for f in &vd.fragments {
        *slots.entry(f.material).or_default() += 1;
    }
    lines.push(format!(
        "gestalt {} ({} material slots, {} fragments by slot {:?}; drawn {}: {}; missing {:?}; UV set 1 {})",
        vd.gestalt_mesh_path,
        read.materials.len(),
        vd.fragments.len(),
        slots,
        frags.len(),
        frags.iter().map(|f| format!("{} (slot {})", f.name, f.material)).collect::<Vec<_>>().join(", "),
        missing,
        if read.mesh.uv1.is_empty() { "absent".to_string() } else { format!("{} vertices", read.mesh.uv1.len()) }
    ));
    let assets = crate::scene::SceneAssets::new(install.cooked.clone());
    let mut scene = Scene::empty("WeaponCensus", assets);
    let paths: Vec<Option<String>> = read.materials.iter().map(|m| m.and_then(|o| scene.add_material(&mut defs, &mut space, o).ok())).collect();
    let parent = paths.first().cloned().flatten().ok_or("the gun's slot 0 has no material")?;
    let library = MaterialLibrary::read(&mut defs, &mut space, &scene);
    let parts: Vec<(String, String, Vec<(String, [f32; 4])>)> =
        vd.parts.iter().map(|p| (p.slot.clone(), p.path.clone(), p.vectors.clone())).collect();
    let def = PaintDef::read(&mut defs, &mut space, &scene, &library, &parent, &parts);
    let mut cache = TextureCache::default();
    let defs_ref: &DefStore = &defs;
    let mut decode = |p: &str| crate::material::decode_texture(defs_ref, &scene, &library, p);
    let slot_list: Vec<usize> = frags.iter().map(|f| f.material).collect();
    let names: Vec<String> = frags.iter().map(|f| f.name.clone()).collect();
    let paint = GunPaint::build(
        def,
        &slot_list,
        &names,
        &scene,
        &library,
        vd.weapon_type.as_deref().unwrap_or(""),
        read.mesh.uv1.clone(),
        &mut cache,
        &mut decode,
    );
    lines.extend(paint.census_lines());
    Ok(lines)
}

// ------------------------------------------------------------------------------------------------------ the GPU

/// The gun's entry points, added to the skin shader's module (`crate::anim::gpu::skin_shader_source`), so the globals,
/// the colour output and the lighting modules are the skin shader's own. `fs_gun`'s lighting mirrors `fs_main`'s rule
/// (sun, sky, run-time lights, light environment, dynamic shadow, fog); a change there must be mirrored here.
///
/// `GunPaint.v`: 0 `p_DColor`; 1-9 zones A, B, C x (Shadow, Midtone, Hilight); 10 (highlights, shadows intensity);
/// 11 detail channel mask; 12-15 pattern colour, channel scale, scale-position, (channels, replace); 16-19 the same
/// for the decal; 20 (decal rotate, full-colour decal, pattern on, decal on); 21-22 reflect colour, channel scale;
/// 23 (reflect colour scale, reflection on, diffuse scale, normal on); 24 (emissive colour, on); 25 (detail on,
/// emissive clamp, normal z factor).
pub const SHADER: &str = r#"
// Lane V1-WEAPMAT: the gun's paint (crate::weapon::material).
struct GunPaint {
    v: array<vec4<f32>, 26>,
};
@group(1) @binding(4) var gun_masks: texture_2d<f32>;
@group(1) @binding(5) var gun_detail: texture_2d<f32>;
@group(1) @binding(6) var gun_normal: texture_2d<f32>;
@group(1) @binding(7) var gun_pattern: texture_2d<f32>;
@group(1) @binding(8) var gun_decal: texture_2d<f32>;
@group(1) @binding(9) var gun_env: texture_2d<f32>;
@group(1) @binding(10) var gun_pattern_sampler: sampler;
@group(1) @binding(11) var gun_decal_sampler: sampler;
@group(1) @binding(12) var<uniform> paint: GunPaint;

struct GunOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) world: vec3<f32>,
    @location(3) uv1: vec2<f32>,
};

@vertex
fn vs_gun(@location(0) position: vec4<f32>, @location(1) normal: vec4<f32>, @location(2) uv: vec2<f32>,
          @location(3) uv1: vec2<f32>) -> GunOut {
    var out: GunOut;
    out.clip = globals.view_proj * vec4<f32>(position.xyz, 1.0);
    out.normal = normal.xyz;
    out.uv = uv;
    out.world = position.xyz;
    out.uv1 = uv1;
    return out;
}

fn gun_select(t: vec3<f32>, m: vec3<f32>) -> vec3<f32> {
    let n = m.x + m.y + m.z;
    if (n > 0.5 && n < 1.5) {
        return vec3<f32>(dot(t, m));
    }
    return t * m;
}

fn gun_weight(mask: vec3<f32>, s: vec4<f32>) -> f32 {
    let w = mask * s.xyz;
    return clamp(dot(w, w), 0.0, 1.0);
}

fn gun_layer(c: vec3<f32>, tint: vec3<f32>, amount: vec3<f32>, replace: f32) -> vec3<f32> {
    let multiplied = c * (vec3<f32>(1.0) + (tint - vec3<f32>(1.0)) * amount);
    let replaced = c + (tint - c) * amount;
    return mix(multiplied, replaced, replace);
}

fn gun_decal_uv(uv1: vec2<f32>, sp: vec4<f32>, rotate: f32) -> vec2<f32> {
    let a = rotate * 3.14159265358979;
    let s = sin(a);
    let c = cos(a);
    let x = uv1.x + sp.z - 0.5;
    let y = uv1.y + sp.w - 0.5;
    let rx = c * x - s * y + 0.5;
    let ry = s * x + c * y + 0.5;
    return vec2<f32>(rx * sp.x + (1.0 - sp.x) * 0.5, ry * sp.y + (1.0 - sp.y) * 0.5);
}

@fragment
fn fs_gun(in: GunOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    // Derivatives and samples first, in uniform control flow.
    let dp1 = dpdx(in.world);
    let dp2 = dpdy(in.world);
    let duv1 = dpdx(in.uv);
    let duv2 = dpdy(in.uv);
    let w = fract(in.uv);
    let halfv = vec2<f32>(1.0, 0.5);
    let hl = textureSampleGrad(gun_masks, section_sampler, vec2<f32>(w.x, w.y * 0.5), duv1 * halfv, duv2 * halfv);
    let mask = textureSampleGrad(gun_masks, section_sampler, vec2<f32>(w.x, w.y * 0.5 + 0.5), duv1 * halfv, duv2 * halfv).rgb;
    let detail_t = textureSample(gun_detail, section_sampler, in.uv);
    let normal_t = textureSample(gun_normal, section_sampler, in.uv);
    let psp = paint.v[14];
    let pattern_t = textureSample(gun_pattern, gun_pattern_sampler, in.uv1 * psp.xy + psp.zw);
    let decal_t = textureSample(gun_decal, gun_decal_sampler, gun_decal_uv(in.uv1, paint.v[18], paint.v[20].x));

    // The zones over p_DColor (tools/weapon_paint_model.py).
    let high = clamp(hl.r * paint.v[10].x, 0.0, 1.0);
    let low = clamp(hl.g * paint.v[10].y, 0.0, 1.0);
    var c = paint.v[0].rgb;
    for (var z = 0u; z < 3u; z = z + 1u) {
        let tone = mix(mix(paint.v[2u + 3u * z].rgb, paint.v[3u + 3u * z].rgb, high), paint.v[1u + 3u * z].rgb, low);
        c = mix(c, tone, mask[z]);
    }
    if (paint.v[20].z > 0.5) {
        let tint = gun_select(pattern_t.rgb, paint.v[15].rgb) * paint.v[12].rgb;
        c = gun_layer(c, tint, vec3<f32>(gun_weight(mask, paint.v[13])), paint.v[15].w);
    }
    if (paint.v[20].w > 0.5) {
        let rgb = gun_select(decal_t.rgb, paint.v[19].rgb);
        let full = paint.v[20].y;
        let dc = paint.v[16].rgb;
        let tint = dc + (dc * rgb - dc) * full;
        let weight = gun_weight(mask, paint.v[17]);
        let amount = rgb * weight + (vec3<f32>(weight * decal_t.a) - rgb * weight) * full;
        c = gun_layer(c, tint, amount, paint.v[19].w);
    }
    if (paint.v[25].x > 0.5) {
        c = c * dot(detail_t, paint.v[11]);
    } else {
        c = c * 0.5;
    }

    // The normal: the per-pixel tangent frame from the derivatives (module notes).
    var n = in.normal;
    if (!front) {
        n = -n;
    }
    let len = length(n);
    var unit = vec3<f32>(0.0, 0.0, 1.0);
    if (len > 0.0) {
        unit = n / len;
    }
    let p2 = cross(dp2, unit);
    let p1 = cross(unit, dp1);
    var t = p2 * duv1.x + p1 * duv2.x;
    var b = p2 * duv1.y + p1 * duv2.y;
    let m2 = max(dot(t, t), dot(b, b));
    let frame_ok = m2 > 1e-20;
    if (frame_ok) {
        let k = inverseSqrt(m2);
        t = t * k;
        b = b * k;
    }
    if (paint.v[23].w > 0.5 && frame_ok && len > 0.0) {
        let nx = normal_t.r * 2.0 - 1.0;
        let ny = normal_t.g * 2.0 - 1.0;
        let nz = sqrt(max(1.0 - nx * nx - ny * ny, 0.0)) * paint.v[25].z;
        let shaded = t * nx + b * ny + unit * nz;
        if (length(shaded) > 0.0) {
            unit = normalize(shaded);
        }
    }

    // The environment term (the tangent-space reflection's x and y).
    let to_eye = globals.camera.xyz - in.world;
    if (paint.v[23].y > 0.5 && frame_ok && length(to_eye) > 0.0) {
        let r = reflect(-normalize(to_eye), unit);
        let rt = vec2<f32>(dot(r, t), dot(r, b));
        let env = textureSampleLevel(gun_env, section_sampler, rt, 0.0).rgb;
        let refl = env * paint.v[21].rgb * gun_weight(mask, paint.v[22]);
        c = c + refl + (refl * c - refl) * paint.v[23].x;
    }

    // Lighting: fs_main's rule (crate::anim::gpu), no material specular (the paint reading).
    var sun = vec3<f32>(0.0);
    if (len > 0.0) {
        sun = globals.sun.rgb * max(dot(unit, normalize(globals.sun_dir.xyz)), 0.0);
    }
    let sky = mix(globals.sky_lower.rgb, globals.sky_upper.rgb, unit.z * 0.5 + 0.5);
    let rt_light = dynamic_lights(in.world, unit, to_eye, true, vec4<f32>(0.0), vec3<f32>(0.0));
    let dyn_visible = dyn_shadow(in.world, n);
    let sun_visible = dyn_shadow_sun(1.0, dyn_visible);
    let shadow_factor = dyn_shadow_modulate(dyn_visible, 1.0);
    let light = (sky + sun * sun_visible + rt_light.diffuse + light_environment(unit)) * globals.params.x;
    var lit = c * paint.v[23].z * light * shadow_factor;
    if (paint.v[24].w > 0.5) {
        lit = lit + min(paint.v[24].rgb * normal_t.b, vec3<f32>(paint.v[25].y));
    }
    return colour_output(vec4<f32>(fog_apply(lit, in.world, 0.0), 1.0));
}
"#;

/// A texture address mode as UE3's public `TextureAddress` order (module notes).
fn address(mode: u8) -> wgpu::AddressMode {
    match mode {
        1 => wgpu::AddressMode::ClampToEdge,
        2 => wgpu::AddressMode::MirrorRepeat,
        _ => wgpu::AddressMode::Repeat,
    }
}

/// The gun's paint on the GPU: its pipeline, UV set 1 buffer and bind group, drawing the painted sections of a
/// [`SkinnedMesh`] with that mesh's globals and skinned vertices.
pub struct GunLook {
    pipeline: wgpu::RenderPipeline,
    uv1: wgpu::Buffer,
    group: wgpu::BindGroup,
    _uniform: wgpu::Buffer,
    /// (first index, index count) of each painted section.
    ranges: Vec<(u32, u32)>,
}

impl GunLook {
    /// Builds the look for `mesh` (the gun, uploaded with `vertex_count` vertices) drawing into `format` targets;
    /// `views` are the decoded textures per [`PAINT_TEXTURES`] (none: a white placeholder, its term off).
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        mesh: &SkinnedMesh,
        vertex_count: usize,
        paint: &GunPaint,
        views: [Option<&wgpu::TextureView>; 6],
        ranges: Vec<(u32, u32)>,
    ) -> Result<GunLook, String> {
        let (globals_layout, _, _, _, _, index_count) = mesh.draw_parts();
        if ranges.iter().any(|&(f, n)| f.checked_add(n).is_none_or(|e| e > index_count)) {
            return Err("a painted section is past the gun's indices".into());
        }
        let source = crate::anim::gpu::skin_shader_source(format) + SHADER;
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("gun paint"),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });
        let tex = |binding: u32| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let samp = |binding: u32| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("gun paint"),
            entries: &[
                samp(1),
                tex(4),
                tex(5),
                tex(6),
                tex(7),
                tex(8),
                tex(9),
                samp(10),
                samp(11),
                wgpu::BindGroupLayoutEntry {
                    binding: 12,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let sampler_with = |u: wgpu::AddressMode, v: wgpu::AddressMode| {
            device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("gun paint"),
                address_mode_u: u,
                address_mode_v: v,
                address_mode_w: wgpu::AddressMode::Repeat,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::MipmapFilterMode::Linear,
                ..Default::default()
            })
        };
        let modes = |name: &str| {
            paint.def.addresses.iter().find(|(n, _)| n == name).map_or([0, 0], |(_, m)| *m)
        };
        let repeat = sampler_with(wgpu::AddressMode::Repeat, wgpu::AddressMode::Repeat);
        let [pu, pv] = modes("p_Pattern");
        let pattern_sampler = sampler_with(address(pu), address(pv));
        let [du, dv] = modes("p_Decal");
        let decal_sampler = sampler_with(address(du), address(dv));
        let white = crate::render::upload_rgba(device, queue, &[(1, 1, &[255, 255, 255, 255][..])], false)
            .create_view(&Default::default());
        let uniform_bytes: Vec<u8> = paint.uniform.iter().flatten().flat_map(|f| f.to_le_bytes()).collect();
        if paint.uniform.len() != PAINT_VEC4S {
            return Err("the paint uniform has the wrong size".into());
        }
        let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("gun paint"),
            contents: &uniform_bytes,
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let view = |i: usize| wgpu::BindingResource::TextureView(views[i].unwrap_or(&white));
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("gun paint"),
            layout: &layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&repeat) },
                wgpu::BindGroupEntry { binding: 4, resource: view(0) },
                wgpu::BindGroupEntry { binding: 5, resource: view(1) },
                wgpu::BindGroupEntry { binding: 6, resource: view(2) },
                wgpu::BindGroupEntry { binding: 7, resource: view(3) },
                wgpu::BindGroupEntry { binding: 8, resource: view(4) },
                wgpu::BindGroupEntry { binding: 9, resource: view(5) },
                wgpu::BindGroupEntry { binding: 10, resource: wgpu::BindingResource::Sampler(&pattern_sampler) },
                wgpu::BindGroupEntry { binding: 11, resource: wgpu::BindingResource::Sampler(&decal_sampler) },
                wgpu::BindGroupEntry { binding: 12, resource: uniform.as_entire_binding() },
            ],
        });
        let uv1_data: Vec<f32> = if paint.uv1.len() == vertex_count {
            paint.uv1.iter().flatten().copied().collect()
        } else {
            vec![0.0; vertex_count * 2]
        };
        let uv1 = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("gun uv1"),
            contents: &uv1_data.iter().flat_map(|f| f.to_le_bytes()).collect::<Vec<u8>>(),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("gun paint"),
            bind_group_layouts: &[Some(globals_layout), Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("gun paint"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_gun"),
                compilation_options: Default::default(),
                buffers: &[
                    Some(wgpu::VertexBufferLayout {
                        array_stride: crate::anim::gpu::OUT_VERTEX_BYTES,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4],
                    }),
                    // The skin mesh's UV buffer: set 0 then set 1 per vertex (decision 2026-12-14-06); set 0 read here.
                    Some(wgpu::VertexBufferLayout {
                        array_stride: crate::anim::gpu::UV_VERTEX_BYTES,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &wgpu::vertex_attr_array![2 => Float32x2],
                    }),
                    Some(wgpu::VertexBufferLayout {
                        array_stride: 8,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &wgpu::vertex_attr_array![3 => Float32x2],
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
                module: &module,
                entry_point: Some("fs_gun"),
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
        Ok(GunLook { pipeline, uv1, group, _uniform: uniform, ranges })
    }

    /// Draws the painted sections of `mesh` into a pass the caller owns (after the mesh's `skin` and `set_view`).
    pub fn draw_in(&self, pass: &mut wgpu::RenderPass<'_>, mesh: &SkinnedMesh) {
        let (_, globals_group, out, uvs, indices, _) = mesh.draw_parts();
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, globals_group, &[]);
        pass.set_bind_group(1, &self.group, &[]);
        pass.set_vertex_buffer(0, out.slice(..));
        pass.set_vertex_buffer(1, uvs.slice(..));
        pass.set_vertex_buffer(2, self.uv1.slice(..));
        pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
        for &(first, count) in &self.ranges {
            pass.draw_indexed(first..first + count, 0, 0..1);
        }
    }
}

#[cfg(test)]
#[path = "material_tests.rs"]
mod tests;
