//! Lane R3-AMMO. Invented values only (AGENTS.md rule 9): no game object is named and every number is made up.

use super::*;
use crate::movement::collide::CollisionWorld;
use crate::weapon::{Gun, WeaponStats};
use ow_core::units::Rotator;

const DT: f64 = 1.0 / 60.0;
/// A made-up fire interval: 4 shots a second.
const INTERVAL: f64 = 0.25;

/// A made-up gun: 6 rounds a magazine, 1 a shot, 20 to start, 40 at most, a 1.5 s reload refilled at half way.
fn spec() -> AmmoSpec {
    AmmoSpec::new(6, 1, 20, 40, 1.5, 0.5)
}

/// The real gun with made-up numbers beside the ammunition, stepped as play steps them; each step's trigger and R.
struct Rig {
    gun: Gun,
    ammo: Ammo,
    world: CollisionWorld,
    step: u64,
    /// Steps on which the gun fired.
    shots: Vec<u64>,
}

impl Rig {
    fn new(spec: AmmoSpec) -> Rig {
        Rig {
            gun: Gun::new(Ok(WeaponStats::new(10.0, INTERVAL, None, Some(1000.0)))),
            ammo: Ammo::new(spec),
            world: CollisionWorld::new(Vec::new()),
            step: 0,
            shots: Vec::new(),
        }
    }

    fn tick(&mut self, trigger: bool, reload: bool) {
        self.step += 1;
        let gate = self.ammo.step(trigger, reload, DT, self.step);
        if self.gun.step(&self.world, gate, [0.0; 3], Rotator::new(0, 0, 0), DT, self.step).is_some() {
            self.ammo.on_shot(ow_combat::firing::fire_interval(INTERVAL, false, 1.0, 0.0), self.step);
            self.shots.push(self.step);
        }
    }

    fn run(&mut self, steps: u64, trigger: bool) {
        for _ in 0..steps {
            self.tick(trigger, false);
        }
    }

    fn events(&mut self) -> Vec<AmmoEvent> {
        self.ammo.take_events().into_iter().map(|e| e.event).collect()
    }
}

#[test]
fn the_weapon_starts_with_a_full_magazine_and_the_rest_in_reserve() {
    let a = Ammo::new(spec());
    assert_eq!((a.magazine(), a.reserve(), a.ammo_count()), (6, 14, 20));
    assert_eq!(a.hud(), crate::hud::Ammo { magazine: 6, magazine_size: 6, reserve: 14 });
    // AddAmmo clamps the starting rounds to MaxStoredAmmo; a magazine bigger than the rounds holds them all.
    let a = Ammo::new(AmmoSpec::new(6, 1, 50, 40, 1.5, 0.5));
    assert_eq!((a.magazine(), a.reserve()), (6, 34));
    let a = Ammo::new(AmmoSpec::new(6, 1, 4, 40, 1.5, 0.5));
    assert_eq!((a.magazine(), a.reserve()), (4, 0));
}

#[test]
fn firing_until_empty_reloads_on_the_next_refire_tick_and_a_held_trigger_fires_after_it() {
    let mut r = Rig::new(spec());
    // Six shots at steps 1, 16, 31, ... (0.25 s at 1/60 s is 15 steps).
    r.run(90, true);
    assert_eq!(r.shots, vec![1, 16, 31, 46, 61, 76]);
    assert_eq!((r.ammo.magazine(), r.ammo.reserve()), (0, 14));
    // The refire tick one interval after the last round (step 91) starts the reload.
    r.tick(true, false);
    assert!(r.ammo.reloading());
    assert_eq!(r.ammo.counts.automatic_reloads, 1);
    // Refilled 0.75 s (45 steps) in, done at 1.5 s (90 steps); the held trigger fires on the step it ends.
    r.run(44, true);
    assert_eq!(r.ammo.magazine(), 0);
    r.tick(true, false);
    assert_eq!((r.ammo.magazine(), r.ammo.reserve()), (6, 8));
    r.run(44, true);
    assert_eq!(r.shots.len(), 6, "no shot during the reload");
    r.tick(true, false);
    assert_eq!(r.shots.last(), Some(&181));
    assert_eq!((r.ammo.magazine(), r.ammo.reserve()), (5, 8));
    let e = r.events();
    let refill = e.iter().position(|e| *e == AmmoEvent::Refilled).unwrap();
    let done = e.iter().position(|e| *e == AmmoEvent::ReloadDone).unwrap();
    assert!(e.iter().position(|e| *e == AmmoEvent::ReloadStarted(ReloadKind::Automatic)).unwrap() < refill && refill < done);
}

#[test]
fn letting_go_after_the_last_round_still_reloads_and_ends_without_a_shot() {
    let mut r = Rig::new(AmmoSpec::new(2, 1, 10, 40, 1.0, 0.75));
    r.run(16, true);
    assert_eq!(r.shots, vec![1, 16]);
    r.run(15, false);
    assert!(r.ammo.reloading(), "the refire tick after the last round reloads with the trigger let go");
    r.run(70, false);
    assert!(!r.ammo.reloading());
    assert_eq!(r.shots.len(), 2);
    assert_eq!((r.ammo.magazine(), r.ammo.reserve()), (2, 6));
}

#[test]
fn a_press_during_a_reload_that_is_let_go_does_not_fire_when_it_ends() {
    let mut r = Rig::new(spec());
    r.tick(true, false);
    r.tick(false, true);
    assert!(r.ammo.reloading());
    assert_eq!(r.ammo.counts.manual_reloads, 1);
    r.run(10, true);
    r.run(100, false);
    assert_eq!(r.shots.len(), 1);
    assert_eq!((r.ammo.magazine(), r.ammo.reserve()), (6, 13));
}

#[test]
fn r_is_refused_with_a_full_magazine_during_a_reload_and_with_no_reserve() {
    let mut r = Rig::new(spec());
    r.tick(false, true);
    assert!(!r.ammo.reloading());
    assert_eq!(r.events(), vec![AmmoEvent::ReloadRefused("the magazine is full")]);
    r.tick(true, false);
    r.tick(false, true);
    r.tick(false, true);
    assert_eq!(r.ammo.counts.manual_reloads, 1);
    assert_eq!(r.ammo.counts.reloads_refused, 2);
    // A reload started mid-burst (the firing state) is allowed; the trigger is shut while it runs.
    let mut r = Rig::new(spec());
    r.run(2, true);
    r.tick(true, true);
    assert!(r.ammo.reloading());
    // No rounds outside the magazine: refused.
    let mut r = Rig::new(AmmoSpec::new(6, 1, 4, 40, 1.5, 0.5));
    r.tick(true, false);
    r.tick(false, true);
    assert_eq!(r.ammo.counts.manual_reloads, 0);
    assert!(r.events().contains(&AmmoEvent::ReloadRefused("no rounds in reserve")));
}

#[test]
fn with_no_rounds_left_a_press_dry_fires() {
    let mut r = Rig::new(AmmoSpec::new(3, 1, 3, 40, 1.0, 0.5));
    r.run(31, true);
    assert_eq!(r.shots.len(), 3);
    // The refire tick finds no rounds: back to Active, the stopped-firing dry fire.
    r.run(15, true);
    assert_eq!(r.ammo.state(), WeaponState::Active);
    assert_eq!(r.ammo.counts.dry_fires, 1);
    // Held on: nothing more. A new press: the dry fire of the press.
    r.run(10, true);
    assert_eq!(r.ammo.counts.dry_fires, 1);
    r.tick(false, false);
    r.tick(true, false);
    assert_eq!(r.ammo.counts.dry_fires, 2);
    assert_eq!(r.shots.len(), 3);
}

#[test]
fn an_empty_magazine_with_rounds_in_reserve_does_nothing_on_a_press() {
    let mut r = Rig::new(spec());
    r.run(76, true);
    r.tick(false, true);
    assert!(r.ammo.reloading());
    // Stopped before the refill: the magazine stays empty, and a press neither fires nor reloads.
    r.ammo.stop_reloading(r.step);
    assert_eq!(r.events().last(), Some(&AmmoEvent::ReloadStopped { refilled: false }));
    r.tick(false, false);
    r.run(30, true);
    assert_eq!(r.shots.len(), 6);
    assert!(!r.ammo.reloading());
    assert_eq!(r.ammo.counts.dry_fires, 0);
    assert_eq!((r.ammo.magazine(), r.ammo.reserve()), (0, 14));
}

#[test]
fn a_reload_stopped_after_the_refill_keeps_it() {
    let mut r = Rig::new(spec());
    r.tick(true, false);
    r.tick(false, true);
    r.run(50, false);
    r.ammo.stop_reloading(r.step);
    assert!(!r.ammo.reloading());
    assert_eq!((r.ammo.magazine(), r.ammo.reserve()), (6, 13));
    assert_eq!(r.ammo.counts.reloads_done, 0);
    assert_eq!(r.ammo.counts.reloads_stopped, 1);
}

#[test]
fn a_shot_cost_above_the_rounds_in_the_magazine_empties_it() {
    let mut a = Ammo::new(AmmoSpec::new(3, 2, 7, 40, 1.0, 0.5));
    a.on_shot(INTERVAL, 1);
    assert_eq!((a.magazine(), a.ammo_count(), a.reserve()), (1, 5, 4));
    a.on_shot(INTERVAL, 2);
    assert_eq!((a.magazine(), a.ammo_count(), a.reserve()), (0, 3, 3));
}

#[test]
fn the_refill_delay_follows_time_weapon_reload() {
    assert_eq!(AmmoSpec::new(1, 1, 1, 1, 2.0, 0.5).refill_delay(), 1.0);
    assert_eq!(AmmoSpec::new(1, 1, 1, 1, 2.0, 1.5).refill_delay(), 2.0);
    assert_eq!(AmmoSpec::new(1, 1, 1, 1, 2.0, 0.0).refill_delay(), 2.0);
    assert_eq!(AmmoSpec::new(1, 1, 1, 1, 2.0, -1.0).refill_delay(), 2.0);
}

#[test]
fn a_script_segment_named_reload_asks_for_one() {
    assert!(segment_asks_reload("reload"));
    assert!(segment_asks_reload("reload after the burst"));
    assert!(!segment_asks_reload("reloading"));
    assert!(!segment_asks_reload("fire"));
}
