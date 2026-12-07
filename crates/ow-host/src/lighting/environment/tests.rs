//! Lane V3-LIGHTENV: synthetic tests (invented values only).

use super::*;
use crate::lighting::dynamic::{LIGHT_COLLECTION, Treatment};
use crate::movement::collide::Brush;

fn record(index: i32, position: [f32; 3], static_light: bool) -> LightRecord {
    LightRecord {
        level: "L".into(),
        index,
        path: format!("TheWorld.PersistentLevel.C.Light_{index}"),
        class: "Engine.PointLightComponent".into(),
        owner_class: if static_light { LIGHT_COLLECTION.into() } else { "Engine.PointLightMovable".into() },
        brightness: 1.0,
        colour: [1.0, 1.0, 1.0],
        radius: 400.0,
        falloff: 2.0,
        enabled: true,
        use_direct_light_map: true,
        position: Some(position),
        treatment: Some(if static_light { Treatment::Baked } else { Treatment::RunTime }),
        pawn: true,
        ..LightRecord::default()
    }
}

fn lights(records: Vec<LightRecord>) -> DynamicLights {
    let mut l = DynamicLights::default();
    l.records = records;
    l
}

fn bounds() -> Bounds {
    Bounds { centre: [0.0, 0.0, 0.0], radius: 50.0 }
}

fn no_world(_: &GpuLight, _: &[[f32; 3]]) -> Option<(usize, usize)> {
    None
}

#[test]
fn candidates_carry_every_pawn_light_and_gather_keeps_those_that_reach_the_bounds() {
    let mut far = record(2, [5000.0, 0.0, 0.0], true);
    far.radius = 100.0;
    let mut not_pawn = record(3, [10.0, 0.0, 0.0], true);
    not_pawn.pawn = false;
    let l = lights(vec![record(1, [200.0, 0.0, 0.0], true), far, not_pawn]);
    let c = l.pawn_candidates(0.0);
    assert_eq!(c.iter().map(|x| x.0).collect::<Vec<_>>(), vec![0, 1]);
    let s = EnvSettings::default();
    let g = gather(&l, &c, &bounds(), Some(&s));
    assert_eq!(g.len(), 1);
    assert!(g[0].composite);
}

#[test]
fn static_lights_are_composited_and_others_direct_and_dle_refusal_is_direct() {
    let s = EnvSettings::default();
    let mut refused = record(1, [0.0; 3], true);
    refused.allow_dle = Some(false);
    assert!(composited(&record(0, [0.0; 3], true), Some(&s)));
    assert!(!composited(&refused, Some(&s)));
    assert!(!composited(&record(2, [0.0; 3], false), Some(&s)));
    // No light environment: nothing composited.
    assert!(!composited(&record(0, [0.0; 3], true), None));
    let all = EnvSettings { force_composite_all: true, ..EnvSettings::default() };
    assert!(composited(&record(2, [0.0; 3], false), Some(&all)));
}

#[test]
fn the_strongest_composited_lights_are_kept_and_the_rest_go_into_the_sh_term() {
    let records: Vec<LightRecord> =
        (0..5).map(|i| record(i, [100.0 + 40.0 * i as f32, 0.0, 0.0], true)).chain([record(9, [0.0, 80.0, 0.0], false)]).collect();
    let l = lights(records);
    let c = l.pawn_candidates(0.0);
    let s = EnvSettings { ambient_glow: [0.1, 0.2, 0.3], ..EnvSettings::default() };
    let g = gather(&l, &c, &bounds(), Some(&s));
    let r = build(Some(&s), &bounds(), &g, &mut no_world);
    assert_eq!((r.stats.gathered, r.stats.direct, r.stats.composited), (6, 1, 5));
    assert_eq!((r.stats.kept, r.stats.into_sh), (KEPT, 5 - KEPT));
    // Kept first (nearest = strongest), then the direct light.
    assert_eq!(r.list.count, KEPT + 1);
    assert_eq!(r.list.lights[0].position, [100.0, 0.0, 0.0]);
    assert_eq!(r.list.lights[KEPT].position, [0.0, 80.0, 0.0]);
    assert!(r.list.lights.iter().take(r.list.count).all(|l| l.pawn && !l.world));
    // The SH lights are all along +X: brighter facing +X, the glow added unshadowed.
    let front = r.term_at([1.0, 0.0, 0.0]);
    let back = r.term_at([-1.0, 0.0, 0.0]);
    assert!(front[0] > back[0]);
    assert!((back[0] - 0.1).abs() < 1e-6 && (back[2] - 0.3).abs() < 1e-6);
    assert_eq!(r.bytes().len(), ENV_BYTES);
}

#[test]
fn the_sh_projection_of_one_light_matches_the_order_one_lambert_form() {
    let l = lights(vec![record(0, [100.0, 0.0, 0.0], true)]);
    let c = l.pawn_candidates(0.0);
    let s = EnvSettings { synthesize_directional: false, ..EnvSettings::default() };
    let r = build(Some(&s), &bounds(), &gather(&l, &c, &bounds(), Some(&s)), &mut no_world);
    assert_eq!((r.stats.kept, r.stats.into_sh, r.list.count), (0, 1, 0));
    let i = radial_attenuation(100.0, 400.0, 2.0);
    assert!((r.term_at([1.0, 0.0, 0.0])[0] - 0.75 * i).abs() < 1e-5);
    assert!((r.term_at([0.0, 0.0, 1.0])[0] - 0.25 * i).abs() < 1e-5);
    assert_eq!(r.term_at([-1.0, 0.0, 0.0])[0], 0.0);
}

#[test]
fn sh_off_and_no_environment_are_counted_not_drawn() {
    let l = lights(vec![record(0, [100.0, 0.0, 0.0], true), record(1, [120.0, 0.0, 0.0], true)]);
    let c = l.pawn_candidates(0.0);
    let s = EnvSettings { synthesize_directional: false, synthesize_sh: false, ..EnvSettings::default() };
    let r = build(Some(&s), &bounds(), &gather(&l, &c, &bounds(), Some(&s)), &mut no_world);
    assert_eq!((r.stats.sh_off, r.stats.into_sh), (2, 0));
    // No light environment: both drawn direct, no term.
    let r = build(None, &bounds(), &gather(&l, &c, &bounds(), None), &mut no_world);
    assert_eq!((r.stats.direct, r.list.count, r.active), (2, 2, false));
    assert_eq!(r.term_at([1.0, 0.0, 0.0]), [0.0; 3]);
}

#[test]
fn visibility_rays_against_a_wall_block_a_light() {
    // A wall of two triangles across X = 60, between the first light and the bounds at the origin (the light off the
    // wall's diagonal, so no ray runs along the triangles' shared edge).
    let (a, b, c, d) = ([60.0, -500.0, -500.0], [60.0, 500.0, -500.0], [60.0, 500.0, 500.0], [60.0, -500.0, 500.0]);
    let world = CollisionWorld::new(vec![Brush::from_triangle(a, b, c, 0).unwrap(), Brush::from_triangle(a, c, d, 1).unwrap()]);
    let l = lights(vec![record(0, [100.0, 37.0, -91.0], true), record(1, [-100.0, 0.0, 0.0], true)]);
    let cands = l.pawn_candidates(0.0);
    let s = EnvSettings { samples: 7, ..EnvSettings::default() };
    let g = gather(&l, &cands, &bounds(), Some(&s));
    let mut vis = |light: &GpuLight, samples: &[[f32; 3]]| Some(trace_visibility(&world, light, samples));
    let r = build(Some(&s), &bounds(), &g, &mut vis);
    assert_eq!((r.stats.traced, r.stats.blocked), (14, 1));
    // The blocked light still counts as composited but adds nothing: the open one is kept first.
    assert_eq!(r.list.lights[0].position, [-100.0, 0.0, 0.0]);
    assert!(r.list.lights.iter().take(r.list.count).all(|x| x.position != [100.0, 37.0, -91.0]));
}

#[test]
fn visibility_traced_ahead_is_used_without_a_world_while_the_pawn_stays() {
    let (a, b, c, d) = ([60.0, -500.0, -500.0], [60.0, 500.0, -500.0], [60.0, 500.0, 500.0], [60.0, -500.0, 500.0]);
    let world = CollisionWorld::new(vec![Brush::from_triangle(a, b, c, 0).unwrap(), Brush::from_triangle(a, c, d, 1).unwrap()]);
    // Off the wall's diagonal (a ray along a shared triangle edge is not a case this test is about).
    let l = lights(vec![record(0, [100.0, 37.0, -91.0], true)]);
    let cands = l.pawn_candidates(0.0);
    let s = EnvSettings { samples: 3, synthesize_directional: false, ..EnvSettings::default() };
    let mut layer = EnvLayer::default();
    assert_eq!(layer.precompute(0, &l, &cands, Some(&s), bounds(), &world), 3);
    let r = *layer.update(0, &l, &cands, Some(&s), bounds(), 0.0);
    assert_eq!((r.stats.blocked, r.stats.into_sh), (1, 1));
    assert_eq!(r.sh_constant, [0.0; 3]);
    // Moved away from where it was traced: the cache no longer applies, the light counts as visible.
    let moved = Bounds { centre: [0.0, 5.0, 0.0], radius: 50.0 };
    let r = *layer.update(0, &l, &cands, Some(&s), moved, 1.0);
    assert_eq!(r.stats.blocked, 0);
    assert!(r.sh_constant[0] > 0.0);
}

#[test]
fn the_layer_rebuilds_by_its_rule_and_every_frame_in_captures() {
    let l = lights(vec![record(0, [100.0, 0.0, 0.0], true)]);
    let c = l.pawn_candidates(0.0);
    let s = EnvSettings { min_time_between_full_updates: 1.0, ..EnvSettings::default() };
    let mut layer = EnvLayer::default();
    layer.update(0, &l, &c, Some(&s), bounds(), 0.0);
    assert!(!layer.due(0, Some(&s), &bounds(), 0.5));
    assert!(layer.due(0, Some(&s), &bounds(), 1.0));
    let moved = Bounds { centre: [20.0, 0.0, 0.0], radius: 50.0 };
    assert!(layer.due(0, Some(&s), &moved, 0.5));
    let frozen = EnvSettings { dynamic: false, ..s.clone() };
    assert!(!layer.due(0, Some(&frozen), &moved, 9.0));
    layer.every_frame = true;
    assert!(layer.due(0, Some(&s), &bounds(), 0.0));
    layer.reset();
    layer.every_frame = false;
    assert!(layer.due(0, Some(&s), &bounds(), 0.0));
}

#[test]
fn bounds_of_a_placed_box_and_samples() {
    let m = crate::frame::Mat4 {
        cols: [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [10.0, 20.0, 30.0, 1.0]],
    };
    let b = Bounds::of_box([-3.0, -4.0, 0.0], [3.0, 4.0, 0.0], &m).unwrap();
    assert_eq!(b.centre, [10.0, 20.0, 30.0]);
    assert!((b.radius - 5.0).abs() < 1e-6);
    assert_eq!(b.samples(1), vec![[10.0, 20.0, 30.0]]);
    assert_eq!(b.samples(100).len(), MAX_SAMPLES);
    assert_eq!(b.samples(0).len(), 1);
}

