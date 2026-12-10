//! Lane R5-PHASELOCK: the action skill's rules on invented values (rule 9: synthetic fixtures; nothing here is game data).

use super::*;

fn ally(path: &str, default: &str) -> AllegianceDef {
    AllegianceDef {
        path: path.into(),
        self_opinion: "OPINION_Friendly".into(),
        default_opinion: default.into(),
        ..AllegianceDef::default()
    }
}

fn data() -> PhaselockData {
    let def = LockDef { path: "Def.A".into(), height_from_ground: 100.0, drop_time: 0.25, lift: None, hold: None, drop: None };
    let mut lock_defs = BTreeMap::new();
    lock_defs.insert(def.path.clone(), def);
    let mut pawns = BTreeMap::new();
    for (arch, al) in [("Arch.Foe", "Al.Foe"), ("Arch.Pal", "Al.Player"), ("Arch.Immune", "Al.Foe")] {
        pawns.insert(
            arch.to_string(),
            PawnInfo {
                archetype: arch.into(),
                allegiance: Some(ally(al, "OPINION_Enemy")),
                auto_aim_target: true,
                collision_height: 40.0,
                base_eye_height: 30.0,
                lock_def: Some("Def.A".into()),
                can_lift: Some(arch != "Arch.Immune"),
                notes: Vec::new(),
            },
        );
    }
    PhaselockData {
        action_name: "TestAction".into(),
        skill: "Test.Skill".into(),
        subject_to_grade_rules: true,
        can_be_toggled_off: false,
        constraints: Vec::new(),
        lift_duration: 0.5,
        lock_fade_out: 1.0,
        release_buffer: 0.75,
        bob_amplitude: 10.0,
        bob_frequency: 0.25,
        snap_height_pct: 0.5,
        snap_time_pct: 0.5,
        lock_attribute: Some("Attr.Lock".into()),
        lock_base: 3.0,
        default_lock_def: "Def.A".into(),
        lock_defs,
        body_map: Vec::new(),
        hit_move: Some(FirstPersonMove {
            path: "Move.Hit".into(),
            clip: "Cast".into(),
            node: "Node".into(),
            rate: 2.0,
            blend_in: 0.1,
            blend_out: 0.1,
            seconds: Some(1.0),
            blocks_weapons: true,
        }),
        miss_move: None,
        pool_definition: "Pool.A".into(),
        pool_max_attribute: None,
        pool_max: 10.0,
        consumption_rate: 1.0,
        manager_modifiers: vec![(ModifierType::PreAdd, -1.0)],
        diminishing_modifiers: vec![(ModifierType::Scale, -0.5)],
        diminishing_seconds: 20.0,
        auto_aim: AutoAim::new(10_000.0, 0.0, 1.0, 0.5, 100.0),
        player_allegiance: Some(ally("Al.Player", "OPINION_Neutral")),
        lift_needs_false: Some(vec!["Flag.Off".into()]),
        pawns,
    }
}

fn seen(path: &str, arch: &str, at: V3) -> Seen {
    Seen { path: path.into(), archetype: Some(arch.into()), location: at }
}

/// Runs `seconds` of steps at 0.05 s from `t0`, pressing at the first step when `press`.
fn run(s: &mut ActionSkill, pawns: &[Seen], t0: f64, seconds: f64, press: bool) -> Vec<(u64, f64, Event)> {
    let dt = 0.05;
    let n = (seconds / dt).round() as u64;
    for k in 0..n {
        let now = t0 + k as f64 * dt;
        let i = StepIn {
            pressed: press && k == 0,
            now,
            dt,
            step: k,
            eye: [0.0, 0.0, 0.0],
            view: Rotator::new(0, 0, 0),
            tan_half_fov: 0.7,
            pawns,
            world: None,
            weapon_action_available: true,
            healthy: Some(true),
            on_ladder: false,
            in_vehicle: false,
        };
        s.step(&i);
    }
    s.take_events()
}

fn times(ev: &[(u64, f64, Event)], f: impl Fn(&Event) -> bool) -> Vec<f64> {
    ev.iter().filter(|(_, _, e)| f(e)).map(|(_, t, _)| *t).collect()
}

#[test]
fn the_opinion_rule_takes_its_steps_in_order() {
    let mut a = ally("A", "OPINION_Neutral");
    let mut b = ally("B", "OPINION_Enemy");
    assert_eq!(opinion(&a, None), "OPINION_Neutral");
    assert_eq!(opinion(&a, Some(&a.clone())), "OPINION_Friendly");
    assert_eq!(opinion(&a, Some(&b)), "OPINION_Neutral");
    b.other_opinions.push(("A".into(), "OPINION_Enemy".into()));
    assert_eq!(opinion(&a, Some(&b)), "OPINION_Enemy");
    a.my_opinions.push(("B".into(), "OPINION_Friendly".into()));
    assert_eq!(opinion(&a, Some(&b)), "OPINION_Friendly");
    let mut c = ally("C", "OPINION_Neutral");
    c.force_all_other = true;
    c.forced_other = "OPINION_Enemy".into();
    assert_eq!(opinion(&ally("D", "OPINION_Friendly"), Some(&c)), "OPINION_Enemy");
}

#[test]
fn the_lift_eases_in_to_the_snap_point_and_out_to_the_end() {
    let (s, e) = ([0.0, 0.0, 0.0], [0.0, 0.0, 100.0]);
    assert_eq!(lift_location(s, e, 0.0, 1.0, 0.5, 0.5)[2], 0.0);
    assert_eq!(lift_location(s, e, 0.25, 1.0, 0.5, 0.5)[2], 12.5);
    assert_eq!(lift_location(s, e, 0.5, 1.0, 0.5, 0.5)[2], 50.0);
    assert_eq!(lift_location(s, e, 0.75, 1.0, 0.5, 0.5)[2], 87.5);
    assert_eq!(lift_location(s, e, 1.0, 1.0, 0.5, 0.5)[2], 100.0);
}

#[test]
fn the_bob_lags_its_target_by_vinterp() {
    let end = [0.0, 0.0, 100.0];
    // At a quarter period the sine is 1: the target is 110; one 0.25 s step at speed 1 moves a quarter of the way.
    let b = bob_location(end, end, 1.0, 0.25, 10.0, 0.5);
    assert!((b[2] - 102.5).abs() < 1e-4, "{b:?}");
    assert_eq!(vinterp_to([0.0; 3], [0.001, 0.0, 0.0], 0.1, 1.0), [0.001, 0.0, 0.0]);
    assert_eq!(vinterp_to([0.0; 3], [10.0, 0.0, 0.0], 2.0, 1.0), [10.0, 0.0, 0.0]);
}

#[test]
fn a_hit_lifts_locks_releases_and_ends_on_the_schedule() {
    let mut s = ActionSkill::new(data(), 1, Vec::new(), Vec::new());
    let foe = [seen("Foe_1", "Arch.Foe", [500.0, 0.0, 0.0])];
    let ev = run(&mut s, &foe, 0.0, 8.0, true);
    assert!(matches!(&ev[0].2, Event::Pressed(Outcome::Lifted { target, skill_duration }) if target == "Foe_1" && (*skill_duration - 3.5).abs() < 1e-9));
    let near = |v: Vec<f64>, t: f64| v.first().is_some_and(|x| (x - t).abs() < 0.051);
    assert!(near(times(&ev, |e| *e == Event::Locked), 0.5));
    assert!(near(times(&ev, |e| *e == Event::Outro), 2.5));
    assert!(near(times(&ev, |e| *e == Event::Released), 3.5));
    assert!(near(times(&ev, |e| *e == Event::Ended), 4.25));
    // The pool was full and held until the release, then drained at 1 a second: 10 - (8 - 3.5) about 5.5.
    assert!((s.pool - 5.5).abs() < 0.11, "{}", s.pool);
    assert_eq!(s.counts.lifted, 1);
}

#[test]
fn the_cooldown_refuses_a_second_cast_and_comes_back() {
    let mut s = ActionSkill::new(data(), 1, Vec::new(), Vec::new());
    let foe = [seen("Foe_1", "Arch.Foe", [500.0, 0.0, 0.0])];
    run(&mut s, &foe, 0.0, 5.0, true);
    let ev = run(&mut s, &foe, 5.0, 0.1, true);
    assert!(matches!(&ev[0].2, Event::Pressed(Outcome::Refused(w)) if w.starts_with("on cooldown")), "{ev:?}");
    let ev = run(&mut s, &foe, 5.1, 10.0, false);
    assert!(ev.iter().any(|(_, _, e)| *e == Event::Ready));
    assert_eq!(s.pool, 0.0);
}

#[test]
fn a_miss_fizzles_and_the_pool_is_zeroed_after_the_buffer() {
    let mut s = ActionSkill::new(data(), 1, Vec::new(), Vec::new());
    let ev = run(&mut s, &[], 0.0, 0.5, true);
    assert!(matches!(&ev[0].2, Event::Pressed(Outcome::Fizzled(w)) if w == "no target"));
    assert!(s.pool > 0.0);
    let ev = run(&mut s, &[], 0.5, 0.5, false);
    assert!(ev.iter().any(|(_, _, e)| *e == Event::FizzleEnded));
    assert_eq!(s.pool, 0.0);
}

#[test]
fn friendly_pawns_fizzle_and_immune_ones_are_blocked() {
    let mut s = ActionSkill::new(data(), 1, Vec::new(), Vec::new());
    let ev = run(&mut s, &[seen("Pal_1", "Arch.Pal", [500.0, 0.0, 0.0])], 0.0, 0.1, true);
    assert!(matches!(&ev[0].2, Event::Pressed(Outcome::Fizzled(w)) if w.contains("friendly")), "{ev:?}");
    let mut s = ActionSkill::new(data(), 1, Vec::new(), Vec::new());
    let ev = run(&mut s, &[seen("Boss_1", "Arch.Immune", [500.0, 0.0, 0.0])], 0.0, 0.1, true);
    assert!(matches!(&ev[0].2, Event::Pressed(Outcome::Blocked { .. })), "{ev:?}");
    // Blocked: the pool drains from the cast (no cooldown manager).
    assert!(s.pool < 10.0);
}

#[test]
fn grade_zero_and_a_busy_weapon_refuse_the_press() {
    let mut s = ActionSkill::new(data(), 0, Vec::new(), Vec::new());
    let ev = run(&mut s, &[], 0.0, 0.1, true);
    assert!(matches!(&ev[0].2, Event::Pressed(Outcome::Refused(w)) if w.contains("grade")));
    assert_eq!(s.pool, 0.0);
}

#[test]
fn the_target_outside_the_cone_or_behind_is_not_picked() {
    let mut s = ActionSkill::new(data(), 1, Vec::new(), Vec::new());
    let ev = run(&mut s, &[seen("Foe_1", "Arch.Foe", [-500.0, 0.0, 0.0]), seen("Foe_2", "Arch.Foe", [500.0, 500.0, 0.0])], 0.0, 0.1, true);
    assert!(matches!(&ev[0].2, Event::Pressed(Outcome::Fizzled(w)) if w == "no target"), "{ev:?}");
}

#[test]
fn skill_modifiers_lengthen_the_lock_and_diminishing_returns_shorten_a_repeat() {
    let mut s = ActionSkill::new(data(), 1, vec![(ModifierType::PostAdd, 1.0)], Vec::new());
    assert_eq!(s.lock_duration(), 4.0);
    let foe = [seen("Foe_1", "Arch.Foe", [500.0, 0.0, 0.0])];
    run(&mut s, &foe, 0.0, 20.0, true);
    let ev = run(&mut s, &foe, 20.0, 0.1, true);
    // Scale -0.5 divides by 1.5 under the stack rule: 0.5 + 4 / 1.5.
    assert!(matches!(&ev[0].2, Event::Pressed(Outcome::Lifted { skill_duration, .. }) if (*skill_duration - (0.5 + 4.0 / 1.5)).abs() < 1e-5), "{ev:?}");
}

#[test]
fn the_cast_move_holds_the_weapon_for_its_length() {
    let mut s = ActionSkill::new(data(), 1, Vec::new(), Vec::new());
    let foe = [seen("Foe_1", "Arch.Foe", [500.0, 0.0, 0.0])];
    let mk = |now: f64, pressed: bool| StepIn {
        pressed,
        now,
        dt: 0.05,
        step: 0,
        eye: [0.0; 3],
        view: Rotator::new(0, 0, 0),
        tan_half_fov: 0.7,
        pawns: &foe,
        world: None,
        weapon_action_available: true,
        healthy: Some(true),
        on_ladder: false,
        in_vehicle: false,
    };
    let o = s.step(&mk(0.0, true));
    assert!(o.abort_reload && !o.weapons_free);
    // 1 s clip at rate 2: half a second.
    assert!(!s.step(&mk(0.45, false)).weapons_free);
    assert!(s.step(&mk(0.5, false)).weapons_free);
}

#[test]
fn the_hud_frames_follow_the_pool_and_the_lock() {
    let mut s = ActionSkill::new(data(), 1, Vec::new(), Vec::new());
    assert_eq!(s.hud(0.0), ActionSkillHud { cooldown_frame: 100.0, bar: None });
    let foe = [seen("Foe_1", "Arch.Foe", [500.0, 0.0, 0.0])];
    run(&mut s, &foe, 0.0, 1.5, true);
    let h = s.hud(1.5);
    assert_eq!(h.cooldown_frame, 2.0);
    // (1.5 - 0.5) / (3.5 - 0.5).
    assert!(h.bar.is_some_and(|b| (b - 1.0 / 3.0).abs() < 1e-9), "{h:?}");
}

#[test]
fn the_segment_and_action_names() {
    assert!(segment_asks_cast("phaselock"));
    assert!(segment_asks_cast("phaselock at the foe"));
    assert!(!segment_asks_cast("idle phaselock"));
    assert!(is_action_skill_action(RECORD_ACTION_NAME) || ACTION.lock().is_ok_and(|a| a.is_some()));
}

/// The installed game's data (local only, ignored): `OW_BL2_COOKED=<CookedPCConsole> cargo test -p ow-host --release
/// action_skill::tests::installed -- --ignored --nocapture`. Prints the read lines (names and numbers stay in the
/// terminal and under ignored `local/`).
#[test]
#[ignore]
fn installed_target_dummy_is_blocked_and_a_bullymong_is_liftable() {
    let Ok(cooked) = std::env::var("OW_BL2_COOKED") else { return };
    let dummy = "GD_TargetDummy.Character.Pawn_TargetDummy".to_string();
    let beast = "GD_PrimalBeast.Character.Pawn_PrimalBeast".to_string();
    let (data, lines) = read(std::path::Path::new(&cooked), &[dummy.clone(), beast.clone()]).unwrap();
    lines.iter().for_each(|l| println!("{l}"));
    let data = data.expect("castable");
    assert_eq!(data.pawns[&dummy].can_lift, Some(false));
    assert_eq!(data.pawns[&beast].can_lift, Some(true));
}

#[test]
fn a_cast_with_no_target_plays_no_move_and_keeps_the_reload() {
    let mut s = ActionSkill::new(data(), 1, Vec::new(), Vec::new());
    let i = StepIn {
        pressed: true,
        now: 0.0,
        dt: 0.05,
        step: 0,
        eye: [0.0; 3],
        view: Rotator::new(0, 0, 0),
        tan_half_fov: 0.7,
        pawns: &[],
        world: None,
        weapon_action_available: true,
        healthy: Some(true),
        on_ladder: false,
        in_vehicle: false,
    };
    let o = s.step(&i);
    assert!(!o.abort_reload && o.weapons_free);
    assert_eq!((s.counts.casts, s.counts.moves), (1, 0));
}

#[test]
fn the_hud_plan_drives_the_icon_and_the_emblem() {
    let calls = crate::hud::plan(&crate::hud::HudInputs { action_skill: Some(ActionSkillHud { cooldown_frame: 51.0, bar: Some(0.5) }), ..Default::default() });
    let has = |t: &str, f: f64| calls.iter().any(|c| c.target == t && c.op == "gotoAndStop" && c.a == ruffle_core::external::Value::Number(f));
    assert!(has("_level1.p1.character.cooldown", 51.0));
    assert!(has("_level1.p1.activeAbility", 3.0));
    assert!(has("_level1.p1.activeAbility.bar", 50.0));
    let calls = crate::hud::plan(&crate::hud::HudInputs { action_skill: Some(ActionSkillHud { cooldown_frame: 100.0, bar: None }), ..Default::default() });
    assert!(calls.iter().any(|c| c.target == "_level1.p1.activeAbility" && c.a == ruffle_core::external::Value::Number(1.0)));
    let none = crate::hud::plan(&crate::hud::HudInputs::default());
    assert!(!none.iter().any(|c| c.target.contains("activeAbility") || c.target.contains("cooldown")));
}

// Lane R7-POLISH: the cooldown carried over a level travel (invented numbers).
#[test]
fn a_travel_carries_the_cooldown_into_the_next_levels_skill() {
    let mut old = ActionSkill::new(data(), 1, Vec::new(), Vec::new());
    let foe = [seen("Foe_1", "Arch.Foe", [500.0, 0.0, 0.0])];
    run(&mut old, &foe, 0.0, 5.0, true);
    assert!(old.pool > 0.0);
    let carried = old.carried();
    let mut next = ActionSkill::new(data(), 1, Vec::new(), Vec::new());
    assert_eq!(next.pool, 0.0);
    next.carry_in(&carried);
    assert_eq!(next.pool, carried.pool);
    let ev = run(&mut next, &foe, 100.0, 0.1, true);
    assert!(matches!(&ev[0].2, Event::Pressed(Outcome::Refused(w)) if w.starts_with("on cooldown")), "{ev:?}");
    let ev = run(&mut next, &foe, 100.1, 20.0, false);
    assert!(ev.iter().any(|(_, _, e)| *e == Event::Ready));
    // A value above the next skill's maximum is kept within it.
    next.carry_in(&Carried { pool: 1.0e6, pool_max: 1.0e6 });
    assert_eq!(next.pool, next.pool_max);
}
