//! Owner: BL2_MMO fork. A placed `Engine.Terrain` actor's height field and cell flags, and its cells as triangles, for
//! the host's collision. A port of `tools/terrain_decode.py` `decode_terrain` (the native arrays) and of the cell rule
//! `decode_component_geometry` checks against the native index strip (`tools/prepare_terrain.py` module notes). Nothing
//! here draws terrain, blends layers or reads the component strips.
//!
//! AI-assisted (Claude Code). Decision: `docs/decisions/2026-12/2026-12-05-10-*`.
//!
//! **Where the data is** (the tool's reading, fitted to the installed Sanctuary terrains; **UNVERIFIED** beyond them):
//! the actor's tags start at the placed-actor prefix (26 bytes, as for the navigation mesh); right after the `None` tag
//! come a count and that many `u16` heights, then a count and that many flag bytes. Both counts must equal
//! `(NumPatchesX + 1) x (NumPatchesY + 1)` (the tagged ints, each above 0), and the arrays must fit the export. Any other
//! shape is refused, never guessed. What follows the flags (alpha maps, weighted materials) is read separately by
//! [`read_weighted_maps`] (lane V2-TERRAINLAYERS).
//!
//! **The samples** are row-major along +X, then +Y. Sample `(x, y)` sits at `(x, y, (h - 32768) / 128)` in the actor's
//! local space (patch units), which the actor's pose (`DrawScale3D` x `DrawScale`, then `Rotation`, then `Location`)
//! places in the world (`tools/prepare_level.py` `transform`, the tool's "corroborated by component bounds").
//!
//! **The cells.** Cell `(x, y)` (corners `x..=x+1`, `y..=y+1`) takes the flag of sample `(x, y)`: bit 0 set means no
//! cell (a hole), bit 1 a flipped diagonal (corner `x+1, y` to `x, y+1`; otherwise `x, y` to `x+1, y+1`). On every
//! installed Sanctuary component the native index strip agrees with these bits (the tool checks it); the meaning of
//! the bits elsewhere, and cells outside every component's section, are **UNVERIFIED**.

use std::fmt;

use ow_package::package::{Package, PackageError};
use ow_package::props::{self, NoArrayTypes, PropError, PropValue};
use ow_package::reader::ReadError;

use crate::navmesh::PLACED_ACTOR_PREFIX;

/// The tool's sample budget (`MAX_SAMPLES`): a larger field is refused.
pub const MAX_SAMPLES: usize = 4_000_000;

/// A terrain's samples and flags.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heightfield {
    /// Samples along X (`NumPatchesX + 1`) and along Y (`NumPatchesY + 1`).
    pub width: usize,
    pub height: usize,
    /// `width x height` raw heights, row-major (+X, then +Y).
    pub heights: Vec<u16>,
    /// `width x height` flag bytes, the same order.
    pub flags: Vec<u8>,
}

/// One cell: its corner sample and whether its diagonal is flipped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cell {
    pub x: usize,
    pub y: usize,
    pub flipped: bool,
}

impl Heightfield {
    /// Sample `(x, y)` in local space (patch units): `(x, y, (h - 32768) / 128)`.
    pub fn local(&self, x: usize, y: usize) -> [f64; 3] {
        let h = self.heights[y * self.width + x];
        [x as f64, y as f64, (f64::from(h) - 32768.0) / 128.0]
    }

    /// The cells that exist (module notes), row by row.
    pub fn cells(&self) -> impl Iterator<Item = Cell> + '_ {
        let (w, h) = (self.width, self.height);
        (0..h.saturating_sub(1)).flat_map(move |y| {
            (0..w.saturating_sub(1)).filter_map(move |x| {
                let flag = self.flags[y * w + x];
                (flag & 1 == 0).then_some(Cell { x, y, flipped: flag & 2 != 0 })
            })
        })
    }

    /// A cell's two triangles as local points, split along its diagonal (module notes).
    pub fn triangles(&self, c: Cell) -> [[[f64; 3]; 3]; 2] {
        let a = self.local(c.x, c.y);
        let b = self.local(c.x + 1, c.y);
        let cc = self.local(c.x, c.y + 1);
        let d = self.local(c.x + 1, c.y + 1);
        if c.flipped { [[a, cc, b], [b, cc, d]] } else { [[a, cc, d], [a, d, b]] }
    }
}

/// Why a terrain was not read.
#[derive(Debug)]
pub enum TerrainError {
    NotTerrain(String),
    Package(PackageError),
    Props(PropError),
    Read(ReadError),
    /// `NumPatchesX` / `NumPatchesY` missing, not an int, or not above 0.
    BadDimensions,
    /// More samples than [`MAX_SAMPLES`].
    TooLarge(usize),
    /// A count that does not equal the sample count (which array, the count read).
    CountMismatch(&'static str, i64),
    /// The arrays run past the export.
    Truncated,
}

impl fmt::Display for TerrainError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TerrainError::NotTerrain(c) => write!(f, "not a Terrain actor (class {c})"),
            TerrainError::Package(e) => write!(f, "terrain: {e}"),
            TerrainError::Props(e) => write!(f, "terrain tags: {e}"),
            TerrainError::Read(e) => write!(f, "terrain arrays: {e}"),
            TerrainError::BadDimensions => write!(f, "terrain: NumPatchesX / NumPatchesY missing or not above 0"),
            TerrainError::TooLarge(n) => write!(f, "terrain: {n} samples, above the budget {MAX_SAMPLES}"),
            TerrainError::CountMismatch(what, n) => write!(f, "terrain: the {what} count {n} does not match the patches"),
            TerrainError::Truncated => write!(f, "terrain: the arrays run past the export"),
        }
    }
}

impl std::error::Error for TerrainError {}

impl From<PackageError> for TerrainError {
    fn from(e: PackageError) -> Self {
        TerrainError::Package(e)
    }
}
impl From<PropError> for TerrainError {
    fn from(e: PropError) -> Self {
        TerrainError::Props(e)
    }
}
impl From<ReadError> for TerrainError {
    fn from(e: ReadError) -> Self {
        TerrainError::Read(e)
    }
}

/// Reads export `index` of `package`, a placed `Terrain` actor (module notes).
pub fn read_terrain(package: &Package, index: i32) -> Result<Heightfield, TerrainError> {
    let object = package.object(index)?;
    let class = if object.class == 0 { String::new() } else { package.object(object.class)?.name.clone() };
    if class != "Terrain" {
        return Err(TerrainError::NotTerrain(class));
    }
    let tagged = props::read_tagged(package, index, PLACED_ACTOR_PREFIX, &NoArrayTypes)?;
    let int = |name: &str| {
        tagged.entries.iter().find(|e| e.name == name && e.index == 0).and_then(|e| match e.value {
            PropValue::Int(v) if v > 0 => usize::try_from(v).ok(),
            _ => None,
        })
    };
    let (Some(px), Some(py)) = (int("NumPatchesX"), int("NumPatchesY")) else {
        return Err(TerrainError::BadDimensions);
    };
    let (width, height) = (px + 1, py + 1);
    let count = width.checked_mul(height).ok_or(TerrainError::TooLarge(usize::MAX))?;
    if count > MAX_SAMPLES {
        return Err(TerrainError::TooLarge(count));
    }
    let (begin, end) = props::property_range(package, index, PLACED_ACTOR_PREFIX)?;
    let base = begin - PLACED_ACTOR_PREFIX;
    let mut r = package.reader();
    r.set_pos(base + tagged.end);
    r.set_limit(end);
    let need = 8 + 3 * count;
    if r.limit().saturating_sub(r.pos()) < need {
        return Err(TerrainError::Truncated);
    }
    let n = r.u32()?;
    if n as usize != count {
        return Err(TerrainError::CountMismatch("height", i64::from(n)));
    }
    let raw = r.take(2 * count)?;
    let heights: Vec<u16> = raw.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
    let n = r.u32()?;
    if n as usize != count {
        return Err(TerrainError::CountMismatch("flag", i64::from(n)));
    }
    let flags = r.take(count)?.to_vec();
    Ok(Heightfield { width, height, heights, flags })
}

// Lane V2-TERRAINLAYERS (decision `2026-12-06-*-terrain-layers-*`): the cooked weighted materials after the flags.

/// One cooked weighted material: its per-sample weights and what they pair with (package references in the terrain's
/// own file).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WeightedMap {
    /// `width x height` weight bytes, row-major (+X, then +Y), on the weight grid.
    pub data: Vec<u8>,
    /// The `TerrainMaterial` the weights belong to.
    pub material: i32,
    /// The `TerrainWeightMapTexture` paired with it (entry `i` of the second list pairs with weight `i`).
    pub texture: i32,
}

/// A terrain's weighted materials (`tools/terrain_decode.py` `decode_alpha_maps` and `decode_weighted_materials`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WeightedMaps {
    /// `WeightmapTesselationLevel` (default 1): weight sample `(x, y)` sits at patch `(x, y) / tessellation`.
    pub tessellation: usize,
    /// The weight grid: `NumPatchesX x tessellation + 1` by `NumPatchesY x tessellation + 1`.
    pub width: usize,
    pub height: usize,
    /// How many per-layer alpha maps came first (0 when the tail does not start with them); not read further.
    pub alpha_maps: usize,
    pub maps: Vec<WeightedMap>,
}

/// The most weighted materials the reader takes (the tool's bound).
pub const MAX_WEIGHTED: usize = 64;

/// Reads the weighted materials of export `index`, a `Terrain` with `layers` entries in `Layers`. The tool's layout,
/// observed on the eight installed Sanctuary terrains (2026-09-22) and **UNVERIFIED** elsewhere: after the flags,
/// optionally a `u32` equal to `layers` and that many (`u32` count = the weight grid, the bytes) alpha maps; then a
/// `u32` entry count (1 to [`MAX_WEIGHTED`]), each entry a `u32` count = the weight grid, the bytes, then `i32` SizeX,
/// SizeY (the grid), the owner (this export) and a non-zero `TerrainMaterial` reference; then a `u32` equal to the
/// entry count and that many positive `TerrainWeightMapTexture` references. Any other shape is refused.
pub fn read_weighted_maps(package: &Package, index: i32, layers: usize) -> Result<WeightedMaps, TerrainError> {
    let object = package.object(index)?;
    let class = if object.class == 0 { String::new() } else { package.object(object.class)?.name.clone() };
    if class != "Terrain" {
        return Err(TerrainError::NotTerrain(class));
    }
    let tagged = props::read_tagged(package, index, PLACED_ACTOR_PREFIX, &NoArrayTypes)?;
    let int = |name: &str| {
        tagged.entries.iter().find(|e| e.name == name && e.index == 0).map(|e| match e.value {
            PropValue::Int(v) if v > 0 => usize::try_from(v).ok(),
            _ => None,
        })
    };
    let (Some(Some(px)), Some(Some(py))) = (int("NumPatchesX"), int("NumPatchesY")) else {
        return Err(TerrainError::BadDimensions);
    };
    let tessellation = match int("WeightmapTesselationLevel") {
        None => 1,
        Some(Some(t)) => t,
        Some(None) => return Err(TerrainError::BadDimensions),
    };
    let samples = (px + 1).checked_mul(py + 1).ok_or(TerrainError::TooLarge(usize::MAX))?;
    let (gw, gh) = (
        px.checked_mul(tessellation).and_then(|v| v.checked_add(1)).ok_or(TerrainError::TooLarge(usize::MAX))?,
        py.checked_mul(tessellation).and_then(|v| v.checked_add(1)).ok_or(TerrainError::TooLarge(usize::MAX))?,
    );
    let grid = gw.checked_mul(gh).ok_or(TerrainError::TooLarge(usize::MAX))?;
    if samples > MAX_SAMPLES || grid > MAX_SAMPLES {
        return Err(TerrainError::TooLarge(samples.max(grid)));
    }
    let (begin, end) = props::property_range(package, index, PLACED_ACTOR_PREFIX)?;
    let base = begin - PLACED_ACTOR_PREFIX;
    let end = end.min(package.data.len());
    // The tail starts after the heights and flags read_terrain reads (counts checked there; skipped here).
    let tail = base + tagged.end + 8 + 3 * samples;
    let data: &[u8] = &package.data;
    let u32_at = |at: usize| -> Option<u32> {
        (at.checked_add(4)? <= end.min(data.len())).then(|| u32::from_le_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]]))
    };
    let i32_at = |at: usize| u32_at(at).map(|v| v as i32);
    // The optional alpha maps.
    let mut alpha = None;
    if u32_at(tail).is_some_and(|n| n as usize == layers) {
        let mut at = tail + 4;
        let mut ok = true;
        for _ in 0..layers {
            if u32_at(at).is_none_or(|n| n as usize != grid) || at + 4 + grid > end {
                ok = false;
                break;
            }
            at += 4 + grid;
        }
        if ok {
            alpha = Some(at);
        }
    }
    let mut at = alpha.unwrap_or(tail);
    let entries = u32_at(at).ok_or(TerrainError::Truncated)? as usize;
    if !(1..=MAX_WEIGHTED).contains(&entries) {
        return Err(TerrainError::CountMismatch("weighted material", entries as i64));
    }
    at += 4;
    let mut maps = Vec::with_capacity(entries);
    for _ in 0..entries {
        let n = u32_at(at).ok_or(TerrainError::Truncated)?;
        if n as usize != grid {
            return Err(TerrainError::CountMismatch("weight", i64::from(n)));
        }
        if at + 4 + grid + 16 > end {
            return Err(TerrainError::Truncated);
        }
        let bytes = data[at + 4..at + 4 + grid].to_vec();
        let at2 = at + 4 + grid;
        let (sx, sy, owner, material) = (i32_at(at2), i32_at(at2 + 4), i32_at(at2 + 8), i32_at(at2 + 12));
        if sx != i32::try_from(gw).ok() || sy != i32::try_from(gh).ok() {
            return Err(TerrainError::CountMismatch("weight size", i64::from(sx.unwrap_or(-1))));
        }
        if owner != Some(index) || material.is_none_or(|m| m == 0) {
            return Err(TerrainError::CountMismatch("weight owner", i64::from(owner.unwrap_or(-1))));
        }
        maps.push(WeightedMap { data: bytes, material: material.unwrap_or(0), texture: 0 });
        at = at2 + 16;
    }
    let n = u32_at(at).ok_or(TerrainError::Truncated)? as usize;
    if n != entries {
        return Err(TerrainError::CountMismatch("weight texture", n as i64));
    }
    at += 4;
    if at + 4 * entries > end {
        return Err(TerrainError::Truncated);
    }
    for (k, map) in maps.iter_mut().enumerate() {
        let t = i32_at(at + 4 * k).unwrap_or(0);
        if t <= 0 {
            return Err(TerrainError::CountMismatch("weight texture reference", i64::from(t)));
        }
        map.texture = t;
    }
    Ok(WeightedMaps { tessellation, width: gw, height: gh, alpha_maps: if alpha.is_some() { layers } else { 0 }, maps })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An invented 3 x 2 field: heights rising along X, one hole and one flipped cell.
    fn field() -> Heightfield {
        Heightfield {
            width: 3,
            height: 2,
            heights: vec![32768, 32768 + 128, 32768 + 256, 32768, 32768 + 128, 32768 + 256],
            flags: vec![0, 2, 1, 0, 0, 0],
        }
    }

    #[test]
    fn samples_sit_at_patch_units_with_the_height_scaled() {
        let f = field();
        assert_eq!(f.local(0, 0), [0.0, 0.0, 0.0]);
        assert_eq!(f.local(2, 1), [2.0, 1.0, 2.0]);
    }

    #[test]
    fn cells_follow_the_flag_of_their_first_corner() {
        let f = field();
        // Cells exist for x in 0..2, y in 0..1; the flag at (0, 0) is 0, at (1, 0) is 2 (flipped). The hole flag at
        // (2, 0) is on the last column, which starts no cell.
        let cells: Vec<Cell> = f.cells().collect();
        assert_eq!(cells, vec![Cell { x: 0, y: 0, flipped: false }, Cell { x: 1, y: 0, flipped: true }]);
        let mut holed = field();
        holed.flags[0] = 1;
        assert_eq!(holed.cells().count(), 1, "bit 0 is a hole");
    }

    #[test]
    fn the_diagonal_follows_bit_1() {
        let f = field();
        let [t0, t1] = f.triangles(Cell { x: 0, y: 0, flipped: false });
        // Unflipped: both triangles share corner (0, 0) and the far corner (1, 1).
        assert!(t0.contains(&f.local(0, 0)) && t0.contains(&f.local(1, 1)));
        assert!(t1.contains(&f.local(0, 0)) && t1.contains(&f.local(1, 1)));
        let [u0, u1] = f.triangles(Cell { x: 0, y: 0, flipped: true });
        // Flipped: both share (1, 0) and (0, 1).
        assert!(u0.contains(&f.local(1, 0)) && u0.contains(&f.local(0, 1)));
        assert!(u1.contains(&f.local(1, 0)) && u1.contains(&f.local(0, 1)));
    }
}

// Lane V2-TERRAINLAYERS: the weighted-material reader on an invented terrain (AGENTS.md rule 9).
#[cfg(test)]
mod weighted_tests {
    use super::*;
    use ow_package::testkit::PackageBuilder;

    /// An invented 1 x 1-patch terrain (2 x 2 samples) with tessellation 2 (a 3 x 3 weight grid), `alpha` alpha maps
    /// for its two layers, and two weighted materials: `tail` edits the bytes after the flags.
    fn package(alpha: bool, edit: impl Fn(&mut Vec<u8>)) -> Package {
        let mut b = PackageBuilder::new_empty();
        b.names(["None"]);
        let mut payload = vec![0u8; PLACED_ACTOR_PREFIX];
        payload.extend(b.int_tag("NumPatchesX", 1));
        payload.extend(b.int_tag("NumPatchesY", 1));
        payload.extend(b.int_tag("WeightmapTesselationLevel", 2));
        payload.extend(b.none());
        let u32s = |t: &mut Vec<u8>, v: u32| t.extend_from_slice(&v.to_le_bytes());
        u32s(&mut payload, 4);
        payload.extend([0u8; 8]);
        u32s(&mut payload, 4);
        payload.extend([0u8; 4]);
        let mut tail = Vec::new();
        if alpha {
            u32s(&mut tail, 2);
            for _ in 0..2 {
                u32s(&mut tail, 9);
                tail.extend([7u8; 9]);
            }
        }
        u32s(&mut tail, 2);
        for (k, material) in [(0u8, -2i32), (1, -3)] {
            u32s(&mut tail, 9);
            tail.extend((0..9u8).map(|i| i * 10 + k));
            for v in [3i32, 3, 1, material] {
                tail.extend_from_slice(&v.to_le_bytes());
            }
        }
        u32s(&mut tail, 2);
        for t in [2i32, 3] {
            tail.extend_from_slice(&t.to_le_bytes());
        }
        edit(&mut tail);
        payload.extend(tail);
        let cls = b.add_import("Core", "Class", 0, "Terrain");
        b.add_import("Engine", "TerrainMaterial", 0, "TMat_A");
        b.add_import("Engine", "TerrainMaterial", 0, "TMat_B");
        let wcls = b.add_import("Core", "Class", 0, "TerrainWeightMapTexture");
        b.add_export(cls, "Terrain_0", payload);
        b.add_export(wcls, "TerrainWeightMapTexture_0", vec![0u8; 4]);
        b.add_export(wcls, "TerrainWeightMapTexture_1", vec![0u8; 4]);
        Package::from_decoded(Default::default(), "probe".into(), b.build()).unwrap()
    }

    #[test]
    fn invented_weighted_materials_read_back_with_and_without_alpha_maps() {
        for alpha in [true, false] {
            let w = read_weighted_maps(&package(alpha, |_| {}), 1, 2).unwrap();
            assert_eq!((w.tessellation, w.width, w.height), (2, 3, 3));
            assert_eq!(w.alpha_maps, if alpha { 2 } else { 0 });
            assert_eq!(w.maps.len(), 2);
            assert_eq!(w.maps[1].data, (0..9u8).map(|i| i * 10 + 1).collect::<Vec<_>>());
            assert_eq!((w.maps[0].material, w.maps[0].texture), (-2, 2));
            assert_eq!((w.maps[1].material, w.maps[1].texture), (-3, 3));
        }
    }

    #[test]
    fn other_shapes_are_refused() {
        // A weight count that is not the grid.
        let bad_count = package(false, |t| t[4] = 8);
        assert!(matches!(read_weighted_maps(&bad_count, 1, 2), Err(TerrainError::CountMismatch("weight", 8))));
        // A texture list whose count differs from the entries.
        let bad_list = package(false, |t| {
            let at = t.len() - 12;
            t[at] = 3;
        });
        assert!(read_weighted_maps(&bad_list, 1, 2).is_err());
        // Cut short.
        let short = package(false, |t| t.truncate(t.len() - 2));
        assert!(matches!(read_weighted_maps(&short, 1, 2), Err(TerrainError::Truncated)));
    }
}
