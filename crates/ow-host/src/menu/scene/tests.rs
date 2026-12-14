//! Lane R3-MENUBG: the menu rig's maths on invented values.

use super::*;

#[test]
fn rotator_of_rows_undoes_rotator_axes() {
    for r in [
        Rotator::new(0, 0, 0),
        Rotator::new(1000, 20000, -3000),
        Rotator::new(-4000, -12000, 5000),
        Rotator::new(2048, 20480, 0),
    ] {
        let back = rotator_of_rows(&rotator_axes(r));
        assert!((back.pitch - r.pitch).abs() <= 1 && (back.yaw - r.yaw).abs() <= 1 && (back.roll - r.roll).abs() <= 1, "{r:?} -> {back:?}");
    }
}

#[test]
fn an_unrotated_base_adds_the_relative_offset() {
    let (loc, rot) = attach_pose([100.0, 200.0, 300.0], Rotator::new(0, 0, 0), [10.0, -20.0, 5.0], Rotator::new(0, 1000, 0));
    assert_eq!(loc, [110.0, 180.0, 305.0]);
    assert_eq!(rot, Rotator::new(0, 1000, 0));
}

#[test]
fn a_quarter_turn_base_turns_the_offset_and_the_rotation() {
    // Yaw 16384 (90 degrees): local +X lands on world +Y, local -Y on world +X.
    let (loc, rot) = attach_pose([0.0; 3], Rotator::new(0, 16384, 0), [0.0, -50.0, 0.0], Rotator::new(0, 16384, 0));
    assert!((loc[0] - 50.0).abs() < 1e-3 && loc[1].abs() < 1e-3 && loc[2].abs() < 1e-3, "{loc:?}");
    assert_eq!(crate::frame::normalize(rot), Rotator::new(0, -32768, 0));
}

#[test]
fn a_rolled_base_turns_a_relative_yaw_into_pitch() {
    // A base rolled by -2048 with a camera turned 16384 to its right looks down by 2048 (invented values).
    let (_, rot) = attach_pose([0.0; 3], Rotator::new(0, 0, -2048), [0.0, -100.0, 0.0], Rotator::new(0, 16384, 0));
    assert_eq!((rot.pitch, rot.yaw), (2048, 16384), "{rot:?}");
}

#[test]
fn the_cut_is_the_last_at_or_before_the_position() {
    let cuts = vec![(0.0, "A".to_string()), (5.0, "B".to_string()), (9.0, "C".to_string())];
    assert_eq!(cut_at(&cuts, 0.0), Some("A"));
    assert_eq!(cut_at(&cuts, 6.0), Some("B"));
    assert_eq!(cut_at(&cuts, 9.0), Some("C"));
    assert_eq!(cut_at(&cuts[1..], 1.0), None);
}

#[test]
fn a_rigid_inverse_undoes_its_transform() {
    let a = Affine { rows: rotator_axes(Rotator::new(1000, 20000, -3000)), translation: [10.0, -20.0, 30.0] };
    let id = a.then(&inverse_rigid(&a));
    for i in 0..3 {
        for j in 0..3 {
            assert!((id.rows[i][j] - if i == j { 1.0 } else { 0.0 }).abs() < 1e-9);
        }
        assert!(id.translation[i].abs() < 1e-9);
    }
}

#[test]
fn holster_sizes_follow_the_weapon_type() {
    // Decision 2026-12-14-07: pistol small, SMG medium, launcher extra large, every other type large.
    assert_eq!([0, 1, 2, 3, 4, 5].map(super::holster_likeness), [6, 8, 7, 8, 8, 9]);
}
