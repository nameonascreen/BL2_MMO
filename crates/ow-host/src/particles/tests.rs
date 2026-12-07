//! Lane V4-PSYSSIM: the simulator and the quad builder on synthetic emitters (invented values, rule 9).

use std::sync::Arc;

use ow_assets::particles::distribution::{LookupTable, Op, RawDistribution, Width};
use ow_assets::particles::{EmitterDef, Fields, LodDef, ModuleDef, ObjRef, ParticleSystemDef, Value};
use ow_assets::placement::{Affine, Placement as Pose};
use ow_core::units::Rotator;

use super::render::{self, LookSet, image_rect};
use super::sim::*;

fn dist(width: Width, op: Op, elements: u8, chunk: u8, time_scale: f32, body: &[f32]) -> Value {
    let lo = body.iter().copied().fold(f32::INFINITY, f32::min);
    let hi = body.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let mut values = vec![lo, hi];
    values.extend_from_slice(body);
    Value::Distribution(Box::new(RawDistribution {
        width,
        table: LookupTable { type_: 0, op, elements, chunk, time_scale, start_time: 0.0, values },
        object_path: None,
        object_class: None,
        object: None,
        object_error: None,
    }))
}

fn constant(v: f32) -> Value {
    dist(Width::Float, Op::None, 1, 1, 0.0, &[v, v])
}

fn vconst(v: [f32; 3]) -> Value {
    dist(Width::Vector, Op::None, 1, 3, 0.0, &[v[0], v[1], v[2], v[0], v[1], v[2]])
}

/// A float curve with evenly spaced entries over 0..1.
fn curve(points: &[f32]) -> Value {
    dist(Width::Float, Op::None, 1, 1, (points.len() - 1) as f32, points)
}

fn module(class: &str, fields: Vec<(&str, Value)>) -> ModuleDef {
    ModuleDef {
        path: format!("Test.{class}_0"),
        class: format!("ParticleModule{class}"),
        fields: Fields(fields.into_iter().map(|(n, v)| (n.to_string(), v)).collect()),
        error: None,
    }
}

fn material() -> Value {
    Value::Object(Some(ObjRef { package: 0, index: -1, path: "Test.Mat_Smoke".into() }))
}

fn emitter(required: Vec<(&str, Value)>, spawn: Vec<(&str, Value)>, modules: Vec<ModuleDef>) -> EmitterDef {
    let mut req = vec![("Material", material())];
    req.extend(required);
    EmitterDef {
        path: "Test.ParticleSpriteEmitter_0".into(),
        class: "ParticleSpriteEmitter".into(),
        name: "Smoke".into(),
        cooked_out: false,
        fields: Fields(vec![("ConvertedModules".into(), Value::Bool(true))]),
        lods: vec![LodDef {
            path: "Test.ParticleLODLevel_0".into(),
            level: 0,
            enabled: true,
            required: Some(module("Required", req)),
            spawn: Some(module("Spawn", spawn)),
            type_data: None,
            modules,
        }],
    }
}

fn system(emitters: Vec<EmitterDef>) -> ParticleSystemDef {
    ParticleSystemDef {
        path: "Test.Part_Smoke".into(),
        package: 0,
        class: "ParticleSystem".into(),
        fields: Fields::default(),
        emitters,
        issues: Vec::new(),
    }
}

fn at(location: [f32; 3]) -> Affine {
    Pose::new(location, Rotator::default(), 1.0, [1.0; 3]).affine().unwrap()
}

fn steady(rate: f32, life: f32) -> EmitterDef {
    emitter(
        vec![("EmitterDuration", Value::Float(1.0)), ("EmitterLoops", Value::Int(0))],
        vec![("Rate", constant(rate)), ("RateScale", constant(1.0))],
        vec![
            module("Lifetime", vec![("Lifetime", constant(life))]),
            module("Size", vec![("StartSize", vconst([10.0, 10.0, 10.0]))]),
            module("Velocity", vec![("StartVelocity", vconst([0.0, 0.0, 100.0]))]),
        ],
    )
}

#[test]
fn a_steady_rate_reaches_rate_times_lifetime() {
    let mut w = ParticleWorld::new(7);
    w.spawn(&system(vec![steady(10.0, 2.0)]), at([0.0; 3]), "test");
    w.warm_up(3.0, 1.0 / 30.0);
    // 10 a second living 2 s: about 20 alive once the first ones die.
    let alive = w.alive();
    assert!((19..=21).contains(&alive), "{alive}");
}

#[test]
fn particles_move_by_their_velocity_from_the_component() {
    let mut w = ParticleWorld::new(1);
    w.spawn(&system(vec![steady(30.0, 5.0)]), at([100.0, 200.0, 300.0]), "test");
    w.warm_up(1.0, 0.1);
    let e = &w.systems[0].emitters[0];
    for q in &e.particles {
        assert_eq!(q.location[0], 100.0);
        assert_eq!(q.location[1], 200.0);
        // Rises 100 uu a second for its age.
        assert!((q.location[2] - (300.0 + 100.0 * q.age)).abs() < 1e-2, "{q:?}");
    }
}

#[test]
fn the_same_seed_gives_the_same_particles_and_reset_restarts() {
    let def = system(vec![emitter(
        vec![("EmitterDuration", Value::Float(1.0))],
        vec![("Rate", constant(20.0))],
        vec![
            module("Lifetime", vec![("Lifetime", dist(Width::Float, Op::Random, 2, 2, 0.0, &[1.0, 3.0, 1.0, 3.0]))]),
            module("Size", vec![("StartSize", vconst([5.0; 3]))]),
            module(
                "LocationPrimitiveSphere",
                vec![("StartRadius", constant(50.0)), ("SurfaceOnly", Value::Bool(true))],
            ),
        ],
    )]);
    let run = || {
        let mut w = ParticleWorld::new(3);
        w.spawn(&def, at([0.0; 3]), "test");
        w.warm_up(2.0, 1.0 / 30.0);
        w.systems[0].emitters[0].particles.clone()
    };
    let a = run();
    assert_eq!(a, run());
    for q in &a {
        let r = (q.location[0].powi(2) + q.location[1].powi(2) + q.location[2].powi(2)).sqrt();
        assert!((r - 50.0).abs() < 1e-3, "on the sphere's surface: {r}");
    }
    let mut w = ParticleWorld::new(3);
    w.spawn(&def, at([0.0; 3]), "test");
    w.warm_up(2.0, 1.0 / 30.0);
    w.reset();
    w.warm_up(2.0, 1.0 / 30.0);
    assert_eq!(w.systems[0].emitters[0].particles, a);
}

#[test]
fn bursts_fire_once_a_loop_and_loops_end() {
    let def = system(vec![emitter(
        vec![("EmitterDuration", Value::Float(0.5)), ("EmitterLoops", Value::Int(2)), ("bKillOnCompleted", Value::Bool(true))],
        vec![(
            "BurstList",
            Value::Array(vec![Value::Struct {
                ty: "ParticleBurst".into(),
                fields: Fields(vec![
                    ("Count".into(), Value::Int(5)),
                    ("CountLow".into(), Value::Int(-1)),
                    ("Time".into(), Value::Float(0.0)),
                ]),
            }]),
        )],
        vec![module("Lifetime", vec![("Lifetime", constant(10.0))])],
    )]);
    let mut w = ParticleWorld::new(1);
    w.spawn(&def, at([0.0; 3]), "test");
    w.warm_up(2.0, 0.05);
    let e = &w.systems[0].emitters[0];
    assert_eq!(e.counts.spawned, 10, "two loops of five");
    assert!(e.completed);
}

#[test]
fn the_required_modules_burst_list_is_superseded_once_converted() {
    let burst = |n: i32| {
        Value::Array(vec![Value::Struct {
            ty: "ParticleBurst".into(),
            fields: Fields(vec![("Count".into(), Value::Int(n)), ("CountLow".into(), Value::Int(-1)), ("Time".into(), Value::Float(0.0))]),
        }])
    };
    let e = emitter(vec![("BurstList", burst(20))], vec![("BurstList", burst(3))], vec![]);
    let mut c = CompileCensus::default();
    let p = EmitterProgram::compile(&e, &mut c).unwrap();
    assert_eq!(p.bursts.len(), 1);
    assert_eq!(p.bursts[0].count, 3);
    assert_eq!(c.required_bursts_superseded, 1);
}

#[test]
fn over_life_modules_follow_relative_time() {
    let def = system(vec![emitter(
        vec![("EmitterDuration", Value::Float(1.0))],
        vec![(
            "BurstList",
            Value::Array(vec![Value::Struct {
                ty: "ParticleBurst".into(),
                fields: Fields(vec![("Count".into(), Value::Int(1)), ("CountLow".into(), Value::Int(-1)), ("Time".into(), Value::Float(0.0))]),
            }]),
        )],
        vec![
            module("Lifetime", vec![("Lifetime", constant(2.0))]),
            module("Size", vec![("StartSize", vconst([10.0; 3]))]),
            module("ColorOverLife", vec![("ColorOverLife", vconst([1.0, 0.5, 0.25])), ("AlphaOverLife", curve(&[0.0, 1.0]))]),
            module("SizeMultiplyLife", vec![("LifeMultiplier", dist(Width::Vector, Op::None, 1, 3, 1.0, &[1.0, 1.0, 1.0, 3.0, 3.0, 3.0]))]),
        ],
    )]);
    let mut w = ParticleWorld::new(1);
    w.spawn(&def, at([0.0; 3]), "test");
    w.warm_up(1.0, 0.1);
    let q = w.systems[0].emitters[0].particles[0];
    // The burst spawns at the end of the first step (spawning follows the update), so after ten 0.1 s steps it has
    // lived 0.9 s of a 2 s life: relative time 0.45, which the last update read.
    assert!((q.relative_time - 0.45).abs() < 1e-4, "{q:?}");
    assert!((q.colour[3] - 0.45).abs() < 1e-3, "{q:?}");
    assert_eq!(&q.colour[..3], &[1.0, 0.5, 0.25]);
    assert!((q.size[0] - 10.0 * 1.9).abs() < 1e-2, "{q:?}");
    assert_eq!(q.base_size[0], 10.0);
}

#[test]
fn unknown_and_type_data_modules_are_counted_not_guessed() {
    let mut e = steady(1.0, 1.0);
    e.lods[0].modules.push(module("Orbit", vec![]));
    let mut c = CompileCensus::default();
    let p = EmitterProgram::compile(&e, &mut c).unwrap();
    assert_eq!(c.skipped.get("Orbit"), Some(&1));
    assert_eq!(c.implemented.get("Lifetime"), Some(&1));
    assert_eq!(p.modules.len(), 3);
    e.lods[0].type_data = Some(module("TypeDataMesh", vec![]));
    assert_eq!(EmitterProgram::compile(&e, &mut c), Err(Skip::TypeData("TypeDataMesh".into())));
}

#[test]
fn delay_holds_spawning_and_local_space_starts_at_the_origin() {
    let def = system(vec![emitter(
        vec![("EmitterDuration", Value::Float(1.0)), ("EmitterDelay", Value::Float(0.5)), ("bUseLocalSpace", Value::Bool(true))],
        vec![("Rate", constant(10.0))],
        vec![module("Lifetime", vec![("Lifetime", constant(5.0))])],
    )]);
    let mut w = ParticleWorld::new(1);
    w.spawn(&def, at([1000.0, 0.0, 0.0]), "test");
    w.warm_up(0.4, 0.1);
    assert_eq!(w.alive(), 0);
    w.warm_up(0.4, 0.1);
    assert!(w.alive() > 0);
    assert!(w.systems[0].emitters[0].particles.iter().all(|q| q.location == [0.0; 3]));
}

#[test]
fn sub_uv_rectangles_run_left_to_right_then_down() {
    assert_eq!(image_rect(0, 2, 2), [0.0, 0.0, 0.5, 0.5]);
    assert_eq!(image_rect(1, 2, 2), [0.5, 0.0, 0.5, 0.5]);
    assert_eq!(image_rect(2, 2, 2), [0.0, 0.5, 0.5, 0.5]);
    assert_eq!(image_rect(9, 2, 2), [0.5, 0.5, 0.5, 0.5], "clamped to the last image");
}

fn look_set() -> LookSet {
    let mut looks = LookSet::default();
    looks.looks.insert(
        "Test.Mat_Smoke".into(),
        render::Look { outcome: Ok("test"), ..render::Look::refused("") },
    );
    looks
}

/// A view-projection whose rows 0 and 1 are world Y (right) and Z (up): a camera looking down +X.
fn looking_down_x() -> crate::frame::Mat4 {
    crate::frame::Mat4 { cols: [[0.0, 0.0, 1.0, 1.0], [1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0]] }
}

#[test]
fn quads_face_the_camera_at_their_size_and_systems_draw_far_first() {
    let mut w = ParticleWorld::new(1);
    let def = system(vec![steady(10.0, 5.0)]);
    w.spawn(&def, at([1000.0, 0.0, 0.0]), "near");
    w.spawn(&def, at([5000.0, 0.0, 0.0]), "far");
    w.warm_up(0.5, 0.1);
    let (vertices, ranges, counts) = render::build(&w, &look_set(), &looking_down_x(), [0.0; 3]);
    assert_eq!(counts.particles_drawn, w.alive());
    assert_eq!(vertices.len(), 4 * w.alive());
    assert_eq!(ranges.len(), 1, "one material, contiguous");
    // The far system's quads come first.
    assert!(vertices[0].position[0] > 4000.0);
    // A 10 uu square in the Y-Z plane: top left (-5, +5), bottom right (+5, -5) around the centre.
    let (tl, br) = (vertices[0].position, vertices[2].position);
    assert!((br[1] - tl[1] - 10.0).abs() < 1e-3 && (tl[2] - br[2] - 10.0).abs() < 1e-3);
    assert_eq!(tl[0], br[0]);
    assert_eq!(vertices[0].uv, [0.0, 0.0]);
    assert_eq!(vertices[2].uv, [1.0, 1.0]);
}

#[test]
fn emitters_with_no_drawable_look_and_far_systems_are_counted() {
    let mut w = ParticleWorld::new(1);
    let def = system(vec![steady(10.0, 5.0)]);
    let i = w.spawn(&def, at([1000.0, 0.0, 0.0]), "test");
    w.warm_up(0.5, 0.1);
    let (v, _, counts) = render::build(&w, &LookSet::default(), &looking_down_x(), [0.0; 3]);
    assert!(v.is_empty());
    assert_eq!(counts.particles_no_look, w.alive());
    w.systems[i].max_draw_distance = 500.0;
    let (v, _, counts) = render::build(&w, &look_set(), &looking_down_x(), [0.0; 3]);
    assert!(v.is_empty());
    assert_eq!(counts.systems_culled, 1);
}

#[test]
fn compiled_templates_are_shared_by_path() {
    let mut w = ParticleWorld::new(1);
    let def = system(vec![steady(1.0, 1.0)]);
    w.spawn(&def, at([0.0; 3]), "a");
    w.spawn(&def, at([0.0; 3]), "b");
    assert_eq!(w.compiled.len(), 1);
    assert!(Arc::ptr_eq(&w.systems[0].emitters[0].program, &w.systems[1].emitters[0].program));
}
