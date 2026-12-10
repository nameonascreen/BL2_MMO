//! Lane R3-MOVE (BL2_MMO fork, AI-assisted, Claude Code): sprint, crouch and the jump's crouch rule in the mover.
//! Invented geometry only (AGENTS.md rule 9): boxes placed by hand. The movement numbers are
//! [`MovementParams::maya`]'s fallback values; a test that needs another number sets it on its own copy.

use super::collide::{Brush, CollisionWorld, SKIN};
use super::geom::V3;
use super::mover::{MoveInput, MovementParams, Mover, Physics};
use super::walk::{Segment, parse_script, script_text};
use ow_core::units::Rotator;

const DT: f64 = 1.0 / 60.0;
const REST: f64 = 80.0 + SKIN;

fn cuboid(lo: V3, hi: V3, source: u32) -> Brush {
    let mut points = Vec::new();
    for i in 0..8 {
        points.push([
            if i & 4 == 0 { lo[0] } else { hi[0] },
            if i & 2 == 0 { lo[1] } else { hi[1] },
            if i & 1 == 0 { lo[2] } else { hi[2] },
        ]);
    }
    Brush::from_hull(&points, &[], source).expect("a box")
}

fn floor() -> Brush {
    cuboid([-5000.0, -5000.0, -100.0], [5000.0, 5000.0, 0.0], 0)
}

fn standing_with(world: &CollisionWorld, params: MovementParams) -> Mover {
    let mut m = Mover::spawn(params, [0.0, 0.0, REST + 20.0], Rotator::new(0, 0, 0));
    for _ in 0..120 {
        m.tick(world, &MoveInput::default(), DT);
    }
    assert_eq!(m.physics, Physics::Walking, "settled on the floor");
    m
}

fn standing(world: &CollisionWorld) -> Mover {
    standing_with(world, MovementParams::maya())
}

fn ticks(seconds: f64) -> usize {
    super::geom::floor_index((seconds / DT).round(), 1_000_000)
}

fn hold(world: &CollisionWorld, m: &mut Mover, input: MoveInput, seconds: f64) {
    for _ in 0..ticks(seconds) {
        m.tick(world, &input, DT);
    }
}

fn input(forward: f64, strafe: f64, sprint: bool, crouch: bool) -> MoveInput {
    MoveInput::new(forward, strafe, false, 0, 0).with_keys(sprint, crouch, false)
}

fn speed(m: &Mover) -> f64 {
    ow_core::num::sqrt_f64(m.velocity[0] * m.velocity[0] + m.velocity[1] * m.velocity[1])
}

fn close(a: f64, b: f64, tolerance: f64) -> bool {
    (a - b).abs() <= tolerance
}

#[test]
fn the_sprint_speed_is_the_attribute_stack_formula_on_the_foot_speed_scale() {
    let mut p = MovementParams::maya();
    p.ground_speed = 400.0;
    p.sprint_foot_speed_scale_up = 0.5;
    p.sprint_foot_speed_scale_down = 0.0;
    assert!(close(p.sprint_ground_speed(), 600.0, 1e-9));
    p.sprint_foot_speed_scale_down = -1.0;
    assert!(close(p.sprint_ground_speed(), 300.0, 1e-9), "(1 + 0.5) / (1 + 1)");
    // The crouched eye height: min(0.8 h, h - 10).
    assert!(close(MovementParams::maya().crouched_eye_height(), 40.0, 1e-9));
}

#[test]
fn sprinting_runs_at_the_sprint_speed_and_goes_on_after_the_key_is_let_go() {
    let world = CollisionWorld::new(vec![floor()]);
    let mut m = standing(&world);
    hold(&world, &mut m, input(1.0, 0.0, false, false), 1.0);
    assert!(close(speed(&m), 440.0, 1e-6), "run {}", speed(&m));
    // A short press: sprint is a press, not a hold.
    hold(&world, &mut m, input(1.0, 0.0, true, false), 0.1);
    hold(&world, &mut m, input(1.0, 0.0, false, false), 1.0);
    assert!(m.sprinting);
    assert!(close(speed(&m), 594.0, 1e-6), "sprint {}", speed(&m));
    // Letting go of forward ends it; forward again does not bring it back without a new press.
    hold(&world, &mut m, MoveInput::default(), 0.5);
    assert!(!m.sprinting);
    hold(&world, &mut m, input(1.0, 0.0, false, false), 1.0);
    assert!(!m.sprinting);
    assert!(close(speed(&m), 440.0, 1e-6), "run again {}", speed(&m));
}

#[test]
fn sprint_needs_input_within_45_degrees_of_ahead() {
    let world = CollisionWorld::new(vec![floor()]);
    for (forward, strafe, allowed) in [(0.0, 1.0, false), (-1.0, 0.0, false), (1.0, 1.1, false), (1.0, 0.9, true), (1.0, 0.0, true)] {
        let mut m = standing(&world);
        hold(&world, &mut m, input(forward, strafe, true, false), 0.5);
        assert_eq!(m.sprinting, allowed, "forward {forward} strafe {strafe}");
    }
    // Turning to a strafe ends a running sprint.
    let mut m = standing(&world);
    hold(&world, &mut m, input(1.0, 0.0, true, false), 0.5);
    assert!(m.sprinting);
    hold(&world, &mut m, input(0.0, 1.0, true, false), 0.1);
    assert!(!m.sprinting);
}

#[test]
fn a_press_while_standing_waits_for_forward_input_while_the_key_is_held() {
    let world = CollisionWorld::new(vec![floor()]);
    let mut m = standing(&world);
    hold(&world, &mut m, input(0.0, 0.0, true, false), 0.5);
    assert!(!m.sprinting);
    hold(&world, &mut m, input(1.0, 0.0, true, false), 0.1);
    assert!(m.sprinting, "the held press went through once forward came");
    // Pressed and let go while standing: nothing waits.
    let mut m = standing(&world);
    hold(&world, &mut m, input(0.0, 0.0, true, false), 0.2);
    hold(&world, &mut m, input(0.0, 0.0, false, false), 0.2);
    hold(&world, &mut m, input(1.0, 0.0, false, false), 0.5);
    assert!(!m.sprinting);
}

#[test]
fn firing_ends_a_sprint_and_keeps_one_from_beginning() {
    let world = CollisionWorld::new(vec![floor()]);
    let mut m = standing(&world);
    hold(&world, &mut m, input(1.0, 0.0, true, false), 0.5);
    assert!(m.sprinting);
    hold(&world, &mut m, input(1.0, 0.0, false, false).with_keys(false, false, true), 0.1);
    assert!(!m.sprinting, "firing ended it");
    // Pressed while firing: wanted, and begun once the firing stops.
    hold(&world, &mut m, MoveInput::new(1.0, 0.0, false, 0, 0).with_keys(true, false, true), 0.3);
    assert!(!m.sprinting);
    hold(&world, &mut m, input(1.0, 0.0, true, false), 0.1);
    assert!(m.sprinting);
}

#[test]
fn crouching_shrinks_the_cylinder_lowers_the_centre_and_halves_the_speed() {
    let world = CollisionWorld::new(vec![floor()]);
    let mut m = standing(&world);
    let feet = m.location[2] - 80.0;
    let eye = m.eye()[2];
    m.tick(&world, &input(0.0, 0.0, false, true), DT);
    assert!(m.crouched);
    assert!(close(m.location[2] - 50.0, feet, 1e-6), "the feet stay: centre {}", m.location[2]);
    // The view does not jump down: the eye height rose by the height change, eased one step, then was clamped to
    // the crouched half height plus MaxStepHeight (50 + 35 = 85 above the centre).
    assert!(close(m.eye_height, 85.0, 1e-9), "eye height {}", m.eye_height);
    assert!(m.eye()[2] < eye && m.eye()[2] > eye - 20.0, "eye {} from {}", m.eye()[2], eye);
    hold(&world, &mut m, input(1.0, 0.0, false, true), 1.5);
    assert!(close(speed(&m), 220.0, 1e-6), "crouched speed {}", speed(&m));
    assert!(close(m.eye_height, 40.0, 0.01), "crouched eye height {}", m.eye_height);
    // Letting go stands the pawn up where there is room.
    hold(&world, &mut m, input(0.0, 0.0, false, false), 1.0);
    assert!(!m.crouched);
    assert!(close(m.location[2], REST, 1e-6), "standing centre {}", m.location[2]);
    assert!(close(m.eye_height, 70.0, 0.01), "standing eye height {}", m.eye_height);
}

#[test]
fn crouch_and_sprint_cancel_each_other() {
    let world = CollisionWorld::new(vec![floor()]);
    let mut m = standing(&world);
    hold(&world, &mut m, input(1.0, 0.0, true, false), 0.5);
    assert!(m.sprinting);
    hold(&world, &mut m, input(1.0, 0.0, false, true), 0.1);
    assert!(!m.sprinting, "the crouch key ended the sprint");
    assert!(m.crouched);
    // A sprint press while crouched (crouch still held) clears bDuck: the pawn stands and sprints.
    hold(&world, &mut m, input(1.0, 0.0, true, true), 0.5);
    assert!(!m.crouched && m.sprinting);
}

#[test]
fn under_a_low_ceiling_the_pawn_stays_crouched_until_it_has_room() {
    // A slab from x 200 to 600 whose underside is 120 uu above the floor: room for the crouched cylinder (100 uu)
    // and not for the standing one (160 uu).
    let slab = cuboid([200.0, -1000.0, 120.0], [600.0, 1000.0, 300.0], 1);
    let world = CollisionWorld::new(vec![floor(), slab]);
    let mut m = standing(&world);
    // Standing, the pawn cannot go under it.
    hold(&world, &mut m, input(1.0, 0.0, false, false), 1.5);
    assert!(m.location[0] < 200.0, "stopped at the slab: x {}", m.location[0]);
    // Crouched, it can.
    hold(&world, &mut m, input(1.0, 0.0, false, true), 1.2);
    assert!(m.crouched);
    assert!(m.location[0] > 250.0 && m.location[0] < 550.0, "under the slab: x {}", m.location[0]);
    // Let go under it: it stays crouched, and the jump cannot fire.
    hold(&world, &mut m, input(0.0, 0.0, false, false), 0.5);
    assert!(m.crouched, "no room to stand");
    m.tick(&world, &MoveInput::new(0.0, 0.0, true, 0, 0), DT);
    assert_eq!(m.physics, Physics::Walking, "no jump while crouched");
    // Walking out (key up) at the crouched speed, it stands once the standing cylinder fits.
    hold(&world, &mut m, input(1.0, 0.0, false, false), 2.0);
    assert!(!m.crouched, "stood up past the slab: x {}", m.location[0]);
    assert!(m.location[0] > 600.0 + 42.0 - 1.0, "x {}", m.location[0]);
}

#[test]
fn a_jump_press_while_crouched_only_stands_the_pawn_up() {
    let world = CollisionWorld::new(vec![floor()]);
    let mut m = standing(&world);
    hold(&world, &mut m, input(0.0, 0.0, false, true), 0.2);
    assert!(m.crouched);
    // Crouch key still held: the jump clears bDuck, cannot jump this tick, and the pawn stands.
    m.tick(&world, &MoveInput::new(0.0, 0.0, true, 0, 0).with_keys(false, true, false), DT);
    assert_eq!(m.physics, Physics::Walking);
    assert!(!m.crouched);
    // Standing, a jump jumps.
    m.tick(&world, &MoveInput::new(0.0, 0.0, true, 0, 0), DT);
    assert_eq!(m.physics, Physics::Falling);
}

#[test]
fn a_sprint_cannot_begin_in_a_jump_but_a_running_one_goes_on_in_the_air() {
    let world = CollisionWorld::new(vec![floor()]);
    let mut m = standing(&world);
    hold(&world, &mut m, input(1.0, 0.0, false, false), 0.5);
    m.tick(&world, &MoveInput::new(1.0, 0.0, true, 0, 0), DT);
    hold(&world, &mut m, input(1.0, 0.0, true, false), 0.3);
    assert_eq!(m.physics, Physics::Falling);
    assert!(!m.sprinting, "not begun in the jump");
    // Still held on landing: the pending press goes through then (bWantsToSprint).
    hold(&world, &mut m, input(1.0, 0.0, true, false), 2.0);
    assert_eq!(m.physics, Physics::Walking);
    assert!(m.sprinting, "begun on landing");
    m.tick(&world, &MoveInput::new(1.0, 0.0, true, 0, 0), DT);
    hold(&world, &mut m, input(1.0, 0.0, false, false), 0.3);
    assert_eq!(m.physics, Physics::Falling);
    assert!(m.sprinting, "goes on in the air");
}

#[test]
fn the_crouch_toggle_flips_on_a_press_and_ignores_a_double_click() {
    let world = CollisionWorld::new(vec![floor()]);
    let mut p = MovementParams::maya();
    p.crouch_toggle = true;
    p.double_click_time = 0.2;
    let mut m = standing_with(&world, p);
    hold(&world, &mut m, input(0.0, 0.0, false, true), 0.05);
    hold(&world, &mut m, input(0.0, 0.0, false, false), 0.5);
    assert!(m.crouched, "a press crouches and the release keeps it");
    // A second press within the double-click time is ignored; one after it stands up.
    hold(&world, &mut m, input(0.0, 0.0, false, true), 0.05);
    hold(&world, &mut m, input(0.0, 0.0, false, false), 0.05);
    hold(&world, &mut m, input(0.0, 0.0, false, true), 0.05);
    hold(&world, &mut m, input(0.0, 0.0, false, false), 0.5);
    assert!(!m.crouched, "the press after the double-click time stood up");
}

#[test]
fn crouch_does_not_start_or_end_in_the_air() {
    let world = CollisionWorld::new(vec![floor()]);
    let mut m = standing(&world);
    m.tick(&world, &MoveInput::new(0.0, 0.0, true, 0, 0), DT);
    hold(&world, &mut m, input(0.0, 0.0, false, true), 0.3);
    assert_eq!(m.physics, Physics::Falling);
    assert!(!m.crouched, "bWantsToCrouch does not follow bDuck while falling");
    hold(&world, &mut m, input(0.0, 0.0, false, true), 3.0);
    assert!(m.crouched, "crouched once landed");
}

#[test]
fn script_actions_hold_the_sprint_and_crouch_keys_and_read_back() {
    let script = parse_script("1 1 0 s 0 sprint\n1 1 0 c 0 crouch\n1 1 0 jfsc 0 everything\n1 0 0 1 0 jump\n").expect("parses");
    assert!(script[0].sprint && !script[0].crouch);
    assert!(script[1].crouch && !script[1].sprint);
    assert!(script[2].jump && script[2].fire && script[2].sprint && script[2].crouch);
    assert!(script[3].jump && !script[3].sprint);
    assert_eq!(parse_script(&script_text(&script)).expect("reads back"), script);
    let old = script_text(&[Segment::new("j", 1.0, 0.0, 0.0, true, 0), Segment::new("jf", 1.0, 0.0, 0.0, true, 0).firing()]);
    let words: Vec<&str> = old.lines().map(|l| l.split_whitespace().nth(3).unwrap_or("")).collect();
    assert_eq!(words, ["1", "jf"], "the old actions words stay");
    assert!(parse_script("1 1 0 x 0 bad").is_err());
}

/// BL2_MMO fork: the bob (section 15 step 5) stays zero standing still, swings sideways and up while running at the
/// documented amplitudes (b x speed sideways, b x 0.75 x speed up), and decays once airborne; `WeaponBob` scales it.
#[test]
fn walking_bobs_the_eye_and_a_jump_lets_it_decay() {
    let world = CollisionWorld::new(vec![floor()]);
    let mut m = standing(&world);
    hold(&world, &mut m, input(0.0, 0.0, false, false), 0.5);
    assert_eq!(m.walk_bob, [0.0; 3], "no bob standing still");
    let mut side: f64 = 0.0;
    let mut up: f64 = 0.0;
    for _ in 0..ticks(2.0) {
        m.tick(&world, &input(1.0, 0.0, false, false), DT);
        side = side.max(m.walk_bob[0].hypot(m.walk_bob[1]));
        up = up.max(m.walk_bob[2].abs());
    }
    let b = m.params.bob;
    let v = speed(&m);
    assert!(side > 0.8 * b * v && side <= b * v + 1e-9, "side {side} against {}", b * v);
    assert!(up > 0.8 * b * 0.75 * v && up <= b * 0.75 * v + 1e-9, "up {up} against {}", b * 0.75 * v);
    let wb = m.weapon_bob(0.5);
    assert!((wb[0] - 0.5 * m.walk_bob[0]).abs() < 1e-12);
    let before = m.walk_bob;
    m.tick(&world, &MoveInput { jump: true, ..input(1.0, 0.0, false, false) }, DT);
    m.tick(&world, &input(1.0, 0.0, false, false), DT);
    assert_eq!(m.bob_time, 0.0, "BobTime resets in the air");
    let decay = (1.0 - 8.0 * DT) * (1.0 - 8.0 * DT);
    assert!((m.walk_bob[2] - before[2] * decay).abs() < 1e-9 || m.physics == Physics::Walking);
}
