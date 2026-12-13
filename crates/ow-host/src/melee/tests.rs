//! Lane R5-MELEE-GRENADE. Invented values only (AGENTS.md rule 9): no game object is named and every number is made up.

use super::*;
use crate::ammo::{Ammo, AmmoSpec};
use crate::world::PawnActor;

const DT: f64 = 0.1;

fn pawn(path: &str, class: &str, at: [f32; 3]) -> PawnActor {
    PawnActor { path: path.into(), class: class.into(), archetype: None, location: at, rotation: Rotator::new(0, 0, 0), vitals: Default::default(), matinee_anim: None, hidden: false }
}

/// A made-up melee: a 1 s action with its hit at 0.3 s, a 200 uu cone of 30 degrees, damage 50.
fn spec() -> MeleeSpec {
    MeleeSpec {
        seconds: 1.0,
        hit_at: 0.3,
        arms_move: None,
        definition: "Toy.Melee".into(),
        use_cone: true,
        use_radius: false,
        trace_distance: 200.0,
        cone_angle: 30.0,
        hit_start_offset: [-10.0, 0.0, 0.0],
        knockback: 0.5,
        damage: Ok(50.0),
        affects: [true; 3],
        damage_type: None,
        damage_source: None,
    }
}

#[test]
fn an_action_runs_its_notify_then_ends_on_time() {
    let mut a = SharedAction::new();
    a.start(ActionKind::Melee, 0.5, &[(0.25, Notify::MeleeHit)], &WeaponNow::default(), false, 1);
    assert!(a.busy());
    assert_eq!(a.step(false, DT, 2), (vec![], None));
    assert_eq!(a.step(false, DT, 3), (vec![], None));
    assert_eq!(a.step(false, DT, 4).0, vec![Notify::MeleeHit]);
    assert_eq!(a.step(false, DT, 5), (vec![], None));
    let (n, done) = a.step(false, DT, 6);
    assert!(n.is_empty() && matches!(done, Some((ActionKind::Melee, _))));
    assert!(!a.busy());
}

#[test]
fn a_length_of_zero_is_one_second_and_a_late_notify_is_missed() {
    let mut a = SharedAction::new();
    a.start(ActionKind::Grenade, 0.0, &[(1.5, Notify::GrenadeRelease)], &WeaponNow::default(), false, 1);
    for s in 0..9 {
        assert!(a.step(false, DT, 2 + s).1.is_none());
    }
    let (n, done) = a.step(false, DT, 20);
    assert!(n.is_empty() && done.is_some());
    assert!(a.take_events().iter().any(|(_, e)| matches!(e, ActionEvent::NotifyMissed { .. })));
}

#[test]
fn nothing_starts_during_an_action_or_a_put_down() {
    let mut a = SharedAction::new();
    assert!(a.may_start(&WeaponNow { putting_down: true, ..WeaponNow::default() }).is_err());
    assert!(a.may_start(&WeaponNow { equipping: true, ..WeaponNow::default() }).is_ok());
    a.start(ActionKind::Melee, 1.0, &[], &WeaponNow::default(), false, 1);
    assert!(a.may_start(&WeaponNow::default()).is_err());
}

#[test]
fn a_held_trigger_comes_back_after_the_action_and_a_press_during_it_does_not() {
    let mut a = SharedAction::new();
    a.start(ActionKind::Melee, 0.2, &[], &WeaponNow::default(), true, 1);
    assert!(!a.gate(true));
    a.step(true, DT, 2);
    a.step(true, DT, 3);
    assert!(!a.busy() && a.gate(true), "held from before: fires again");
    let mut b = SharedAction::new();
    b.start(ActionKind::Melee, 0.2, &[], &WeaponNow::default(), false, 1);
    b.step(true, DT, 2); // pressed during the action
    b.step(true, DT, 3);
    assert!(!b.busy() && !b.gate(true), "pressed during it: refused until let go");
    b.step(false, DT, 4);
    assert!(b.gate(true));
}

#[test]
fn the_cone_hits_the_pawn_ahead_and_never_the_player() {
    let pawns = [
        pawn("Toy.Player", "Toy.WillowPlayerPawn", [50.0, 0.0, 0.0]),
        pawn("Toy.Side", "Toy.Pawn", [0.0, 150.0, 0.0]),
        pawn("Toy.Ahead", "Toy.Pawn", [150.0, 10.0, 0.0]),
    ];
    let world = CollisionWorld::new(Vec::new());
    let hit = melee_hit(&spec(), [0.0; 3], Rotator::new(0, 0, 0), &pawns, &world, 7);
    assert_eq!(hit.target.as_ref().map(|t| t.0.as_str()), Some("Toy.Ahead"));
    assert_eq!(hit.candidates, 2);
    assert_eq!(hit.rejected, [0, 1, 0]);
    assert!(hit.momentum[0] > 0.0 && hit.momentum[2] == 0.0);
    assert!(hit.text().contains("damage 50"));
}

#[test]
fn a_definition_that_spares_some_allegiance_hits_nobody_in_play() {
    let mut s = spec();
    s.affects = [true, false, true];
    let pawns = [pawn("Toy.Ahead", "Toy.Pawn", [100.0, 0.0, 0.0])];
    let hit = melee_hit(&s, [0.0; 3], Rotator::new(0, 0, 0), &pawns, &CollisionWorld::new(Vec::new()), 1);
    assert!(hit.target.is_none());
}

fn actions(melee: Option<MeleeSpec>) -> PlayActions {
    PlayActions::new(ActionsRead { melee, ..ActionsRead::default() })
}

fn inputs<'a>(world: &'a CollisionWorld, pawns: &'a [PawnActor], melee: bool, trigger: bool, step: u64) -> StepInputs<'a> {
    StepInputs {
        melee_pressed: melee,
        grenade_pressed: false,
        trigger,
        eye: [0.0; 3],
        view: Rotator::new(0, 0, 0),
        pawns,
        world,
        dt: DT,
        step,
    }
}

#[test]
fn a_melee_stops_a_reload_and_an_empty_magazine_reloads_after_it() {
    // A made-up gun: 4 rounds a magazine, 1 a shot, 10 to start, a 2 s reload refilled at half way.
    let mut ammo = Some(Ammo::new(AmmoSpec::new(4, 1, 10, 40, 2.0, 0.5)));
    for s in 1..=4 {
        ammo.as_mut().unwrap().on_shot(0.0, s);
    }
    assert_eq!(ammo.as_ref().unwrap().magazine(), 0);
    ammo.as_mut().unwrap().step(false, true, DT, 5); // R
    assert!(ammo.as_ref().unwrap().reloading());
    let world = CollisionWorld::new(Vec::new());
    let mut a = actions(Some(spec()));
    let mut loadout = None;
    assert!(!a.step(&inputs(&world, &[], true, true, 6), &mut ammo, &mut loadout));
    assert!(!ammo.as_ref().unwrap().reloading(), "the melee stopped the reload");
    assert_eq!(ammo.as_ref().unwrap().magazine(), 0, "stopped before its refill: the magazine stays empty");
    for s in 7..=16 {
        a.step(&inputs(&world, &[], false, false, s), &mut ammo, &mut loadout);
    }
    assert!(!a.busy());
    assert!(ammo.as_ref().unwrap().reloading(), "CheckReload began a reload of the empty magazine");
    assert_eq!(a.shared.counts.melee_misses, 1);
}

#[test]
fn a_second_press_during_the_action_is_refused() {
    let world = CollisionWorld::new(Vec::new());
    let mut a = actions(Some(spec()));
    let (mut ammo, mut loadout) = (None, None);
    a.step(&inputs(&world, &[], true, false, 1), &mut ammo, &mut loadout);
    a.step(&inputs(&world, &[], true, false, 2), &mut ammo, &mut loadout);
    assert_eq!((a.shared.counts.melees, a.shared.counts.refused), (1, 1));
    let mut none = actions(None);
    none.step(&inputs(&world, &[], true, false, 1), &mut ammo, &mut loadout);
    assert_eq!(none.shared.counts.refused, 1, "no melee read: refused");
}

#[test]
fn the_segment_conventions_read_the_first_word() {
    assert!(segment_asks_melee("melee at the pawn"));
    assert!(!segment_asks_melee("a melee"));
    assert!(crate::grenade::segment_asks_grenade("grenade throw"));
}

#[test]
fn the_arms_sets_end_with_the_holds_or_the_stand_in() {
    let base = crate::anim::tree::report::HANDS_SETS;
    assert_eq!(arms_sets(&[]).last().map(String::as_str), Some(base[base.len() - 1]));
    assert_eq!(arms_sets(&["Toy.Set".into()]).last().map(String::as_str), Some("Toy.Set"));
}
