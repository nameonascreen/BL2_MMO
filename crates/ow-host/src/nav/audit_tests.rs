//! Lane V6-AUDIT: the audit's pieces on synthetic worlds (invented boxes and floors, rule 9).

use super::*;
use crate::movement::Brush;
use crate::movement::collide::{BLOCKS_ALL, BLOCKS_LINE};

fn box_brush(lo: V3, hi: V3, source: u32) -> Brush {
    let mut points = Vec::new();
    for x in [lo[0], hi[0]] {
        for y in [lo[1], hi[1]] {
            for z in [lo[2], hi[2]] {
                points.push([x, y, z]);
            }
        }
    }
    Brush::from_hull(&points, &[], source).unwrap()
}

fn floor() -> Brush {
    box_brush([-4000.0, -4000.0, -64.0], [4000.0, 4000.0, 0.0], u32::MAX)
}

fn dt() -> f64 {
    1.0 / 60.0
}

#[test]
fn origins_split_untagged_brushes_into_terrain_bsp_and_volumes_in_build_order() {
    let s = [3, 3, 7, u32::MAX, u32::MAX, u32::MAX, u32::MAX, u32::MAX, u32::MAX];
    let o = origins(&s, 2, 1);
    assert_eq!(&o[..3], &[Origin::Mesh(3), Origin::Mesh(3), Origin::Mesh(7)]);
    assert_eq!(&o[3..], &[Origin::Terrain, Origin::Terrain, Origin::Terrain, Origin::Bsp, Origin::Bsp, Origin::Volume]);
    // Counts that do not fit are said, not guessed.
    assert!(origins(&[u32::MAX], 2, 0).iter().all(|o| *o == Origin::Unknown));
}

#[test]
fn ghosts_are_placements_with_no_extent_brush() {
    // Placement 1: line only. Placement 2: a line-only brush and an extent brush (split shapes): not a ghost.
    let brushes = vec![
        floor(),
        box_brush([0.0, 0.0, 0.0], [10.0, 10.0, 10.0], 1),
        box_brush([20.0, 0.0, 0.0], [30.0, 10.0, 50.0], 1),
        box_brush([100.0, 0.0, 0.0], [110.0, 10.0, 10.0], 2),
        box_brush([100.0, 0.0, 0.0], [110.0, 10.0, 10.0], 2),
    ];
    let masks = [BLOCKS_ALL, BLOCKS_LINE, BLOCKS_LINE, BLOCKS_LINE, BLOCKS_ALL];
    let w = CollisionWorld::with_masks(brushes, &masks);
    let g = ghosts(&w);
    assert_eq!(g.bounds.keys().copied().collect::<Vec<_>>(), vec![1]);
    assert_eq!(g.bounds[&1], ([0.0, 0.0, 0.0], [30.0, 10.0, 50.0]));
    assert_eq!(g.world.brushes().len(), 2);
}

#[test]
fn yaw_and_turn_take_the_short_way() {
    assert_eq!(yaw_of([1.0, 0.0, 0.0]), 0);
    assert_eq!(yaw_of([0.0, 1.0, 0.0]), 16384);
    assert_eq!(yaw_of([-1.0, 0.0, 0.0]).abs(), 32768);
    assert_eq!(turn(30000, -30000), 5536);
    assert_eq!(turn(-30000, 30000), -5536);
}

#[test]
fn an_open_route_is_reached_without_findings() {
    let w = CollisionWorld::new(vec![floor()]);
    let g = ghosts(&w);
    let mut m = stand(&w, [0.0, 0.0, 0.0], dt()).unwrap();
    let f = follow(&w, &g, &mut m, &[[0.0, 0.0, 0.0], [800.0, 0.0, 0.0], [800.0, 600.0, 0.0]], dt(), 10.0);
    assert!(f.reached, "{f:?}");
    assert!(f.stalls.is_empty() && f.fall.is_none() && f.passes.is_empty());
    assert!((f.end[0] - 800.0).abs() < ARRIVE + 1.0 && (f.end[1] - 600.0).abs() < ARRIVE + 1.0);
}

#[test]
fn a_wall_across_the_route_is_a_stall_naming_its_brush() {
    let wall = box_brush([400.0, -1000.0, 0.0], [420.0, 1000.0, 300.0], 9);
    let w = CollisionWorld::new(vec![floor(), wall]);
    let g = ghosts(&w);
    let mut m = stand(&w, [0.0, 0.0, 0.0], dt()).unwrap();
    let f = follow(&w, &g, &mut m, &[[0.0, 0.0, 0.0], [800.0, 0.0, 0.0]], dt(), 10.0);
    assert!(!f.reached);
    let s = f.stalls.first().expect("a stall");
    let (brush, normal) = s.blocker.expect("a blocker");
    assert_eq!(w.brushes()[brush as usize].source, 9);
    assert!(normal[0] < -0.9, "{normal:?}");
    assert!(s.at[0] < 400.0);
}

#[test]
fn grazing_a_line_only_post_is_not_deep() {
    // The route passes 30 uu beside a 20 uu post: the 42 uu pawn touches it, the half-size (21 uu) cylinder does not.
    let post = box_brush([390.0, 30.0, 0.0], [410.0, 50.0, 300.0], 6);
    let w = CollisionWorld::with_masks(vec![post, floor()], &[BLOCKS_LINE]);
    let g = ghosts(&w);
    let mut m = stand(&w, [0.0, 0.0, 0.0], dt()).unwrap();
    let f = follow(&w, &g, &mut m, &[[0.0, 0.0, 0.0], [800.0, 0.0, 0.0]], dt(), 10.0);
    assert!(f.reached);
    assert_eq!(f.passes.len(), 1);
    assert!(!f.passes[0].deep, "{:?}", f.passes[0]);
}

#[test]
fn a_line_only_wall_is_walked_through_and_reported() {
    let wall = box_brush([400.0, -1000.0, 0.0], [500.0, 1000.0, 300.0], 5);
    let w = CollisionWorld::with_masks(vec![wall, floor()], &[BLOCKS_LINE]);
    let g = ghosts(&w);
    let mut m = stand(&w, [0.0, 0.0, 0.0], dt()).unwrap();
    let f = follow(&w, &g, &mut m, &[[0.0, 0.0, 0.0], [800.0, 0.0, 0.0]], dt(), 10.0);
    assert!(f.reached && f.stalls.is_empty());
    assert_eq!(f.passes.len(), 1);
    let p = f.passes[0];
    assert_eq!(p.placement, 5);
    assert!(p.deep && p.ticks > 0);
}

#[test]
fn walking_off_the_floor_is_a_fall() {
    let small = box_brush([-200.0, -200.0, -64.0], [200.0, 200.0, 0.0], u32::MAX);
    let w = CollisionWorld::new(vec![small]);
    let g = ghosts(&w);
    let mut m = stand(&w, [0.0, 0.0, 0.0], dt()).unwrap();
    let f = follow(&w, &g, &mut m, &[[0.0, 0.0, 0.0], [2000.0, 0.0, 0.0]], dt(), 20.0);
    let fall = f.fall.expect("a fall");
    assert!(fall.at[0] > 200.0);
    assert_eq!(fall.floor_z, 0.0);
}

#[test]
fn endpoints_keep_one_point_per_cell_and_floor_band() {
    let pts = vec![
        (0, [10.0, 10.0, 0.0]),
        (0, [20.0, 20.0, 5.0]),   // same cell
        (0, [20.0, 20.0, 400.0]), // a floor above
        (0, [2000.0, 10.0, 0.0]),
        (1, [10.0, 10.0, 0.0]), // another mesh
    ];
    let e = endpoints(&pts);
    assert_eq!(e, vec![pts[0], pts[2], pts[3], pts[4]]);
}

#[test]
fn the_tour_visits_each_mesh_nearest_first() {
    let pts = vec![(0, [0.0, 0.0, 0.0]), (0, [3000.0, 0.0, 0.0]), (0, [1000.0, 0.0, 0.0]), (1, [5.0, 5.0, 0.0])];
    let t = tour(&pts, |_, _| true);
    assert_eq!(t, vec![([0.0, 0.0, 0.0], [1000.0, 0.0, 0.0]), ([1000.0, 0.0, 0.0], [3000.0, 0.0, 0.0])]);
    // No path to the nearest: the next nearest that joins is taken; none joins: a jump without a route.
    let t = tour(&pts, |_, b| b[0] != 1000.0);
    assert_eq!(t, vec![([0.0, 0.0, 0.0], [3000.0, 0.0, 0.0])]);
    assert!(tour(&pts, |_, _| false).is_empty());
}

#[test]
fn probes_start_at_the_nearest_clear_floors_in_reach_and_height_spread_apart() {
    let b = ([0.0, 0.0, 0.0], [100.0, 100.0, 200.0]);
    let floors = [
        [-50.0, 50.0, 0.0],    // nearest, but not clear
        [-300.0, 50.0, 0.0],   // the first
        [-350.0, 50.0, 0.0],   // too near the first
        [400.0, 50.0, 0.0],    // the second
        [-100.0, 50.0, 900.0], // above the top
        [-5000.0, 50.0, 0.0],  // out of reach
    ];
    let starts = probe_starts(&b, &floors, 160.0, |p| p[0] != -50.0);
    assert_eq!(starts, vec![[-300.0, 50.0, 0.0], [400.0, 50.0, 0.0]]);
    assert!(probe_starts(&b, &floors[4..], 160.0, |_| true).is_empty());
    let r = probe_route([-300.0, 50.0, 0.0], &b);
    assert_eq!(r[1], [50.0, 50.0, 0.0]);
    assert!(r[2][0] > 100.0 + PROBE_OVERSHOOT - 1.0);
}

#[test]
fn shapes_bucket_by_bounds() {
    let s = |lo: V3, hi: V3| shape_of(&(lo, hi), 0.0, 160.0);
    assert_eq!(s([0.0, 0.0, 200.0], [100.0, 100.0, 300.0]), "overhead");
    assert_eq!(s([0.0, 0.0, 0.0], [100.0, 100.0, 40.0]), "low (under 60 uu)");
    assert_eq!(s([0.0, 0.0, 0.0], [60.0, 60.0, 400.0]), "post or pillar");
    assert_eq!(s([0.0, 0.0, 0.0], [20.0, 500.0, 300.0]), "wall or panel");
    assert_eq!(s([0.0, 0.0, 0.0], [300.0, 300.0, 100.0]), "waist high (60 to 130 uu)");
    assert_eq!(s([0.0, 0.0, 0.0], [300.0, 300.0, 300.0]), "large solid");
}

#[test]
fn the_command_line_parses() {
    let a = |v: &[&str]| parse_args(&v.iter().map(std::ffi::OsString::from).collect::<Vec<_>>());
    let p = a(&["--game", "G", "--walk-audit", "--out", "O", "--routes", "5"]).unwrap();
    assert_eq!(p.map, "Sanctuary_P");
    assert_eq!(p.routes, Some(5));
    assert_eq!(p.probes, None);
    assert_eq!(p.out, Some(PathBuf::from("O")));
    assert!(a(&["--walk-audit"]).is_err());
    assert!(a(&["--game", "G", "--walk-audit", "--frames", "3"]).is_err());
    assert!(a(&["--game", "G", "--walk-audit", "--routes", "x"]).is_err());
}

#[test]
fn islands_split_a_run_where_no_neighbour_joins_it() {
    use crate::nav::tests::{Spec, map, squares};
    // Two squares side by side, then one apart: two islands in the radius 22 run; the radius 40 run (the last
    // square's two triangles, invented) is outside.
    let (mut vertices, mut triangles) = (Vec::new(), Vec::new());
    squares(&[(0, 0), (1, 0), (3, 0), (5, 0)], 100.0, 0.0, &mut vertices, &mut triangles);
    let spec = Spec { vertices, triangles, runs: vec![(22.0, 0), (40.0, 6)], grid: (6, 1, [0.0, 0.0, 0.0], [100.0, 100.0, 0.0]) };
    let m = map(&spec);
    let mesh = &m.meshes()[0].1;
    assert_eq!(islands(mesh, 22.0), vec![0, 0, 0, 0, 1, 1, usize::MAX, usize::MAX]);
    assert_eq!(islands(mesh, 40.0), vec![usize::MAX; 6].into_iter().chain([0, 0]).collect::<Vec<_>>());
    assert!(islands(mesh, 30.0).iter().all(|&i| i == usize::MAX));
}

#[test]
fn stall_categories_name_the_cause() {
    let w = |origin: Origin, hidden: bool| Who {
        origin,
        level: String::new(),
        path: String::new(),
        mesh: String::new(),
        owner_class: String::new(),
        hidden,
    };
    assert_eq!(stall_category(None, false), "stuck: nothing in the way");
    assert_eq!(stall_category(Some(&w(Origin::Mesh(1), false)), true), "blocked: ledge under the step height");
    assert_eq!(stall_category(Some(&w(Origin::Volume, false)), false), "invisible wall: blocking volume");
    assert_eq!(stall_category(Some(&w(Origin::Mesh(1), true)), false), "invisible wall: hidden mesh");
    assert_eq!(stall_category(Some(&w(Origin::Mesh(1), false)), false), "blocked: drawn mesh");
    assert_eq!(stall_category(Some(&w(Origin::Bsp, false)), false), "blocked: BSP");
}
