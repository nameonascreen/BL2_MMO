//! Lane V6-MESHCOLL. Synthetic meshes and bodies only (AGENTS.md rule 9): invented values in packages built with the
//! testkit, in the layout `mesh.rs`'s own fixture uses.

use super::*;
use crate::collision::read_body_setup;
use crate::mesh::read_mesh;
use crate::mesh::tests::mesh_package;
use crate::movement::collide::{CollisionWorld, Shape};
use ow_package::schema::SchemaTyper;
use ow_package::testkit::{PackageBuilder, words};

fn f32s(values: &[f32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

/// An invented mesh: three vertices (0,0,0), (100,0,0), (0,100,0), one section over triangle 0 1 2 whose collision
/// word is `collision`, and the kDOP data given (box, node size and count, triangle size and triangles).
fn kdop_mesh(bound: [f32; 6], node: (u32, u32), triangle_size: u32, triangles: &[[u16; 4]], collision: u32) -> Vec<u8> {
    let mut b = PackageBuilder::new_empty();
    b.names(["None"]);
    let mut native = vec![0u8; 28 + 4];
    native.extend(f32s(&bound));
    native.extend(words(&[node.0, node.1]));
    native.extend(vec![0u8; (node.0 * node.1) as usize]);
    native.extend(words(&[triangle_size, triangles.len() as u32]));
    for t in triangles {
        for w in t {
            native.extend(w.to_le_bytes());
        }
    }
    native.extend(words(&[18, 0, 0, 0, 1]));
    native.extend(words(&[0, 0, 0, 0, 1]));
    native.extend(words(&[0, collision, 0, 1, 0, 1, 0, 2, 0, 0]));
    native.push(0);
    native.extend(words(&[12, 3, 12, 3]));
    native.extend(f32s(&[0.0, 0.0, 0.0, 100.0, 0.0, 0.0, 0.0, 100.0, 0.0]));
    native.extend(words(&[1, 12, 3, 0, 12, 3]));
    for _ in 0..3 {
        native.extend([255, 128, 128, 255, 128, 128, 255, 255, 0, 0, 0, 0]);
    }
    native.extend(words(&[0, 0]));
    native.extend(words(&[3, 2, 3]));
    for i in [0u16, 1, 2] {
        native.extend(i.to_le_bytes());
    }
    let mut payload = words(&[0]);
    payload.extend(b.none());
    payload.extend(native);
    payload
}

const BOUND: [f32; 6] = [0.0, 0.0, 0.0, 100.0, 100.0, 0.0];

fn lod(package: &Package) -> MeshLod {
    read_mesh(package, 1, 4, &SchemaTyper::new_empty()).unwrap().lods.remove(0)
}

#[test]
fn the_kdop_triangles_and_section_words_read_and_meet_lod_zero() {
    let package = mesh_package("StaticMesh", kdop_mesh(BOUND, (6, 2), 8, &[[0, 1, 2, 0]], 1));
    let k = read_kdop(&package, 1).unwrap();
    assert_eq!(k.bound, [[0.0; 3], [100.0, 100.0, 0.0]]);
    assert_eq!((k.nodes, k.triangles.as_slice(), k.section_collision.as_slice()), (2, &[[0, 1, 2]][..], &[1][..]));
    let lod = lod(&package);
    assert_eq!(k.check(&lod), Ok(()));
    assert!(k.matches_collision_sections(&lod));
    // A section whose word is 0 contributes no triangle, so one kDOP triangle no longer matches; none does.
    let off = mesh_package("StaticMesh", kdop_mesh(BOUND, (6, 0), 8, &[[0, 1, 2, 0]], 0));
    assert!(!read_kdop(&off, 1).unwrap().matches_collision_sections(&lod));
    let none = mesh_package("StaticMesh", kdop_mesh(BOUND, (6, 0), 8, &[], 0));
    assert!(read_kdop(&none, 1).unwrap().matches_collision_sections(&lod));
}

#[test]
fn other_element_sizes_and_cut_payloads_are_refused() {
    let nodes = mesh_package("StaticMesh", kdop_mesh(BOUND, (7, 1), 8, &[[0, 1, 2, 0]], 1));
    assert_eq!(read_kdop(&nodes, 1), Err(AssetError::BulkArrayStride));
    let tris = mesh_package("StaticMesh", kdop_mesh(BOUND, (6, 1), 6, &[], 1));
    assert_eq!(read_kdop(&tris, 1), Err(AssetError::BulkArrayStride));
    let full = kdop_mesh(BOUND, (6, 1), 8, &[[0, 1, 2, 0]], 1);
    // The read ends with LOD 0's sections: 4 + 8 (prefix and None) + 32 + 24 + 14 (nodes) + 16 (one triangle) + 20 +
    // 20 (LOD header) + 41 (one section) = 179 bytes; every shorter cut is refused.
    for end in 0..179 {
        assert!(read_kdop(&mesh_package("StaticMesh", full[..end].to_vec()), 1).is_err(), "{end}");
    }
    assert!(read_kdop(&mesh_package("StaticMesh", full[..179].to_vec()), 1).is_ok());
    assert_eq!(read_kdop(&mesh_package("Texture2D", full), 1), Err(AssetError::NotStaticMesh));
}

#[test]
fn indices_and_vertices_are_checked_against_lod_zero_and_the_box() {
    let package = mesh_package("StaticMesh", kdop_mesh(BOUND, (6, 0), 8, &[[0, 1, 2, 0]], 1));
    let lod = lod(&package);
    let beyond = read_kdop(&mesh_package("StaticMesh", kdop_mesh(BOUND, (6, 0), 8, &[[0, 1, 3, 0]], 1)), 1).unwrap();
    assert_eq!(beyond.check(&lod), Err("a kDOP triangle index beyond LOD 0's vertices"));
    let small = [0.0, 0.0, 0.0, 99.9, 100.0, 0.0];
    let outside = read_kdop(&mesh_package("StaticMesh", kdop_mesh(small, (6, 0), 8, &[[0, 1, 2, 0]], 1)), 1).unwrap();
    assert_eq!(outside.check(&lod), Err("a kDOP vertex outside the kDOP box"));
    let near = [0.0, 0.0, 0.0, 99.995, 100.0, 0.0];
    let inside = read_kdop(&mesh_package("StaticMesh", kdop_mesh(near, (6, 0), 8, &[[0, 1, 2, 0]], 1)), 1).unwrap();
    assert_eq!(inside.check(&lod), Ok(()), "within the 0.01 uu tolerance");
}

#[test]
fn each_trace_kind_chooses_by_the_mesh_flags_and_the_owner() {
    use BodyKind as B;
    use Choice as C;
    assert_eq!(choose(B::Hulls(2), true, false), C::Simple);
    assert_eq!(choose(B::Hulls(2), false, false), C::PerPoly);
    assert_eq!(choose(B::Hulls(2), true, true), C::PerPoly);
    assert_eq!(choose(B::None, true, false), C::PerPoly);
    assert_eq!(choose(B::Hulls(0), true, false), C::EmptyBody);
    assert_eq!(choose(B::Hulls(0), false, false), C::PerPoly);
    assert_eq!(choose(B::Refused, true, false), C::BodyRefused);
    assert_eq!(choose(B::Refused, false, false), C::PerPoly);
}

#[test]
fn the_sphere_points_are_42_distinct_unit_vectors() {
    let p = unit_sphere_points();
    assert_eq!(p.len(), 42);
    for (i, a) in p.iter().enumerate() {
        let l = a[0] * a[0] + a[1] * a[1] + a[2] * a[2];
        assert!((l - 1.0).abs() < 1e-12);
        for b in &p[i + 1..] {
            let d: f64 = (0..3).map(|k| (a[k] - b[k]) * (a[k] - b[k])).sum();
            assert!(d > 0.1, "distinct");
        }
    }
}

/// A plane's tagged bytes in the reader's W, X, Y, Z order, from (X, Y, Z, W), as `collision/tests.rs` writes them.
fn plane(p: [f32; 4]) -> Vec<u8> {
    f32s(&[p[3], p[0], p[1], p[2]])
}

/// A body with one sphere and one capsule element (invented values), the capsule's frame turned so its Z row is +X.
fn round_body(tm_scale: f32) -> Package {
    let mut b = PackageBuilder::new_empty();
    b.names(["None"]);
    let matrix = |rows: [[f32; 4]; 4]| rows.iter().flat_map(|r| plane(*r)).collect::<Vec<u8>>();
    let sphere_tm = matrix([[tm_scale, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [10.0, 0.0, 0.0, 1.0]]);
    let capsule_tm = matrix([[0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [1.0, 0.0, 0.0, 0.0], [0.0, 0.0, 50.0, 1.0]]);
    let mut sphere = b.struct_tag("TM", "Matrix", &sphere_tm);
    sphere.extend(b.float_tag("Radius", 5.0));
    sphere.extend(b.none());
    let mut capsule = b.struct_tag("TM", "Matrix", &capsule_tm);
    capsule.extend(b.float_tag("Radius", 4.0));
    capsule.extend(b.float_tag("Length", 20.0));
    capsule.extend(b.none());
    let mut aggregate = b.array_tag("SphereElems", 1, &sphere);
    aggregate.extend(b.array_tag("SphylElems", 1, &capsule));
    aggregate.extend(b.none());
    let mut payload = 0i32.to_le_bytes().to_vec();
    payload.extend(b.struct_tag("AggGeom", "KAggregateGeom", &aggregate));
    payload.extend(b.none());
    let cls = b.add_import("Core", "Class", 0, "RB_BodySetup");
    b.add_export(cls, "Body", payload);
    Package::from_decoded(Default::default(), "probe".into(), b.build()).unwrap()
}

fn extent(points: &[[f64; 3]]) -> ([f64; 3], [f64; 3]) {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for p in points {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    (lo, hi)
}

#[test]
fn spheres_and_capsules_become_hulls_on_their_surface() {
    let body = read_body_setup(&round_body(1.0), 1).unwrap();
    assert_eq!(body.hulls.len(), 2);
    let sphere = &body.hulls[0].vertices;
    assert_eq!(sphere.len(), 42);
    assert!(sphere.iter().all(|p| {
        let d = [p[0] - 10.0, p[1], p[2]];
        ((d[0] * d[0] + d[1] * d[1] + d[2] * d[2]) - 25.0).abs() < 1e-9
    }));
    // The capsule's Z row is +X: hemisphere centres at x = -10 and 10, radius 4, centred on z = 50.
    let (lo, hi) = extent(&body.hulls[1].vertices);
    assert_eq!(body.hulls[1].vertices.len(), 84);
    assert!((lo[0] + 14.0).abs() < 1e-9 && (hi[0] - 14.0).abs() < 1e-9, "{lo:?} {hi:?}");
    assert!((hi[2] - 54.0).abs() < 1e-9 && (lo[2] - 46.0).abs() < 1e-9, "{lo:?} {hi:?}");
    // Each hull makes a brush.
    for hull in &body.hulls {
        assert!(Brush::from_hull(&hull.vertices, &hull.triangles, 0).is_ok());
    }
    assert_eq!(
        read_body_setup(&round_body(2.0), 1),
        Err(CollisionError::Malformed("a scaled or sheared sphere/capsule frame".into()))
    );
}

#[test]
fn line_and_extent_traces_see_only_the_brushes_that_block_them() {
    let wall = |x: f64| {
        let pts: Vec<[f64; 3]> = (0..8)
            .map(|i| [x + if i & 1 == 0 { 0.0 } else { 10.0 }, if i & 2 == 0 { -100.0 } else { 100.0 }, if i & 4 == 0 { -100.0 } else { 100.0 }])
            .collect();
        Brush::from_hull(&pts, &[], 0).unwrap()
    };
    let world = CollisionWorld::with_masks(vec![wall(100.0), wall(200.0)], &[BLOCKS_LINE, BLOCKS_EXTENT]);
    let line = Shape::Cylinder { radius: 0.0, half_height: 0.0 };
    let pawn = Shape::Cylinder { radius: 10.0, half_height: 20.0 };
    let ray = world.trace(&line, [0.0; 3], [300.0, 0.0, 0.0]);
    assert_eq!(ray.brush, Some(0));
    let sweep = world.trace(&pawn, [0.0; 3], [300.0, 0.0, 0.0]);
    assert_eq!(sweep.brush, Some(1));
    assert_eq!((world.mask(0), world.mask(1), world.mask(2)), (BLOCKS_LINE, BLOCKS_EXTENT, BLOCKS_ALL));
    // Without masks every brush blocks both.
    let plain = CollisionWorld::new(vec![wall(100.0), wall(200.0)]);
    assert_eq!(plain.trace(&pawn, [0.0; 3], [300.0, 0.0, 0.0]).brush, Some(0));
}
