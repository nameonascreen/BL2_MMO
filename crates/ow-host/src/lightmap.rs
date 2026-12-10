//! Owner: lane H9-LIGHTMAPS. The scene's baked lighting as its packages hold it: each placed static mesh
//! component's light map (a texture light map in an atlas, or one sample per vertex) and the dominant light's shadow
//! map, the lighting textures they name, and the light-map UV set of each mesh.
//!
//! AI-assisted (Claude Code). Decision: `docs/decisions/2026-11/2026-11-16-65-*`.
//!
//! **Where the layout comes from.** No record, tool or C++ reader in this repository decodes light maps, and no
//! listing was read: the layout below was fitted to the installed packages and checked with structural oracles
//! (AGENTS.md rule 4), on every `StaticMeshComponent` of Sanctuary's ten level files (4,890 of them).
//! A component's tags end with `None` (read at the component prefix); its untagged tail is, in this order:
//! - a count of LODs; for each LOD:
//!   - an array of shadow map references (`ShadowMap2D` exports): a count, then 32-bit references;
//!   - an array of shadow vertex buffer references (`ShadowMap1D` exports), the same way;
//!   - a light map type word: 0 none, 1 per-vertex, 2 texture;
//!   - for type 1 or 2: an array of light GUIDs (a count, then 16 bytes each);
//!   - for type 2: three coefficient slots, each a texture reference (a `LightMapTexture2D` export or 0) and a scale
//!     of three floats; then the atlas UV scale (two floats) and UV bias (two floats);
//!   - for type 1: a reference to the component itself, then a bulk array of samples (a flags word, a count, a byte
//!     size, the absolute file offset of the data, then the data: 8 bytes, two `FColor`s, per vertex), three scales
//!     of three floats, and a second bulk array (empty on Sanctuary);
//!   - a byte: 1 when per-vertex override colours follow (a stride word of 4, a count, a bulk element size of 4, the
//!     count again, then 4 bytes per vertex), else 0.
//!
//! The oracles: every one of the 4,890 tails is consumed exactly to its export's end; every bulk array's offset word
//! equals the data's own position in the file; every type-2 slot names a `LightMapTexture2D` (slots 0 and 1) or
//! nothing (slot 2); the light map counts match the census of decision 2026-11-16-58 (136 `LightMapTexture2D`
//! exports). [`parse_lods`] refuses anything else. What the fields mean beyond their shape is read from the data:
//! slot 0's textures are named `EnvironmentLightmap*` and carry scale (1, 1, 1), slot 1's `DominantBouncemap*` with a
//! per-component scale; every `ShadowMap2D` of Sanctuary carries the dominant directional light's `LightGuid`.
//! How the game combines them is **UNVERIFIED** (the renderer's decode is a labelled fit: `crate::render`). The colour
//! space each lighting texture is decoded in, and the per-vertex samples', is `crate::colour`'s (lane V0-COLOUR); the
//! scales and UV scale and bias read here are applied as stored.

use ow_core::OrderedMap;
use ow_defs::DefStore;
use ow_object::prefix::PropertyPrefix;
use ow_package::package::Package;
use ow_package::props::{self, NoArrayTypes, PropEntry, PropValue};

use crate::scene::{ExportKey, Holder, Scene};

/// The coefficient slots of a texture light map.
pub const COEFFICIENTS: usize = 3;
/// Bytes of one per-vertex light map sample: two `FColor`s (B, G, R, A each).
pub const SAMPLE_BYTES: usize = 8;
/// The key prefix of a lighting texture in a renderer's texture source: `lightmap:<file>.<path>` (light map atlases
/// are top-level objects of each level file, so their bare paths repeat across levels).
pub const KEY_PREFIX: &str = "lightmap:";

/// A light map as a component's LOD serializes it (references unresolved).
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq)]
pub enum RawLightMap {
    None,
    /// Per vertex: two `FColor`s per vertex, and a scale per coefficient.
    Vertex {
        owner: i32,
        guids: usize,
        samples: Vec<[u8; SAMPLE_BYTES]>,
        scales: [[f32; 3]; COEFFICIENTS],
    },
    /// In atlas textures: a texture reference and a scale per coefficient, and where the component's rectangle is.
    Texture {
        guids: usize,
        textures: [i32; COEFFICIENTS],
        scales: [[f32; 3]; COEFFICIENTS],
        uv_scale: [f32; 2],
        uv_bias: [f32; 2],
    },
}

/// One LOD of a component's tail.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq)]
pub struct RawLod {
    pub shadow_maps: Vec<i32>,
    pub shadow_vertex_buffers: Vec<i32>,
    pub light_map: RawLightMap,
    /// The count of per-vertex override colours that follow, when the flag byte says they do.
    pub override_colors: Option<u32>,
    /// Lane V1-VCOLOR hook: those colours, 4 bytes each as stored (`crate::draw::vertex_colour`).
    pub override_data: Vec<[u8; 4]>,
}

/// A bounds-checked little-endian cursor over a tail.
struct Cursor<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Cursor<'_> {
    fn take(&mut self, n: usize) -> Result<&[u8], String> {
        let end = self.at.checked_add(n).ok_or("a size overflows")?;
        let out = self.bytes.get(self.at..end).ok_or_else(|| {
            format!(
                "the tail ends before byte {end} (it has {})",
                self.bytes.len()
            )
        })?;
        self.at = end;
        Ok(out)
    }

    fn word(&mut self) -> Result<i32, String> {
        let b = self.take(4)?;
        Ok(i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn float(&mut self) -> Result<f32, String> {
        let b = self.take(4)?;
        let f = f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        if f.is_finite() {
            Ok(f)
        } else {
            Err(format!("a non-finite float before byte {}", self.at))
        }
    }

    fn vector(&mut self) -> Result<[f32; 3], String> {
        Ok([self.float()?, self.float()?, self.float()?])
    }

    /// A count of elements of `size` bytes each that must fit in what is left.
    fn count(&mut self, size: usize) -> Result<usize, String> {
        let n = self.word()?;
        let n = usize::try_from(n).map_err(|_| format!("a negative count {n}"))?;
        let left = self.bytes.len() - self.at;
        if n.checked_mul(size).is_none_or(|b| b > left) {
            return Err(format!(
                "a count of {n} elements of {size} bytes past the tail's {left} bytes"
            ));
        }
        Ok(n)
    }

    fn refs(&mut self) -> Result<Vec<i32>, String> {
        let n = self.count(4)?;
        (0..n).map(|_| self.word()).collect()
    }

    /// A bulk array: flags, count, byte size, offset, then the data. The flags must be 0 and the offset the data's
    /// own position in the file (`tail_at` is the tail's).
    fn bulk(&mut self, tail_at: usize, element: usize) -> Result<&[u8], String> {
        let flags = self.word()?;
        let count = self.word()?;
        let size = self.word()?;
        let offset = self.word()?;
        if flags != 0 {
            return Err(format!("a bulk array with flags {flags}"));
        }
        let (Ok(count), Ok(size)) = (usize::try_from(count), usize::try_from(size)) else {
            return Err("a negative bulk count or size".into());
        };
        if count.checked_mul(element) != Some(size) {
            return Err(format!(
                "a bulk array of {count} elements in {size} bytes, not {element} each"
            ));
        }
        let here = tail_at.checked_add(self.at).ok_or("a position overflows")?;
        if usize::try_from(offset).ok() != Some(here) {
            return Err(format!(
                "a bulk array's offset {offset} is not its position {here}"
            ));
        }
        self.take(size)
    }
}

/// Parses a component's untagged tail (module documentation), `tail_at` being its absolute position in the file.
/// `Err` unless the bytes are consumed exactly.
pub fn parse_lods(tail: &[u8], tail_at: usize) -> Result<Vec<RawLod>, String> {
    let mut c = Cursor { bytes: tail, at: 0 };
    // The smallest LOD is 13 bytes (two empty arrays, type 0, the flag byte).
    let lods = c.count(13)?;
    let mut out = Vec::with_capacity(lods);
    for _ in 0..lods {
        let shadow_maps = c.refs()?;
        let shadow_vertex_buffers = c.refs()?;
        let light_map = light_map_at(&mut c, tail_at)?;
        let mut override_data = Vec::new(); // Lane V1-VCOLOR hook
        let override_colors = match c.take(1)?[0] {
            0 => None,
            1 => {
                let stride = c.word()?;
                let n = c.word()?;
                let element = c.word()?;
                let count = c.count(4)?;
                if stride != 4 || element != 4 || usize::try_from(n).ok() != Some(count) {
                    return Err(format!(
                        "an override colour stream {stride} {n} {element} {count}"
                    ));
                }
                override_data = c
                    .take(count * 4)?
                    .chunks_exact(4)
                    .map(|b| [b[0], b[1], b[2], b[3]])
                    .collect();
                Some(u32::try_from(count).map_err(|_| "a colour count past u32")?)
            }
            b => return Err(format!("an override colour flag {b}")),
        };
        out.push(RawLod {
            shadow_maps,
            shadow_vertex_buffers,
            light_map,
            override_colors,
            override_data,
        });
    }
    if c.at != tail.len() {
        return Err(format!("{} bytes left after the LODs", tail.len() - c.at));
    }
    Ok(out)
}

/// Lane V2-TERRAINLIGHT hook: one light map (its type word, GUIDs and body, as [`parse_lods`] reads a LOD's) read from
/// `bytes` at `at`, `tail_at` being `bytes`' absolute position in the file; returns it and where it ends. A
/// `TerrainComponent` serializes the same structure after its bounds tree (`crate::terrain::light`).
pub fn parse_light_map(bytes: &[u8], at: usize, tail_at: usize) -> Result<(RawLightMap, usize), String> {
    let mut c = Cursor { bytes, at };
    let light_map = light_map_at(&mut c, tail_at)?;
    Ok((light_map, c.at))
}

/// One light map at the cursor (module documentation).
fn light_map_at(c: &mut Cursor<'_>, tail_at: usize) -> Result<RawLightMap, String> {
    let kind = c.word()?;
    let guids = match kind {
        1 | 2 => {
            let n = c.count(16)?;
            c.take(n * 16)?;
            n
        }
        _ => 0,
    };
    let light_map = match kind {
        0 => RawLightMap::None,
        1 => {
            let owner = c.word()?;
            let data = c.bulk(tail_at, SAMPLE_BYTES)?;
            let samples = data
                .chunks_exact(SAMPLE_BYTES)
                .map(|s| {
                    let mut a = [0u8; SAMPLE_BYTES];
                    a.copy_from_slice(s);
                    a
                })
                .collect();
            let scales = [c.vector()?, c.vector()?, c.vector()?];
            if !c.bulk(tail_at, SAMPLE_BYTES)?.is_empty() {
                return Err("a second per-vertex sample array that is not empty".into());
            }
            RawLightMap::Vertex {
                owner,
                guids,
                samples,
                scales,
            }
        }
        2 => {
            let mut textures = [0i32; COEFFICIENTS];
            let mut scales = [[0f32; 3]; COEFFICIENTS];
            for (t, s) in textures.iter_mut().zip(scales.iter_mut()) {
                *t = c.word()?;
                *s = c.vector()?;
            }
            let uv_scale = [c.float()?, c.float()?];
            let uv_bias = [c.float()?, c.float()?];
            RawLightMap::Texture {
                guids,
                textures,
                scales,
                uv_scale,
                uv_bias,
            }
        }
        k => return Err(format!("light map type {k}")),
    };
    Ok(light_map)
}

/// A component's light map, ready for the renderer.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq)]
pub enum LightMap {
    /// Atlas textures by coefficient (keys of [`SceneLighting::textures`], `None` for an empty slot), their scales,
    /// and the component's rectangle in the atlas: `uv * uv_scale + uv_bias`.
    Texture {
        textures: [Option<String>; COEFFICIENTS],
        scales: [[f32; 3]; COEFFICIENTS],
        uv_scale: [f32; 2],
        uv_bias: [f32; 2],
    },
    /// One sample per LOD 0 vertex, and a scale per coefficient.
    Vertex {
        samples: Vec<[u8; SAMPLE_BYTES]>,
        scales: [[f32; 3]; COEFFICIENTS],
    },
}

/// The dominant directional light's shadow map of a component.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq)]
pub struct ShadowMap {
    /// A key of [`SceneLighting::textures`] (a `ShadowMapTexture2D`).
    pub texture: String,
    /// The component's rectangle in the shadow atlas: `uv * uv_scale + uv_bias`.
    pub uv_scale: [f32; 2],
    pub uv_bias: [f32; 2],
    /// `bIsShadowFactorTexture` (class default true): false on every Sanctuary shadow map, whose textures look like
    /// distance fields (UNVERIFIED reading).
    pub shadow_factor: bool,
}

/// What a placed component's LOD 0 holds.
#[non_exhaustive]
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ComponentLight {
    pub light_map: Option<LightMap>,
    pub shadow: Option<ShadowMap>,
    /// Lane V1-VCOLOR hook: LOD 0's per-vertex override colours, 4 bytes each as stored (`crate::draw::vertex_colour`).
    pub override_colours: Option<Vec<[u8; 4]>>,
    /// Lane V2-CULL hook: LODs 1 and up of the component's tail, read by the same rules (their own `lods` empty), for
    /// the mesh's LODs past 0 (`crate::draw::cull`). Not counted in the census.
    pub lods: Vec<ComponentLight>,
}

/// What [`SceneLighting::read`] counted.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LightingCensus {
    pub placements: usize,
    /// Tails that parsed exactly.
    pub parsed: usize,
    /// Tails refused by [`parse_lods`] or whose references did not check (first reasons in `errors`).
    pub refused: usize,
    pub texture_light_maps: usize,
    pub vertex_light_maps: usize,
    pub no_light_map: usize,
    /// Components with a shadow map of the dominant light.
    pub shadowed: usize,
    /// Shadow map references whose `LightGuid` is not the dominant light's (not used).
    pub other_shadow_maps: usize,
    /// A component's second (or later) shadow map of the dominant light: not used, the first one is (none on
    /// Sanctuary; review r1 of PR #365).
    pub second_sun_shadow_maps: usize,
    /// Components whose LOD 0 carries per-vertex override colours (kept in [`ComponentLight::override_colours`]).
    pub override_colors: usize,
    /// Decoded meshes whose tags did not read, or whose `LightMapCoordinateIndex` is negative: no light-map UV set
    /// is known for them, so their components' light maps are not applied (first reasons in `errors`).
    pub uv_set_unread: usize,
    /// Per-vertex shadow buffers (`ShadowMap1D`), not read.
    pub shadow_vertex_buffers: usize,
}

/// The scene's baked lighting.
#[non_exhaustive]
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SceneLighting {
    /// By placement key (the component's export).
    pub components: OrderedMap<ExportKey, ComponentLight>,
    /// Lighting textures by key ([`KEY_PREFIX`]), with their class and holder.
    pub textures: OrderedMap<String, (String, Holder)>,
    /// Each decoded mesh's `LightMapCoordinateIndex`; 0 where the mesh does not serialize it (UNVERIFIED default: on
    /// Sanctuary 377 meshes serialize 1, 2 serialize 2 and none serializes 0, which fits a property serialized only
    /// when it differs from a default of 0). A mesh whose tags did not read is absent ([`LightingCensus::uv_set_unread`]).
    pub uv_sets: OrderedMap<String, usize>,
    pub census: LightingCensus,
    /// The first refusal reasons.
    pub errors: Vec<String>,
    /// Lane V2-TERRAINLIGHT hook: the terrain components' light maps and shadow maps (`crate::terrain::light`).
    pub terrains: crate::terrain::light::TerrainLighting,
    /// Lane V2-BSPLIGHT hook: the root BSP models' lighting (`crate::bsp_light`).
    pub bsp: crate::bsp_light::BspLighting,
}

/// How many refusal reasons [`SceneLighting::errors`] keeps.
const KEPT_ERRORS: usize = 20;

impl SceneLighting {
    /// Reads every placement's component of `scene` (loaded through `defs`); `sun_guid` is the dominant directional
    /// light's `LightGuid` ([`crate::lighting::Sun::light_guid`]), which picks the shadow map.
    pub fn read(defs: &DefStore, scene: &Scene, sun_guid: Option<[i32; 4]>) -> SceneLighting {
        let mut out = SceneLighting::default();
        for (path, mesh) in scene.meshes.iter() {
            let Some(holder) = &mesh.holder else { continue };
            let pkg = defs.packages().get(holder.package);
            let index = props::read_tagged(
                pkg,
                holder.export,
                PropertyPrefix::Ordinary.bytes(),
                &NoArrayTypes,
            )
            .map_err(|e| e.to_string())
            .and_then(|t| match int_of(&t.entries, "LightMapCoordinateIndex") {
                None => Ok(0),
                Some(i) => usize::try_from(i).map_err(|_| format!("LightMapCoordinateIndex {i}")),
            });
            match index {
                Ok(index) => {
                    out.uv_sets.insert(path.clone(), index);
                }
                Err(e) => {
                    out.census.uv_set_unread += 1;
                    if out.errors.len() < KEPT_ERRORS {
                        out.errors
                            .push(format!("{path}: the light-map UV set: {e}"));
                    }
                }
            }
        }
        for (key, _) in scene.placements.iter() {
            out.census.placements += 1;
            let Some(level) = usize::try_from(key.level)
                .ok()
                .and_then(|l| scene.levels.get(l))
            else {
                continue;
            };
            match out.component(defs, level.package, key.export, sun_guid) {
                Ok(light) => {
                    out.census.parsed += 1;
                    match &light.light_map {
                        Some(LightMap::Texture { .. }) => out.census.texture_light_maps += 1,
                        Some(LightMap::Vertex { .. }) => out.census.vertex_light_maps += 1,
                        None => out.census.no_light_map += 1,
                    }
                    out.census.shadowed += usize::from(light.shadow.is_some());
                    out.components.insert(*key, light);
                }
                Err(e) => {
                    out.census.refused += 1;
                    if out.errors.len() < KEPT_ERRORS {
                        out.errors
                            .push(format!("{}:{}: {e}", level.name, key.export));
                    }
                }
            }
        }
        // Lane V2-TERRAINLIGHT hook: the terrains' components, their atlases recorded with the rest.
        let terrains = crate::terrain::light::TerrainLighting::read(defs, scene, sun_guid, &mut out);
        out.terrains = terrains;
        // Lane V2-BSPLIGHT hook: the BSP models' components, their textures registered with the static meshes'.
        out.bsp = crate::bsp_light::BspLighting::read(defs, scene, sun_guid, &mut out);
        out
    }

    /// LOD 0 of component `export` of `package`.
    fn component(
        &mut self,
        defs: &DefStore,
        package: ow_package::PackageId,
        export: i32,
        sun_guid: Option<[i32; 4]>,
    ) -> Result<ComponentLight, String> {
        let pkg = defs.packages().get(package);
        let object = pkg.object(export).map_err(|e| e.to_string())?;
        let offset = usize::try_from(object.offset).map_err(|_| "a negative export offset")?;
        let size = usize::try_from(object.size).map_err(|_| "a negative export size")?;
        let tagged = props::read_tagged(
            pkg,
            export,
            PropertyPrefix::Component.bytes(),
            &NoArrayTypes,
        )
        .map_err(|e| e.to_string())?;
        let end = offset
            .checked_add(size)
            .ok_or("the export's end overflows")?;
        let tail_at = offset
            .checked_add(tagged.end)
            .ok_or("the tail's position overflows")?;
        let tail = pkg
            .data
            .get(tail_at..end)
            .ok_or("the tail is past the data")?;
        let lods = parse_lods(tail, tail_at)?;
        let Some(lod) = lods.first() else {
            return Ok(ComponentLight::default());
        };
        self.census.shadow_vertex_buffers += lod.shadow_vertex_buffers.len();
        self.census.override_colors += usize::from(lod.override_colors.is_some());
        let mut light = self.lod_light(pkg, package, export, lod, sun_guid)?;
        // Lane V2-CULL hook: the other LODs by the same rules; the census stays LOD 0's (restored after them).
        let census = self.census;
        for other in lods.iter().skip(1) {
            light.lods.push(self.lod_light(pkg, package, export, other, sun_guid)?);
        }
        self.census = census;
        Ok(light)
    }

    /// Lane V2-CULL hook (moved out of `component`, unchanged): one LOD of a component's tail, references resolved.
    fn lod_light(
        &mut self,
        pkg: &Package,
        package: ow_package::PackageId,
        export: i32,
        lod: &RawLod,
        sun_guid: Option<[i32; 4]>,
    ) -> Result<ComponentLight, String> {
        let light_map = match &lod.light_map {
            RawLightMap::None => None,
            RawLightMap::Vertex {
                owner,
                samples,
                scales,
                ..
            } => {
                if *owner != export {
                    return Err(format!(
                        "a per-vertex light map owned by {owner}, not by the component"
                    ));
                }
                Some(LightMap::Vertex {
                    samples: samples.clone(),
                    scales: *scales,
                })
            }
            RawLightMap::Texture {
                textures,
                scales,
                uv_scale,
                uv_bias,
                ..
            } => {
                let mut keys: [Option<String>; COEFFICIENTS] = Default::default();
                for (k, &t) in keys.iter_mut().zip(textures) {
                    if t != 0 {
                        *k = Some(self.texture(pkg, package, t, "LightMapTexture2D")?);
                    }
                }
                Some(LightMap::Texture {
                    textures: keys,
                    scales: *scales,
                    uv_scale: *uv_scale,
                    uv_bias: *uv_bias,
                })
            }
        };
        let mut shadow = None;
        for &r in &lod.shadow_maps {
            let Some(found) = self.sun_shadow_map(pkg, package, r, sun_guid)? else { continue };
            if shadow.is_some() {
                self.census.second_sun_shadow_maps += 1;
                continue;
            }
            shadow = Some(found);
        }
        // Lane V1-VCOLOR hook.
        let override_colours = lod.override_colors.map(|_| lod.override_data.clone());
        Ok(ComponentLight { light_map, shadow, override_colours, lods: Vec::new() })
    }

    /// Lane V2-TERRAINLIGHT hook (moved out of `component`, unchanged): shadow map export `r` of `pkg` when its
    /// `LightGuid` is `sun_guid`, `None` (counted in `other_shadow_maps`) when it is another light's.
    pub(crate) fn sun_shadow_map(
        &mut self,
        pkg: &Package,
        package: ow_package::PackageId,
        r: i32,
        sun_guid: Option<[i32; 4]>,
    ) -> Result<Option<ShadowMap>, String> {
        let class = class_of(pkg, r)?;
        if class != "ShadowMap2D" {
            return Err(format!("a shadow map reference to a {class}"));
        }
        let entries =
            props::read_tagged(pkg, r, PropertyPrefix::Ordinary.bytes(), &NoArrayTypes)
                .map_err(|e| e.to_string())?
                .entries;
        if sun_guid.is_none() || guid_of(&entries, "LightGuid") != sun_guid {
            self.census.other_shadow_maps += 1;
            return Ok(None);
        }
        let texture = match entries
            .iter()
            .find(|e| e.name == "Texture")
            .map(|e| &e.value)
        {
            Some(PropValue::Object(t)) if *t > 0 => {
                self.texture(pkg, package, *t, "ShadowMapTexture2D")?
            }
            _ => return Err("a shadow map with no texture".into()),
        };
        Ok(Some(ShadowMap {
            texture,
            uv_scale: vector2_of(&entries, "CoordinateScale").ok_or("no CoordinateScale")?,
            uv_bias: vector2_of(&entries, "CoordinateBias").ok_or("no CoordinateBias")?,
            shadow_factor: entries
                .iter()
                .find_map(|e| match (e.name.as_str(), &e.value) {
                    ("bIsShadowFactorTexture", PropValue::Bool(b)) => Some(*b),
                    _ => None,
                })
                .unwrap_or(true),
        }))
    }

    /// The key of export `index` of `pkg`, which must be of class `class`; recorded with its holder. Lane
    /// V2-TERRAINLIGHT hook: `pub(crate)` for the terrain components' atlases.
    pub(crate) fn texture(
        &mut self,
        pkg: &Package,
        package: ow_package::PackageId,
        index: i32,
        class: &str,
    ) -> Result<String, String> {
        let found = class_of(pkg, index)?;
        if found != class {
            return Err(format!("a {class} reference to a {found}"));
        }
        let key = format!(
            "{KEY_PREFIX}{}.{}",
            pkg.name,
            pkg.path_of(index).map_err(|e| e.to_string())?
        );
        if !self.textures.contains_key(key.as_str()) {
            let holder = Holder {
                package,
                file: pkg.name.clone(),
                export: index,
            };
            self.textures.insert(key.clone(), (found, holder));
        }
        Ok(key)
    }

    /// Decodes lighting texture `key` through `ow_assets::texture::read_lighting_texture`.
    pub fn decode(
        &self,
        defs: &DefStore,
        scene: &Scene,
        key: &str,
    ) -> Result<ow_assets::texture::TextureAsset, String> {
        self.decode_as(defs, scene, key, false)
    }

    /// Lane R8-UPRENDER: [`SceneLighting::decode`] keeping PF_DXT1 / PF_DXT5 blocks for the block-compressed upload
    /// (`ow_assets::texture::read_lighting_texture_blocks`).
    pub fn decode_blocks(
        &self,
        defs: &DefStore,
        scene: &Scene,
        key: &str,
    ) -> Result<ow_assets::texture::TextureAsset, String> {
        self.decode_as(defs, scene, key, true)
    }

    fn decode_as(
        &self,
        defs: &DefStore,
        scene: &Scene,
        key: &str,
        keep_blocks: bool,
    ) -> Result<ow_assets::texture::TextureAsset, String> {
        let (_, holder) = self
            .textures
            .get(key)
            .ok_or_else(|| format!("{key} is not a lighting texture of the scene"))?;
        let read = if keep_blocks {
            ow_assets::texture::read_lighting_texture_blocks
        } else {
            ow_assets::texture::read_lighting_texture
        };
        read(
            defs.packages().get(holder.package),
            holder.export,
            PropertyPrefix::Ordinary.bytes(),
            &NoArrayTypes,
            &scene.assets.tfc_root,
        )
        .map_err(|e| e.to_string())
    }
}

/// The class name of export `index` (an export of a class the file imports or exports).
/// (Lane V2-BSPLIGHT hook: crate-visible.)
pub(crate) fn class_of(pkg: &Package, index: i32) -> Result<String, String> {
    if index <= 0 {
        return Err(format!("reference {index} is not an export"));
    }
    let object = pkg.object(index).map_err(|e| e.to_string())?;
    if object.class == 0 {
        return Ok("Class".into());
    }
    Ok(pkg
        .object(object.class)
        .map_err(|e| e.to_string())?
        .name
        .clone())
}

fn int_of(entries: &[PropEntry], name: &str) -> Option<i32> {
    entries
        .iter()
        .find_map(|e| match (e.name.as_str(), &e.value) {
            (n, PropValue::Int(i)) if n == name => Some(*i),
            _ => None,
        })
}

fn struct_fields<'a>(entries: &'a [PropEntry], name: &str) -> Option<&'a [PropEntry]> {
    entries
        .iter()
        .find_map(|e| match (e.name.as_str(), &e.value) {
            (n, PropValue::Struct { fields, .. }) if n == name => Some(fields.as_slice()),
            _ => None,
        })
}

fn float_of(entries: &[PropEntry], name: &str) -> Option<f32> {
    entries
        .iter()
        .find_map(|e| match (e.name.as_str(), &e.value) {
            (n, PropValue::Float(f)) if n == name => Some(*f),
            _ => None,
        })
}

/// A `Vector2D` struct property's (X, Y).
/// (Lane V2-BSPLIGHT hook: crate-visible.)
pub(crate) fn vector2_of(entries: &[PropEntry], name: &str) -> Option<[f32; 2]> {
    let f = struct_fields(entries, name)?;
    Some([float_of(f, "X")?, float_of(f, "Y")?])
}

/// A `Guid` struct property's (A, B, C, D).
pub fn guid_of(entries: &[PropEntry], name: &str) -> Option<[i32; 4]> {
    let f = struct_fields(entries, name)?;
    Some([
        int_of(f, "A")?,
        int_of(f, "B")?,
        int_of(f, "C")?,
        int_of(f, "D")?,
    ])
}

#[cfg(test)]
mod tests;
