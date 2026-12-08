//! Owner: lane V6-MESHCOLL. A static mesh's collision as its settings ask: the per-polygon (kDOP) triangles the mesh
//! serializes after its body reference, which of a mesh's simple and per-polygon shapes each kind of trace uses, and
//! the sphere and capsule elements of a body as convex hulls.
//!
//! AI-assisted (Claude Code). BL2_MMO fork. Decision:
//! `docs/decisions/2026-12/2026-12-08-05-static-mesh-collision-as-each-mesh-asks-kdop-triangles.md`.
//!
//! **The kDOP data** ([`read_kdop`]). `ow_assets::mesh::read_mesh` (the C++ reader's layout) skips, after the tags,
//! 28 bytes, the body reference, 24 bytes and two bulk arrays. This module reads those same bytes instead of skipping
//! them; no offset is new. What the bytes mean was fitted on the installed Sanctuary packages (430 decoded meshes, the
//! census in the decision file), with these structural oracles:
//! - The 24 bytes are six floats: the minimum and maximum corner of a box. On every mesh with collision triangles
//!   (326) the box equals the bounds of the vertices those triangles use, within 0.01 uu.
//! - The first bulk array's element is 6 bytes on every mesh (the tree's nodes; their contents are not read: the host
//!   builds its own broad phase).
//! - The second bulk array's element is 8 bytes on every mesh: four 16-bit words, three LOD 0 vertex indices and a
//!   fourth word. On 430 of 430 meshes the triangles' index triples, as a multiset, equal LOD 0's triangles of the
//!   sections whose first skipped word (of the 12 bytes `read_lod` skips after a section's material) is 1. So that
//!   word is read as the section's collision switch, and the triangles as the mesh's collision triangles.
//! - The fourth word equals the section's ordinal on 429 meshes and not on one (one section, word 3). It is not used;
//!   what it means is UNVERIFIED.
//!
//! [`read_kdop`] refuses a mesh whose element sizes differ from 6 and 8, and [`KdopTriangles::check`] one whose index
//! leaves LOD 0's vertices or whose vertex leaves the box (0.01 uu and a 1e-5 relative margin). Nothing is clamped.
//!
//! **Which shape a trace uses** ([`choose`]). Public UE3 behaviour, UNVERIFIED for BL2 (no live read, no native note):
//! a trace of no extent (a line: weapons, visibility) uses the mesh's simple shapes when the mesh has a body and its
//! `UseSimpleLineCollision` is true; a trace with extent (the pawn's sweep) when the body exists and
//! `UseSimpleBoxCollision` is true. Otherwise, or when the owner actor's `bCollideComplex` is true, it uses the
//! per-polygon triangles. A body with no element under a simple choice collides with nothing for that kind (as the host
//! did before for the 50 such placements). A `bCollideComplex` owner of a mesh with no collision triangle uses the
//! simple shapes (`NATIVE_SPAWN_PLACEMENT.md`, "Complex collision", read from the native code for the spawn tests).
//!
//! A component blocks a kind only when its `BlockZeroExtent` (line) or `BlockNonZeroExtent` (extent) is true: the
//! rule the native notes read for the game's box and point sweeps (`NATIVE_SPAWN_PLACEMENT.md`, "Which blocking flag a
//! primitive needs"), applied here to the pawn's sweep and the host's line traces; not observed in the running game.
//! Component and owner flags untagged on the object take the class default through the definition store.
//!
//! **Untagged mesh flags.** The installed packages declare no script class for `Engine.StaticMesh` (the definition
//! store answers "class not found"), so no class default can be read for its two flags. Tags are written where a value
//! differs from the default, and every tag of either flag on Sanctuary's meshes is `false` (45 `UseSimpleBoxCollision`,
//! 24 `UseSimpleLineCollision`, none `true`), so an untagged flag is taken as `true` ([`SIMPLE_DEFAULT`]): UNVERIFIED.
//! The native note on the skeletal mesh's line test (`NATIVE_LINK7_LINE_CHECK.md` section 4, by fit) describes the same
//! choice by the same two flags for skeletal meshes; it is not a reading of the static mesh's test.
//!
//! **Spheres and capsules** ([`sphere_hull`], [`sphyl_hull`]): the 42 points of a once-subdivided icosahedron on the
//! sphere, and two such point sets at the capsule's two hemisphere centres, become a convex hull; the hull lies inside
//! the true shape (a host stand-in, not the game's shape). The element's frame must be rigid
//! (`collision_geometry.py` `rigid_rows`). The capsule's long axis is taken as the frame's Z axis and `Length` as the
//! distance between the hemisphere centres, as `collision_geometry.py` reads it: UNVERIFIED (decision 2026-10-21-02).
//! No placed Sanctuary mesh has either element (that decision's census, and this lane's: no body was refused).

use ow_package::package::Package;
use ow_package::props::{NoArrayTypes, PropEntry, PropValue};

use ow_core::DetMap;
use ow_defs::DefStore;
use ow_defs::store::DefError;
use ow_object::heap::ObjectSpace;
use ow_object::ids::{ObjRef, PropAddr};
use ow_object::prefix::PropertyPrefix;
use ow_object::value::Value;

use crate::movement::collide::{BLOCKS_ALL, BLOCKS_EXTENT, BLOCKS_LINE, Brush};
use crate::placement::Affine;
use crate::scene::{ExportKey, MeshStatus, Scene};
use super::{CollisionError, ConvexHull, affine_rows, field, fields, float, shape_flags, volume_check};
use crate::mesh::MeshLod;
use crate::texture::{AssetError, check, class_name, count, read_u16, real, walk_properties};

/// What an untagged `UseSimpleLineCollision` or `UseSimpleBoxCollision` is taken to be (module documentation,
/// "Untagged mesh flags"). UNVERIFIED.
pub const SIMPLE_DEFAULT: bool = true;

/// The kDOP tree's node size in bytes, and its triangle size (module documentation).
pub const KDOP_NODE_BYTES: u32 = 6;
pub const KDOP_TRIANGLE_BYTES: u32 = 8;

/// How far outside the kDOP box a vertex may lie, uu, plus a relative margin of [`BOUND_RELATIVE`] of its size.
pub const BOUND_TOLERANCE: f32 = 0.01;
pub const BOUND_RELATIVE: f32 = 1e-5;

/// A mesh's per-polygon collision data.
#[non_exhaustive]
#[derive(Debug, Clone, Default, PartialEq)]
pub struct KdopTriangles {
    /// The box's minimum and maximum corners (mesh space, uu).
    pub bound: [[f32; 3]; 2],
    /// The tree's node count (not otherwise read).
    pub nodes: usize,
    /// The collision triangles as LOD 0 vertex indices, in stored order.
    pub triangles: Vec<[u16; 3]>,
    /// The first skipped word of each LOD 0 section, read as its collision switch (module documentation).
    pub section_collision: Vec<u32>,
}

/// Reads mesh export `index`'s kDOP data and its LOD 0 sections' collision words, walking the tags from 4 bytes as
/// the scene does (module documentation).
pub fn read_kdop(package: &Package, index: i32) -> Result<KdopTriangles, AssetError> {
    let class = class_name(package, index)?;
    check(class == "StaticMesh" || class == "WiringMesh", AssetError::NotStaticMesh)?;
    let (native_at, object_end) = walk_properties(package, index, 4, &NoArrayTypes)?;
    let mut r = package.reader();
    r.set_pos(native_at);
    r.set_limit(object_end);
    r.skip(28)?;
    r.i32()?;
    let mut out = KdopTriangles::default();
    for corner in out.bound.iter_mut() {
        for v in corner.iter_mut() {
            *v = real(&mut r)?;
        }
    }
    check(r.u32()? == KDOP_NODE_BYTES, AssetError::BulkArrayStride)?;
    out.nodes = count(&mut r, KDOP_NODE_BYTES as usize)?;
    r.skip(out.nodes * KDOP_NODE_BYTES as usize)?;
    check(r.u32()? == KDOP_TRIANGLE_BYTES, AssetError::BulkArrayStride)?;
    let triangles = count(&mut r, KDOP_TRIANGLE_BYTES as usize)?;
    out.triangles.reserve(triangles);
    for _ in 0..triangles {
        out.triangles.push([read_u16(&mut r)?, read_u16(&mut r)?, read_u16(&mut r)?]);
        read_u16(&mut r)?;
    }
    // From here to the sections: `read_mesh` and `read_lod`'s walk, unchanged.
    r.u32()?;
    check(r.u32()? == 0, AssetError::SourceLod)?;
    let skipped = count(&mut r, 7)?;
    r.skip(skipped * 7)?;
    r.u32()?;
    let lods = count(&mut r, 16)?;
    check(lods > 0 && lods <= 32, AssetError::LodCount)?;
    let flags = r.u32()?;
    r.u32()?;
    let stored = r.u32()?;
    r.u32()?;
    if flags & 1 == 0 && flags & 32 == 0 {
        r.skip(stored as usize)?;
    }
    let sections = count(&mut r, 41)?;
    for _ in 0..sections {
        let material = r.i32()?;
        if material != 0 {
            package.object(material)?;
        }
        out.section_collision.push(r.u32()?);
        // The rest of `read_lod`'s 12 skipped bytes, then first index, face count, min and max vertex and one word.
        r.skip(8 + 20)?;
        let fragments = count(&mut r, 8)?;
        r.skip(fragments * 8)?;
        check(r.take(1)?[0] == 0, AssetError::Ps3Section)?;
    }
    Ok(out)
}

impl KdopTriangles {
    /// Checks the triangles against the mesh's LOD 0: every index below its vertex count, every vertex used inside
    /// the box (module documentation).
    pub fn check(&self, lod: &MeshLod) -> Result<(), &'static str> {
        let count = lod.vertices.len();
        if self.triangles.iter().flatten().any(|&i| usize::from(i) >= count) {
            return Err("a kDOP triangle index beyond LOD 0's vertices");
        }
        let [lo, hi] = self.bound;
        for &i in self.triangles.iter().flatten() {
            let p = lod.vertices[usize::from(i)].position;
            for a in 0..3 {
                let margin = BOUND_TOLERANCE + BOUND_RELATIVE * p[a].abs();
                if p[a] < lo[a] - margin || p[a] > hi[a] + margin {
                    return Err("a kDOP vertex outside the kDOP box");
                }
            }
        }
        Ok(())
    }

    /// True when the triangles, as a multiset of index triples, equal LOD 0's triangles of the sections whose
    /// collision word is 1 (the oracle of the module documentation, kept as a census count).
    pub fn matches_collision_sections(&self, lod: &MeshLod) -> bool {
        if self.section_collision.len() != lod.sections.len() {
            return false;
        }
        let mut expected = Vec::new();
        for (s, &on) in lod.sections.iter().zip(&self.section_collision) {
            if on != 1 {
                continue;
            }
            for f in 0..s.face_count as usize {
                let i = s.first_index as usize + 3 * f;
                let Some(t) = lod.indices.get(i..i + 3) else { return false };
                let (Ok(a), Ok(b), Ok(c)) = (u16::try_from(t[0]), u16::try_from(t[1]), u16::try_from(t[2])) else {
                    return false;
                };
                expected.push([a, b, c]);
            }
        }
        let mut got = self.triangles.clone();
        got.sort_unstable();
        expected.sort_unstable();
        got == expected
    }
}

/// What a mesh's body offers a trace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BodyKind {
    /// No body.
    None,
    /// A body that decoded, with this many hulls.
    Hulls(usize),
    /// A body that did not decode.
    Refused,
}

/// The shape a trace kind uses (module documentation).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Choice {
    /// The body's hulls.
    Simple,
    /// The body was chosen and has no element: nothing.
    EmptyBody,
    /// The body was chosen and did not decode: nothing (a census line).
    BodyRefused,
    /// The kDOP triangles.
    PerPoly,
}

/// [`Choice`] for one trace kind: `use_simple` is the mesh's `UseSimpleLineCollision` (no extent) or
/// `UseSimpleBoxCollision` (extent), `collide_complex` the owner's `bCollideComplex`. UNVERIFIED (module
/// documentation).
pub fn choose(body: BodyKind, use_simple: bool, collide_complex: bool) -> Choice {
    if !use_simple || collide_complex {
        return Choice::PerPoly;
    }
    match body {
        BodyKind::None => Choice::PerPoly,
        BodyKind::Hulls(0) => Choice::EmptyBody,
        BodyKind::Hulls(_) => Choice::Simple,
        BodyKind::Refused => Choice::BodyRefused,
    }
}

/// The frame of a sphere or capsule element: its `TM`'s rows, refused unless the axes are orthonormal within 1e-3
/// (`collision_geometry.py` `rigid_rows`).
fn rigid_rows(entries: &[PropEntry]) -> Result<[[f64; 3]; 4], CollisionError> {
    let tm = field(entries, "TM")?.ok_or_else(|| CollisionError::Malformed("TM missing".into()))?;
    let rows = affine_rows(tm)?;
    for i in 0..3 {
        for j in 0..3 {
            let d: f64 = (0..3).map(|k| rows[i][k] * rows[j][k]).sum();
            let want = if i == j { 1.0 } else { 0.0 };
            if (d - want).abs() > 1e-3 {
                return Err(CollisionError::Malformed("a scaled or sheared sphere/capsule frame".into()));
            }
        }
    }
    Ok(rows)
}

/// A radius or length: finite, not negative, and not zero unless `allow_zero`, when it may also be untagged
/// (`collision_geometry.py` `radius`).
fn radius(entries: &[PropEntry], name: &str, allow_zero: bool) -> Result<f64, CollisionError> {
    let v = match field(entries, name)? {
        Some(v) => float(v, name)?,
        None if allow_zero => 0.0,
        None => return Err(CollisionError::Malformed(format!("{name} missing"))),
    };
    if v < 0.0 || (v == 0.0 && !allow_zero) {
        return Err(CollisionError::Malformed(format!("an invalid {name}")));
    }
    Ok(v)
}

/// The 42 unit vectors of a once-subdivided icosahedron: its 12 corners, then the midpoints of its 30 edges pushed out
/// to the unit sphere, in a fixed order.
pub fn unit_sphere_points() -> Vec<[f64; 3]> {
    let t = (1.0 + ow_core::num::sqrt_f64(5.0)) / 2.0;
    let mut corners = Vec::with_capacity(12);
    for (a, b) in [(-1.0, t), (1.0, t), (-1.0, -t), (1.0, -t)] {
        corners.push([a, b, 0.0]);
        corners.push([0.0, a, b]);
        corners.push([b, 0.0, a]);
    }
    let unit = |p: [f64; 3]| {
        let l = ow_core::num::sqrt_f64(p[0] * p[0] + p[1] * p[1] + p[2] * p[2]);
        [p[0] / l, p[1] / l, p[2] / l]
    };
    let mut out: Vec<[f64; 3]> = corners.iter().map(|c| unit(*c)).collect();
    // An edge joins two corners 2 apart (the icosahedron's edge length for these coordinates).
    for i in 0..corners.len() {
        for j in i + 1..corners.len() {
            let d: f64 = (0..3).map(|k| (corners[i][k] - corners[j][k]) * (corners[i][k] - corners[j][k])).sum();
            if (d - 4.0).abs() < 1e-9 {
                out.push(unit([0, 1, 2].map(|k| corners[i][k] + corners[j][k])));
            }
        }
    }
    out
}

/// A `KSphereElem` as a convex hull (module documentation).
pub fn sphere_hull(value: &PropValue) -> Result<ConvexHull, CollisionError> {
    let entries = fields(value, "KSphereElem")?;
    shape_flags(entries)?;
    let rows = rigid_rows(entries)?;
    let r = radius(entries, "Radius", false)?;
    let vertices: Vec<[f64; 3]> =
        unit_sphere_points().iter().map(|u| [0, 1, 2].map(|k| rows[3][k] + r * u[k])).collect();
    volume_check(&vertices)?;
    Ok(ConvexHull { vertices, triangles: Vec::new() })
}

/// A `KSphylElem` as a convex hull: its axis the frame's Z row, UNVERIFIED (module documentation).
pub fn sphyl_hull(value: &PropValue) -> Result<ConvexHull, CollisionError> {
    let entries = fields(value, "KSphylElem")?;
    shape_flags(entries)?;
    let rows = rigid_rows(entries)?;
    let r = radius(entries, "Radius", false)?;
    let half = radius(entries, "Length", true)? / 2.0;
    let mut vertices = Vec::with_capacity(84);
    for side in [-1.0, 1.0] {
        let centre: [f64; 3] = [0, 1, 2].map(|k| rows[3][k] + side * half * rows[2][k]);
        for u in unit_sphere_points() {
            // The sphere's points in the element's frame.
            let p: [f64; 3] = [0, 1, 2].map(|k| u[0] * rows[0][k] + u[1] * rows[1][k] + u[2] * rows[2][k]);
            vertices.push([0, 1, 2].map(|k| centre[k] + r * p[k]));
        }
        if half == 0.0 {
            break;
        }
    }
    volume_check(&vertices)?;
    Ok(ConvexHull { vertices, triangles: Vec::new() })
}

// ---- The collision world's side (used by `movement::level::build`). ----

/// What the mesh collision of a level's blocking placements read and chose (lane V6-MESHCOLL).
#[non_exhaustive]
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MeshCensus {
    /// Placements whose component or owner flags could not be read (left out), by reason.
    pub flags_unreadable: DetMap<String, usize>,
    /// Placements whose component blocks neither kind of trace (`BlockZeroExtent` and `BlockNonZeroExtent` false),
    /// only line traces, only extent traces.
    pub blocks_neither: usize,
    pub line_only: usize,
    pub extent_only: usize,
    /// Placements whose owner sets `bCollideComplex`.
    pub collide_complex: usize,
    /// What each kind of trace uses, by placement.
    pub line: DetMap<String, usize>,
    pub extent: DetMap<String, usize>,
    /// Placements whose two kinds use different shapes (two brush sets).
    pub split: usize,
    /// Placements with a per-polygon choice whose mesh has no collision triangle (nothing placed for that choice).
    pub per_poly_empty: usize,
    /// Placements with a per-polygon choice whose kDOP data was refused, by reason.
    pub per_poly_refused: DetMap<String, usize>,
    /// Triangle brushes placed from kDOP data.
    pub triangles: usize,
    /// Distinct meshes of blocking placements: kDOP read (and of them, those whose triangles equal LOD 0's collision
    /// sections, and those with none), kDOP refused by reason, and mesh flags set false by a tag.
    pub meshes_kdop: usize,
    pub meshes_kdop_match_sections: usize,
    pub meshes_kdop_empty: usize,
    pub meshes_kdop_refused: DetMap<String, usize>,
    pub meshes_simple_box_false: usize,
    pub meshes_simple_line_false: usize,
    pub meshes_flags_unreadable: DetMap<String, usize>,
}

/// One mesh's collision inputs, read once.
struct MeshInfo {
    simple_line: bool,
    simple_box: bool,
    /// The collision triangles in mesh space, or why not.
    triangles: Result<Vec<[[f64; 3]; 3]>, String>,
}

/// A placement's body, as the caller read it.
#[derive(Clone, Copy)]
pub enum PlacementBody<'a> {
    None,
    Hulls(&'a [ConvexHull]),
    Refused,
}

/// Builds the brushes of blocking placements as their meshes ask, caching each mesh's inputs.
#[derive(Default)]
pub struct MeshColliders {
    meshes: DetMap<String, Option<MeshInfo>>,
}

/// What [`MeshColliders::place`] made: brushes with their trace bits, and hulls or triangles that did not make one.
#[derive(Default)]
pub struct Placed {
    pub brushes: Vec<(Brush, u8)>,
    /// Some simple hull was placed.
    pub simple_hulls: bool,
    pub refused: Vec<String>,
}

fn bump(map: &mut DetMap<String, usize>, key: &str) {
    let n = map.entry(key.to_string()).or_insert(0);
    *n = n.saturating_add(1);
}

fn read_bool(space: &ObjectSpace, o: ObjRef, name: &str) -> Result<bool, String> {
    let class = space.heap.get(o).map_err(|e| e.to_string())?.class;
    let Some(p) = space.prop(class, name) else {
        return Err(format!("the class declares no {name}"));
    };
    match space.read(o, PropAddr::scalar(p)).map_err(|e| format!("{name}: {e}"))? {
        Value::Bool(b) => Ok(*b),
        v => Err(format!("{name} is a {}, not a bool", v.kind_name())),
    }
}

fn choice_name(c: Choice) -> &'static str {
    match c {
        Choice::Simple => "simple hulls",
        Choice::EmptyBody => "body with no element (nothing)",
        Choice::BodyRefused => "body refused (nothing)",
        Choice::PerPoly => "per-polygon triangles",
    }
}

/// A mesh export's `UseSimpleLineCollision` and `UseSimpleBoxCollision`: its own tags (from 4 bytes, in the file the
/// scene decoded it from), else [`SIMPLE_DEFAULT`] (module documentation, "Untagged mesh flags").
fn mesh_flags(defs: &DefStore, package: ow_package::PackageId, export: i32) -> Result<(bool, bool), String> {
    let names = ["UseSimpleLineCollision", "UseSimpleBoxCollision"];
    let pkg = defs.packages().get(package);
    let tags = ow_package::props::read_tagged(pkg, export, 4, &NoArrayTypes).map_err(|e| e.to_string())?;
    let mut out = [SIMPLE_DEFAULT; 2];
    for e in &tags.entries {
        if let Some(i) = names.iter().position(|n| *n == e.name) {
            match e.value {
                PropValue::Bool(b) => out[i] = b,
                _ => return Err(format!("{} is not a bool", e.name)),
            }
        }
    }
    Ok((out[0], out[1]))
}

impl MeshColliders {
    pub fn new() -> MeshColliders {
        MeshColliders::default()
    }

    /// The mesh's inputs: its `UseSimpleLineCollision` and `UseSimpleBoxCollision` (class defaults through the
    /// store) and its kDOP triangles checked against LOD 0. `None` when the mesh is not decoded or its flags do not
    /// read (a census line).
    fn info(&mut self, scene: &Scene, defs: &mut DefStore, path: &str, census: &mut MeshCensus) {
        if self.meshes.contains_key(path) {
            return;
        }
        let info = (|| {
            let m = scene.meshes.get(path)?;
            let (MeshStatus::Decoded(asset), Some(holder)) = (&m.status, &m.holder) else { return None };
            let flags = mesh_flags(defs, holder.package, holder.export);
            let (simple_line, simple_box) = match flags {
                Ok(f) => f,
                Err(e) => {
                    bump(&mut census.meshes_flags_unreadable, &e);
                    return None;
                }
            };
            if !simple_line {
                census.meshes_simple_line_false = census.meshes_simple_line_false.saturating_add(1);
            }
            if !simple_box {
                census.meshes_simple_box_false = census.meshes_simple_box_false.saturating_add(1);
            }
            let lod = asset.lods.first()?;
            let triangles = read_kdop(defs.packages().get(holder.package), holder.export)
                .map_err(|e| e.to_string())
                .and_then(|k| {
                    k.check(lod)?;
                    Ok(k)
                })
                .map(|k| {
                    census.meshes_kdop = census.meshes_kdop.saturating_add(1);
                    if k.matches_collision_sections(lod) {
                        census.meshes_kdop_match_sections = census.meshes_kdop_match_sections.saturating_add(1);
                    }
                    if k.triangles.is_empty() {
                        census.meshes_kdop_empty = census.meshes_kdop_empty.saturating_add(1);
                    }
                    let at = |i: u16| lod.vertices[usize::from(i)].position.map(f64::from);
                    k.triangles.iter().map(|t| [at(t[0]), at(t[1]), at(t[2])]).collect::<Vec<_>>()
                });
            if let Err(e) = &triangles {
                bump(&mut census.meshes_kdop_refused, e);
            }
            Some(MeshInfo { simple_line, simple_box, triangles })
        })();
        self.meshes.insert(path.to_string(), info);
    }

    /// The brushes of blocking placement `key` (component object `component`, world transform `affine`, census tag
    /// `source`) as its mesh and flags ask (module documentation).
    #[allow(clippy::too_many_arguments)]
    pub fn place(
        &mut self,
        scene: &Scene,
        defs: &mut DefStore,
        space: &mut ObjectSpace,
        key: ExportKey,
        component: ObjRef,
        mesh: &str,
        body: PlacementBody<'_>,
        affine: &Affine,
        source: u32,
        census: &mut MeshCensus,
    ) -> Placed {
        let mut out = Placed::default();
        let flags = (|| -> Result<(bool, bool, bool), String> {
            let line = read_bool(space, component, "BlockZeroExtent")?;
            let extent = read_bool(space, component, "BlockNonZeroExtent")?;
            let level = scene.levels.get(key.level as usize).ok_or("no such level")?;
            let outer = defs.packages().get(level.package).object(key.export).map_err(|e| e.to_string())?.outer;
            let complex = if outer > 0 {
                // A placed actor's prefix, or the one the store derives (a collection actor reads from 4).
                let actor = match defs.load_export(space, level.package, outer, PropertyPrefix::PlacedActor) {
                    Err(DefError::PrefixMismatch { derived, .. }) => {
                        defs.load_export(space, level.package, outer, derived)
                    }
                    other => other,
                }
                .map_err(|e| format!("owner: {e}"))?;
                read_bool(space, actor, "bCollideComplex")?
            } else {
                false
            };
            Ok((line, extent, complex))
        })();
        let (line, extent, complex) = match flags {
            Ok(f) => f,
            Err(e) => {
                bump(&mut census.flags_unreadable, &e);
                return out;
            }
        };
        match (line, extent) {
            (false, false) => {
                census.blocks_neither = census.blocks_neither.saturating_add(1);
                return out;
            }
            (true, false) => census.line_only = census.line_only.saturating_add(1),
            (false, true) => census.extent_only = census.extent_only.saturating_add(1),
            (true, true) => {}
        }
        if complex {
            census.collide_complex = census.collide_complex.saturating_add(1);
        }
        self.info(scene, defs, mesh, census);
        let Some(Some(info)) = self.meshes.get(mesh) else {
            bump(&mut census.flags_unreadable, "the mesh's inputs did not read");
            return out;
        };
        let kind = match body {
            PlacementBody::None => BodyKind::None,
            PlacementBody::Hulls(h) => BodyKind::Hulls(h.len()),
            PlacementBody::Refused => BodyKind::Refused,
        };
        // A `bCollideComplex` owner of a mesh with no collision triangle falls back to the simple shapes
        // (`NATIVE_SPAWN_PLACEMENT.md`, "Complex collision": a primitive with no per-polygon collision of its own is
        // tested with its simple collision even when complex is asked for).
        let no_triangles = info.triangles.as_ref().is_ok_and(|t| t.is_empty());
        let pick = |simple: bool| {
            let c = choose(kind, simple, complex);
            if complex && c == Choice::PerPoly && no_triangles {
                choose(kind, true, false)
            } else {
                c
            }
        };
        let on_line = line.then(|| pick(info.simple_line));
        let on_extent = extent.then(|| pick(info.simple_box));
        if let Some(c) = on_line {
            bump(&mut census.line, choice_name(c));
        }
        if let Some(c) = on_extent {
            bump(&mut census.extent, choice_name(c));
        }
        let sets: Vec<(Choice, u8)> = match (on_line, on_extent) {
            (Some(a), Some(b)) if a == b => vec![(a, BLOCKS_ALL)],
            (a, b) => {
                if a.is_some() && b.is_some() {
                    census.split = census.split.saturating_add(1);
                }
                a.map(|c| (c, BLOCKS_LINE)).into_iter().chain(b.map(|c| (c, BLOCKS_EXTENT))).collect()
            }
        };
        let mut per_poly_counted = false;
        for (choice, mask) in sets {
            match choice {
                Choice::Simple => {
                    let PlacementBody::Hulls(hulls) = body else { continue };
                    out.simple_hulls |= !hulls.is_empty();
                    for hull in hulls {
                        let points: Vec<[f64; 3]> = hull.vertices.iter().map(|v| affine.point(*v)).collect();
                        match Brush::from_hull(&points, &hull.triangles, source) {
                            Ok(b) => out.brushes.push((b, mask)),
                            Err(e) => out.refused.push(e.to_string()),
                        }
                    }
                }
                Choice::PerPoly => match &info.triangles {
                    Ok(tris) => {
                        if tris.is_empty() && !per_poly_counted {
                            census.per_poly_empty = census.per_poly_empty.saturating_add(1);
                        }
                        for t in tris {
                            let [a, b, c] = t.map(|p| affine.point(p));
                            match Brush::from_triangle(a, b, c, source) {
                                Ok(brush) => {
                                    census.triangles = census.triangles.saturating_add(1);
                                    out.brushes.push((brush, mask));
                                }
                                Err(e) => out.refused.push(format!("kDOP triangle: {e}")),
                            }
                        }
                        per_poly_counted = true;
                    }
                    Err(e) => {
                        if !per_poly_counted {
                            bump(&mut census.per_poly_refused, e);
                        }
                        per_poly_counted = true;
                    }
                },
                Choice::EmptyBody | Choice::BodyRefused => {}
            }
        }
        out
    }
}

#[cfg(test)]
mod tests;
