//! Lane R5-MELEE-GRENADE. Invented values only (AGENTS.md rule 9).

use super::*;

const FWD: V3 = [1.0, 0.0, 0.0];

fn c(index: usize, location: V3) -> Candidate {
    Candidate { index, location }
}

#[test]
fn the_offset_moves_the_origin_along_the_attackers_axes() {
    let axes = [[0.0, 1.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 0.0, 1.0]];
    assert_eq!(melee_origin([10.0, 20.0, 30.0], axes, [-5.0, 2.0, 1.0]), [8.0, 15.0, 31.0]);
}

#[test]
fn the_cone_picks_the_candidate_nearest_the_forward_line() {
    let list = [c(0, [100.0, 60.0, 0.0]), c(1, [200.0, 10.0, 0.0]), c(2, [-50.0, 0.0, 0.0])];
    let (hit, rejected) = cone_target([0.0; 3], FWD, &list, 300.0, 45.0, |_| true);
    assert_eq!(hit, Some(1));
    assert_eq!(rejected, vec![(2, Rejected::OutsideCone)]);
}

#[test]
fn the_cone_angle_is_used_whole_not_halved() {
    // 30 degrees off the forward line: inside a 40 degree cone read whole, outside one read as plus or minus 20.
    let a = 30f64.to_radians();
    let list = [c(7, [100.0 * ow_core::num::cos_f64(a), 100.0 * ow_core::num::sin_f64(a), 0.0])];
    assert_eq!(cone_target([0.0; 3], FWD, &list, 300.0, 40.0, |_| true).0, Some(7));
    assert_eq!(cone_target([0.0; 3], FWD, &list, 300.0, 25.0, |_| true).0, None);
}

#[test]
fn far_and_blocked_candidates_are_not_hit() {
    let list = [c(0, [400.0, 0.0, 0.0]), c(1, [100.0, 0.0, 0.0])];
    let (hit, rejected) = cone_target([0.0; 3], FWD, &list, 300.0, 40.0, |i| i != 1);
    assert_eq!(hit, None);
    assert_eq!(rejected, vec![(0, Rejected::TooFar), (1, Rejected::Blocked)]);
}

#[test]
fn equal_dots_keep_the_first_in_the_list() {
    let list = [c(3, [100.0, 0.0, 0.0]), c(4, [150.0, 0.0, 0.0])];
    assert_eq!(cone_target([0.0; 3], FWD, &list, 300.0, 40.0, |_| true).0, Some(3));
}

#[test]
fn knockback_is_horizontal_and_scaled() {
    let m = knockback_momentum([0.0, 0.0, 0.0], [3.0, 4.0, 50.0], 0.5);
    assert!((m[0] - 30_000.0).abs() < 1e-6 && (m[1] - 40_000.0).abs() < 1e-6 && m[2] == 0.0);
    assert_eq!(knockback_momentum([1.0, 1.0, 0.0], [1.0, 1.0, 9.0], 2.0), [0.0; 3]);
}

#[test]
fn a_bounce_reflects_then_scales() {
    let v = bounce([100.0, 0.0, -200.0], [0.0, 0.0, 1.0], 0.5);
    assert_eq!(v, [50.0, 0.0, 100.0]);
    assert!((speed([3.0, 4.0, 0.0]) - 5.0).abs() < 1e-12);
}
