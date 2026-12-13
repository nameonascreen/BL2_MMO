//! Lane R5-MELEE-GRENADE. Invented values only (AGENTS.md rule 9): no game object is named and every number is made up.

use super::*;
use crate::world::PawnActor;

const DT: f64 = 1.0 / 60.0;

fn box_brush(lo: V3, hi: V3) -> crate::movement::Brush {
    let points: Vec<_> = (0..8)
        .map(|i| {
            [
                if i & 1 == 0 { lo[0] } else { hi[0] },
                if i & 2 == 0 { lo[1] } else { hi[1] },
                if i & 4 == 0 { lo[2] } else { hi[2] },
            ]
        })
        .collect();
    crate::movement::Brush::from_hull(&points, &[], 0).unwrap()
}

/// A made-up graph shaped like a timed grenade: spawn starts timer 1 (3 s); a world contact bounces at 0.5 and,
/// through a gate of one, starts timer 2 (1 s); either timer detonates; the explosion explodes.
fn graph() -> Graph {
    Graph {
        events: vec![
            ("OnSpawn".into(), vec![(0, -1, 0.0)]),
            ("OnHitTheWorld".into(), vec![(1, -1, 0.0)]),
            (Graph::timer_event(1), vec![(4, 0, 0.0)]),
            (Graph::timer_event(2), vec![(4, 0, 0.0)]),
            ("OnExplode".into(), vec![(5, 0, 0.0)]),
        ],
        steps: vec![
            (Step::Timer { timer: 1, start: true, delay: 3.0 }, vec![]),
            (Step::Bounce { elasticity: 0.5 }, vec![(2, -1, 0.0)]),
            (Step::Gate { count: 1 }, vec![(3, 0, 0.0)]),
            (Step::Timer { timer: 2, start: true, delay: 1.0 }, vec![]),
            (Step::Detonate, vec![]),
            (Step::Explode, vec![]),
        ],
    }
}

fn spec() -> GrenadeSpec {
    GrenadeSpec {
        mod_definition: "Toy.Mod".into(),
        projectile: "Toy.Projectile".into(),
        level: 3,
        seconds: 1.0,
        release_at: 0.4,
        consume: true,
        arms_move: None,
        speed: 1000.0,
        upward_bonus: 100.0,
        gravity_scaling: 0.5,
        at_rest_speed: 30.0,
        lifespan: 10.0,
        resource: Some("Toy.Resource".into()),
        cost: 1.0,
        graph: graph(),
        explosion: ExplosionSpec {
            radius: 300.0,
            full_damage: true,
            falloff: ow_combat::firing::Falloff::default(),
            damage: Ok(80.0),
            momentum: 1000.0,
            definition: None,
            element: crate::particles::combat::Element::Explosive,
            damage_type: Some("Toy.DamageType".into()),
            damage_source: Some("Toy.DmgSource_Grenade".into()),
        },
        not_applied: Vec::new(),
    }
}

fn pawn(path: &str, at: [f32; 3]) -> PawnActor {
    PawnActor { path: path.into(), class: "Toy.Pawn".into(), archetype: None, location: at, rotation: Rotator::new(0, 0, 0), vitals: Default::default(), matinee_anim: None, hidden: false }
}

#[test]
fn the_grenade_file_reads_its_keys() {
    let g = parse_grenade_file("# a toy\ndefinition Toy.Mod\nlevel 7\npart Payload Toy.Part\n").unwrap();
    assert_eq!((g.definition.as_str(), g.level, g.parts.len()), ("Toy.Mod", Some(7), 1));
    assert!(parse_grenade_file("level 7\n").is_err());
    assert!(parse_grenade_file("definition A\nlevel 99\n").is_err());
    assert!(parse_grenade_file("definition A\ncolour red\n").is_err());
}

#[test]
fn the_gate_passes_the_first_contact_only() {
    let g = graph();
    let mut st = GraphState::default();
    let first = st.run(&g, "OnHitTheWorld");
    assert_eq!(first.bounce, Some(0.5));
    assert_eq!(first.timers, vec![(2, Some(1.0))]);
    let second = st.run(&g, "OnHitTheWorld");
    assert_eq!(second.bounce, Some(0.5));
    assert!(second.timers.is_empty());
    assert!(st.run(&g, &Graph::timer_event(2)).detonate);
    assert!(st.run(&g, "OnExplode").explode);
}

#[test]
fn a_grenade_falls_bounces_and_explodes_on_its_contact_timer() {
    let world = CollisionWorld::new(vec![box_brush([-5000.0, -5000.0, -100.0], [5000.0, 5000.0, 0.0])]);
    let mut g = Grenades::new(spec());
    // Thrown level from 200 uu up, looking ahead (yaw 0).
    g.release([0.0, 0.0, 200.0], Rotator::new(0, 0, 0), 1);
    let pawns = [pawn("Toy.Near", [0.0, 0.0, 0.0]), pawn("Toy.Far", [99_000.0, 0.0, 0.0])];
    let mut events = g.take_events();
    for s in 2..400 {
        g.step(&world, &pawns, [-90_000.0, 0.0, 0.0], DT, s);
        events.extend(g.take_events());
        if g.live.is_empty() {
            break;
        }
    }
    let bounce = events.iter().position(|(_, e)| matches!(e, GrenadeEvent::Bounced { .. })).expect("a bounce");
    let explode = events.iter().position(|(_, e)| matches!(e, GrenadeEvent::Exploded { .. })).expect("an explosion");
    assert!(bounce < explode);
    // The explosion comes 1 s (60 steps) after the first contact, not at the 3 s spawn timer.
    let (contact_step, explode_step) = (events[bounce].0, events[explode].0);
    assert!((59..=61).contains(&(explode_step - contact_step)), "{contact_step} -> {explode_step}");
    if let GrenadeEvent::Exploded { at, victims, .. } = &events[explode].1 {
        let near: Vec<_> = victims.iter().filter(|v| v.distance <= 300.0).collect();
        assert!(at[2] >= -1.0);
        // The near pawn is inside the radius only if the grenade stopped within 300 uu of it.
        for v in near {
            assert_eq!(v.damage, Ok(80.0), "full damage inside the radius");
        }
        assert!(victims.iter().all(|v| v.path != "Toy.Far"));
    }
    assert_eq!(g.exploded, 1);
}

#[test]
fn falloff_scales_damage_and_momentum_away_from_the_centre() {
    let mut e = spec().explosion;
    e.full_damage = false;
    let pawns = [pawn("Toy.A", [0.0, 0.0, 0.0]), pawn("Toy.B", [270.0, 0.0, 0.0])];
    let (v, inside) = explosion_victims(&e, [0.0; 3], &pawns, [100.0, 0.0, 0.0]);
    assert!(inside);
    assert_eq!(v[0].damage, Ok(80.0));
    let b = v[1].damage.clone().unwrap();
    assert!(b < 80.0 && b > 0.0);
    assert!(v[1].momentum[0] > 0.0);
}

#[test]
fn a_contact_with_no_bounce_stops_the_grenade() {
    let mut s = spec();
    s.graph.events.retain(|(n, _)| n != "OnHitTheWorld");
    let world = CollisionWorld::new(vec![box_brush([-5000.0, -5000.0, -100.0], [5000.0, 5000.0, 0.0])]);
    let mut g = Grenades::new(s);
    g.release([0.0, 0.0, 50.0], Rotator::new(-8192, 0, 0), 1);
    let mut stopped = false;
    for st in 2..200 {
        g.step(&world, &[], [0.0; 3], DT, st);
        stopped |= g.take_events().iter().any(|(_, e)| matches!(e, GrenadeEvent::Stopped { .. }));
    }
    assert!(stopped);
}

#[test]
fn the_trailing_number_of_an_enum_name() {
    assert_eq!(trailing_number("BTIMER_2"), Some(2));
    assert_eq!(trailing_number("BTIMER_MAX"), None);
}
