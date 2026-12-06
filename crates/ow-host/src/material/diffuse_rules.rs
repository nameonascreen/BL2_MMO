//! Owner: lane V0-GREY. The diffuse inferences `tools/prepare_level.py` kept as inspected, per-material tables,
//! ported as package rules (no material or texture names), and the report of what is still drawn without a texture
//! and why.
//!
//! AI-assisted (Claude Code). BL2_MMO fork. Decision: `docs/decisions/2026-12/2026-12-06-*-v0-grey-*`.
//!
//! **The rules**, run after [`crate::material::diffuse_source`] has found nothing (they never replace a named
//! diffuse, an unnamed `_Dif` sample, or a sole cooked `_Dif`):
//!
//! 1. **Colour/luminosity masters** ([`is_hls`]): a chain that names both a `Color` and a `Luminosity` texture
//!    parameter combines a hue/saturation atlas and a luminosity atlas in its (stripped) graph. Neither is a base
//!    colour: the luminosity atlas drawn as one is the neon green/magenta the tool's `REGULAR_DIFFUSE_FALLBACKS`
//!    comment describes, and before this lane the sole-cooked-texture rule picked exactly that atlas. Such a material
//!    takes the diffuse of the one other scene material of the same package with the same object name
//!    ([`DiffuseSource::Sibling`]), the tool's `same_package_regular_diffuse_fallback_v1` without its name table; with
//!    none, it is left untextured ([`Reason::ColourLuminosity`]). The combine itself is not reconstructed.
//! 2. **First cooked `_Dif`** ([`first_cooked_dif`]): an opaque material whose cooked texture list holds
//!    several `_Dif` textures takes the first one in list order, after leaving out any that its chain binds under a
//!    named parameter of another purpose (the icicles' glow texture). This is the rule behind every entry of the
//!    tool's `INSPECTED_COLOR_FALLBACKS`: on Sanctuary it gives the texture the tool's inspector chose for each of
//!    them (moon base, chemical tank, glacier, ice road, icicles, distant mountains and snow, the terrain layers). Why
//!    the list order puts the base colour first is not known: the list is the compiled resource's texture order, and
//!    reading it as "base colour first" is UNVERIFIED (fitted to those inspected choices, not to the graph; it differs
//!    from the inspector on one terrain layer, `Mat_SolidSnow`, where the tool chose the second `_Dif`). The
//!    tool applied its table to opaque materials only, and so does this rule: on Sanctuary's masked materials it would
//!    pick a lens flare for two eye lenses and a smoke overlay for a rock, so they stay untextured
//!    ([`Reason::SeveralDif`]).
//!
//! **Not ported**, because they are colour calibrations or channel recipes and not diffuse inferences: the tool's
//! `INSPECTED_SCENE_MATERIAL_RECIPES` (emissive layers, a mask palette for the world map), tints and emissive scales.
//!
//! Status: UNVERIFIED as the game's look; checked only against the tool's inspected choices.

use ow_core::OrderedMap;

use crate::draw::{Channel, DrawPlan, channel_for_parameter, pick_diffuse};
use crate::material::{Blend, DiffuseSource, MaterialInfo, MaterialLibrary, is_diffuse_name};
use crate::scene::{Scene, SceneMaterial};

/// The parameter names of a colour/luminosity master (rule 1), folded.
const HLS_PARAMETERS: [&str; 2] = ["color", "luminosity"];

/// Whether `material`'s chain names both a `Color` and a `Luminosity` texture parameter (rule 1).
pub fn is_hls(material: &SceneMaterial) -> bool {
    HLS_PARAMETERS.iter().all(|want| {
        material
            .textures
            .iter()
            .any(|t| t.parameter.as_deref().is_some_and(|p| p.eq_ignore_ascii_case(want)))
    })
}

/// The textures `material`'s chain binds under a named parameter that is not a diffuse one: what the graph uses them
/// for is named, and it is not the base colour. The tool's unnamed sample names
/// (`MaterialExpressionTextureSampleParameter2D_<n>`) name nothing and do not count.
pub fn claimed_textures(material: &SceneMaterial) -> Vec<&str> {
    material
        .textures
        .iter()
        .filter(|t| {
            t.parameter.as_deref().is_some_and(|p| {
                channel_for_parameter(p) != Some(Channel::Diffuse)
                    && !p.to_ascii_lowercase().starts_with("materialexpressiontexturesampleparameter2d_")
            })
        })
        .map(|t| t.path.as_str())
        .collect()
}

/// The distinct `_Dif` `Texture2D`s of `info`'s cooked list, in list order.
fn cooked_difs<'a>(info: &'a MaterialInfo, class_of: &dyn Fn(&str) -> Option<String>) -> Vec<&'a str> {
    let mut out: Vec<&str> = Vec::new();
    for t in &info.cooked_textures {
        if is_diffuse_name(t) && class_of(t).as_deref() == Some("Engine.Texture2D") && !out.contains(&t.as_str()) {
            out.push(t);
        }
    }
    out
}

/// Rule 2: the first `_Dif` `Texture2D` of the cooked list that the chain does not claim, for an opaque material whose
/// list holds more than one distinct `_Dif` (a sole one is the existing rule's).
pub fn first_cooked_dif(
    material: &SceneMaterial,
    info: &MaterialInfo,
    class_of: &dyn Fn(&str) -> Option<String>,
) -> Option<String> {
    if info.blend != Blend::Opaque {
        return None;
    }
    let difs = cooked_difs(info, class_of);
    if difs.len() < 2 {
        return None;
    }
    let claimed = claimed_textures(material);
    difs.into_iter()
        .find(|t| !claimed.iter().any(|c| c.eq_ignore_ascii_case(t)))
        .map(str::to_string)
}

/// The rules for one material, after [`crate::material::diffuse_source`]: rule 1 clears what the cooked-list rules
/// picked for a colour/luminosity master (its sibling is found later, [`resolve_siblings`]); rule 2 fills a `None`.
pub fn refine(material: &SceneMaterial, info: &mut MaterialInfo, class_of: &dyn Fn(&str) -> Option<String>) {
    if is_hls(material) {
        if matches!(info.diffuse, DiffuseSource::CookedDif(_) | DiffuseSource::CookedSole(_)) {
            info.diffuse = DiffuseSource::None;
        }
        return;
    }
    if info.diffuse == DiffuseSource::None
        && let Some(t) = first_cooked_dif(material, info, class_of)
    {
        info.diffuse = DiffuseSource::CookedFirstDif(t);
    }
}

/// `(package, object name)` of a material path: its first and last dotted components.
fn package_and_name(path: &str) -> Option<(&str, &str)> {
    let (package, _) = path.split_once('.')?;
    let (_, name) = path.rsplit_once('.')?;
    Some((package, name))
}

/// The texture a material is drawn with by the parameter rule or a fallback rule, every candidate taken as decodable.
fn drawn_texture(scene: &Scene, library: &MaterialLibrary, path: &str) -> Option<String> {
    let material = scene.materials.get(path)?;
    match library.materials.get(path).map(|i| &i.diffuse) {
        Some(DiffuseSource::Named) | None => pick_diffuse(material),
        Some(source) => source.texture().map(str::to_string),
    }
}

/// Rule 1's second half, once every material is read: each colour/luminosity master with no diffuse takes the
/// texture of the one other scene material of its package with its object name that has one (not itself a master).
pub fn resolve_siblings(library: &mut MaterialLibrary, scene: &Scene) {
    let mut found: Vec<(String, DiffuseSource)> = Vec::new();
    for (path, info) in library.materials.iter() {
        let Some(material) = scene.materials.get(path.as_str()) else { continue };
        if info.diffuse != DiffuseSource::None || !is_hls(material) {
            continue;
        }
        let Some((package, name)) = package_and_name(path) else { continue };
        let siblings: Vec<(&str, String)> = scene
            .materials
            .iter()
            .filter(|(other, m)| {
                other.as_str() != path.as_str()
                    && !is_hls(m)
                    && package_and_name(other).is_some_and(|(p, n)| {
                        p.eq_ignore_ascii_case(package) && n.eq_ignore_ascii_case(name)
                    })
            })
            .filter_map(|(other, _)| drawn_texture(scene, library, other).map(|t| (other.as_str(), t)))
            .collect();
        if let [(other, texture)] = siblings.as_slice() {
            found.push((
                path.clone(),
                DiffuseSource::Sibling { material: (*other).to_string(), texture: texture.clone() },
            ));
        }
    }
    for (path, source) in found {
        if let Some(info) = library.materials.get_mut(&path) {
            info.diffuse = source;
        }
    }
}

/// Why a section is drawn without a texture.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Reason {
    /// The section names no material (a null reference or an import that does not resolve): UE3 would draw its
    /// default material.
    NoMaterial,
    /// The material is not in the scene's materials.
    UnknownMaterial,
    /// The material's chain could not be read (its error is in the library).
    Unread,
    /// Drawn with an unconnected `DiffuseColor` input's constant, as the graph says: not a missing texture.
    Constant,
    /// A colour/luminosity master with no same-named sibling (rule 1); the combine is the stripped graph's.
    ColourLuminosity,
    /// The cooked list holds textures, but none a rule takes as a base colour (packed masks, normals, cubes, or a
    /// blended material's overlays).
    OnlyAuxiliary,
    /// The cooked list is empty and there is no constant: the base colour is the stripped graph's (a vertex colour,
    /// a parameter or arithmetic).
    NoTextures,
    /// A masked or blended material whose cooked list holds several `_Dif` textures: rule 2 is fitted on opaque
    /// materials only.
    SeveralDif,
    /// A blended material with neither a diffuse nor a constant: not drawn at all (`PlanStats::blended_skipped`).
    BlendedSkipped,
}

impl Reason {
    pub fn label(self) -> &'static str {
        match self {
            Reason::NoMaterial => "section names no material",
            Reason::UnknownMaterial => "material not in the scene",
            Reason::Unread => "material chain unread",
            Reason::Constant => "unconnected DiffuseColor constant (drawn as that colour)",
            Reason::ColourLuminosity => "colour/luminosity master without a same-named sibling",
            Reason::SeveralDif => "masked or blended with several cooked _Dif (rule 2 is opaque only)",
            Reason::OnlyAuxiliary => "cooked list holds no base-colour texture",
            Reason::NoTextures => "no texture anywhere in the chain or cooked list",
            Reason::BlendedSkipped => "blended with no diffuse (not drawn)",
        }
    }
}

/// What kind of geometry a batch draws, by [`crate::draw::DrawPlan`]'s mesh naming (`bsp_mesh` and `terrain_mesh`).
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    StaticMesh,
    Bsp,
    /// Terrain layers are lane V2-TERRAINLAYERS'.
    Terrain,
}

impl Kind {
    fn of(mesh_path: &str) -> Kind {
        if mesh_path.starts_with("BSP ") {
            Kind::Bsp
        } else if mesh_path.ends_with(" (terrain)") {
            Kind::Terrain
        } else {
            Kind::StaticMesh
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Kind::StaticMesh => "static mesh",
            Kind::Bsp => "BSP",
            Kind::Terrain => "terrain",
        }
    }
}

/// The reason a material slot is untextured, or `None` when it has a texture (or is the sky).
pub fn slot_reason(
    scene: &Scene,
    library: &MaterialLibrary,
    path: &str,
    diffuse_empty: bool,
    constant: bool,
    sky: bool,
) -> Option<Reason> {
    if sky || !diffuse_empty {
        return None;
    }
    if constant {
        return Some(Reason::Constant);
    }
    let Some(material) = scene.materials.get(path) else {
        return Some(Reason::UnknownMaterial);
    };
    let Some(info) = library.materials.get(path) else {
        return Some(Reason::Unread);
    };
    if info.error.is_some() && info.cooked_textures.is_empty() {
        return Some(Reason::Unread);
    }
    if is_hls(material) {
        return Some(Reason::ColourLuminosity);
    }
    let class_of = |t: &str| library.texture(scene, t).map(|t| t.class);
    if info.blend != Blend::Opaque && cooked_difs(info, &class_of).len() > 1 {
        return Some(Reason::SeveralDif);
    }
    if !info.blend.writes_depth() {
        return Some(Reason::BlendedSkipped);
    }
    if info.cooked_textures.is_empty() && material.textures.is_empty() {
        return Some(Reason::NoTextures);
    }
    Some(Reason::OnlyAuxiliary)
}

/// The untextured section instances of a plan, by kind and reason, with the materials behind each.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Default)]
pub struct UntexturedReport {
    /// Section instances drawn with a texture, by kind.
    pub textured: OrderedMap<Kind, usize>,
    /// `(kind, reason)` to section instances and the material paths (`-` for none), first-seen order.
    pub untextured: OrderedMap<(Kind, Reason), (usize, Vec<String>)>,
    /// Blended section instances not batched (`PlanStats::blended_skipped`); their materials are in `untextured`
    /// under [`Reason::BlendedSkipped`] with a count of 0 where no instance of them was batched.
    pub blended_skipped: usize,
}

impl UntexturedReport {
    /// The report of `plan`, built from `scene` with `library`.
    pub fn of(plan: &DrawPlan, scene: &Scene, library: &MaterialLibrary) -> UntexturedReport {
        let mut report = UntexturedReport { blended_skipped: plan.stats.blended_skipped, ..Default::default() };
        let mut entries: Vec<((Kind, Reason), usize, String)> = Vec::new();
        for batch in &plan.batches {
            let Some(mesh) = plan.meshes.get(batch.key.mesh as usize) else { continue };
            let kind = Kind::of(&mesh.path);
            let count = batch.instances.len();
            let slot = batch.key.material.and_then(|i| plan.slots.get(i as usize));
            let reason = match slot {
                None => Some((Reason::NoMaterial, String::from("-"))),
                Some(s) => slot_reason(scene, library, &s.path, s.diffuse.is_empty(), s.constant.is_some(), s.sky.is_some())
                    .map(|r| (r, s.path.clone())),
            };
            match reason {
                None => match report.textured.get_mut(&kind) {
                    Some(n) => *n += count,
                    None => {
                        report.textured.insert(kind, count);
                    }
                },
                Some((r, path)) => entries.push(((kind, r), count, path)),
            }
        }
        // Blended materials with nothing to draw are left out of the batches; list them by slot.
        for s in &plan.slots {
            if !s.blend.writes_depth() && s.sky.is_none() && s.constant.is_none() && s.diffuse.is_empty() {
                entries.push(((Kind::StaticMesh, Reason::BlendedSkipped), 0, s.path.clone()));
            }
        }
        entries.sort_by(|a, b| a.0.cmp(&b.0));
        for (key, count, path) in entries {
            if !report.untextured.contains_key(&key) {
                report.untextured.insert(key, (0, Vec::new()));
            }
            let Some(entry) = report.untextured.get_mut(&key) else { continue };
            entry.0 += count;
            if !entry.1.contains(&path) {
                entry.1.push(path);
            }
        }
        if let Some(e) = report.untextured.get_mut(&(Kind::StaticMesh, Reason::BlendedSkipped)) {
            e.0 = report.blended_skipped;
        }
        report
    }

    /// Untextured section instances and distinct materials, the drawn-as-a-constant ones left out (they draw what the
    /// graph says).
    pub fn totals(&self) -> (usize, usize) {
        let mut materials: Vec<&str> = Vec::new();
        let mut instances = 0;
        for ((_, reason), (count, paths)) in self.untextured.iter() {
            if *reason == Reason::Constant {
                continue;
            }
            instances += count;
            for p in paths {
                if !materials.contains(&p.as_str()) {
                    materials.push(p);
                }
            }
        }
        (instances, materials.len())
    }

    /// One line per `(kind, reason)`, then the materials of each.
    pub fn lines(&self) -> Vec<String> {
        let (instances, materials) = self.totals();
        let textured: Vec<String> =
            self.textured.iter().map(|(kind, n)| format!("{n} {}", kind.label())).collect();
        let mut out = vec![format!(
            "untextured: {instances} section instances, {materials} materials without a texture (constants left out); \
             textured: {}",
            textured.join(", ")
        )];
        for ((kind, reason), (count, paths)) in self.untextured.iter() {
            out.push(format!("untextured {}: {count} instances, {} materials: {}", kind.label(), paths.len(), reason.label()));
            for p in paths {
                out.push(format!("untextured   {p}"));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests;
