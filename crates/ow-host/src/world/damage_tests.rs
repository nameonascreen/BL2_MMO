//! Lane R6-DAMAGE: play's side of the hits on world pawns, on invented pawns (AGENTS.md rule 9).

use ow_core::units::Rotator;

use super::*;
use crate::world::PawnActor;

fn pawn(path: &str, class: &str, at: [f32; 3], shape: HitShape) -> PawnActor {
    PawnActor {
        path: path.into(),
        class: class.into(),
        archetype: None,
        location: at,
        rotation: Rotator::new(0, 0, 0),
        vitals: PawnVitals { cylinder: Some((30.0, 50.0)), shape, health: Some((100.0, 100.0)), ..PawnVitals::default() },
        matinee_anim: None, hidden: false,
    }
}

#[test]
fn the_gun_hits_the_nearest_pawn_shape_on_the_line() {
    let pawns = vec![
        pawn("Toy.Far", "Toy.AIPawn", [600.0, 0.0, 0.0], HitShape::Cylinder),
        pawn("Toy.Near", "Toy.AIPawn", [300.0, 0.0, 0.0], HitShape::PhysicsAsset),
        pawn("Toy.Beside", "Toy.AIPawn", [200.0, 200.0, 0.0], HitShape::Cylinder),
    ];
    let hit = gun_hit(7, [0.0; 3], [1.0, 0.0, 0.0], 1000.0, &pawns, Some("Toy.Gun".into())).expect("a hit");
    assert_eq!(hit.path, "Toy.Near");
    assert_eq!(hit.kind, HitKind::Gun);
    assert_eq!(hit.step, 7);
    assert_eq!(hit.weapon.as_deref(), Some("Toy.Gun"));
    assert_eq!(hit.shape, "cylinder stand-in for the physics asset");
    let at = hit.location.expect("a location");
    assert!((at[0] - 270.0).abs() < 1e-6, "{at:?}");
}

#[test]
fn the_level_in_front_the_player_and_pawns_that_block_no_line_are_not_hit() {
    let pawns = vec![
        pawn("Toy.Player", "WillowGame.WillowPlayerPawn", [100.0, 0.0, 0.0], HitShape::Cylinder),
        pawn("Toy.Ghost", "Toy.AIPawn", [200.0, 0.0, 0.0], HitShape::None),
        pawn("Toy.Behind", "Toy.AIPawn", [500.0, 0.0, 0.0], HitShape::Cylinder),
    ];
    // The level was hit at 400 uu: the pawn behind it is out of reach.
    assert!(gun_hit(1, [0.0; 3], [1.0, 0.0, 0.0], 400.0, &pawns, None).is_none());
    let hit = gun_hit(1, [0.0; 3], [1.0, 0.0, 0.0], 1000.0, &pawns, None).expect("a hit");
    assert_eq!(hit.path, "Toy.Behind");
    assert_eq!(hit.shape, "cylinder");
}

#[test]
fn a_pawn_without_a_cylinder_is_not_hit() {
    let mut p = pawn("Toy.NoCylinder", "Toy.AIPawn", [300.0, 0.0, 0.0], HitShape::Cylinder);
    p.vitals.cylinder = None;
    assert!(gun_hit(1, [0.0; 3], [1.0, 0.0, 0.0], 1000.0, &[p], None).is_none());
}

fn outcome(state_before: &str, state_after: &str) -> HitOutcome {
    HitOutcome {
        hit: PawnHit {
            kind: HitKind::Melee,
            step: 3,
            path: "Toy.Pawn".into(),
            damage: Some(20.0),
            damage_type: None,
            source: None,
            weapon: None,
            location: None,
            momentum: [0.0; 3],
            bone: None,
            shape: "melee cone".into(),
        },
        result: Ok(Applied {
            pellets: 1,
            arriving: 20.0,
            applied: 20.0,
            health_before: 30.0,
            health_after: 10.0,
            state_before: state_before.into(),
            state_after: state_after.into(),
            reactions: vec!["StartCringe".into()],
            kept: true,
            damage_type: "none".into(),
            source: "none".into(),
            ..Applied::default()
        }),
    }
}

#[test]
fn the_counts_and_the_line_say_what_the_world_did() {
    let mut c = DamageCounts::default();
    c.count(&outcome("none", "none"));
    c.count(&outcome("none", "Dying"));
    c.count(&HitOutcome { result: Err("refused".into()), ..outcome("none", "none") });
    assert_eq!((c.applied, c.refused, c.deaths), (2, 1, 1));
    let text = outcome("none", "none").text();
    assert!(text.contains("damage (melee) step 3: Toy.Pawn via melee cone"), "{text}");
    assert!(text.contains("health 30.00 -> 10.00"), "{text}");
    assert!(text.contains("reactions: StartCringe"), "{text}");
}

#[test]
fn vitals_read_dead_from_the_dying_state_or_zero_health() {
    let mut v = PawnVitals { health: Some((5.0, 100.0)), ..PawnVitals::default() };
    assert!(!v.dead());
    v.state = Some("Dying".into());
    assert!(v.dead());
    let v = PawnVitals { health: Some((0.0, 100.0)), ..PawnVitals::default() };
    assert!(v.dead());
}

#[test]
fn a_registered_weapon_is_found_by_its_label() {
    let mut spec = ow_items::data::WeaponSpec::default();
    spec.definition = "Toy.WeaponType".into();
    spec.level = 3;
    register_weapon("Toy.WeaponType.R6", &spec);
    assert_eq!(weapon_spec("Toy.WeaponType.R6").map(|s| s.level), Some(3));
    assert!(weapon_spec("Toy.Missing").is_none());
}
