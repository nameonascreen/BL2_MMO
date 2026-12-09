//! Lane R6-DAMAGE: the cylinder line test, on invented cylinders.

use super::*;

fn cyl(x: f64, y: f64, z: f64) -> Cylinder {
    Cylinder { centre: [x, y, z], radius: 30.0, half_height: 50.0 }
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

#[test]
fn a_line_straight_at_the_side_enters_at_the_radius() {
    let e = line_entry([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], 1000.0, &cyl(200.0, 0.0, 0.0)).expect("hit");
    assert!(close(e.distance, 170.0));
    assert!(close(e.point[0], 170.0));
}

#[test]
fn a_line_that_passes_beside_or_above_misses() {
    assert!(line_entry([0.0, 31.0, 0.0], [1.0, 0.0, 0.0], 1000.0, &cyl(200.0, 0.0, 0.0)).is_none());
    assert!(line_entry([0.0, 0.0, 51.0], [1.0, 0.0, 0.0], 1000.0, &cyl(200.0, 0.0, 0.0)).is_none());
}

#[test]
fn a_line_too_short_misses() {
    assert!(line_entry([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], 169.0, &cyl(200.0, 0.0, 0.0)).is_none());
}

#[test]
fn a_vertical_line_enters_through_the_cap() {
    let e = line_entry([200.0, 0.0, 300.0], [0.0, 0.0, -1.0], 1000.0, &cyl(200.0, 0.0, 0.0)).expect("hit");
    assert!(close(e.distance, 250.0));
    assert!(close(e.point[2], 50.0));
}

#[test]
fn a_start_inside_enters_at_zero() {
    let e = line_entry([200.0, 0.0, 0.0], [1.0, 0.0, 0.0], 10.0, &cyl(200.0, 0.0, 0.0)).expect("hit");
    assert!(close(e.distance, 0.0));
}

#[test]
fn a_line_pointing_away_misses() {
    assert!(line_entry([0.0, 0.0, 0.0], [-1.0, 0.0, 0.0], 1000.0, &cyl(200.0, 0.0, 0.0)).is_none());
}

#[test]
fn a_degenerate_cylinder_is_never_hit() {
    let mut c = cyl(200.0, 0.0, 0.0);
    c.radius = 0.0;
    assert!(line_entry([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], 1000.0, &c).is_none());
}

#[test]
fn the_nearest_of_several_wins() {
    let list = [(1, cyl(400.0, 0.0, 0.0)), (2, cyl(200.0, 0.0, 0.0)), (3, cyl(200.0, 100.0, 0.0))];
    let (k, e) = nearest([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], 1000.0, &list).expect("hit");
    assert_eq!(k, 2);
    assert!(close(e.distance, 170.0));
}
