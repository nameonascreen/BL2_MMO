//! Lane R2-UPSTREAM: the mover collision toggle on synthetic brushes and read-backs (invented values).

use ow_assets::movement::collide::{Brush, CollisionWorld, Shape};
use ow_core::units::Rotator;

use super::{DoorAudioCue, MoverCollision, is_away};
use crate::draw::movers::MoverActor;

fn cuboid(lo: [f64; 3], hi: [f64; 3], source: u32) -> Brush {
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

#[test]
fn a_door_that_moves_away_loses_its_collision_and_gets_it_back_at_rest() {
    let mut world = CollisionWorld::new(vec![cuboid([100.0, -50.0, 0.0], [110.0, 50.0, 200.0], 7)]);
    let ray = Shape::Cylinder { radius: 0.0, half_height: 0.0 };
    let blocked = world.trace(&ray, [0.0, 0.0, 100.0], [200.0, 0.0, 100.0]);
    assert!(blocked.blocked());
    let mut doors = MoverCollision::from_sources(&[("Lvl.TheWorld:PersistentLevel.InterpActor_1", &[7])]);
    let path = "Lvl.TheWorld:PersistentLevel.InterpActor_1";
    let rest = MoverActor::new(path, [105.0, 0.0, 0.0], Rotator::default());
    assert!(doors.hear(&mut world, std::slice::from_ref(&rest)).is_empty());
    let swung = MoverActor::new(path, [105.0, 0.0, 0.0], Rotator { pitch: 0, yaw: 16384, roll: 0 });
    assert_eq!(doors.hear(&mut world, std::slice::from_ref(&swung)), vec![DoorAudioCue::Open]);
    assert!(!world.trace(&ray, [0.0, 0.0, 100.0], [200.0, 0.0, 100.0]).blocked());
    assert!(doors.hear(&mut world, std::slice::from_ref(&swung)).is_empty(), "no second cue while away");
    assert_eq!(doors.hear(&mut world, std::slice::from_ref(&rest)), vec![DoorAudioCue::Close]);
    assert_eq!(world.trace(&ray, [0.0, 0.0, 100.0], [200.0, 0.0, 100.0]), blocked);
    let s = doors.stats();
    assert_eq!((s.opened, s.closed, s.open_now), (1, 1, 0));
    // An actor the table does not name changes nothing.
    let other = MoverActor::new("Lvl.Other", [0.0; 3], Rotator { pitch: 0, yaw: 9000, roll: 0 });
    assert!(doors.hear(&mut world, &[other]).is_empty());
}

#[test]
fn the_away_thresholds_and_rotator_wrap() {
    let r = |yaw| Rotator { pitch: 0, yaw, roll: 0 };
    assert!(!is_away(([0.0; 3], r(0)), ([0.5, 0.0, 0.0], r(100))));
    assert!(is_away(([0.0; 3], r(0)), ([1.5, 0.0, 0.0], r(0))));
    assert!(is_away(([0.0; 3], r(0)), ([0.0; 3], r(200))));
    // 65536 is a whole turn: the same heading.
    assert!(!is_away(([0.0; 3], r(-10)), ([0.0; 3], r(65536 + 10))));
    assert!(is_away(([0.0; 3], r(0)), ([f32::NAN, 0.0, 0.0], r(0))));
}
