//! Owner: lane V2-TERRAINHOLES (BL2_MMO fork, visual parity plan). Terrain completeness: hidden quads (holes) and
//! edge-turn (diagonal) flags checked against each component's cooked index strip, the tessellation settings against
//! what the host draws, seams between components and between terrain actors, decoration layers, and the layer
//! materials' normal and specular maps. `ow-host --terrain-census MAP [MAP]...` prints it per map; `--capture` prints
//! the same lines as `capture terrain holes:`.
//!
//! AI-assisted (Claude Code). Fitted to the installed packages with the repo's readers (`ow-package`, `ow-assets`),
//! following `tools/terrain_decode.py` `decode_component_geometry`, not from any listing. Decision:
//! `docs/decisions/2026-12/2026-12-06-*-terrain-holes-*`.
//!
//! **Holes and edge turns** were already drawn before this lane: `ow_assets::terrain::Heightfield::cells` leaves out a
//! cell whose corner sample's flag has bit 0 set and splits a cell with bit 1 set along the other diagonal, and
//! `crate::draw::terrain_mesh_scaled` builds the one index buffer both the scene pass and the terrain layer pass draw
//! from. This module adds the evidence: [`check_component`] walks a `TerrainComponent`'s untagged tail (the bounds tree,
//! the light map that lane V2-TERRAINLIGHT parses, the `(1, own index)` words) to its vertex array and index strip and
//! checks, cell by cell over its section, that the strip leaves out exactly the bit-0 cells and splits every other cell
//! along the bit-1 diagonal ([`StripCheck`]). Any disagreement refuses the component and is counted; nothing is guessed.
//! The vertex array's element layout (`u8` x, `u8` y, `u16` height, two `i16` words) and the strip's hardware order
//! (degenerate repeats skipped) are the tool's reading, fitted on Sanctuary; the two `i16` words stay **UNVERIFIED**.
//!
//! **Tessellation.** The terrain's `MaxTesselationLevel`, `MinTessellationLevel`, `TesselationDistanceScale` (and
//! `CollisionTesselationLevel`, `bMorphingEnabled`, `NormalMapLayer`) are read from its tags as cooked, `None` where
//! not tagged (the class default applies; its value is not read here). The component's cooked vertex array holds one
//! vertex per height sample of its section, `(SectionSizeX + 1) x (SectionSizeY + 1)`, checked against the height grid,
//! which is what the host draws: one quad per patch, at every distance. Whether the game subdivides a patch further
//! where `MaxTesselationLevel` is above 1 is public UE3 behaviour, **UNVERIFIED** for BL2 and not drawn.
//!
//! **Seams.** Inside one terrain actor every component draws from the one mesh (shared vertices), so no crack can open
//! at a component edge; the strip check also confirms each component's own edge vertices carry the grid's heights.
//! Between terrain actors, [`actor_seams`] counts boundary samples of one terrain lying within [`SEAM_TOLERANCE`] uu
//! (XY) of another's and the largest height gap among them.
//!
//! **Decorations.** A terrain's `DecoLayers` tag is counted (none on the eight census maps; the reader for its
//! struct array is not written). Normal and specular maps of the layer materials are counted from the plan's slots
//! (lane V1-NORMAL's `normal_source`, lane V1-SPEC's `SlotSpecular`); no layer material on the census maps has a
//! specular term, so the terrain pass still draws none.
//!
//! **Layer normal maps** (the terrain pass, `crate::terrain::layers` `fs_terrain`). Each blended layer whose material
//! slot has normal candidates (lane V1-NORMAL's rules) gets its first candidate that decodes with a vector form
//! ([`layer_normals`]); the mapped layers go into one compact linear array (resampled to the largest, box mips),
//! with a per-layer uniform of (form, slice). Per pixel each layer's normal is its texel perturbing the surface
//! normal, with the tangent along the layer's `u` mapping row and the binormal along its `v` row taken through the
//! model's linear part (derived tangents, a host choice), or the surface normal for a layer without a map; the
//! layer normals are blended by the same weights as the colours and normalised, and that normal lights the sun, sky
//! and run-time light terms (light map coefficients as before, as in `fs_main`). How the game combines layer
//! normals, and the green channel's direction, are **UNVERIFIED**.

use std::collections::{BTreeMap, HashMap};

use ow_assets::terrain::Heightfield;
use ow_defs::DefStore;
use ow_object::prefix::PropertyPrefix;
use ow_package::package::Package;
use ow_package::props::{self, NoArrayTypes, PropEntry, PropValue};

use crate::draw::DrawPlan;
use crate::scene::{ExportKey, Scene};

/// Bytes of one cooked vertex in a component's vertex array (the tool's `<BBHhh`).
pub const VERTEX_BYTES: usize = 8;
/// Two boundary samples of different terrains closer than this (uu, XY) are taken as one seam point.
pub const SEAM_TOLERANCE: f64 = 1.0;

/// A height field's flags, cell by cell (module notes).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FlagCensus {
    /// Cells `(width - 1) x (height - 1)`; hidden (bit 0); drawn with the flipped diagonal (bit 1, not hidden).
    pub cells: usize,
    pub hidden: usize,
    pub flipped: usize,
    /// Samples on the last row or column (they start no cell) with bit 0 or bit 1 set.
    pub edge_flags: usize,
    /// Samples by their flag bits above bit 1 (`flag >> 2`), where any is set.
    pub other_bits: BTreeMap<u8, usize>,
}

/// Counts `field`'s flags (module notes).
pub fn flag_census(field: &Heightfield) -> FlagCensus {
    let mut c = FlagCensus::default();
    let (w, h) = (field.width, field.height);
    for y in 0..h {
        for x in 0..w {
            let f = field.flags[y * w + x];
            if f >> 2 != 0 {
                *c.other_bits.entry(f >> 2).or_default() += 1;
            }
            if x + 1 == w || y + 1 == h {
                c.edge_flags += usize::from(f & 3 != 0);
                continue;
            }
            c.cells += 1;
            if f & 1 != 0 {
                c.hidden += 1;
            } else if f & 2 != 0 {
                c.flipped += 1;
            }
        }
    }
    c
}

/// A terrain's tessellation and decoration tags as cooked (module notes); `None` where not tagged.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TerrainTags {
    pub max_tessellation: Option<i32>,
    pub min_tessellation: Option<i32>,
    pub distance_scale: Option<f32>,
    pub collision_tessellation: Option<i32>,
    pub morphing: Option<bool>,
    pub normal_map_layer: Option<i32>,
    /// Whether `DecoLayers` is tagged (its elements are not read).
    pub deco_layers: bool,
}

/// Reads [`TerrainTags`] from a terrain's tag entries.
pub fn terrain_tags(entries: &[PropEntry]) -> TerrainTags {
    let find = |name: &str| entries.iter().find(|e| e.name == name && e.index == 0).map(|e| &e.value);
    let int = |name: &str| match find(name) {
        Some(PropValue::Int(v)) => Some(*v),
        _ => None,
    };
    TerrainTags {
        max_tessellation: int("MaxTesselationLevel"),
        min_tessellation: int("MinTessellationLevel"),
        distance_scale: match find("TesselationDistanceScale") {
            Some(PropValue::Float(v)) => Some(*v),
            _ => None,
        },
        collision_tessellation: int("CollisionTesselationLevel"),
        morphing: match find("bMorphingEnabled") {
            Some(PropValue::Bool(b)) => Some(*b),
            _ => None,
        },
        normal_map_layer: int("NormalMapLayer"),
        deco_layers: entries.iter().any(|e| e.name == "DecoLayers"),
    }
}

/// One component's strip checked against the flags (module notes).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StripCheck {
    /// `SectionBaseX`, `SectionBaseY`, `SectionSizeX`, `SectionSizeY`.
    pub section: [usize; 4],
    /// Cells the strip draws, of them along the flipped diagonal; cells it leaves out (each a bit-0 cell).
    pub drawn: usize,
    pub flipped: usize,
    pub hidden: usize,
    /// Strip indices.
    pub indices: usize,
}

/// The strip's triangles in hardware order: degenerate ones skipped, odd ones with their first two corners swapped.
pub fn strip_triangles(indices: &[u16]) -> impl Iterator<Item = [u16; 3]> + '_ {
    indices.windows(3).enumerate().filter_map(|(i, t)| {
        let (a, b, c) = (t[0], t[1], t[2]);
        if a == b || b == c || a == c {
            return None;
        }
        Some(if i % 2 == 0 { [a, b, c] } else { [b, a, c] })
    })
}

/// Checks a strip over a `section` of `field` (`indices` into its `(sx + 1) x (sy + 1)` vertex grid) against the
/// flags: every cell drawn by exactly two triangles sharing its flag's diagonal, every bit-0 cell absent, no triangle
/// outside one cell.
pub fn check_strip(field: &Heightfield, section: [usize; 4], indices: &[u16]) -> Result<StripCheck, String> {
    let [x0, y0, sx, sy] = section;
    let lw = sx + 1;
    let count = lw * (sy + 1);
    if let Some(bad) = indices.iter().find(|&&i| usize::from(i) >= count) {
        return Err(format!("strip index {bad} past the {count} vertices"));
    }
    let mut cells: HashMap<(usize, usize), Vec<[usize; 3]>> = HashMap::new();
    for t in strip_triangles(indices) {
        let t = t.map(usize::from);
        let xs = t.map(|v| v % lw);
        let ys = t.map(|v| v / lw);
        let (cx, cy) = (*xs.iter().min().unwrap_or(&0), *ys.iter().min().unwrap_or(&0));
        if xs.iter().max() != Some(&(cx + 1)) || ys.iter().max() != Some(&(cy + 1)) {
            return Err(format!("strip triangle {t:?} spans more than one cell"));
        }
        cells.entry((cx, cy)).or_default().push(t);
    }
    let mut out = StripCheck { section, drawn: 0, flipped: 0, hidden: 0, indices: indices.len() };
    for cy in 0..sy {
        for cx in 0..sx {
            let flag = field.flags[(y0 + cy) * field.width + x0 + cx];
            let tris = cells.remove(&(cx, cy));
            if flag & 1 != 0 {
                if tris.is_some() {
                    return Err(format!("the strip draws cell ({}, {}), whose flag hides it", x0 + cx, y0 + cy));
                }
                out.hidden += 1;
                continue;
            }
            let a = cy * lw + cx;
            let diagonal = if flag & 2 != 0 { [a + 1, a + lw] } else { [a, a + lw + 1] };
            let ok = tris.as_ref().is_some_and(|t| {
                let mut sorted: Vec<[usize; 3]> = t.iter().map(|x| { let mut s = *x; s.sort_unstable(); s }).collect();
                sorted.dedup();
                t.len() == 2 && sorted.len() == 2 && t.iter().all(|x| diagonal.iter().all(|d| x.contains(d)))
            });
            if !ok {
                return Err(format!("cell ({}, {}): the strip's split disagrees with flag {flag}", x0 + cx, y0 + cy));
            }
            out.drawn += 1;
            out.flipped += usize::from(flag & 2 != 0);
        }
    }
    if !cells.is_empty() {
        return Err(format!("{} strip cells outside the section", cells.len()));
    }
    Ok(out)
}

/// Walks component `index`'s tail (module notes) to its vertex array and index strip, checks the vertices against
/// `field`'s height grid, and the strip by [`check_strip`].
pub fn check_component(pkg: &Package, index: i32, field: &Heightfield) -> Result<StripCheck, String> {
    let object = pkg.object(index).map_err(|e| e.to_string())?;
    let offset = usize::try_from(object.offset).map_err(|_| "a negative export offset")?;
    let size = usize::try_from(object.size).map_err(|_| "a negative export size")?;
    let tagged = props::read_tagged(pkg, index, PropertyPrefix::Component.bytes(), &NoArrayTypes).map_err(|e| e.to_string())?;
    let int = |name: &str| {
        tagged.entries.iter().find_map(|e| match (&e.value, e.index) {
            (PropValue::Int(v), 0) if e.name == name => Some(*v),
            _ => None,
        })
    };
    let get = |name: &str| -> Result<usize, String> {
        usize::try_from(int(name).unwrap_or(0)).map_err(|_| format!("{name} is negative"))
    };
    let section = [get("SectionBaseX")?, get("SectionBaseY")?, get("SectionSizeX")?, get("SectionSizeY")?];
    let [x0, y0, sx, sy] = section;
    if sx == 0 || sy == 0 {
        return Err("no SectionSizeX / SectionSizeY".into());
    }
    if x0 + sx >= field.width || y0 + sy >= field.height {
        return Err(format!("section {section:?} exceeds the {}x{} grid", field.width, field.height));
    }
    let end = offset.checked_add(size).ok_or("the export's end overflows")?;
    let tail_at = offset.checked_add(tagged.end).ok_or("the tail's position overflows")?;
    let tail = pkg.data.get(tail_at..end).ok_or("the tail is past the data")?;
    let word = |at: usize| -> Result<u32, String> {
        let b = tail.get(at..at + 4).ok_or_else(|| format!("the tail ends before byte {}", at + 4))?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    let nodes = word(0)? as usize;
    let at = nodes
        .checked_mul(crate::terrain::light::NODE_BYTES)
        .and_then(|n| n.checked_add(4))
        .filter(|a| *a <= tail.len())
        .ok_or_else(|| format!("{nodes} bounds tree nodes past the tail"))?;
    let (_, after) = crate::lightmap::parse_light_map(tail, at, tail_at)?;
    if (word(after)?, word(after + 4)? as i32) != (1, index) {
        return Err("the light map is not followed by (1, own index)".into());
    }
    let lw = sx + 1;
    let count = lw * (sy + 1);
    let header = (word(after + 8)? as usize, word(after + 12)? as usize);
    if header != (VERTEX_BYTES, count) {
        return Err(format!("the vertex array header is {header:?}, not ({VERTEX_BYTES}, {count})"));
    }
    let vertices = after + 16;
    let vbytes = tail.get(vertices..vertices + VERTEX_BYTES * count).ok_or("the vertex array runs past the tail")?;
    for (i, v) in vbytes.chunks_exact(VERTEX_BYTES).enumerate() {
        let (vx, vy, h) = (usize::from(v[0]), usize::from(v[1]), u16::from_le_bytes([v[2], v[3]]));
        if (vx, vy) != (i % lw, i / lw) || h != field.heights[(y0 + vy) * field.width + x0 + vx] {
            return Err(format!("vertex {i} disagrees with the height grid"));
        }
    }
    // Two retained words, then the strip as a u16 array.
    let strip = vertices + VERTEX_BYTES * count + 8;
    let (elem, n) = (word(strip)? as usize, word(strip + 4)? as usize);
    if elem != 2 {
        return Err(format!("the index array's element size is {elem}, not 2"));
    }
    let ibytes = tail.get(strip + 8..strip + 8 + 2 * n).ok_or("the index strip runs past the tail")?;
    let indices: Vec<u16> = ibytes.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
    check_strip(field, section, &indices)
}

/// How a terrain's components tile it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tiling {
    /// Cells in more than one section; cells in none (of them, cells the mesh draws); component pairs sharing an edge.
    pub overlapping: usize,
    pub uncovered: usize,
    pub uncovered_drawn: usize,
    pub shared_edges: usize,
}

/// How `sections` tile `field` (module notes).
pub fn tiling(field: &Heightfield, sections: &[[usize; 4]]) -> Tiling {
    let (cw, ch) = (field.width.saturating_sub(1), field.height.saturating_sub(1));
    let mut cover = vec![0u8; cw * ch];
    for &[x0, y0, sx, sy] in sections {
        for y in y0..(y0 + sy).min(ch) {
            for x in x0..(x0 + sx).min(cw) {
                cover[y * cw + x] = cover[y * cw + x].saturating_add(1);
            }
        }
    }
    let mut t = Tiling::default();
    for y in 0..ch {
        for x in 0..cw {
            match cover[y * cw + x] {
                0 => {
                    t.uncovered += 1;
                    t.uncovered_drawn += usize::from(field.flags[y * field.width + x] & 1 == 0);
                }
                1 => {}
                _ => t.overlapping += 1,
            }
        }
    }
    for (i, a) in sections.iter().enumerate() {
        for b in &sections[i + 1..] {
            let overlap = |a0: usize, al: usize, b0: usize, bl: usize| a0.max(b0) < (a0 + al).min(b0 + bl);
            let x_touch = a[0] + a[2] == b[0] || b[0] + b[2] == a[0];
            let y_touch = a[1] + a[3] == b[1] || b[1] + b[3] == a[1];
            if (x_touch && overlap(a[1], a[3], b[1], b[3])) || (y_touch && overlap(a[0], a[2], b[0], b[2])) {
                t.shared_edges += 1;
            }
        }
    }
    t
}

/// The world positions of a terrain's boundary samples.
pub fn boundary(field: &Heightfield, affine: &crate::frame::Affine) -> Vec<[f64; 3]> {
    let (w, h) = (field.width, field.height);
    let mut out = Vec::new();
    for y in 0..h {
        for x in 0..w {
            if x == 0 || y == 0 || x + 1 == w || y + 1 == h {
                out.push(affine.point(field.local(x, y)));
            }
        }
    }
    out
}

/// One pair of terrain actors whose boundaries meet: (first, second, seam points, of them more than
/// [`SEAM_TOLERANCE`] apart in height, the largest height gap there, uu).
pub type Seam = (usize, usize, usize, usize, f64);

/// The pairs of `boundaries` (one per terrain) whose samples meet within [`SEAM_TOLERANCE`] in XY.
pub fn actor_seams(boundaries: &[Vec<[f64; 3]>]) -> Vec<Seam> {
    let cell = |p: &[f64; 3]| ((p[0] / SEAM_TOLERANCE).floor() as i64, (p[1] / SEAM_TOLERANCE).floor() as i64);
    let mut grid: HashMap<(i64, i64), Vec<(usize, [f64; 3])>> = HashMap::new();
    for (t, b) in boundaries.iter().enumerate() {
        for p in b {
            grid.entry(cell(p)).or_default().push((t, *p));
        }
    }
    let mut pairs: BTreeMap<(usize, usize), (usize, usize, f64)> = BTreeMap::new();
    for (t, b) in boundaries.iter().enumerate() {
        for p in b {
            let (cx, cy) = cell(p);
            let mut best: BTreeMap<usize, f64> = BTreeMap::new();
            for dx in -1..=1 {
                for dy in -1..=1 {
                    for (u, q) in grid.get(&(cx + dx, cy + dy)).into_iter().flatten() {
                        if *u <= t || (p[0] - q[0]).hypot(p[1] - q[1]) > SEAM_TOLERANCE {
                            continue;
                        }
                        let gap = (p[2] - q[2]).abs();
                        let e = best.entry(*u).or_insert(gap);
                        *e = e.min(gap);
                    }
                }
            }
            for (u, gap) in best {
                let e = pairs.entry((t, u)).or_insert((0, 0, 0.0));
                e.0 += 1;
                e.1 += usize::from(gap > SEAM_TOLERANCE);
                e.2 = e.2.max(gap);
            }
        }
    }
    pairs.into_iter().map(|((a, b), (n, apart, gap))| (a, b, n, apart, gap)).collect()
}

/// The per-map census (module notes): one line per terrain, then the totals.
pub fn census(map: &str, defs: &DefStore, scene: &Scene, plan: &DrawPlan) -> Vec<String> {
    let mut out = Vec::new();
    let (mut terrains, mut read, mut cells, mut hidden, mut flipped) = (0usize, 0usize, 0usize, 0usize, 0usize);
    let (mut comps, mut agree, mut refused, mut decos, mut edges) = (0usize, 0usize, 0usize, 0usize, 0usize);
    let mut boundaries = Vec::new();
    let mut names = Vec::new();
    for (key, t) in scene.terrains.iter() {
        terrains += 1;
        let ExportKey { level, export } = *key;
        let Some(lvl) = usize::try_from(level).ok().and_then(|l| scene.levels.get(l)) else { continue };
        let pkg = defs.packages().get(lvl.package);
        let tags = props::read_tagged(pkg, export, PropertyPrefix::PlacedActor.bytes(), &NoArrayTypes)
            .map(|t| terrain_tags(&t.entries))
            .unwrap_or_default();
        decos += usize::from(tags.deco_layers);
        let name = format!("{}.{}", lvl.name, t.path);
        let field = match &t.field {
            Ok(f) => f,
            Err(e) => {
                out.push(format!("terrain holes {map}: {name}: no field ({e}); {tags:?}"));
                continue;
            }
        };
        read += 1;
        let f = flag_census(field);
        cells += f.cells;
        hidden += f.hidden;
        flipped += f.flipped;
        let mut sections = Vec::new();
        let mut strip = (0usize, 0usize, Vec::new());
        for (i, e) in pkg.exports.iter().enumerate() {
            let Ok(index) = i32::try_from(i + 1) else { break };
            if e.outer != export || e.class == 0 || pkg.path_of(e.class).ok().as_deref() != Some("Engine.TerrainComponent") {
                continue;
            }
            comps += 1;
            match check_component(pkg, index, field) {
                Ok(c) => {
                    agree += 1;
                    strip.0 += 1;
                    sections.push(c.section);
                }
                Err(err) => {
                    refused += 1;
                    strip.1 += 1;
                    strip.2.push(format!("{}: {err}", pkg.path_of(index).unwrap_or_default()));
                }
            }
        }
        let tile = tiling(field, &sections);
        edges += tile.shared_edges;
        out.push(format!(
            "terrain holes {map}: {name}: {}x{} samples, {} cells, {} hidden, {} flipped, {} edge-sample flags, other \
             bits {:?}; {} components, strip agrees with the flags on {}, refused {}; tiling: {} shared edges, {} \
             overlapping cells, {} cells in no section ({} of them drawn); tessellation max {:?} min {:?} distance scale \
             {:?} collision {:?} morphing {:?}; NormalMapLayer {:?}; DecoLayers {}",
            field.width, field.height, f.cells, f.hidden, f.flipped, f.edge_flags, f.other_bits, strip.0 + strip.1,
            strip.0, strip.1, tile.shared_edges, tile.overlapping, tile.uncovered, tile.uncovered_drawn,
            tags.max_tessellation, tags.min_tessellation, tags.distance_scale, tags.collision_tessellation,
            tags.morphing, tags.normal_map_layer, if tags.deco_layers { "tagged (not read)" } else { "none" },
        ));
        for e in strip.2 {
            out.push(format!("terrain holes {map}: refused {e}"));
        }
        let pose = crate::frame::Placement::new(t.pose.location, t.pose.rotation, t.pose.draw_scale, t.pose.draw_scale3d);
        if let Some(a) = pose.affine() {
            boundaries.push(boundary(field, &a));
            names.push(name);
        }
    }
    let seams = actor_seams(&boundaries);
    for (a, b, n, apart, gap) in &seams {
        out.push(format!(
            "terrain holes {map}: seam {} / {}: {n} boundary samples meet in XY, {apart} of them apart in height, \
             largest gap {gap:.2} uu",
            names[*a], names[*b]
        ));
    }
    // The layer materials' normal and specular maps, by unique material path.
    let mut layer_paths: Vec<&str> = scene
        .terrains
        .iter()
        .flat_map(|(_, t)| t.layers.iter().flat_map(|l| l.materials.iter().filter_map(|m| m.material.as_deref())))
        .collect();
    layer_paths.sort_unstable();
    layer_paths.dedup();
    let (mut with_normal, mut with_spec, mut no_slot) = (0usize, 0usize, 0usize);
    let mut sources: BTreeMap<&str, usize> = BTreeMap::new();
    for path in &layer_paths {
        let Some(i) = plan.slots.iter().position(|s| s.path == *path) else {
            no_slot += 1;
            continue;
        };
        if let Some(n) = plan.normals.slots.get(i) {
            *sources.entry(n.source.label()).or_default() += 1;
            with_normal += usize::from(!n.candidates.is_empty());
        }
        with_spec += usize::from(plan.slots[i].specular.lit());
    }
    let blended_layers: usize = plan.terrain_layers.blends.iter().map(|b| b.layers.len()).sum();
    let blended_normals: usize = plan.terrain_layers.blends.iter().flat_map(|b| &b.layers).filter(|l| {
        l.slot.and_then(|s| plan.normals.slots.get(s as usize)).is_some_and(|n| !n.candidates.is_empty())
    }).count();
    out.push(format!(
        "terrain holes {map}: {terrains} terrains, {read} fields read; {cells} cells, {hidden} hidden, {flipped} \
         flipped; {comps} components, strip agrees on {agree}, refused {refused}; {edges} shared component edges (one \
         mesh per terrain: no crack); {} terrain pairs meet; {decos} terrains with DecoLayers",
        seams.len()
    ));
    out.push(format!(
        "terrain holes {map}: layer materials: {} unique, {no_slot} without a plan slot; {with_normal} name a normal map \
         (by source {sources:?}); {with_spec} have specular; blended layers {blended_layers}, {blended_normals} with a \
         normal map",
        layer_paths.len()
    ));
    out
}

// ------------------------------------------------------------------------------------------------- layer normals

/// What the terrain pass's layer normals uploaded (module notes, "Layer normal maps").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct NormalUpload {
    /// Blended layers drawn with a normal map; with candidates none of which decoded with a vector form; without one.
    pub mapped: usize,
    pub undecoded: usize,
    pub none: usize,
    /// Mapped layers in the swizzled (alpha, green) form; resampled to the array's size.
    pub swizzled: usize,
    pub resampled: usize,
}

impl std::fmt::Display for NormalUpload {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "layer normals: {} mapped ({} swizzled AG, {} resampled), {} undecoded, {} without a normal map",
            self.mapped, self.swizzled, self.resampled, self.undecoded, self.none
        )
    }
}

/// Bytes of the per-layer normal uniform: [`crate::terrain::layers::MAX_LAYERS`] `vec4`s, x the form
/// ([`crate::material::normal::NormalForm::shader_value`], 0 none), y the layer's slice in the normal array.
pub const NORMAL_INFO_BYTES: usize = crate::terrain::layers::MAX_LAYERS * 16;

/// The per-layer normal uniform from each layer's `(form, slice)`.
pub fn normal_info_bytes(layers: &[(f32, u32)]) -> Vec<u8> {
    let mut v = vec![0f32; NORMAL_INFO_BYTES / 4];
    for (i, (form, slice)) in layers.iter().take(crate::terrain::layers::MAX_LAYERS).enumerate() {
        v[i * 4] = *form;
        v[i * 4 + 1] = *slice as f32;
    }
    v.iter().flat_map(|f| f.to_le_bytes()).collect()
}

/// One blend's layer normals ready for upload: the compact array's slices (linear RGBA mips, each slice one mapped
/// layer, a flat 1 x 1 slice when none is) and each layer's `(form, slice)`.
pub struct LayerNormals {
    pub size: (u32, u32),
    pub slices: Vec<Vec<(u32, u32, Vec<u8>)>>,
    pub layers: Vec<(f32, u32)>,
}

/// Picks and decodes each blended layer's normal map (lane V1-NORMAL's slot candidates, linear, its form by
/// `form_of`), resampled to the largest at most `max_dimension`.
pub fn layer_normals(
    plan: &DrawPlan,
    blend: &crate::terrain::layers::TerrainBlend,
    max_dimension: u32,
    textures: &mut dyn FnMut(&str) -> Result<ow_assets::texture::TextureAsset, String>,
    upload: &mut NormalUpload,
) -> LayerNormals {
    use crate::material::normal::{NormalForm, form_of};
    let n = blend.layers.len().min(crate::terrain::layers::MAX_LAYERS);
    let mut images: Vec<(u32, u32, Vec<u8>)> = Vec::new();
    let mut layers = Vec::with_capacity(n);
    for layer in &blend.layers[..n] {
        let normal = layer.slot.and_then(|s| plan.normals.slots.get(s as usize)).filter(|n| !n.candidates.is_empty());
        let Some(normal) = normal else {
            upload.none += 1;
            layers.push((0.0, 0));
            continue;
        };
        let mut failed: Vec<String> = Vec::new();
        let picked = loop {
            let Some(pick) = crate::draw::pick_from(&normal.candidates, &|p| !failed.iter().any(|f| f == p)) else { break None };
            let path = pick.path.clone();
            match textures(&path) {
                Ok(t) if form_of(&t).is_some() && t.mips.first().is_some_and(|m| m.width > 0 && m.height > 0) => break Some(t),
                _ => failed.push(path),
            }
        };
        let Some(t) = picked else {
            upload.undecoded += 1;
            layers.push((0.0, 0));
            continue;
        };
        let form = form_of(&t);
        upload.swizzled += usize::from(form == Some(NormalForm::Ag));
        let Some(m) = t.mips.into_iter().find(|m| m.width <= max_dimension && m.height <= max_dimension) else {
            upload.undecoded += 1;
            layers.push((0.0, 0));
            continue;
        };
        upload.mapped += 1;
        layers.push((NormalForm::shader_value(form), images.len() as u32));
        images.push((m.width, m.height, m.rgba));
    }
    let (aw, ah) = images.iter().fold((1u32, 1u32), |(w, h), (iw, ih, _)| (w.max(*iw), h.max(*ih)));
    let mut slices = Vec::with_capacity(images.len().max(1));
    for (w, h, rgba) in images {
        upload.resampled += usize::from((w, h) != (aw, ah));
        slices.push(crate::terrain::layers::box_mips(crate::terrain::layers::resample(&rgba, w, h, aw, ah), aw, ah));
    }
    if slices.is_empty() {
        slices.push(crate::terrain::layers::box_mips(vec![128, 128, 255, 255], 1, 1));
    }
    LayerNormals { size: (aw, ah), slices, layers }
}

/// Uploads [`LayerNormals`] as a linear 2D array and its info uniform; returns the array's view and the buffer.
pub fn upload_normals(device: &wgpu::Device, queue: &wgpu::Queue, normals: &LayerNormals) -> (wgpu::TextureView, wgpu::Buffer) {
    use wgpu::util::DeviceExt;
    let (aw, ah) = normals.size;
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("terrain normals"),
        size: wgpu::Extent3d { width: aw, height: ah, depth_or_array_layers: normals.slices.len() as u32 },
        mip_level_count: normals.slices[0].len() as u32,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    for (slice, levels) in normals.slices.iter().enumerate() {
        for (level, (w, h, rgba)) in levels.iter().enumerate() {
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: level as u32,
                    origin: wgpu::Origin3d { x: 0, y: 0, z: slice as u32 },
                    aspect: wgpu::TextureAspect::All,
                },
                rgba,
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: Some(*h) },
                wgpu::Extent3d { width: *w, height: *h, depth_or_array_layers: 1 },
            );
        }
    }
    let view = texture.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(wgpu::TextureViewDimension::D2Array),
        ..Default::default()
    });
    let info = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("terrain normal info"),
        contents: &normal_info_bytes(&normals.layers),
        usage: wgpu::BufferUsages::UNIFORM,
    });
    (view, info)
}

/// The terrain pass's layer-normal WGSL (put before `crate::terrain::layers::TERRAIN_SHADER`): the array, the
/// per-layer info, and one layer's perturbed normal with the tangent along the layer's `u` mapping row and the
/// binormal along its `v` row, both through the model's linear part (`m` its columns) into world space, then lane
/// V1-NORMAL's `perturb_normal` (which removes their components along the normal).
pub const SHADER: &str = r#"
// Lane V2-TERRAINHOLES: per-layer normal maps (crate::terrain::holes).
@group(3) @binding(6) var terrain_normals: texture_2d_array<f32>;
@group(3) @binding(7) var<uniform> terrain_normal_info: array<vec4<f32>, 16>;

fn terrain_layer_normal(unit: vec3<f32>, m: mat3x3<f32>, u: vec4<f32>, v: vec4<f32>, texel: vec4<f32>, form: f32) -> vec3<f32> {
    let t = m * u.xyz;
    let b = m * v.xyz;
    return perturb_normal(unit, vec4<f32>(t, 1.0), b, texel, form);
}
"#;

// ------------------------------------------------------------------------------------------------- the census run

/// `ow-host --game DIR --terrain-census MAP [MAP]...`.
#[derive(Debug, Clone, PartialEq)]
pub struct CensusArgs {
    pub game: std::path::PathBuf,
    pub maps: Vec<String>,
}

/// Parses `--game DIR --terrain-census MAP [MAP]...`; any other flag is refused.
pub fn parse_args(args: &[std::ffi::OsString]) -> Result<CensusArgs, String> {
    let mut game = None;
    let mut maps = Vec::new();
    let mut census = false;
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let text = arg.to_str().ok_or_else(|| format!("unknown argument {}", arg.to_string_lossy()))?;
        match text {
            "--game" => {
                let value = it.next().and_then(|v| v.to_str()).ok_or("--game needs a folder")?;
                if game.replace(std::path::PathBuf::from(value)).is_some() {
                    return Err("--game given twice".into());
                }
            }
            "--terrain-census" => census = true,
            flag if flag.starts_with("--") => {
                return Err(format!("--terrain-census takes --game and map names only, not {flag}"));
            }
            map if census => maps.push(map.to_string()),
            other => return Err(format!("unknown argument {other}")),
        }
    }
    if maps.is_empty() {
        return Err("--terrain-census needs at least one map name".into());
    }
    Ok(CensusArgs { game: game.ok_or("--game is required")?, maps })
}

/// Prints each map's census; the exit code is 1 when a map fails to load.
pub fn run(args: &CensusArgs) -> std::process::ExitCode {
    let mut code = std::process::ExitCode::SUCCESS;
    for map in &args.maps {
        match census_of(args, map) {
            Ok(lines) => lines.iter().for_each(|l| println!("{l}")),
            Err(e) => {
                eprintln!("ow-host --terrain-census: {map}: {e}");
                code = std::process::ExitCode::from(1);
            }
        }
    }
    code
}

fn census_of(args: &CensusArgs, map: &str) -> Result<Vec<String>, String> {
    use ow_core::{PackageName, ParityMode};
    use ow_defs::identity::IdentityPolicy;
    use ow_object::heap::ObjectSpace;
    let install = crate::find_install(&args.game).map_err(|e| e.to_string())?;
    let (map, file) = crate::movement::sanctuary::resolve_map(&install.cooked, map).map_err(|e| e.to_string())?;
    let name = PackageName::parse(&map).map_err(|_| format!("{map:?} is not a package name"))?;
    let mut defs = DefStore::open(install.cooked.clone(), IdentityPolicy::FirstInScanOrder, ParityMode::Off)
        .map_err(|e| e.to_string())?;
    let mut space = ObjectSpace::new();
    let assets = crate::scene::SceneAssets::new(install.cooked.clone());
    let scene =
        Scene::load_at(&mut defs, &mut space, &assets, &name, file.as_deref()).map_err(|e| format!("loading {map}: {e}"))?;
    let library = crate::material::MaterialLibrary::read(&mut defs, &mut space, &scene);
    let plan = DrawPlan::build_visible(&scene, Some(&library), None, None);
    Ok(census(&map, &defs, &scene, &plan))
}

#[cfg(test)]
mod tests;
