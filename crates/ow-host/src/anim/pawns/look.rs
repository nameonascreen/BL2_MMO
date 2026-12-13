//! Owner: lane V2-PAWNS (BL2_MMO fork, visual parity plan). How each section of a pawn's mesh is drawn: its
//! material's diffuse, picked by the static meshes' rule (`crate::draw::MaterialSlot`, the tool's candidate order and
//! lane V0-GREY's package rules through the [`MaterialLibrary`]), then decoded through the same texture source the
//! scene uses (`crate::material::decode_texture`), a candidate that does not decode giving way to the next as
//! `crate::render` does.
//!
//! AI-assisted (Claude Code).
//!
//! **What a section gets.** A texture when a candidate decodes; the material's unconnected `DiffuseColor` constant as
//! a tint when the library gives one; else the pawn's flat colour (counted as untextured, with the reason). A masked
//! material keeps its opacity-mask clip. A blended material (translucent, additive, modulate) is not drawn: the pawn
//! pass is opaque, and drawing it opaque would hide what is behind it (counted). Character colour parameters (skin and
//! gear tints) are lane V1-CHARMAT's: its hook below fills [`SectionChoice::character`] (`crate::anim::materials`).

use ow_core::DetMap;

use crate::draw::{MaterialSlot, pick_from};
use crate::material::{Blend, MaterialLibrary};
use crate::scene::Scene;

/// What one section of a pawn draws with.
#[derive(Debug, Clone, PartialEq)]
pub struct SectionChoice {
    pub first_index: u32,
    pub index_count: u32,
    /// Index into the layer's decoded textures.
    pub texture: Option<usize>,
    pub tint: [f32; 3],
    pub clip: f32,
    pub outcome: Outcome,
    /// Lane V1-SPEC hook: the specular colour and power, and its texture's index into the layer's decoded textures.
    pub specular: [f32; 4],
    pub specular_texture: Option<usize>,
    /// Lane V1-CHARMAT hook: the normal map and colour zones (`crate::anim::materials::choose`).
    pub character: crate::anim::materials::CharSection,
    /// BL2_MMO fork (decision 2026-12-13-03): the material is unlit (`MLM_Unlit`): its colour is drawn as is.
    pub unlit: bool,
}

/// Why a section looks as it does (the report counts these).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Outcome {
    Textured,
    /// The material's unconnected `DiffuseColor` constant.
    Constant,
    /// Not drawn: a blended material.
    Blended,
    /// Drawn in the flat colour: why.
    Untextured(String),
    /// BL2_MMO fork (decision 2026-12-13-03): an unlit material with no texture, drawn in its named colour
    /// parameter.
    UnlitColour(String),
}

impl Outcome {
    pub fn label(&self) -> String {
        match self {
            Outcome::Textured => "textured".into(),
            Outcome::Constant => "diffuse constant".into(),
            Outcome::Blended => "not drawn (blended material)".into(),
            Outcome::Untextured(why) => format!("flat colour ({why})"),
            Outcome::UnlitColour(name) => format!("unlit colour ({name})"),
        }
    }
}

/// The decoded textures the layer uploads, shared by every pawn (one decode per path).
#[derive(Default)]
pub struct TextureCache {
    pub decoded: Vec<ow_assets::texture::TextureAsset>,
    by_path: DetMap<String, Option<usize>>,
    pub failed: usize,
    /// Lane V1-CHARMAT hook: decoded indices uploaded linear whatever their tags say (normal maps, V1-NORMAL's rule).
    pub force_linear: std::collections::BTreeSet<usize>,
}

impl TextureCache {
    /// The paths that decoded (kept after the upload drops the decoded data).
    pub fn decoded_count(&self) -> usize {
        self.by_path.values().filter(|v| v.is_some()).count()
    }

    /// The decoded index of `path` (decoded once; `None` when it does not decode). Lane V1-CHARMAT and V1-WEAPMAT
    /// hooks: crate-visible, so the character materials and the gun's paint textures share the view model's cache.
    pub(crate) fn fetch(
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
                self.failed += 1;
                None
            }
        };
        self.by_path.insert(path.to_string(), got);
        got
    }
}

/// BL2_MMO fork (decision 2026-12-13-03): the vector parameters that give an untextured unlit material its colour,
/// first found wins. `p_EyeColorA` is the first and brightest of `Master_HyperionEye`'s five eye colours (the
/// robots' eye lenses); the master's graph is stripped, so how the five and its gradient textures combine is not
/// read: a reading of the parameter name, UNVERIFIED.
pub const UNLIT_COLOURS: &[&str] = &["p_EyeColorA"];

/// The choice for each of `sections` (`(material path, first index, index count)`), `flat` the pawn's own colour.
pub fn choose(
    sections: &[(Option<String>, u32, u32)],
    scene: &Scene,
    library: &MaterialLibrary,
    flat: [f32; 3],
    cache: &mut TextureCache,
    decode: &mut dyn FnMut(&str) -> Result<ow_assets::texture::TextureAsset, String>,
) -> Vec<SectionChoice> {
    sections
        .iter()
        .map(|(material, first_index, index_count)| {
            let mut c = SectionChoice {
                first_index: *first_index,
                index_count: *index_count,
                texture: None,
                tint: flat,
                clip: 0.0,
                outcome: Outcome::Untextured(String::new()),
                specular: [0.0; 4],
                specular_texture: None,
                character: Default::default(),
                unlit: false,
            };
            let Some(path) = material else {
                c.outcome = Outcome::Untextured("no material".into());
                return c;
            };
            let Some(read) = scene.materials.get(path.as_str()) else {
                c.outcome = Outcome::Untextured("material not read".into());
                return c;
            };
            let slot = MaterialSlot::of(path, read, Some(library));
            match slot.blend {
                Blend::Translucent | Blend::Additive | Blend::Modulate => {
                    c.outcome = Outcome::Blended;
                    return c;
                }
                Blend::Masked => c.clip = slot.clip,
                Blend::Opaque => {}
            }
            // Lane V1-SPEC hook: the material's specular (crate::material::specular), its texture through the cache.
            if slot.specular.lit() {
                let s = &slot.specular;
                c.specular = [s.colour[0], s.colour[1], s.colour[2], s.power];
                c.specular_texture = crate::material::specular::pick(s, &mut |p| cache.fetch(p, decode));
            }
            // Lane V1-CHARMAT hook: the normal map and colour zones (crate::anim::materials).
            c.character = crate::anim::materials::choose(path, &slot, scene, library, cache, decode);
            if let Some(constant) = slot.constant {
                c.tint = constant;
                c.outcome = Outcome::Constant;
                return c;
            }
            c.unlit = slot.unlit;
            if slot.diffuse.is_empty() {
                // Decision 2026-12-13-03: an unlit material with no texture takes its colour from a named vector
                // parameter of its chain ([`UNLIT_COLOURS`]).
                if slot.unlit
                    && let Some(chain) = library.params.materials.get(path.as_str())
                    && let Some((name, v)) = UNLIT_COLOURS.iter().find_map(|n| chain.vector(n).map(|v| (*n, v)))
                {
                    c.tint = [v[0], v[1], v[2]];
                    c.outcome = Outcome::UnlitColour(name.to_string());
                    return c;
                }
                if std::env::var_os("OW_MATERIAL_TRACE").is_some() {
                    eprintln!("material {path}: no diffuse candidate; read {read:?}");
                    eprintln!("material {path}: info {:?}", library.materials.get(path.as_str()));
                    eprintln!("material {path}: chain {:?}", library.params.materials.get(path.as_str()));
                }
                c.outcome = Outcome::Untextured("no diffuse candidate".into());
                return c;
            }
            let mut failed: Vec<String> = Vec::new();
            while let Some(pick) = pick_from(&slot.diffuse, &|p| !failed.iter().any(|f| f == p)) {
                let pick = pick.path.clone();
                match cache.fetch(&pick, decode) {
                    Some(i) => {
                        c.texture = Some(i);
                        // Lane V1-PARAMS hook: the material's parameter tint (crate::material::params).
                        c.tint = slot.tint;
                        c.outcome = Outcome::Textured;
                        return c;
                    }
                    None => failed.push(pick),
                }
            }
            c.outcome = Outcome::Untextured("no candidate decoded".into());
            c
        })
        .collect()
}
