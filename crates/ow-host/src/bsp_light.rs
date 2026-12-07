//! Owner: lane V2-BSPLIGHT. The baked lighting of a level's root BSP model: each `Engine.ModelComponent`'s elements
//! with their light maps and shadow maps, and each polygon vertex's light-map UV, so BSP is drawn through `fs_main`'s
//! light-map path as static meshes are (lane H9, [`crate::lightmap`]).
//!
//! AI-assisted (Claude Code). Decision: `docs/decisions/2026-12/2026-12-06-*-bsp-baked-lighting*`.
//!
//! **Where the layout comes from.** No listing was read. The component layout is `tools/bsp_decode.py`
//! `decode_component`'s (element framing, membership and back references, all checked against the installed packages
//! by that tool), whose 64-byte "fixed lighting block" of a kind-2 element is read here as the static mesh texture
//! light map lane H9 fitted (three slots of a reference and three floats, then a UV scale and a UV bias), and whose two
//! trailing per-element arrays are read as shadow map references and 16-byte light GUIDs. A component's tags end
//! with `None` (read at the component prefix); its untagged tail is:
//! - the model reference (must be the root model's export), then a word the tool requires to be 1 (meaning not read);
//! - a count of elements; for each element:
//!   - a light map type word: 0 none, 2 texture (anything else refused, as the tool does);
//!   - for type 2: an array of light GUIDs (a count, then 16 bytes each), then the texture block above;
//!   - a reference to the component itself, the element's material reference;
//!   - its nodes (a count, then 16-bit node indices);
//!   - its shadow maps (a count, then references, each a `ShadowMap2D` export);
//!   - an array of 16-byte GUIDs (a count, then 16 bytes each; read as GUIDs by shape only);
//! - the component's ordinal (16 bits) and its nodes (a count, then 16-bit node indices).
//!
//! The light-map UV of a polygon vertex is the first float pair of the model's 24-byte vertex record after its point
//! and side words ([`ow_assets::bsp::Polygon::lightmap_uvs`]), mapped into the atlas by the element's UV scale and bias
//! exactly as a static mesh's light-map UV is.
//!
//! **The oracles** (each refuses the component, counted in [`BspCensus::refused`]): every tail is consumed exactly to
//! its export's end; every element's self reference names its component; every node is in the model and its
//! polygon's material is the element's; the component's nodes are the union of its elements' without duplicates;
//! each node's component and position back references (node int 3) match; every type-2 slot names a
//! `LightMapTexture2D` or nothing; every shadow map reference names a `ShadowMap2D`. Over the model, the components
//! must cover every node exactly once ([`BspCensus::uncovered`] counts nodes they do not). The light-map UVs of every
//! lit polygon are counted inside or outside `[0, 1]` ([`BspCensus::uv_outside`]), before and after the element's
//! light-map and shadow-map rectangles map them into their atlases ([`BspCensus::atlas_outside`]). That the fields mean what the names
//! say, and how the game combines them, is **UNVERIFIED** (no real-game reference for BSP lighting was taken).

use ow_core::OrderedMap;
use ow_defs::DefStore;
use ow_object::prefix::PropertyPrefix;
use ow_package::props::{self, NoArrayTypes, PropValue};

use crate::draw::{
    InstanceLight, LightMode, LightingSlot, MeshData, SectionRange, ShadowMode, Vertex, BSP_TEXEL_SCALE,
};
use crate::lightmap::{self, LightMap, SceneLighting, ShadowMap, COEFFICIENTS};
use crate::scene::{ExportKey, Scene};

/// A kind-2 element's texture light map as serialized (references unresolved).
#[derive(Debug, Clone, PartialEq)]
pub struct RawTexture {
    pub guids: usize,
    pub textures: [i32; COEFFICIENTS],
    pub scales: [[f32; 3]; COEFFICIENTS],
    pub uv_scale: [f32; 2],
    pub uv_bias: [f32; 2],
}

/// One serialized element of a model component.
#[derive(Debug, Clone, PartialEq)]
pub struct RawElement {
    pub light_map: Option<RawTexture>,
    pub component: i32,
    pub material: i32,
    pub nodes: Vec<u16>,
    pub shadow_maps: Vec<i32>,
    pub light_guids: usize,
}

/// A model component's untagged tail.
#[derive(Debug, Clone, PartialEq)]
pub struct RawComponent {
    pub model: i32,
    pub elements: Vec<RawElement>,
    pub ordinal: u16,
    pub nodes: Vec<u16>,
}

/// A bounds-checked little-endian cursor over a tail.
struct Cursor<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Cursor<'_> {
    fn take(&mut self, n: usize) -> Result<&[u8], String> {
        let end = self.at.checked_add(n).ok_or("a size overflows")?;
        let out = self
            .bytes
            .get(self.at..end)
            .ok_or_else(|| format!("the tail ends before byte {end} (it has {})", self.bytes.len()))?;
        self.at = end;
        Ok(out)
    }

    fn word(&mut self) -> Result<i32, String> {
        let b = self.take(4)?;
        Ok(i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn short(&mut self) -> Result<u16, String> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    fn float(&mut self) -> Result<f32, String> {
        let at = self.at;
        let b = self.take(4)?;
        let f = f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        if f.is_finite() { Ok(f) } else { Err(format!("a non-finite float at byte {at}")) }
    }

    /// A count of elements of `size` bytes each that must fit in what is left.
    fn count(&mut self, size: usize) -> Result<usize, String> {
        let n = self.word()?;
        let n = usize::try_from(n).map_err(|_| format!("a negative count {n}"))?;
        let left = self.bytes.len() - self.at;
        if n.checked_mul(size).is_none_or(|b| b > left) {
            return Err(format!("a count of {n} elements of {size} bytes past the tail's {left} bytes"));
        }
        Ok(n)
    }

    fn shorts(&mut self) -> Result<Vec<u16>, String> {
        let n = self.count(2)?;
        (0..n).map(|_| self.short()).collect()
    }
}

/// Parses a model component's untagged tail (module documentation). `Err` unless the bytes are consumed exactly.
pub fn parse_component(tail: &[u8]) -> Result<RawComponent, String> {
    let mut c = Cursor { bytes: tail, at: 0 };
    let model = c.word()?;
    let header = c.word()?;
    if header != 1 {
        return Err(format!("a component header word {header}, not 1"));
    }
    // The smallest element is 28 bytes (type 0, two references, three empty arrays).
    let n = c.count(28)?;
    let mut elements = Vec::with_capacity(n);
    for _ in 0..n {
        let kind = c.word()?;
        let light_map = match kind {
            0 => None,
            2 => {
                let guids = c.count(16)?;
                c.take(guids * 16)?;
                let mut textures = [0i32; COEFFICIENTS];
                let mut scales = [[0f32; 3]; COEFFICIENTS];
                for (t, s) in textures.iter_mut().zip(scales.iter_mut()) {
                    *t = c.word()?;
                    *s = [c.float()?, c.float()?, c.float()?];
                }
                let uv_scale = [c.float()?, c.float()?];
                let uv_bias = [c.float()?, c.float()?];
                Some(RawTexture { guids, textures, scales, uv_scale, uv_bias })
            }
            k => return Err(format!("element light map type {k}")),
        };
        let component = c.word()?;
        let material = c.word()?;
        let nodes = c.shorts()?;
        let shadows = c.count(4)?;
        let shadow_maps = (0..shadows).map(|_| c.word()).collect::<Result<Vec<_>, _>>()?;
        let light_guids = c.count(16)?;
        c.take(light_guids * 16)?;
        elements.push(RawElement { light_map, component, material, nodes, shadow_maps, light_guids });
    }
    let ordinal = c.short()?;
    let nodes = c.shorts()?;
    if c.at != tail.len() {
        return Err(format!("{} bytes left after the component", tail.len() - c.at));
    }
    Ok(RawComponent { model, elements, ordinal, nodes })
}

/// One element's lighting, ready for the renderer.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ElementLight {
    /// Always [`LightMap::Texture`] when present.
    pub light_map: Option<LightMap>,
    pub shadow: Option<ShadowMap>,
}

/// A root model's lighting: its elements, and each polygon's element.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ModelLight {
    pub elements: Vec<ElementLight>,
    /// By polygon (node) index; `None` for a node no component covers.
    pub polygon_element: Vec<Option<u32>>,
}

/// What [`BspLighting::read`] counted.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BspCensus {
    /// Root models read, and those whose geometry did not read (not lit).
    pub models: usize,
    pub models_unread: usize,
    /// Nodes (polygons) of the read root models.
    pub nodes: usize,
    /// Model components naming a read root model, those that parsed and checked, and those refused (first reasons in
    /// [`BspLighting::errors`]).
    pub components: usize,
    pub parsed: usize,
    pub refused: usize,
    pub elements: usize,
    pub texture_light_maps: usize,
    pub no_light_map: usize,
    /// Texture light maps with a third coefficient texture, which the renderer does not bind.
    pub third_coefficient: usize,
    /// Elements with a shadow map of the dominant light; shadow maps of other lights; a second sun shadow map.
    pub shadowed: usize,
    pub other_shadow_maps: usize,
    pub second_sun_shadow_maps: usize,
    /// Nodes of read models that no parsed component covers, and nodes covered twice.
    pub uncovered: usize,
    pub covered_twice: usize,
    /// Light-map UV coordinates (each of U and V of each vertex of a lit polygon) inside and outside `[0, 1]`.
    pub uv_inside: usize,
    pub uv_outside: usize,
    /// The same coordinates mapped by their element's light-map rectangle (`uv * scale + bias`) and shadow-map
    /// rectangle, inside and outside `[0, 1]` of the atlas.
    pub atlas_inside: usize,
    pub atlas_outside: usize,
}

impl std::fmt::Display for BspCensus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} root models ({} unread) with {} nodes, {} model components ({} parsed, {} refused); {} elements: {} with a texture \
             light map, {} with none, {} with a third coefficient not bound; {} shadowed by the dominant light ({} \
             other lights' and {} second sun shadow maps not used); {} nodes uncovered, {} covered twice; light-map \
             UVs {} inside [0, 1], {} outside; mapped into their atlases {} inside, {} outside",
            self.models,
            self.models_unread,
            self.nodes,
            self.components,
            self.parsed,
            self.refused,
            self.elements,
            self.texture_light_maps,
            self.no_light_map,
            self.third_coefficient,
            self.shadowed,
            self.other_shadow_maps,
            self.second_sun_shadow_maps,
            self.uncovered,
            self.covered_twice,
            self.uv_inside,
            self.uv_outside,
            self.atlas_inside,
            self.atlas_outside
        )
    }
}

/// The scene's BSP lighting (lane V2-BSPLIGHT).
#[non_exhaustive]
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BspLighting {
    /// By root model key ([`Scene::bsp`]).
    pub models: OrderedMap<ExportKey, ModelLight>,
    pub census: BspCensus,
    pub errors: Vec<String>,
}

/// How many refusal reasons [`BspLighting::errors`] keeps.
const KEPT_ERRORS: usize = 20;

impl BspLighting {
    /// Reads every root model's components; lighting textures are registered in `out`'s texture map so the renderer
    /// decodes them as the static meshes' ([`SceneLighting::decode`]).
    pub fn read(defs: &DefStore, scene: &Scene, sun_guid: Option<[i32; 4]>, out: &mut SceneLighting) -> BspLighting {
        let mut me = BspLighting::default();
        for (key, model) in scene.bsp.iter() {
            let model = match model {
                Ok(model) => model,
                Err(e) => {
                    me.census.models_unread += 1;
                    if me.errors.len() < KEPT_ERRORS {
                        me.errors.push(format!("model {}:{} not read (not lit): {e}", key.level, key.export));
                    }
                    continue;
                }
            };
            me.census.models += 1;
            me.census.nodes += model.polygons.len();
            let Some(level) = usize::try_from(key.level).ok().and_then(|l| scene.levels.get(l)) else { continue };
            let pkg = defs.packages().get(level.package);
            let mut light = ModelLight { elements: Vec::new(), polygon_element: vec![None; model.polygons.len()] };
            let mut twice = 0;
            for export in 1..=i32::try_from(pkg.exports.len()).unwrap_or(0) {
                if lightmap::class_of(pkg, export).ok().as_deref() != Some("ModelComponent") {
                    continue;
                }
                match me.component(defs, level.package, export, key.export, model, sun_guid, out) {
                    Ok(None) => {} // another model's component
                    Ok(Some(elements)) => {
                        me.census.components += 1;
                        me.census.parsed += 1;
                        for (element, nodes) in elements {
                            let id = u32::try_from(light.elements.len()).unwrap_or(u32::MAX);
                            for n in nodes {
                                let slot = &mut light.polygon_element[usize::from(n)];
                                twice += usize::from(slot.is_some());
                                *slot = Some(id);
                            }
                            light.elements.push(element);
                        }
                    }
                    Err(e) => {
                        me.census.components += 1;
                        me.census.refused += 1;
                        if me.errors.len() < KEPT_ERRORS {
                            me.errors.push(format!("{}:{export}: {e}", level.name));
                        }
                    }
                }
            }
            me.census.covered_twice += twice;
            me.census.uncovered += light.polygon_element.iter().filter(|e| e.is_none()).count();
            for (polygon, element) in model.polygons.iter().zip(&light.polygon_element) {
                let Some(e) = element.and_then(|e| light.elements.get(e as usize)) else { continue };
                if e.light_map.is_none() && e.shadow.is_none() {
                    continue;
                }
                let mut rects = Vec::new();
                if let Some(LightMap::Texture { uv_scale, uv_bias, .. }) = &e.light_map {
                    rects.push((*uv_scale, *uv_bias));
                }
                if let Some(s) = &e.shadow {
                    rects.push((s.uv_scale, s.uv_bias));
                }
                for uv in &polygon.lightmap_uvs {
                    for k in 0..2 {
                        let inside = (0.0..=1.0).contains(&uv[k]);
                        me.census.uv_inside += usize::from(inside);
                        me.census.uv_outside += usize::from(!inside);
                        for (scale, bias) in &rects {
                            let a = uv[k] * f64::from(scale[k]) + f64::from(bias[k]);
                            let inside = (0.0..=1.0).contains(&a);
                            me.census.atlas_inside += usize::from(inside);
                            me.census.atlas_outside += usize::from(!inside);
                        }
                    }
                }
            }
            me.models.insert(*key, light);
        }
        me
    }

    /// Component `export`'s elements with their nodes, `Ok(None)` when it belongs to another model than `model_export`.
    #[allow(clippy::too_many_arguments)]
    fn component(
        &mut self,
        defs: &DefStore,
        package: ow_package::PackageId,
        export: i32,
        model_export: i32,
        model: &ow_assets::bsp::BspModel,
        sun_guid: Option<[i32; 4]>,
        out: &mut SceneLighting,
    ) -> Result<Option<Vec<(ElementLight, Vec<u16>)>>, String> {
        let pkg = defs.packages().get(package);
        let object = pkg.object(export).map_err(|e| e.to_string())?;
        let offset = usize::try_from(object.offset).map_err(|_| "a negative export offset")?;
        let size = usize::try_from(object.size).map_err(|_| "a negative export size")?;
        let tagged = props::read_tagged(pkg, export, PropertyPrefix::Component.bytes(), &NoArrayTypes)
            .map_err(|e| e.to_string())?;
        let end = offset.checked_add(size).ok_or("the export's end overflows")?;
        let tail_at = offset.checked_add(tagged.end).ok_or("the tail's position overflows")?;
        let tail = pkg.data.get(tail_at..end).ok_or("the tail is past the data")?;
        // The model reference is the tail's first word: a component of another model is skipped, not refused.
        if tail.len() >= 4 && i32::from_le_bytes([tail[0], tail[1], tail[2], tail[3]]) != model_export {
            return Ok(None);
        }
        let raw = parse_component(tail)?;
        check_membership(&raw, export, model)?;
        let mut out_elements = Vec::with_capacity(raw.elements.len());
        for e in &raw.elements {
            self.census.elements += 1;
            let light_map = match &e.light_map {
                None => {
                    self.census.no_light_map += 1;
                    None
                }
                Some(t) => {
                    let mut keys: [Option<String>; COEFFICIENTS] = Default::default();
                    for (k, &r) in keys.iter_mut().zip(&t.textures) {
                        if r != 0 {
                            *k = Some(out.texture(pkg, package, r, "LightMapTexture2D")?);
                        }
                    }
                    self.census.texture_light_maps += 1;
                    self.census.third_coefficient += usize::from(keys[COEFFICIENTS - 1].is_some());
                    Some(LightMap::Texture { textures: keys, scales: t.scales, uv_scale: t.uv_scale, uv_bias: t.uv_bias })
                }
            };
            let mut shadow = None;
            for &r in &e.shadow_maps {
                let class = lightmap::class_of(pkg, r)?;
                if class != "ShadowMap2D" {
                    return Err(format!("a shadow map reference to a {class}"));
                }
                let entries = props::read_tagged(pkg, r, PropertyPrefix::Ordinary.bytes(), &NoArrayTypes)
                    .map_err(|e| e.to_string())?
                    .entries;
                if sun_guid.is_none() || lightmap::guid_of(&entries, "LightGuid") != sun_guid {
                    self.census.other_shadow_maps += 1;
                    continue;
                }
                if shadow.is_some() {
                    self.census.second_sun_shadow_maps += 1;
                    continue;
                }
                let texture = match entries.iter().find(|e| e.name == "Texture").map(|e| &e.value) {
                    Some(PropValue::Object(t)) if *t > 0 => out.texture(pkg, package, *t, "ShadowMapTexture2D")?,
                    _ => return Err("a shadow map with no texture".into()),
                };
                shadow = Some(ShadowMap {
                    texture,
                    uv_scale: lightmap::vector2_of(&entries, "CoordinateScale").ok_or("no CoordinateScale")?,
                    uv_bias: lightmap::vector2_of(&entries, "CoordinateBias").ok_or("no CoordinateBias")?,
                    shadow_factor: entries
                        .iter()
                        .find_map(|e| match (e.name.as_str(), &e.value) {
                            ("bIsShadowFactorTexture", PropValue::Bool(b)) => Some(*b),
                            _ => None,
                        })
                        .unwrap_or(true),
                });
            }
            self.census.shadowed += usize::from(shadow.is_some());
            out_elements.push((ElementLight { light_map, shadow }, e.nodes.clone()));
        }
        Ok(Some(out_elements))
    }
}

/// The membership oracles of `tools/bsp_decode.py` `decode_component` (module documentation).
pub fn check_membership(raw: &RawComponent, export: i32, model: &ow_assets::bsp::BspModel) -> Result<(), String> {
    if raw.elements.is_empty() {
        return Err("a component with no element".into());
    }
    let mut all: Vec<u16> = Vec::new();
    for e in &raw.elements {
        if e.component != export {
            return Err(format!("an element owned by {}, not by the component", e.component));
        }
        if e.nodes.is_empty() {
            return Err("an element with no node".into());
        }
        for &n in &e.nodes {
            let Some(p) = model.polygons.get(usize::from(n)) else {
                return Err(format!("node {n} past the model's {}", model.polygons.len()));
            };
            if p.material != e.material {
                return Err(format!("node {n}'s material {} is not its element's {}", p.material, e.material));
            }
        }
        all.extend(&e.nodes);
    }
    let mut sorted = all.clone();
    sorted.sort_unstable();
    let mut own = raw.nodes.clone();
    own.sort_unstable();
    if sorted.windows(2).any(|w| w[0] == w[1]) || own.windows(2).any(|w| w[0] == w[1]) || sorted != own {
        return Err("the component's and its elements' nodes disagree".into());
    }
    for (position, &n) in raw.nodes.iter().enumerate() {
        let p = &model.polygons[usize::from(n)];
        if p.component != [raw.ordinal, u16::try_from(position).unwrap_or(u16::MAX)] {
            return Err(format!("node {n}'s back reference {:?} is not ({}, {position})", p.component, raw.ordinal));
        }
    }
    Ok(())
}

/// What the draw plan did with BSP lighting ([`crate::draw::PlanStats::bsp_light`]).
#[non_exhaustive]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BspDrawStats {
    /// Section instances drawn with a texture light map, with a shadow map, and with neither (sky term).
    pub lit: usize,
    pub shadowed: usize,
    pub unlit: usize,
    /// Of the unlit: no lighting read for the model, the polygons' element has no light map or shadow map, or no
    /// component covers them.
    pub no_model_light: usize,
    pub element_unlit: usize,
    pub uncovered: usize,
}

impl std::fmt::Display for BspDrawStats {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "BSP section instances: {} lit by a texture light map, {} shadowed; {} unlit ({} without model lighting, \
             {} whose element has none, {} uncovered nodes)",
            self.lit, self.shadowed, self.unlit, self.no_model_light, self.element_unlit, self.uncovered
        )
    }
}

/// A root BSP model as one mesh in world space (`crate::draw::bsp_mesh`'s rules). One section per distinct (material
/// path, element) in first-use order; the second value is each section's material path and element (`None` without
/// `light`, or for uncovered nodes). With `light`, each vertex carries its polygon's light-map UV and the mesh is
/// marked as having light-map UVs; without it, the texture UV is repeated there as before.
pub fn mesh(
    path: &str,
    model: &ow_assets::bsp::BspModel,
    light: Option<&ModelLight>,
) -> Option<(MeshData, Vec<(Option<String>, Option<u32>)>)> {
    let mut vertices = Vec::new();
    let mut groups: Vec<((Option<String>, Option<u32>), Vec<u32>)> = Vec::new();
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    for (k, polygon) in model.polygons.iter().enumerate() {
        let base = u32::try_from(vertices.len()).ok()?;
        let normal = [polygon.plane[0] as f32, polygon.plane[1] as f32, polygon.plane[2] as f32];
        for (i, p) in polygon.points.iter().enumerate() {
            let d = [p[0] - polygon.base[0], p[1] - polygon.base[1], p[2] - polygon.base[2]];
            let uv =
                [(dot(d, polygon.texture_u) / BSP_TEXEL_SCALE) as f32, (dot(d, polygon.texture_v) / BSP_TEXEL_SCALE) as f32];
            let lightmap_uv = match (light, polygon.lightmap_uvs.get(i)) {
                (Some(_), Some(l)) => [l[0] as f32, l[1] as f32],
                _ => uv,
            };
            vertices.push(Vertex { position: [p[0] as f32, p[1] as f32, p[2] as f32], normal, uv, lightmap_uv });
        }
        let material = model.material_paths.get(k).cloned().flatten();
        let element = light.and_then(|l| l.polygon_element.get(k).copied().flatten());
        let key = (material, element);
        let slot = match groups.iter().position(|(m, _)| *m == key) {
            Some(i) => i,
            None => {
                groups.push((key, Vec::new()));
                groups.len() - 1
            }
        };
        for t in &polygon.triangles {
            for &i in [t[0], t[2], t[1]].iter() {
                groups[slot].1.push(base + u32::try_from(i).ok()?);
            }
        }
    }
    let mut indices = Vec::new();
    let mut sections = Vec::new();
    let mut keys = Vec::new();
    for (key, list) in groups {
        if list.is_empty() {
            continue;
        }
        let first = u32::try_from(indices.len()).ok()?;
        let count = u32::try_from(list.len()).ok()?;
        indices.extend(list);
        sections.push(SectionRange { first_index: first, index_count: count });
        keys.push(key);
    }
    if indices.is_empty() {
        return None;
    }
    let lightmap_uvs = light.is_some() && model.polygons.iter().all(|p| p.lightmap_uvs.len() == p.points.len());
    Some((MeshData { path: path.to_string(), vertices, indices, sections, lightmap_uvs, lod: 0 }, keys)) // lod: lane V2-CULL hook
}

/// An element's instance lighting and lighting slot, as the static mesh path builds them (`crate::draw`): `None`
/// when the element has neither a light map nor a shadow map.
pub fn element_slot(element: &ElementLight) -> Option<(InstanceLight, LightingSlot)> {
    let mut light = InstanceLight::default();
    let mut slot = LightingSlot::default();
    if let Some(LightMap::Texture { textures, scales, uv_scale, uv_bias }) = &element.light_map {
        slot.textures = [textures[0].clone(), textures[1].clone()];
        light.mode = LightMode::Texture;
        light.lightmap_rect = [uv_scale[0], uv_scale[1], uv_bias[0], uv_bias[1]];
        light.scales = [scales[0], scales[1]];
    }
    if let Some(shadow) = &element.shadow {
        slot.shadow = Some(shadow.texture.clone());
        light.shadow = if shadow.shadow_factor { ShadowMode::Factor } else { ShadowMode::DistanceField };
        light.shadow_rect = [shadow.uv_scale[0], shadow.uv_scale[1], shadow.uv_bias[0], shadow.uv_bias[1]];
    }
    if slot == LightingSlot::default() { None } else { Some((light, slot)) }
}

#[cfg(test)]
mod tests;
