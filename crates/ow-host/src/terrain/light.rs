//! Owner: lane V2-TERRAINLIGHT (BL2_MMO fork, visual parity plan). Terrain baked lighting: each `TerrainComponent`'s
//! light map and the dominant light's shadow map, applied by the terrain pass (`crate::terrain::layers` `fs_terrain`)
//! as the scene shader (`crate::render` `fs_main`) applies a static mesh component's.
//!
//! AI-assisted (Claude Code). Fitted to the installed packages with the repo's readers, not from any listing.
//! Decision: `docs/decisions/2026-12/2026-12-06-*-terrain-baked-lighting-*`.
//!
//! **Where it lives** (fitted on the 15 `TerrainComponent`s of Sanctuary's eight terrains, all in `Sanctuary_P` and
//! `Sanctuary_Land`). Each component (an export inside its `Terrain`) holds:
//! - in its tags, `ShadowMaps`: an array of `ShadowMap2D` references (one each on Sanctuary, every one carrying the
//!   dominant directional light's `LightGuid`), read as lane H9 reads a static mesh's
//!   ([`crate::lightmap::SceneLighting::sun_shadow_map`]: `Texture`, `CoordinateScale`, `CoordinateBias`,
//!   `bIsShadowFactorTexture`);
//! - in its untagged tail, after the bounds tree (a count, then 37 bytes per node: `tools/terrain_decode.py`), the
//!   same light map structure a static mesh component's LOD serializes ([`crate::lightmap::parse_light_map`]: a type
//!   word, the light GUIDs, then for type 2 three coefficient slots and the atlas UV scale and bias), then two words
//!   `(1, the component's own export index)` and the vertex array's header `(8, (SectionSizeX + 1) x (SectionSizeY +
//!   1))`. The tool had read the GUID array as "a u16 array with an opaque 14-byte stride" and the slots as "an opaque
//!   72-byte block"; read as GUIDs (16 bytes each) the type word 2 and count sit exactly where its array header was.
//!   [`read_component`] refuses a component unless the light map parses and both trailing checks hold: on Sanctuary
//!   all 15 do, all of type 2, slot 0 an `EnvironmentLightmap*` and slot 1 a `DominantBouncemap*` atlas, slot 2 empty.
//!
//! **How the atlas rectangle maps over the patches (UNVERIFIED).** On all 15 components both rectangles are `S x r +
//! 9` texels per axis (`S` the section size in patches, `r` the terrain's `StaticLightingResolution`, 4 where the tag is
//! absent, a class default inferred from this fit: Terrain_10 is the one terrain without the tag and the one whose
//! rectangles fit `r = 4`), and every light-map bias lands on a whole texel while every shadow-map bias lands half a
//! texel in. Comparing neighbouring components' atlas rows across their shared edge, the two agree over the texels
//! `2 .. S x r + 6` of each rectangle and not over the outer two on either side, a band symmetric about texels `4 ..
//! 4 + S x r`. The host reads that as: patch vertex `k` (from the section's base) at texel `4 + k x r`, with four texels
//! of expanded lighting and padding on each side, sampled at the texel centre. So, per axis, in the terrain's local
//! patch coordinate `x` (the mesh's local position):
//! - light map: `u = bias + scale x (4.5 + (x - base) x r) / (S x r + 9)`;
//! - shadow map: `u = bias + scale x (4 + (x - base) x r) / (S x r + 9)` (its bias already holds the half texel).
//!
//! Atlas U follows local X and V local Y (not transposed or flipped): **UNVERIFIED**, a host reading checked only by eye
//! in the captures. Each rectangle's size, and the bias's texel phase, are checked per component against its atlas's
//! `SizeX` / `SizeY` ([`RectFit`]); a component whose rectangle does not fit is not drawn lit (counted).
//!
//! **Drawing.** A blended terrain (the terrain pass) carries a table of up to [`MAX_COMPONENTS`] components: each its
//! patch rectangle, the two affine maps above, its coefficient scales and modes. `fs_terrain` picks the first
//! component whose rectangle holds the fragment's local position and lights it as `fs_main` lights a static mesh with
//! a texture light map: `indirect = c0 x scale0 + c1 x scale1`, the shadow texel as visibility (a distance field
//! thresholded at one half when `bIsShadowFactorTexture` is false, as on every Sanctuary shadow map; else the factor).
//! The terrain's atlases are its batch's lighting slot (`DrawPlan::lightings`), so all of a terrain's drawn components
//! must name the same three atlases; a component naming others is counted and drawn unlit, as is a per-vertex light
//! map (none on Sanctuary: its vertex order over the patches is not fitted). A terrain drawn by the scene pipeline
//! (single-layer, not blended) gets no table and stays sky-lit (counted). How the game combines the coefficients and
//! filters across components is **UNVERIFIED**.

use ow_core::OrderedMap;
use ow_defs::DefStore;
use ow_object::prefix::PropertyPrefix;
use ow_package::package::Package;
use ow_package::props::{self, NoArrayTypes, PropEntry, PropValue};

use crate::lightmap::{COEFFICIENTS, LightMap, RawLightMap, SceneLighting, ShadowMap};
use crate::scene::{ExportKey, Scene};

/// The most components one terrain's table holds; further components are counted and drawn unlit.
pub const MAX_COMPONENTS: usize = 16;
/// Texels of expanded lighting and padding on each side of a component's rectangle (module notes; UNVERIFIED).
pub const PADDING: u32 = 4;
/// `StaticLightingResolution` where the terrain does not serialize it (module notes; UNVERIFIED class default).
pub const DEFAULT_RESOLUTION: u32 = 4;
/// Bytes of one bounds tree node in a component's tail (`tools/terrain_decode.py` `decode_component`).
pub const NODE_BYTES: usize = 37;

/// Whether a component's atlas rectangles fit its section (module notes), each `None` when there is no such map or
/// its atlas size did not read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RectFit {
    pub light_map: Option<bool>,
    pub shadow: Option<bool>,
}

/// One component's baked lighting as read.
#[derive(Debug, Clone, PartialEq)]
pub struct ComponentLighting {
    /// The component's object path.
    pub path: String,
    /// `SectionBaseX/Y` and `SectionSizeX/Y`, in patches.
    pub base: [u32; 2],
    pub size: [u32; 2],
    pub light_map: Option<LightMap>,
    pub shadow: Option<ShadowMap>,
    pub fit: RectFit,
}

/// One terrain's components, in export order, and its `StaticLightingResolution`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TerrainComponents {
    pub resolution: u32,
    /// Whether the resolution was serialized (else [`DEFAULT_RESOLUTION`]).
    pub resolution_tagged: bool,
    pub components: Vec<ComponentLighting>,
}

/// What [`TerrainLighting::read`] counted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TerrainLightCensus {
    pub terrains: usize,
    pub components: usize,
    /// Components whose tail or references did not check (first reasons in `errors`).
    pub refused: usize,
    pub texture_light_maps: usize,
    pub vertex_light_maps: usize,
    pub no_light_map: usize,
    /// Components with a shadow map of the dominant light.
    pub shadowed: usize,
    /// Shadow map references of another light (not used), and second ones of the dominant light (not used).
    pub other_shadow_maps: usize,
    pub second_sun_shadow_maps: usize,
    /// Texture light maps whose third coefficient slot names a texture (not drawn; none on Sanctuary).
    pub third_coefficient: usize,
    /// Rectangles that fit, that do not fit, and whose atlas size did not read: light maps, then shadow maps.
    pub light_fit: usize,
    pub light_misfit: usize,
    pub light_unsized: usize,
    pub shadow_fit: usize,
    pub shadow_misfit: usize,
    pub shadow_unsized: usize,
    /// Terrains whose `StaticLightingResolution` is the class default (not serialized).
    pub default_resolution: usize,
}

impl std::fmt::Display for TerrainLightCensus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} terrains ({} at the default resolution), {} components ({} refused); light maps {} texture, {} \
             per-vertex, {} none ({} with a third coefficient); {} shadowed by the dominant light ({} other-light and \
             {} second shadow maps unused); rectangles fit: light maps {} fit, {} misfit, {} unsized; shadow maps {} \
             fit, {} misfit, {} unsized",
            self.terrains,
            self.default_resolution,
            self.components,
            self.refused,
            self.texture_light_maps,
            self.vertex_light_maps,
            self.no_light_map,
            self.third_coefficient,
            self.shadowed,
            self.other_shadow_maps,
            self.second_sun_shadow_maps,
            self.light_fit,
            self.light_misfit,
            self.light_unsized,
            self.shadow_fit,
            self.shadow_misfit,
            self.shadow_unsized
        )
    }
}

/// The scene's terrain baked lighting (a [`SceneLighting`] field).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TerrainLighting {
    /// By terrain actor (keys of `Scene::terrains`).
    pub terrains: OrderedMap<ExportKey, TerrainComponents>,
    pub census: TerrainLightCensus,
    /// The first refusal reasons.
    pub errors: Vec<String>,
}

/// How many refusal reasons [`TerrainLighting::errors`] keeps.
const KEPT_ERRORS: usize = 20;

impl TerrainLighting {
    /// Reads every terrain's components of `scene`; their atlases are recorded in `lighting`'s textures, and their
    /// shadow maps picked by `sun_guid` as a static mesh's are.
    pub fn read(defs: &DefStore, scene: &Scene, sun_guid: Option<[i32; 4]>, lighting: &mut SceneLighting) -> TerrainLighting {
        let mut out = TerrainLighting::default();
        // The shadow map counters are SceneLighting's; the terrains' share is the difference.
        let (other0, second0) = (lighting.census.other_shadow_maps, lighting.census.second_sun_shadow_maps);
        for (key, _) in scene.terrains.iter() {
            let Some(level) = usize::try_from(key.level).ok().and_then(|l| scene.levels.get(l)) else { continue };
            let package = level.package;
            let pkg = defs.packages().get(package);
            out.census.terrains += 1;
            let tagged = props::read_tagged(pkg, key.export, PropertyPrefix::PlacedActor.bytes(), &NoArrayTypes);
            let resolution = tagged.as_ref().ok().and_then(|t| int_of(&t.entries, "StaticLightingResolution"));
            let mut terrain = TerrainComponents {
                resolution: resolution.and_then(|r| u32::try_from(r).ok()).filter(|r| *r > 0).unwrap_or(DEFAULT_RESOLUTION),
                resolution_tagged: resolution.is_some(),
                components: Vec::new(),
            };
            out.census.default_resolution += usize::from(!terrain.resolution_tagged);
            for (i, e) in pkg.exports.iter().enumerate() {
                let Ok(index) = i32::try_from(i + 1) else { break };
                if e.outer != key.export || e.class == 0 || pkg.path_of(e.class).ok().as_deref() != Some("Engine.TerrainComponent") {
                    continue;
                }
                out.census.components += 1;
                match read_component(pkg, package, index, terrain.resolution, sun_guid, lighting) {
                    Ok(c) => {
                        match &c.light_map {
                            Some(LightMap::Texture { textures, .. }) => {
                                out.census.texture_light_maps += 1;
                                out.census.third_coefficient += usize::from(textures[COEFFICIENTS - 1].is_some());
                            }
                            Some(LightMap::Vertex { .. }) => out.census.vertex_light_maps += 1,
                            None => out.census.no_light_map += 1,
                        }
                        out.census.shadowed += usize::from(c.shadow.is_some());
                        let count = |fit: Option<bool>, has: bool, ok: &mut usize, bad: &mut usize, nosize: &mut usize| match (has, fit) {
                            (false, _) => {}
                            (true, Some(true)) => *ok += 1,
                            (true, Some(false)) => *bad += 1,
                            (true, None) => *nosize += 1,
                        };
                        let c_ = &mut out.census;
                        count(c.fit.light_map, matches!(c.light_map, Some(LightMap::Texture { .. })), &mut c_.light_fit, &mut c_.light_misfit, &mut c_.light_unsized);
                        count(c.fit.shadow, c.shadow.is_some(), &mut c_.shadow_fit, &mut c_.shadow_misfit, &mut c_.shadow_unsized);
                        terrain.components.push(c);
                    }
                    Err(err) => {
                        out.census.refused += 1;
                        if out.errors.len() < KEPT_ERRORS {
                            out.errors.push(format!("{}:{index}: {err}", level.name));
                        }
                    }
                }
            }
            out.terrains.insert(*key, terrain);
        }
        out.census.other_shadow_maps = lighting.census.other_shadow_maps - other0;
        out.census.second_sun_shadow_maps = lighting.census.second_sun_shadow_maps - second0;
        out
    }
}

/// Reads `TerrainComponent` export `index` of `pkg` (module notes) in a terrain of `resolution`.
pub fn read_component(
    pkg: &Package,
    package: ow_package::PackageId,
    index: i32,
    resolution: u32,
    sun_guid: Option<[i32; 4]>,
    lighting: &mut SceneLighting,
) -> Result<ComponentLighting, String> {
    let object = pkg.object(index).map_err(|e| e.to_string())?;
    let offset = usize::try_from(object.offset).map_err(|_| "a negative export offset")?;
    let size = usize::try_from(object.size).map_err(|_| "a negative export size")?;
    let tagged = props::read_tagged(pkg, index, PropertyPrefix::Component.bytes(), &NoArrayTypes).map_err(|e| e.to_string())?;
    let int = |name: &str| int_of(&tagged.entries, name).map(|v| u32::try_from(v).map_err(|_| format!("{name} {v}"))).transpose();
    let base = [int("SectionBaseX")?.unwrap_or(0), int("SectionBaseY")?.unwrap_or(0)];
    let section = [int("SectionSizeX")?.unwrap_or(0), int("SectionSizeY")?.unwrap_or(0)];
    if section.contains(&0) {
        return Err("no SectionSizeX / SectionSizeY".into());
    }
    let shadow_refs = match tagged.entries.iter().find(|e| e.name == "ShadowMaps").map(|e| &e.value) {
        None => Vec::new(),
        Some(PropValue::Raw(b)) if b.len() % 4 == 0 => {
            b.chunks_exact(4).map(|w| i32::from_le_bytes([w[0], w[1], w[2], w[3]])).collect()
        }
        Some(_) => return Err("ShadowMaps is not an array of references".into()),
    };
    let end = offset.checked_add(size).ok_or("the export's end overflows")?;
    let tail_at = offset.checked_add(tagged.end).ok_or("the tail's position overflows")?;
    let tail = pkg.data.get(tail_at..end).ok_or("the tail is past the data")?;
    let word = |at: usize| -> Result<u32, String> {
        let b = tail.get(at..at + 4).ok_or_else(|| format!("the tail ends before byte {}", at + 4))?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    let nodes = word(0)? as usize;
    let at = nodes.checked_mul(NODE_BYTES).and_then(|n| n.checked_add(4)).filter(|a| *a <= tail.len());
    let at = at.ok_or_else(|| format!("{nodes} bounds tree nodes past the tail"))?;
    let (raw, after) = crate::lightmap::parse_light_map(tail, at, tail_at)?;
    // The structural oracles: the component's own reference, then the vertex array's header for its section.
    let own = (word(after)?, word(after + 4)? as i32);
    if own != (1, index) {
        return Err(format!("the light map is followed by {own:?}, not (1, {index})"));
    }
    let vertices = (section[0] as usize + 1) * (section[1] as usize + 1);
    let header = (word(after + 8)?, word(after + 12)? as usize);
    if header != (8, vertices) {
        return Err(format!("the vertex array header is {header:?}, not (8, {vertices})"));
    }
    let mut fit = RectFit::default();
    let texels = |n: u32| (n * resolution + 2 * PADDING + 1) as f64;
    let light_map = match raw {
        RawLightMap::None => None,
        RawLightMap::Vertex { owner, samples, scales, .. } => {
            if owner != index {
                return Err(format!("a per-vertex light map owned by {owner}"));
            }
            Some(LightMap::Vertex { samples, scales })
        }
        RawLightMap::Texture { textures, scales, uv_scale, uv_bias, .. } => {
            let mut keys: [Option<String>; COEFFICIENTS] = Default::default();
            for (k, &t) in keys.iter_mut().zip(&textures) {
                if t != 0 {
                    *k = Some(lighting.texture(pkg, package, t, "LightMapTexture2D")?);
                }
            }
            // The rectangle against the first named atlas's size.
            fit.light_map = textures.iter().find(|t| **t > 0).and_then(|t| atlas_size(pkg, *t)).map(|size| {
                rect_fits(size, uv_scale, uv_bias, [texels(section[0]), texels(section[1])], 0.0)
            });
            Some(LightMap::Texture { textures: keys, scales, uv_scale, uv_bias })
        }
    };
    let mut shadow = None;
    for r in shadow_refs {
        let Some(found) = lighting.sun_shadow_map(pkg, package, r, sun_guid)? else { continue };
        if shadow.is_some() {
            lighting.census.second_sun_shadow_maps += 1;
            continue;
        }
        let atlas = props::read_tagged(pkg, r, PropertyPrefix::Ordinary.bytes(), &NoArrayTypes)
            .ok()
            .and_then(|t| t.entries.iter().find_map(|e| match (e.name.as_str(), &e.value) {
                ("Texture", PropValue::Object(o)) => Some(*o),
                _ => None,
            }));
        fit.shadow = atlas.and_then(|t| atlas_size(pkg, t)).map(|size| {
            rect_fits(size, found.uv_scale, found.uv_bias, [texels(section[0]), texels(section[1])], 0.5)
        });
        shadow = Some(found);
    }
    let path = pkg.path_of(index).map_err(|e| e.to_string())?;
    Ok(ComponentLighting { path, base, size: section, light_map, shadow, fit })
}

/// Whether a rectangle of `uv_scale` and `uv_bias` on an atlas of `size` texels is `texels` texels per axis, with its
/// bias `phase` texels past a whole texel (module notes), to within a thousandth of a texel.
pub fn rect_fits(size: [u32; 2], uv_scale: [f32; 2], uv_bias: [f32; 2], texels: [f64; 2], phase: f64) -> bool {
    (0..2).all(|k| {
        let w = f64::from(size[k]);
        let span = f64::from(uv_scale[k]) * w;
        let start = f64::from(uv_bias[k]) * w - phase;
        (span - texels[k]).abs() < 1e-3 && (start - start.round()).abs() < 1e-3
    })
}

/// A lighting texture export's `SizeX` and `SizeY`.
fn atlas_size(pkg: &Package, texture: i32) -> Option<[u32; 2]> {
    let t = props::read_tagged(pkg, texture, PropertyPrefix::Ordinary.bytes(), &NoArrayTypes).ok()?;
    let get = |n: &str| int_of(&t.entries, n).and_then(|v| u32::try_from(v).ok()).filter(|v| *v > 0);
    Some([get("SizeX")?, get("SizeY")?])
}

fn int_of(entries: &[PropEntry], name: &str) -> Option<i32> {
    entries.iter().find_map(|e| match (e.name.as_str(), &e.value) {
        (n, PropValue::Int(i)) if n == name && e.index == 0 => Some(*i),
        _ => None,
    })
}

/// The affine map `u = x A + B` (per axis) from local patch coordinate `x` to a rectangle's atlas UV, sampling patch
/// vertex `k` at texel `PADDING + k r + centre` of the rectangle (module notes).
pub fn patch_to_atlas(base: [u32; 2], size: [u32; 2], resolution: u32, uv_scale: [f32; 2], uv_bias: [f32; 2], centre: f64) -> [f32; 4] {
    let mut out = [0f32; 4];
    for k in 0..2 {
        let texels = f64::from(size[k] * resolution + 2 * PADDING + 1);
        let s = f64::from(uv_scale[k]) / texels;
        let r = f64::from(resolution);
        out[k] = (s * r) as f32;
        out[2 + k] = (f64::from(uv_bias[k]) + s * (f64::from(PADDING) + centre - f64::from(base[k]) * r)) as f32;
    }
    out
}

/// One row of a terrain's table: a component as the terrain pass draws it.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ComponentRow {
    /// Its patch rectangle in the terrain's local coordinates: min x, min y, max x, max y.
    pub rect: [f32; 4],
    /// The light map's map ([`patch_to_atlas`], `A.xy` then `B.xy`) and coefficient scales; `None`: unlit (sky).
    pub light: Option<([f32; 4], [[f32; 3]; 2])>,
    /// The shadow map's map, and whether its texel is a distance field (else a shadow factor); `None`: unshadowed.
    pub shadow: Option<([f32; 4], bool)>,
}

/// A blended terrain's table and the atlases its batch binds.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TerrainLightPlan {
    /// The plan mesh it draws (`DrawPlan::meshes`).
    pub mesh: u32,
    /// Its batch's lighting slot (`DrawPlan::lightings`), set by the plan.
    pub lighting: Option<u32>,
    pub rows: Vec<ComponentRow>,
    /// Coefficient 0 and 1 atlases and the shadow atlas (keys of `SceneLighting::textures`).
    pub textures: [Option<String>; 2],
    pub shadow_texture: Option<String>,
}

/// What the plan drew and skipped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LightPlanStats {
    /// Terrains with a table, and components in them lit by a light map and shadowed by a shadow map.
    pub terrains: usize,
    pub lit: usize,
    pub shadowed: usize,
    /// Components (and their maps) not drawn: in a terrain drawn by the scene pipeline (not blended); past
    /// [`MAX_COMPONENTS`]; a per-vertex light map; a rectangle that does not fit or whose atlas did not size; an atlas
    /// other than the terrain's first.
    pub not_blended: usize,
    pub over_limit: usize,
    pub vertex_skipped: usize,
    pub light_misfit: usize,
    pub shadow_misfit: usize,
    pub light_other_atlas: usize,
    pub shadow_other_atlas: usize,
}

impl std::fmt::Display for LightPlanStats {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} terrains with a table; components drawn: {} lit, {} shadowed; skipped: {} in terrains not blended, {} \
             past the limit, {} per-vertex light maps, {} light and {} shadow rectangles that do not fit, {} light \
             and {} shadow maps on another atlas",
            self.terrains,
            self.lit,
            self.shadowed,
            self.not_blended,
            self.over_limit,
            self.vertex_skipped,
            self.light_misfit,
            self.shadow_misfit,
            self.light_other_atlas,
            self.shadow_other_atlas
        )
    }
}

/// The plan's terrain tables (a `PlanLayers` field).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PlanLight {
    pub terrains: Vec<TerrainLightPlan>,
    pub stats: LightPlanStats,
}

impl PlanLight {
    /// The table of a terrain drawn as plan mesh `mesh`, `blended` when the terrain pass draws it; `None` (counted)
    /// when nothing of it is drawn.
    pub fn plan(&mut self, terrain: &TerrainComponents, mesh: u32, blended: bool) -> Option<&mut TerrainLightPlan> {
        let s = &mut self.stats;
        if !blended {
            s.not_blended += terrain.components.len();
            return None;
        }
        let mut plan = TerrainLightPlan { mesh, ..Default::default() };
        for (i, c) in terrain.components.iter().enumerate() {
            if i >= MAX_COMPONENTS {
                s.over_limit += 1;
                continue;
            }
            let rect = [
                c.base[0] as f32,
                c.base[1] as f32,
                (c.base[0] + c.size[0]) as f32,
                (c.base[1] + c.size[1]) as f32,
            ];
            let mut row = ComponentRow { rect, light: None, shadow: None };
            match &c.light_map {
                Some(LightMap::Texture { textures, scales, uv_scale, uv_bias }) if c.fit.light_map == Some(true) => {
                    let named = [textures[0].clone(), textures[1].clone()];
                    if plan.textures == [None, None] {
                        plan.textures = named.clone();
                    }
                    if plan.textures == named {
                        let map = patch_to_atlas(c.base, c.size, terrain.resolution, *uv_scale, *uv_bias, 0.5);
                        row.light = Some((map, [scales[0], scales[1]]));
                        s.lit += 1;
                    } else {
                        s.light_other_atlas += 1;
                    }
                }
                Some(LightMap::Texture { .. }) => s.light_misfit += 1,
                Some(LightMap::Vertex { .. }) => s.vertex_skipped += 1,
                None => {}
            }
            if let Some(sh) = &c.shadow {
                if c.fit.shadow == Some(true) {
                    let first = plan.shadow_texture.get_or_insert_with(|| sh.texture.clone());
                    if *first == sh.texture {
                        let map = patch_to_atlas(c.base, c.size, terrain.resolution, sh.uv_scale, sh.uv_bias, 0.0);
                        row.shadow = Some((map, !sh.shadow_factor));
                        s.shadowed += 1;
                    } else {
                        s.shadow_other_atlas += 1;
                    }
                } else {
                    s.shadow_misfit += 1;
                }
            }
            plan.rows.push(row);
        }
        if plan.rows.iter().all(|r| r.light.is_none() && r.shadow.is_none()) {
            return None;
        }
        s.terrains += 1;
        self.terrains.push(plan);
        self.terrains.last_mut()
    }

    /// The table of plan mesh `mesh`.
    pub fn get(&self, mesh: u32) -> Option<&TerrainLightPlan> {
        self.terrains.iter().find(|t| t.mesh == mesh)
    }
}

/// The terrain light table's WGSL, put before the terrain pass's (it uses group 3, binding 5).
pub const SHADER: &str = r#"
// Lane V2-TERRAINLIGHT: the terrain components' baked lighting (crate::terrain::light).
struct TerrainLightRow {
    // min x, min y, max x, max y in local patch units
    rect: vec4<f32>,
    // light map uv = local.xy * light.xy + light.zw; shadow the same
    light: vec4<f32>,
    shadow: vec4<f32>,
    // rgb: coefficient 0 scale, w: light mode (2 texture, 0 none)
    scale0: vec4<f32>,
    // rgb: coefficient 1 scale, w: shadow mode (2 distance field, 1 factor, 0 none)
    scale1: vec4<f32>,
};

struct TerrainLight {
    // x: rows
    count: vec4<f32>,
    rows: array<TerrainLightRow, 16>,
};

@group(3) @binding(5) var<uniform> terrain_light: TerrainLight;

struct TerrainLightAt {
    light_uv: vec2<f32>,
    shadow_uv: vec2<f32>,
    scale0: vec3<f32>,
    scale1: vec3<f32>,
    // x light mode, y shadow mode
    modes: vec2<f32>,
};

// The first row whose rectangle holds local position `p` (zeros, so no light and no shadow, when none does).
fn terrain_light_at(p: vec2<f32>) -> TerrainLightAt {
    var out: TerrainLightAt;
    let count = u32(terrain_light.count.x);
    for (var i = 0u; i < 16u; i = i + 1u) {
        if (i >= count) {
            break;
        }
        let row = terrain_light.rows[i];
        if (all(p >= row.rect.xy) && all(p <= row.rect.zw)) {
            out.light_uv = p * row.light.xy + row.light.zw;
            out.shadow_uv = p * row.shadow.xy + row.shadow.zw;
            out.scale0 = row.scale0.xyz;
            out.scale1 = row.scale1.xyz;
            out.modes = vec2<f32>(row.scale0.w, row.scale1.w);
            break;
        }
    }
    return out;
}
"#;

/// Bytes of the table uniform: the count vector, then [`MAX_COMPONENTS`] rows of five vectors.
pub const TABLE_BYTES: usize = 16 + MAX_COMPONENTS * 80;

/// What the upload drew.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LightUpload {
    /// Terrains uploaded with a table, and their components lit and shadowed.
    pub terrains: usize,
    pub lit: usize,
    pub shadowed: usize,
    /// Components whose light map or shadow map was dropped because its atlas did not decode.
    pub light_undecoded: usize,
    pub shadow_undecoded: usize,
}

impl std::fmt::Display for LightUpload {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} terrains with a table; {} components lit, {} shadowed; dropped (atlas undecoded): {} light maps, {} \
             shadow maps",
            self.terrains, self.lit, self.shadowed, self.light_undecoded, self.shadow_undecoded
        )
    }
}

/// The table uniform of `plan` (zeros, so every fragment unlit, for `None`); `light_ok` and `shadow_ok` say whether
/// its batch's atlases decoded. Counted in `upload`.
pub fn table_bytes(plan: Option<&TerrainLightPlan>, light_ok: bool, shadow_ok: bool, upload: &mut LightUpload) -> Vec<u8> {
    let mut v = vec![0f32; TABLE_BYTES / 4];
    if let Some(plan) = plan {
        let n = plan.rows.len().min(MAX_COMPONENTS);
        v[0] = n as f32;
        upload.terrains += 1;
        for (i, row) in plan.rows[..n].iter().enumerate() {
            let at = 4 + i * 20;
            v[at..at + 4].copy_from_slice(&row.rect);
            if let Some((map, scales)) = row.light {
                if light_ok {
                    v[at + 4..at + 8].copy_from_slice(&map);
                    v[at + 12..at + 15].copy_from_slice(&scales[0]);
                    v[at + 15] = 2.0;
                    v[at + 16..at + 19].copy_from_slice(&scales[1]);
                    upload.lit += 1;
                } else {
                    upload.light_undecoded += 1;
                }
            }
            if let Some((map, distance_field)) = row.shadow {
                if shadow_ok {
                    v[at + 8..at + 12].copy_from_slice(&map);
                    v[at + 19] = if distance_field { 2.0 } else { 1.0 };
                    upload.shadowed += 1;
                } else {
                    upload.shadow_undecoded += 1;
                }
            }
        }
    }
    v.iter().flat_map(|f| f.to_le_bytes()).collect()
}

/// One line per terrain for the capture survey: its components, each with its section, light map and shadow map.
pub fn survey(scene: &Scene, lighting: &TerrainLighting) -> Vec<String> {
    let mut out = Vec::new();
    for (key, t) in lighting.terrains.iter() {
        let name = scene.terrains.get(key).map_or("?", |a| a.path.as_str());
        let level = scene.levels.get(key.level as usize).map_or("?", |l| l.name.as_str());
        let parts: Vec<String> = t
            .components
            .iter()
            .map(|c| {
                let lm = match &c.light_map {
                    Some(LightMap::Texture { uv_scale, uv_bias, .. }) => {
                        format!("texture light map {uv_scale:?}+{uv_bias:?} fit {:?}", c.fit.light_map)
                    }
                    Some(LightMap::Vertex { samples, .. }) => format!("per-vertex light map ({} samples)", samples.len()),
                    None => "no light map".into(),
                };
                let sh = match &c.shadow {
                    Some(s) => format!("shadow {:?}+{:?} fit {:?}", s.uv_scale, s.uv_bias, c.fit.shadow),
                    None => "no shadow map".into(),
                };
                let short = c.path.rsplit('.').next().unwrap_or(&c.path);
                format!("{short} base {:?} size {:?}: {lm}, {sh}", c.base, c.size)
            })
            .collect();
        out.push(format!(
            "{level}.{name}: resolution {}{}; {} components: {}",
            t.resolution,
            if t.resolution_tagged { "" } else { " (default)" },
            t.components.len(),
            parts.join("; ")
        ));
    }
    out
}

#[cfg(test)]
mod tests;
