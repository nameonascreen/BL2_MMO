//! Lane R11-SKELPROPS: synthetic checks of the skeletal props' collision helpers and census command (invented values,
//! rule 9).

use super::*;
use ow_assets::movement::collide::{BLOCKS_LINE, Shape};

/// An axis-aligned box of invented size as hull points.
fn cube(lo: [f64; 3], hi: [f64; 3]) -> Vec<[f64; 3]> {
    let mut out = Vec::new();
    for x in [lo[0], hi[0]] {
        for y in [lo[1], hi[1]] {
            for z in [lo[2], hi[2]] {
                out.push([x, y, z]);
            }
        }
    }
    out
}

#[test]
fn a_hull_is_placed_by_its_bone_then_the_mesh() {
    // A bone 100 uu up the mesh's Z, and a mesh placed at x = 1000 with draw scale 2.
    let bone = Affine { rows: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], translation: [0.0, 0.0, 100.0] };
    let mesh = Placement::new([1000.0, 0.0, 0.0], Rotator::default(), 2.0, [1.0; 3]).affine().unwrap();
    let placed = place_hull(&[[10.0, 0.0, 0.0]], &bone, &mesh);
    assert_eq!(placed, vec![[1020.0, 0.0, 200.0]]);
}

#[test]
fn added_brushes_block_and_the_old_ones_keep_their_masks() {
    let line_only = Brush::from_hull(&cube([-10.0, -10.0, -10.0], [10.0, 10.0, 10.0]), &[], 3).unwrap();
    let world = CollisionWorld::with_masks(vec![line_only], &[BLOCKS_LINE]);
    let pillar = Brush::from_hull(&cube([200.0, -50.0, -100.0], [300.0, 50.0, 400.0]), &[], u32::MAX).unwrap();
    let joined = with_brushes(&world, vec![pillar]);
    assert_eq!(joined.brushes().len(), 2);
    assert_eq!(joined.mask(0), BLOCKS_LINE);
    assert_eq!(joined.mask(1), BLOCKS_ALL);
    let pawn = Shape::Cylinder { radius: 20.0, half_height: 40.0 };
    let hit = joined.trace(&pawn, [100.0, 0.0, 50.0], [400.0, 0.0, 50.0]);
    assert!(hit.blocked(), "the pawn walking into the pillar stops");
    assert!((hit.end[0] - 180.0).abs() < 1.0, "it stops at the pillar's face less its radius: {:?}", hit.end);
    let before = world.trace(&pawn, [100.0, 0.0, 50.0], [400.0, 0.0, 50.0]);
    assert!(!before.blocked(), "without the pillar nothing is there");
}

#[test]
fn no_extra_brushes_leaves_the_world_as_it_was() {
    let b = Brush::from_hull(&cube([0.0; 3], [1.0; 3]), &[], 7).unwrap();
    let mut world = CollisionWorld::new(vec![b]);
    world.set_source_enabled(7, false);
    assert_eq!(with_brushes(&world, Vec::new()), world);
    let extra = Brush::from_hull(&cube([5.0; 3], [6.0; 3]), &[], u32::MAX).unwrap();
    let joined = with_brushes(&world, vec![extra]);
    assert!(!joined.is_source_enabled(7), "a disabled source stays disabled");
}

#[test]
fn the_census_command_reads_its_maps() {
    let args: Vec<std::ffi::OsString> =
        ["--game", "/g", "--skelprops-census", "Test_P", "Other_P"].iter().map(Into::into).collect();
    let parsed = parse_args(&args).unwrap();
    assert_eq!(parsed.maps, vec!["Test_P".to_string(), "Other_P".to_string()]);
    let none: Vec<std::ffi::OsString> = ["--game", "/g", "--skelprops-census"].iter().map(Into::into).collect();
    assert!(parse_args(&none).is_err());
}

#[test]
fn census_lines_count_by_class_and_reason() {
    let mut c = Census::default();
    count(&mut c.placed, "SkeletalMeshActor");
    count(&mut c.placed, "SkeletalMeshActor");
    count(&mut c.placed, "SkeletalMeshActorMAT");
    c.drawn = 2;
    c.bind_pose = 2;
    bump(&mut c.skipped, "hidden (bHidden or HiddenGame)".to_string());
    let lines = c.lines();
    assert!(lines[0].starts_with("skeletal props: 3 placed (SkeletalMeshActor x2, SkeletalMeshActorMAT x1); 2 drawn"), "{}", lines[0]);
    assert!(lines[0].ends_with("skipped: hidden (bHidden or HiddenGame) x1"), "{}", lines[0]);
}
