//! Lane R4-LOADOUT: the loadout's rules on invented values (rule 9: no game data).

use super::*;
use crate::ammo::{AmmoSpec, WeaponState};

const DT: f64 = 1.0 / 60.0;

fn pool_def(base: f64, ups: &[f64]) -> PoolDef {
    PoolDef {
        resource: "Invented.Resource".into(),
        definition: "Invented.Pool".into(),
        base_max: base,
        upgrade_max: ups.to_vec(),
        total_upgrade_count: ups.len() as i32,
        base_min: 0.0,
        starting_value: 0.0,
        start_with_min: false,
        start_with_max: false,
        integer_only: true,
    }
}

fn shared(base: f64) -> SharedPool {
    Rc::new(RefCell::new(AmmoPool::new(pool_def(base, &[]), 0)))
}

fn gun() -> Gun {
    Gun::new(Err(NotYet::not_read("an invented gun", RECORD)))
}

/// Clip 10, cost 1, starting 50, max stored 400, reload 2 s, refill at half.
fn spec() -> AmmoSpec {
    AmmoSpec::new(10, 1, 50, 400, 2.0, 0.5)
}

fn weapon(slot: u8, pool: &SharedPool) -> SlotWeapon {
    SlotWeapon::new(slot, format!("Invented{slot}"), Some(0.5), Some(0.3), gun(), Some(Ammo::with_pool(spec(), Rc::clone(pool), true)))
}

/// A loadout of the slots given, sharing one pool of `base`, with the held weapon's gun and ammunition taken out.
fn loadout(slots: &[u8], base: f64) -> (Loadout, Gun, Option<Ammo>, SharedPool) {
    let p = shared(base);
    let mut l = Loadout::new(slots.iter().map(|s| weapon(*s, &p)).collect(), vec![Rc::clone(&p)]).expect("weapons");
    let (g, a) = l.take_held().expect("held");
    (l, g, a, p)
}

fn steps(l: &mut Loadout, g: &mut Gun, a: &mut Option<Ammo>, n: usize, trigger: bool) -> bool {
    let mut gate = false;
    for i in 0..n {
        gate = l.step((g, a), trigger, DT, i as u64);
    }
    gate
}

#[test]
fn slots_follow_the_default_order_and_weapon_ready_max() {
    use Placement::*;
    assert_eq!(assign_slots(&[None, None, None], 2), vec![Slot(1), Slot(2), Backpack("no free slot of 2 open".into())]);
    assert_eq!(assign_slots(&[None, None, None, None], 4), vec![Slot(1), Slot(2), Slot(3), Slot(4)]);
    assert_eq!(assign_slots(&[None, None, None], 3), vec![Slot(1), Slot(2), Slot(3)]);
    // A named slot evicts the earlier holder; a closed slot is refused.
    let a = assign_slots(&[Some(2), Some(2), Some(4), None], 3);
    assert!(matches!(&a[0], Backpack(_)));
    assert_eq!(a[1], Slot(2));
    assert!(matches!(&a[2], Backpack(w) if w.contains("above WeaponReadyMax")));
    assert_eq!(a[3], Slot(1));
}

#[test]
fn a_loadout_file_names_slots_and_files() {
    let l = parse_loadout("# invented\n2 b.txt\na.txt  # first free\n", Path::new("/x")).expect("parses");
    assert_eq!(l, vec![
        LoadoutEntry { slot: Some(2), file: PathBuf::from("/x/b.txt"), text: None, backpack: false },
        LoadoutEntry { slot: None, file: PathBuf::from("/x/a.txt"), text: None, backpack: false },
    ]);
    assert!(parse_loadout("5 a.txt", Path::new("/")).is_err());
    assert!(parse_loadout("# nothing\n", Path::new("/")).is_err());
}

#[test]
fn script_segments_and_counts_make_requests() {
    assert_eq!(segment_request("switch 2 to the smg"), Some(Request::Slot(2)));
    assert_eq!(segment_request("switch next"), Some(Request::Next));
    assert_eq!(segment_request("switch prev"), Some(Request::Prev));
    assert_eq!(segment_request("switch 5"), None);
    assert_eq!(segment_request("walk to switch"), None);
    let mut r = SwitchRequests::default();
    let before = r;
    assert!(r.hear("Slot3"));
    assert!(r.hear("NextWeapon"));
    assert!(!r.hear("Jump"));
    assert_eq!(r.since(&before), vec![Request::Slot(3), Request::Next]);
}

#[test]
fn a_pool_starts_clamps_and_upgrades() {
    let mut d = pool_def(100.0, &[20.0, 40.0]);
    d.start_with_max = true;
    assert_eq!(d.max_at(0), 100.0);
    assert_eq!(d.max_at(2), 140.0);
    assert_eq!(d.max_at(9), 140.0, "the level is clamped to TotalUpgradeCount");
    let mut p = AmmoPool::new(d, 1);
    assert_eq!((p.max, p.current), (120.0, 120.0));
    p.impulse(-30.5);
    assert_eq!(p.current, 89.0, "integer-only updates truncate");
    p.impulse(1000.0);
    assert_eq!(p.count(), 120);
    p.set_current(-5.0);
    assert_eq!(p.count(), 0);
}

#[test]
fn two_weapons_of_one_resource_share_the_pool() {
    let p = shared(100.0);
    let mut a = Ammo::with_pool(spec(), Rc::clone(&p), true);
    let mut b = Ammo::with_pool(spec(), Rc::clone(&p), true);
    // Each given weapon added its 50 starting rounds to the one pool.
    assert_eq!(p.borrow().count(), 100);
    // `AmmoNotInClip` is worked out when the weapon is given, before the second one added its rounds.
    assert_eq!((a.magazine(), a.reserve()), (10, 40));
    assert_eq!((b.magazine(), b.reserve()), (10, 90));
    // Three shots from the first weapon take three rounds from the pool the second one reads.
    for s in 0..3u64 {
        assert!(a.step(true, false, DT, s));
        a.on_shot(0.0, s);
    }
    assert_eq!(p.borrow().count(), 97);
    assert_eq!(a.magazine(), 7);
    assert_eq!(b.ammo_count(), 97);
    // The second weapon brought up again sees the shared rounds behind its own magazine.
    b.put_down(10);
    b.bring_up();
    assert_eq!((b.magazine(), b.reserve()), (10, 87));
    assert_eq!(b.hud().reserve, 87);
}

#[test]
fn a_pool_caps_what_the_weapons_add() {
    let p = shared(60.0);
    let _a = Ammo::with_pool(spec(), Rc::clone(&p), true);
    let _b = Ammo::with_pool(spec(), Rc::clone(&p), true);
    assert_eq!(p.borrow().count(), 60, "50 + 50 kept to the pool's maximum");
    // A save's weapon adds nothing.
    let q = shared(60.0);
    let _c = Ammo::with_pool(spec(), Rc::clone(&q), false);
    assert_eq!(q.borrow().count(), 0);
}

#[test]
fn a_switch_puts_down_changes_and_equips_by_the_times() {
    let (mut l, mut g, mut a, _p) = loadout(&[1, 2], 400.0);
    assert_eq!(l.held_slot(), 1);
    l.request(Request::Slot(2), (&mut g, &mut a), false, 0);
    assert!(matches!(l.phase(), Phase::PuttingDown { duration, .. } if duration == 0.5));
    // 0.5 s is 30 steps: the change falls on the 30th.
    steps(&mut l, &mut g, &mut a, 29, false);
    assert_eq!(l.held_slot(), 1);
    steps(&mut l, &mut g, &mut a, 1, false);
    assert_eq!(l.held_slot(), 2);
    assert!(matches!(l.phase(), Phase::Equipping { duration, .. } if duration == 0.3));
    steps(&mut l, &mut g, &mut a, 18, false);
    assert_eq!(l.phase(), Phase::Ready);
    assert_eq!((l.counts.put_downs, l.counts.changes, l.counts.equips_done), (1, 1, 1));
    // The current weapon again does nothing.
    l.request(Request::Slot(2), (&mut g, &mut a), false, 50);
    assert_eq!(l.phase(), Phase::Ready);
    assert_eq!(l.counts.ignored, 1);
}

#[test]
fn requests_during_a_put_down_change_the_pending_weapon_or_take_it_back() {
    let (mut l, mut g, mut a, _p) = loadout(&[1, 2, 3], 400.0);
    l.request(Request::Slot(2), (&mut g, &mut a), false, 0);
    l.request(Request::Slot(3), (&mut g, &mut a), false, 1);
    assert_eq!(l.pending(), Some(2));
    steps(&mut l, &mut g, &mut a, 30, false);
    assert_eq!(l.held_slot(), 3);
    // Asking for the weapon being put down makes it current again at once, equipping anew.
    steps(&mut l, &mut g, &mut a, 18, false);
    l.request(Request::Slot(1), (&mut g, &mut a), false, 60);
    l.request(Request::Slot(3), (&mut g, &mut a), false, 61);
    assert_eq!(l.held_slot(), 3);
    assert!(matches!(l.phase(), Phase::Equipping { .. }));
    assert_eq!(l.counts.changes, 2);
}

#[test]
fn the_wheel_cycles_filled_slots_from_the_pending_weapon() {
    let (mut l, mut g, mut a, _p) = loadout(&[1, 3, 4], 400.0);
    assert_eq!(l.choose(Request::Next), Ok(1), "slot 1 to the next filled slot, 3");
    assert_eq!(l.weapons[l.choose(Request::Next).expect("next")].slot, 3);
    assert_eq!(l.weapons[l.choose(Request::Prev).expect("prev")].slot, 4);
    l.request(Request::Next, (&mut g, &mut a), false, 0);
    // While slot 3 is pending, next goes on from it.
    assert_eq!(l.weapons[l.choose(Request::Next).expect("next")].slot, 4);
    assert_eq!(l.choose(Request::Slot(2)), Err("no weapon in that slot"));
    assert_eq!(l.choose(Request::Slot(0)), Err("slot 0 does nothing"));
}

#[test]
fn a_switch_stops_a_reload_and_a_held_trigger_waits_for_a_new_press() {
    let (mut l, mut g, mut a, _p) = loadout(&[1, 2], 400.0);
    let ammo = a.as_mut().expect("ammo");
    // Fire once, then R: a reload in progress.
    assert!(ammo.step(true, false, DT, 0));
    ammo.on_shot(0.0, 0);
    ammo.step(false, true, DT, 1);
    assert!(ammo.reloading());
    l.request(Request::Slot(2), (&mut g, &mut a), true, 2);
    assert_eq!(l.counts.reloads_stopped_by_switch, 1);
    // R during the put-down is refused.
    l.reload_while_switching(&mut a, 3);
    assert_eq!(l.counts.reloads_refused, 1);
    // The trigger held through the change and the equip does not reach the new weapon...
    assert!(!steps(&mut l, &mut g, &mut a, 30 + 18, true));
    assert_eq!(l.phase(), Phase::Ready);
    assert!(!l.step((&mut g, &mut a), true, DT, 100));
    // ...until it is let go and pressed again.
    assert!(!l.step((&mut g, &mut a), false, DT, 101));
    assert!(l.step((&mut g, &mut a), true, DT, 102));
    // Slot 1's stopped reload left its magazine as it was: 9 rounds when brought up again.
    l.request(Request::Slot(1), (&mut g, &mut a), false, 103);
    steps(&mut l, &mut g, &mut a, 30, false);
    assert_eq!(a.as_ref().map(Ammo::magazine), Some(9));
}

#[test]
fn r_during_the_equip_reloads_and_ends_it() {
    let (mut l, mut g, mut a, _p) = loadout(&[1, 2], 400.0);
    // Empty part of slot 2's magazine first: switch to it, fire, switch back and forth.
    l.request(Request::Slot(2), (&mut g, &mut a), false, 0);
    steps(&mut l, &mut g, &mut a, 48, false);
    let ammo = a.as_mut().expect("ammo");
    assert!(ammo.step(true, false, DT, 50));
    ammo.on_shot(0.0, 50);
    l.request(Request::Slot(1), (&mut g, &mut a), false, 51);
    steps(&mut l, &mut g, &mut a, 48, false);
    l.request(Request::Slot(2), (&mut g, &mut a), false, 100);
    steps(&mut l, &mut g, &mut a, 31, false);
    assert!(matches!(l.phase(), Phase::Equipping { .. }));
    l.reload_while_switching(&mut a, 140);
    assert_eq!(l.phase(), Phase::Ready);
    assert_eq!(l.counts.equips_ended_by_reload, 1);
    assert!(a.as_ref().is_some_and(Ammo::reloading));
}

#[test]
fn an_empty_magazine_reloads_when_equipped() {
    let p = shared(400.0);
    // Clip 2, so two shots empty it.
    let small = AmmoSpec::new(2, 1, 50, 400, 2.0, 0.5);
    let w = |slot: u8| SlotWeapon::new(slot, "Invented".into(), Some(0.1), Some(0.1), gun(), Some(Ammo::with_pool(small.clone(), Rc::clone(&p), true)));
    let mut l = Loadout::new(vec![w(1), w(2)], vec![Rc::clone(&p)]).expect("weapons");
    let (mut g, mut a) = l.take_held().expect("held");
    let ammo = a.as_mut().expect("ammo");
    for s in 0..2u64 {
        assert!(ammo.step(true, false, DT, s * 100));
        ammo.on_shot(0.0, s * 100);
    }
    assert_eq!(ammo.magazine(), 0);
    l.request(Request::Slot(2), (&mut g, &mut a), false, 300);
    steps(&mut l, &mut g, &mut a, 12, false);
    l.request(Request::Slot(1), (&mut g, &mut a), false, 400);
    steps(&mut l, &mut g, &mut a, 12, false);
    assert_eq!(l.held_slot(), 1);
    let ammo = a.as_ref().expect("ammo");
    assert!(matches!(ammo.state(), WeaponState::WeaponReloading { .. }), "WeaponEquipped's StartReload");
}

#[test]
fn a_zero_time_uses_the_script_floor() {
    assert_eq!(timer(Some(0.0)), MIN_TIMER);
    assert_eq!(timer(None), MIN_TIMER);
    assert_eq!(timer(Some(0.45)), 0.45);
}
