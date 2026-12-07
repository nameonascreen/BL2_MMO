//! Owner: BL2_MMO fork. A level's root BSP `Engine.Model`: its convex polygons, for the host's collision and drawing. A
//! port of `tools/bsp_decode.py` `read_arrays`, `decode_model` and `polygon_triangles`, with the tool's checks. No
//! BSP solver is read here; `ModelComponent` membership and light maps are read by `ow-host`'s `bsp_light` (lane
//! V2-BSPLIGHT).
//!
//! AI-assisted (Claude Code). Decision: `docs/decisions/2026-12/2026-12-05-12-*`.
//!
//! **Where the data is** (the tool's reading of the installed packages; **UNVERIFIED** beyond them): the model's tags
//! start at the plain object prefix (4 bytes); after the `None` tag come 28 zero bytes (a root model's; a
//! volume-owned model has other bytes there and is not read), then:
//! 1. vectors: `u32` stride 12, `u32` count, `count x 3 f32`;
//! 2. points: the same;
//! 3. nodes: `u32` stride 64, `u32` count, each `4 f32` (the plane) and `12 i32`;
//! 4. an `i32` that must be the model's own export index;
//! 5. surfaces: `u32` count, each 60 bytes (`8 i32`, `4 f32`, `3 i32`);
//! 6. vertices: `u32` stride 24, `u32` count, each `2 i32` and `4 f32`.
//!
//! **A polygon per node**: its vertices `first = int 0`, `count = (int 9 >> 16) & 255` of the node's ints, its surface
//! `int 1`; each vertex's first int is a point index. The surface's int 3 indexes the vector pool, which must equal
//! the surface's own normal (floats 0..3) within 0.001; the node's plane and the surface's plane must agree (dot
//! at least 0.999, every point within 0.02 of the surface plane); the polygon must be planar, convex and ordered with
//! its plane, every point within 0.02 of the node plane. It becomes a triangle fan from its first point, leaving out
//! zero-area triangles. Anything else refuses the whole model. The surface's int 0 is kept as the material reference,
//! and ints 2, 4 and 5 as the texture base point and axes (each must index its pool, as the tool checks).
//!
//! Lane V2-BSPLIGHT hook: each polygon vertex's light-map UV, read as the first float pair after a vertex record's
//! two ints (a pair with a non-finite value leaves the polygon's list empty; the geometry is read as before), and the
//! node's int 3 (the tool's `n[7]`, counting the plane's four floats) as its component ordinal (low 16 bits) and position in that component (high 16 bits), the back
//! references `tools/bsp_decode.py` checks. Both are fits checked by `ow-host`'s `bsp_light` oracles: **UNVERIFIED**.

use std::fmt;

use ow_package::package::{Package, PackageError};
use ow_package::props::{self, NoArrayTypes, PropError};
use ow_package::reader::{ReadError, Reader};

/// Where a plain object's tags start.
pub const OBJECT_PREFIX: usize = 4;
/// The tool's item budget per array.
pub const MAX_ITEMS: usize = 1_000_000;
/// The tool's plane tolerance, uu.
pub const PLANE_TOLERANCE: f64 = 0.02;

/// One convex polygon of the model.
#[derive(Debug, Clone, PartialEq)]
pub struct Polygon {
    pub points: Vec<[f64; 3]>,
    /// The node's plane: unit normal and distance (`n . p = d`).
    pub plane: [f64; 4],
    /// Fan triangles as indices into `points`, ordered with the plane.
    pub triangles: Vec<[usize; 3]>,
    /// The surface's material reference (into the model's package).
    pub material: i32,
    /// The surface's texture base point and U and V axes (surface ints 2, 4 and 5 into the point and vector pools;
    /// docs/verification/BSP_TEXTURE_AXES.md).
    pub base: [f64; 3],
    pub texture_u: [f64; 3],
    pub texture_v: [f64; 3],
    /// Lane V2-BSPLIGHT hook: each point's light-map UV (empty where a value was not finite); module notes.
    pub lightmap_uvs: Vec<[f64; 2]>,
    /// Lane V2-BSPLIGHT hook: the node's component ordinal and position in it (node int 3); module notes.
    pub component: [u16; 2],
}

/// A root model's polygons, by node.
#[derive(Debug, Clone, PartialEq)]
pub struct BspModel {
    pub polygons: Vec<Polygon>,
    /// Each polygon's material as a scene material path, filled by the scene loader (empty from the reader).
    pub material_paths: Vec<Option<String>>,
}

/// Why a model was not read.
#[derive(Debug)]
pub enum BspError {
    Package(PackageError),
    Props(PropError),
    Read(ReadError),
    /// A rule of the module notes that the data breaks.
    Bad(&'static str),
}

impl fmt::Display for BspError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BspError::Package(e) => write!(f, "BSP: {e}"),
            BspError::Props(e) => write!(f, "BSP tags: {e}"),
            BspError::Read(e) => write!(f, "BSP arrays: {e}"),
            BspError::Bad(why) => write!(f, "BSP: {why}"),
        }
    }
}

impl std::error::Error for BspError {}

impl From<PackageError> for BspError {
    fn from(e: PackageError) -> Self {
        BspError::Package(e)
    }
}
impl From<PropError> for BspError {
    fn from(e: PropError) -> Self {
        BspError::Props(e)
    }
}
impl From<ReadError> for BspError {
    fn from(e: ReadError) -> Self {
        BspError::Read(e)
    }
}

fn f32_at(r: &mut Reader<'_>) -> Result<f64, BspError> {
    let v = f32::from_bits(r.u32()?);
    if v.is_finite() { Ok(f64::from(v)) } else { Err(BspError::Bad("a non-finite value")) }
}

fn count(r: &mut Reader<'_>, stride: usize, bulk: bool) -> Result<usize, BspError> {
    if bulk && r.u32()? as usize != stride {
        return Err(BspError::Bad("an unsupported array stride"));
    }
    let n = r.u32()? as usize;
    let left = r.limit().saturating_sub(r.pos());
    if n > MAX_ITEMS || n > left / stride {
        return Err(BspError::Bad("an invalid array count"));
    }
    Ok(n)
}

fn vector_pool(r: &mut Reader<'_>) -> Result<Vec<[f64; 3]>, BspError> {
    let n = count(r, 12, true)?;
    (0..n).map(|_| Ok([f32_at(r)?, f32_at(r)?, f32_at(r)?])).collect()
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

/// `tools/bsp_decode.py` `polygon_triangles`: the fan of a convex, planar polygon ordered with `plane`.
pub fn polygon_triangles(points: &[[f64; 3]], plane: [f64; 4]) -> Result<Vec<[usize; 3]>, BspError> {
    if points.len() < 3 {
        return Err(BspError::Bad("a degenerate polygon"));
    }
    for (i, p) in points.iter().enumerate() {
        if points[..i].contains(p) {
            return Err(BspError::Bad("a degenerate polygon"));
        }
    }
    let normal = [plane[0], plane[1], plane[2]];
    if (dot(normal, normal) - 1.0).abs() > 0.001 {
        return Err(BspError::Bad("a non-unit plane"));
    }
    if points.iter().any(|p| (dot(*p, normal) - plane[3]).abs() > PLANE_TOLERANCE) {
        return Err(BspError::Bad("a point off its plane"));
    }
    for (i, a) in points.iter().enumerate() {
        let edge = sub(points[(i + 1) % points.len()], *a);
        let length = dot(edge, edge).sqrt();
        if length < 1e-6 {
            return Err(BspError::Bad("a zero-length edge"));
        }
        if points.iter().any(|p| dot(cross(edge, sub(*p, *a)), normal) < -PLANE_TOLERANCE * length) {
            return Err(BspError::Bad("a non-convex or reversed polygon"));
        }
    }
    let mut triangles = Vec::new();
    for i in 1..points.len() - 1 {
        let edge = sub(points[i], points[0]);
        let area2 = dot(cross(edge, sub(points[i + 1], points[0])), normal);
        let tolerance = PLANE_TOLERANCE * dot(edge, edge).sqrt();
        if area2 > tolerance {
            triangles.push([0, i, i + 1]);
        } else if area2 < -tolerance {
            return Err(BspError::Bad("a reversed fan triangle"));
        }
    }
    if triangles.is_empty() {
        return Err(BspError::Bad("a zero-area polygon"));
    }
    Ok(triangles)
}

/// Reads export `index` of `package`, a root `Engine.Model` (module notes). The caller checks that the model is the
/// persistent level's own (its outer is the level).
pub fn read_root_model(package: &Package, index: i32) -> Result<BspModel, BspError> {
    let tagged = props::read_tagged(package, index, OBJECT_PREFIX, &NoArrayTypes)?;
    let (begin, end) = props::property_range(package, index, OBJECT_PREFIX)?;
    let base = begin - OBJECT_PREFIX;
    let mut r = package.reader();
    r.set_pos(base + tagged.end);
    r.set_limit(end);
    if r.take(28)?.iter().any(|b| *b != 0) {
        return Err(BspError::Bad("an unsupported root model prefix"));
    }
    let vectors = vector_pool(&mut r)?;
    let points = vector_pool(&mut r)?;
    let n = count(&mut r, 64, true)?;
    let mut nodes = Vec::with_capacity(n);
    for _ in 0..n {
        let plane = [f32_at(&mut r)?, f32_at(&mut r)?, f32_at(&mut r)?, f32_at(&mut r)?];
        let mut ints = [0i32; 12];
        for v in &mut ints {
            *v = r.i32()?;
        }
        nodes.push((plane, ints));
    }
    if r.i32()? != index {
        return Err(BspError::Bad("the model's self reference does not match"));
    }
    let n = count(&mut r, 60, false)?;
    let mut surfaces = Vec::with_capacity(n);
    for _ in 0..n {
        let mut ints = [0i32; 8];
        for v in &mut ints {
            *v = r.i32()?;
        }
        let floats = [f32_at(&mut r)?, f32_at(&mut r)?, f32_at(&mut r)?, f32_at(&mut r)?];
        r.take(12)?;
        surfaces.push((ints, floats));
    }
    let n = count(&mut r, 24, true)?;
    let mut vertex_points = Vec::with_capacity(n);
    let mut vertex_uvs = Vec::with_capacity(n); // Lane V2-BSPLIGHT hook
    for _ in 0..n {
        let point = r.i32()?;
        r.take(4)?;
        let uv = [f32::from_bits(r.u32()?), f32::from_bits(r.u32()?)];
        r.take(8)?;
        vertex_points.push(point);
        vertex_uvs.push(uv.iter().all(|v| v.is_finite()).then(|| [f64::from(uv[0]), f64::from(uv[1])]));
    }
    let mut polygons = Vec::with_capacity(nodes.len());
    for (plane, ints) in &nodes {
        let first = ints[0];
        let surface = ints[1];
        let n = ((ints[9] >> 16) & 255) as usize;
        let (Ok(first), Ok(surface)) = (usize::try_from(first), usize::try_from(surface)) else {
            return Err(BspError::Bad("an invalid polygon range or surface"));
        };
        if n < 3 || first + n > vertex_points.len() || surface >= surfaces.len() {
            return Err(BspError::Bad("an invalid polygon range or surface"));
        }
        let (s_ints, s_floats) = surfaces[surface];
        let normal_index = usize::try_from(s_ints[3]).map_err(|_| BspError::Bad("an invalid surface normal index"))?;
        let Some(vector) = vectors.get(normal_index) else {
            return Err(BspError::Bad("an invalid surface normal index"));
        };
        let surface_normal = [s_floats[0], s_floats[1], s_floats[2]];
        if (0..3).any(|k| (vector[k] - surface_normal[k]).abs() > 0.001) {
            return Err(BspError::Bad("a surface vector and normal that disagree"));
        }
        let mut polygon = Vec::with_capacity(n);
        for &p in &vertex_points[first..first + n] {
            let Some(point) = usize::try_from(p).ok().and_then(|p| points.get(p)) else {
                return Err(BspError::Bad("an invalid point reference"));
            };
            polygon.push(*point);
        }
        let triangles = polygon_triangles(&polygon, *plane)?;
        let node_normal = [plane[0], plane[1], plane[2]];
        if dot(node_normal, surface_normal) < 0.999
            || polygon.iter().any(|p| (dot(*p, surface_normal) - s_floats[3]).abs() > PLANE_TOLERANCE)
        {
            return Err(BspError::Bad("node and surface planes that disagree"));
        }
        let point_at = |i: i32| usize::try_from(i).ok().and_then(|i| points.get(i)).copied();
        let vector_at = |i: i32| usize::try_from(i).ok().and_then(|i| vectors.get(i)).copied();
        let (Some(base), Some(texture_u), Some(texture_v)) = (point_at(s_ints[2]), vector_at(s_ints[4]), vector_at(s_ints[5])) else {
            return Err(BspError::Bad("an invalid surface texture reference"));
        };
        // Lane V2-BSPLIGHT hook: the light-map UVs and the component back references.
        let lightmap_uvs = vertex_uvs[first..first + n].iter().copied().collect::<Option<Vec<_>>>().unwrap_or_default();
        let component = [(ints[3] & 0xffff) as u16, ((ints[3] >> 16) & 0xffff) as u16];
        polygons.push(Polygon {
            points: polygon,
            plane: *plane,
            triangles,
            material: s_ints[0],
            base,
            texture_u,
            texture_v,
            lightmap_uvs,
            component,
        });
    }
    Ok(BspModel { polygons, material_paths: Vec::new() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_convex_quad_fans_into_two_triangles() {
        // An invented unit square in the plane z = 5, ordered counter-clockwise seen from +Z.
        let quad = [[0.0, 0.0, 5.0], [1.0, 0.0, 5.0], [1.0, 1.0, 5.0], [0.0, 1.0, 5.0]];
        let t = polygon_triangles(&quad, [0.0, 0.0, 1.0, 5.0]).unwrap();
        assert_eq!(t, vec![[0, 1, 2], [0, 2, 3]]);
    }

    #[test]
    fn a_reversed_or_off_plane_polygon_is_refused() {
        let quad = [[0.0, 0.0, 5.0], [0.0, 1.0, 5.0], [1.0, 1.0, 5.0], [1.0, 0.0, 5.0]];
        assert!(polygon_triangles(&quad, [0.0, 0.0, 1.0, 5.0]).is_err(), "clockwise against the plane");
        let off = [[0.0, 0.0, 5.0], [1.0, 0.0, 5.0], [1.0, 1.0, 5.5]];
        assert!(polygon_triangles(&off, [0.0, 0.0, 1.0, 5.0]).is_err(), "a point off the plane");
        let collinear = [[0.0, 0.0, 5.0], [1.0, 0.0, 5.0], [2.0, 0.0, 5.0]];
        assert!(polygon_triangles(&collinear, [0.0, 0.0, 1.0, 5.0]).is_err(), "zero area");
    }
}
