//! Lane V4-PSYSTYPES: mesh, beam and trail emitters on synthetic templates (invented values, rule 9).

use std::sync::Arc;

use ow_assets::particles::distribution::{LookupTable, Op, RawDistribution, Width};
use ow_assets::particles::{EmitterDef, Fields, LodDef, ModuleDef, ObjRef, ParticleSystemDef, Value};
use ow_assets::placement::{Affine, Placement as Pose};
use ow_core::units::Rotator;

use super::super::render::{FrameDraw, Look, LookSet, Mode};
use super::super::sim::{CompileCensus, EmitterProgram, ParticleWorld, Skip};
use super::*;

fn table(width: Width, body: &[f32]) -> Value {
    let lo = body.iter().copied().fold(f32::INFINITY, f32::min);
    let hi = body.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let mut values = vec![lo, hi];
    values.extend_from_slice(body);
    let chunk = if width == Width::Float { 1 } else { 3 };
    Value::Distribution(Box::new(RawDistribution {
        width,
        table: LookupTable { type_: 0, op: Op::None, elements: 1, chunk, time_scale: 0.0, start_time: 0.0, values },
        object_path: None,
        object_class: None,
        object: None,
        object_error: None,
    }))
}

fn constant(v: f32) -> Value {
    table(Width::Float, &[v, v])
}

fn vconst(v: [f32; 3]) -> Value {
    table(Width::Vector, &[v[0], v[1], v[2], v[0], v[1], v[2]])
}

fn obj(path: &str) -> Value {
    Value::Object(Some(ObjRef { package: 0, index: -1, path: path.into() }))
}

fn module(class: &str, fields: Vec<(&str, Value)>) -> ModuleDef {
    ModuleDef {
        path: format!("Test.{class}_0"),
        class: format!("ParticleModule{class}"),
        fields: Fields(fields.into_iter().map(|(n, v)| (n.to_string(), v)).collect()),
        error: None,
    }
}

fn emitter(name: &str, type_data: Option<ModuleDef>, rate: f32, modules: Vec<ModuleDef>) -> EmitterDef {
    EmitterDef {
        path: format!("Test.{name}"),
        class: "ParticleSpriteEmitter".into(),
        name: name.into(),
        cooked_out: false,
        fields: Fields(vec![("ConvertedModules".into(), Value::Bool(true))]),
        lods: vec![LodDef {
            path: "Test.ParticleLODLevel_0".into(),
            level: 0,
            enabled: true,
            required: Some(module("Required", vec![("Material", obj("Test.Mat_Fx")), ("EmitterDuration", Value::Float(1.0))])),
            spawn: Some(module("Spawn", vec![("Rate", constant(rate))])),
            type_data,
            modules,
        }],
    }
}

fn system(emitters: Vec<EmitterDef>) -> ParticleSystemDef {
    ParticleSystemDef { path: "Test.Part_Fx".into(), package: 0, class: "ParticleSystem".into(), fields: Fields::default(), emitters, issues: Vec::new() }
}

fn at(location: [f32; 3]) -> Affine {
    Pose::new(location, Rotator::default(), 1.0, [1.0; 3]).affine().unwrap()
}

fn base_modules() -> Vec<ModuleDef> {
    vec![
        module("Lifetime", vec![("Lifetime", constant(2.0))]),
        module("Size", vec![("StartSize", vconst([2.0, 3.0, 4.0]))]),
    ]
}

fn looks_for(keys: &[&str]) -> LookSet {
    let mut looks = LookSet::default();
    for k in keys {
        let mut l = Look::refused("");
        l.mode = Mode::Tested;
        l.outcome = Ok("test");
        looks.looks.insert(typed_key(k), l);
    }
    looks
}

#[test]
fn mesh_type_data_compiles_with_its_rotation_modules_and_anim_trails_are_skipped() {
    let td = module("TypeDataMesh", vec![("Mesh", obj("Test.SM_Rock")), ("CastShadows", Value::Bool(true))]);
    let mut mods = base_modules();
    mods.push(module("MeshRotation", vec![("StartRotation", vconst([0.0, 0.0, 0.25]))]));
    mods.push(module("MeshMaterial", vec![("MeshMaterials", Value::Array(vec![obj("Test.Mat_Rock")]))]));
    let mut c = CompileCensus::default();
    let p = EmitterProgram::compile(&emitter("Rocks", Some(td), 5.0, mods), &mut c).unwrap();
    let Kind::Mesh(m) = &p.types.kind else { panic!("{:?}", p.types) };
    assert_eq!(m.mesh, "Test.SM_Rock");
    assert!(m.cast_shadows && m.has_rotation);
    assert_eq!(m.materials, vec!["Test.Mat_Rock".to_string()]);
    assert_eq!(c.implemented.get("TypeDataMesh"), Some(&1));
    assert_eq!(c.implemented.get("MeshRotation"), Some(&1));
    let anim = emitter("Swipe", Some(module("TypeDataAnimTrail", vec![])), 5.0, base_modules());
    assert!(matches!(EmitterProgram::compile(&anim, &mut c), Err(Skip::TypeData(w)) if w.starts_with("TypeDataAnimTrail")));
    // PhysX sprites run as sprites, counted.
    let physx = EmitterProgram::compile(&emitter("Fluid", Some(module("TypeDataPhysX", vec![])), 5.0, base_modules()), &mut c).unwrap();
    assert!(!physx.types.typed() && physx.types.physx);
}

#[test]
fn mesh_particles_draw_the_mesh_scaled_rotated_and_placed() {
    let td = module("TypeDataMesh", vec![("Mesh", obj("Test.SM_Tri"))]);
    let mut mods = base_modules();
    // A quarter turn of yaw: the mesh's X goes to world Y.
    mods.push(module("MeshRotation", vec![("StartRotation", vconst([0.0, 0.0, 0.25]))]));
    let def = system(vec![emitter("Tri", Some(td), 10.0, mods)]);
    let mut w = ParticleWorld::new(3);
    w.spawn(&def, at([100.0, 0.0, 0.0]), "test");
    w.warm_up(0.5, 0.1);
    let mut looks = looks_for(&["Test.Mat_Tri"]);
    looks.meshes.insert(
        "Test.SM_Tri".into(),
        Arc::new(ParticleMesh {
            positions: vec![[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            uvs: vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
            sections: vec![("Test.Mat_Tri".into(), vec![0, 1, 2])],
        }),
    );
    let s = &w.systems[0];
    let e = &s.emitters[0];
    let n = e.particles.len();
    assert!(n > 0);
    let mut d = FrameDraw::default();
    assert!(build_emitter(e, s, &looks, [0.0, -500.0, 0.0], &mut d));
    assert_eq!(d.types.mesh_instances, n);
    assert_eq!(d.types.mesh_triangles, n);
    assert_eq!(d.vertices.len(), n * 4);
    assert_eq!(d.ranges.len(), 1);
    assert_eq!(d.ranges[0].material, typed_key("Test.Mat_Tri"));
    // The first corner: local X (size 2) turned to world Y, at the particle.
    let q = &e.particles[0];
    let v = d.vertices[0].position;
    assert!((v[0] - q.location[0]).abs() < 1e-3 && (v[1] - (q.location[1] + 2.0)).abs() < 1e-3, "{v:?} {q:?}");
    // The degenerate fourth corner repeats the third.
    assert_eq!(d.vertices[2].position, d.vertices[3].position);
}

#[test]
fn a_distance_beam_runs_along_the_component_x_with_its_tiles_and_sheets() {
    let td = module(
        "TypeDataBeam2",
        vec![("BeamMethod", Value::Enum("PEB2M_Distance".into())), ("Distance", constant(300.0)), ("TextureTile", Value::Int(3)), ("Sheets", Value::Int(2))],
    );
    let def = system(vec![emitter("Beam", Some(td), 2.0, base_modules())]);
    let mut w = ParticleWorld::new(5);
    w.spawn(&def, at([0.0, 0.0, 50.0]), "test");
    w.warm_up(1.0, 0.1);
    let s = &w.systems[0];
    let e = &s.emitters[0];
    let n = e.particles.len();
    assert!(n > 0);
    let looks = looks_for(&["Test.Mat_Fx"]);
    let mut d = FrameDraw::default();
    build_emitter(e, s, &looks, [150.0, -400.0, 50.0], &mut d);
    assert_eq!(d.types.beams, n);
    // Two points, two sheets: two quads a beam.
    assert_eq!(d.types.beam_segments, 2 * n);
    let xs: Vec<f32> = d.vertices.iter().map(|v| v.position[0]).collect();
    assert!(xs.iter().all(|x| (*x - 0.0).abs() < 1e-3 || (*x - 300.0).abs() < 1e-3), "{xs:?}");
    assert!(d.vertices.iter().any(|v| (v.uv[0] - 3.0).abs() < 1e-4));
}

/// Lane V2-VIEWMODEL: a source and target set from outside move a distance beam onto them, and the setter touches only
/// beam emitters.
#[test]
fn set_beam_ends_draws_the_beam_between_the_points_given() {
    let td = module("TypeDataBeam2", vec![("BeamMethod", Value::Enum("PEB2M_Distance".into())), ("Distance", constant(300.0))]);
    let sprite = emitter("Glow", None, 2.0, base_modules());
    let def = system(vec![emitter("Beam", Some(td), 2.0, base_modules()), sprite]);
    let mut w = ParticleWorld::new(5);
    w.spawn(&def, at([0.0, 0.0, 50.0]), "test");
    w.warm_up(1.0, 0.1);
    let ends = BeamEnds { source: Some([10.0, 20.0, 30.0]), target: Some([10.0, 520.0, 30.0]) };
    assert_eq!(set_beam_ends(&mut w.systems[0], ends), 1, "one beam emitter, the sprite left alone");
    assert_eq!(w.systems[0].emitters[1].typed.beam_ends, BeamEnds::default());
    let s = &w.systems[0];
    let e = &s.emitters[0];
    assert!(!e.particles.is_empty());
    let looks = looks_for(&["Test.Mat_Fx"]);
    let mut d = FrameDraw::default();
    build_emitter(e, s, &looks, [150.0, -400.0, 50.0], &mut d);
    assert!(d.types.beams > 0);
    // Every corner lies on the segment between the two points, give or take half the beam's width across it.
    for v in &d.vertices {
        let p = v.position;
        assert!(p[1] >= 20.0 - 1e-3 && p[1] <= 520.0 + 1e-3, "{p:?}");
        assert!((p[0] - 10.0).abs() < 50.0 && (p[2] - 30.0).abs() < 50.0, "{p:?}");
    }
}

#[test]
fn noise_points_stay_within_their_range_and_are_locked_in_time() {
    let td = module("TypeDataBeam2", vec![("Distance", constant(400.0))]);
    let mut mods = base_modules();
    mods.push(module(
        "BeamNoise",
        vec![
            ("bLowFreq_Enabled", Value::Bool(true)),
            ("Frequency", Value::Int(3)),
            ("NoiseRange", table(Width::Vector, &[-10.0, -10.0, -10.0, 10.0, 10.0, 10.0])),
            ("NoiseLockTime", Value::Float(-1.0)),
        ],
    ));
    let mut c = CompileCensus::default();
    let p = EmitterProgram::compile(&emitter("Bolt", Some(td), 1.0, mods), &mut c).unwrap();
    let Kind::Beam(b) = &p.types.kind else { panic!() };
    let mut q = Particle::default();
    q.typed.seed = 77;
    let place = Placement { affine: at([0.0; 3]) };
    let mut counts = TypeCounts::default();
    let a = beam_points(b, &q, &place, &BeamEnds::default(), &mut counts);
    q.age = 5.0;
    let later = beam_points(b, &q, &place, &BeamEnds::default(), &mut counts);
    assert_eq!(a.len(), 5);
    assert_eq!(a, later, "a negative lock time keeps the noise");
    for (i, pt) in a.iter().enumerate() {
        let x = 400.0 * i as f32 / 4.0;
        assert!((pt[0] - x).abs() <= 10.0 + 1e-3 && pt[1].abs() <= 10.0 + 1e-3, "{pt:?}");
    }
}

#[test]
fn a_trail_fed_by_another_emitters_particles_follows_each_of_them() {
    let source = {
        let mut mods = base_modules();
        mods.push(module("Velocity", vec![("StartVelocity", vconst([0.0, 0.0, 100.0]))]));
        emitter("Sparks", None, 2.0, mods)
    };
    let td = module("TypeDataTrail2", vec![("MaxTrailCount", Value::Int(10)), ("MaxParticleInTrailCount", Value::Int(4))]);
    let mut mods = base_modules();
    mods.push(module("TrailSource", vec![("SourceMethod", Value::Enum("PET2SRCM_Particle".into())), ("SourceName", Value::Name("Sparks".into()))]));
    let trail = emitter("Trails", Some(td), 50.0, mods);
    let def = system(vec![source, trail]);
    let mut w = ParticleWorld::new(9);
    w.spawn(&def, at([0.0; 3]), "test");
    w.warm_up(1.5, 0.1);
    let s = &w.systems[0];
    let sparks = s.emitters[0].particles.len();
    let trail = &s.emitters[1];
    assert!(sparks > 0);
    let trails: std::collections::BTreeSet<u32> = trail.particles.iter().map(|q| q.typed.trail).collect();
    assert!(!trails.contains(&0), "no point of the trail emitter's own rate");
    for t in &trails {
        assert!(trail.particles.iter().filter(|q| q.typed.trail == *t).count() <= 4);
    }
    // Every point sits on its source's straight path up the Z axis.
    assert!(trail.particles.iter().all(|q| q.location[0] == 0.0 && q.location[1] == 0.0));
    let looks = looks_for(&["Test.Mat_Fx"]);
    let mut d = FrameDraw::default();
    build_emitter(trail, s, &looks, [300.0, 0.0, 0.0], &mut d);
    assert!(d.types.trails > 0 && d.types.trail_segments > 0, "{:?}", d.types);
}

#[test]
fn euler_axes_turn_as_documented() {
    let a = euler_axes([0.0, 0.0, std::f32::consts::FRAC_PI_2]);
    assert!((a[0][1] - 1.0).abs() < 1e-5);
    let b = euler_axes([0.0, std::f32::consts::FRAC_PI_2, 0.0]);
    assert!((b[0][2] - 1.0).abs() < 1e-5, "{b:?}");
    let c = euler_axes([std::f32::consts::FRAC_PI_2, 0.0, 0.0]);
    assert!((c[1][2] - 1.0).abs() < 1e-5, "{c:?}");
}
