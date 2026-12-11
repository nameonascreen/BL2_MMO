//! Lane R12-POPULATION: the driver's pure rules, on invented values.

use super::kind_of;
use super::world::{DenGate, den_gate, host_unit, weighted};

fn gate() -> DenGate {
    DenGate {
        enabled: true,
        den: [100.0, 200.0, 50.0],
        spawn_radius: 1000.0,
        den_height: 300.0,
        now: 5.0,
        next_spawn_time: 0.0,
        active: 0,
        max_active: 2,
        total: 0,
        max_total: 3,
    }
}

#[test]
fn a_den_spawns_with_a_player_in_range_and_room_left() {
    assert_eq!(den_gate(&gate(), Some([600.0, 200.0, 100.0])), Ok(()));
}

#[test]
fn the_den_gate_refuses_by_each_rule() {
    let near = Some([600.0, 200.0, 100.0]);
    assert_eq!(den_gate(&DenGate { enabled: false, ..gate() }, near), Err("den disabled"));
    assert_eq!(den_gate(&gate(), None), Err("no player pawn"));
    // Horizontal range by the squared distance, vertical by the den height.
    assert_eq!(den_gate(&gate(), Some([1101.0, 200.0, 50.0])), Err("no player within the den's range"));
    assert_eq!(den_gate(&gate(), Some([100.0, 200.0, 351.0])), Err("no player within the den's range"));
    assert_eq!(den_gate(&DenGate { next_spawn_time: 5.0, ..gate() }, near), Err("before NextSpawnTime"));
    assert_eq!(den_gate(&DenGate { active: 2, ..gate() }, near), Err("MaxActiveActors alive"));
    assert_eq!(den_gate(&DenGate { total: 3, ..gate() }, near), Err("MaxTotalActors reached"));
    // MaxTotalActors 0 is unlimited.
    assert_eq!(den_gate(&DenGate { total: 30, max_total: 0, ..gate() }, near), Ok(()));
}

#[test]
fn the_weighted_draw_follows_the_cumulative_weights_and_skips_zeros() {
    let w = [1.0, 0.0, 3.0];
    assert_eq!(weighted(&w, 0.0), Some(0));
    assert_eq!(weighted(&w, 0.24), Some(0));
    assert_eq!(weighted(&w, 0.26), Some(2));
    assert_eq!(weighted(&w, 0.999), Some(2));
    assert_eq!(weighted(&[0.0, -1.0], 0.5), None);
}

#[test]
fn the_host_stream_stays_in_the_unit_interval() {
    for s in 0..1000u64 {
        let u = host_unit(s);
        assert!((0.0..1.0).contains(&u));
    }
    assert_eq!(host_unit(7), host_unit(7));
}

#[test]
fn kinds_follow_the_factory_and_target() {
    assert_eq!(kind_of("WillowGame.PopulationFactoryVendingMachine", "X.Y"), "vending machine");
    assert_eq!(kind_of("WillowGame.PopulationFactoryBalancedAIPawn", "X.Pawn_Z"), "pawn");
    assert_eq!(kind_of("WillowGame.PopulationFactoryInteractiveObject", "A.InteractiveObj_Thing_Ammo"), "ammo box");
    assert_eq!(kind_of("WillowGame.PopulationFactoryInteractiveObject", "A.InteractiveObj_TreasureChest"), "loot container");
    assert_eq!(kind_of("WillowGame.PopulationFactoryInteractiveObject", "A.Something"), "other interactive");
}
