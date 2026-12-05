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
//! shape is refused, never guessed. What follows the flags (alpha maps, weighted materials) is not read.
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
