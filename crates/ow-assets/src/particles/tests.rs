//! Lane V4-PSYSREAD: the particle reader on synthetic packages (invented values only, rule 9).

use std::path::PathBuf;
use std::sync::Arc;

use ow_package::PackageStore;
use ow_package::package::Package;
use ow_package::testkit::{Export, PackageBuilder, ints};

use super::distribution::{self, CurvePoint, LookupTable, Op, check_layout, check_range, check_table, eval_curve, seeded_random};
use super::*;

fn floats(values: &[f32]) -> Vec<u8> {
    values.iter().flat_map(|x| x.to_le_bytes()).collect()
}

/// A `RawDistributionFloat` tag body: the given header bytes (absent when `None`) and table.
fn raw_float(b: &mut PackageBuilder, header: Option<(u8, u8, u8)>, table: &[f32], time_scale: f32, object: i32) -> Vec<u8> {
    let mut body = Vec::new();
    if object != 0 {
        body.extend(b.object_tag("Distribution", object));
    }
    if let Some((op, elements, chunk)) = header {
        body.extend(b.byte_tag("Op", op));
        body.extend(b.byte_tag("LookupTableNumElements", elements));
        body.extend(b.byte_tag("LookupTableChunkSize", chunk));
    }
    if !table.is_empty() {
        body.extend(b.array_tag("LookupTable", table.len() as i32, &floats(table)));
    }
    if time_scale != 0.0 {
        body.extend(b.float_tag("LookupTableTimeScale", time_scale));
    }
    body.extend(b.none());
    body
}

fn point(b: &mut PackageBuilder, x: f32, y: f32, mode: &str) -> Vec<u8> {
    let mut p = b.float_tag("InVal", x);
    p.extend(b.float_tag("OutVal", y));
    p.extend(b.enum_tag("InterpMode", "EInterpCurveMode", mode));
    p.extend(b.none());
    p
}

/// One system: an emitter "Spark" with one LOD: a required module behind an 8-byte prefix, a spawn module with a
/// constant table, a lifetime module whose header comes from its class default (a pair table), and a colour module
/// whose alpha is a kept constant-curve object with no table. Returns the store and the system's export.
fn synthetic() -> (PackageStore, u32) {
    let mut b = PackageBuilder::new_empty();
    b.names(["None"]);
    let engine = b.add_import("Core", "Package", 0, "Engine");
    let class = |b: &mut PackageBuilder, name: &str| b.add_import("Core", "Class", engine, name);
    let c_system = class(&mut b, "ParticleSystem");
    let c_emitter = class(&mut b, "ParticleSpriteEmitter");
    let c_lod = class(&mut b, "ParticleLODLevel");
    let c_required = class(&mut b, "ParticleModuleRequired");
    let c_spawn = class(&mut b, "ParticleModuleSpawn");
    let c_lifetime = class(&mut b, "ParticleModuleLifetime");
    let c_colour = class(&mut b, "ParticleModuleColorOverLife");
    let c_curve = class(&mut b, "DistributionFloatConstantCurve");

    // 1 system, 2 emitter, 3 LOD, 4 required, 5 spawn, 6 lifetime, 7 its class default, 8 colour, 9 the curve.
    let mut p = ints(&[0]);
    p.extend(b.array_tag("Emitters", 1, &ints(&[2])));
    p.extend(b.float_tag("UpdateTime_FPS", 60.0));
    p.extend(b.none());
    b.add_export(c_system, "Part_Test", p);

    let mut p = ints(&[0]);
    p.extend(b.name_tag("EmitterName", "Spark"));
    p.extend(b.array_tag("LODLevels", 1, &ints(&[3])));
    p.extend(b.none());
    let mut e = Export::new(c_emitter, "ParticleSpriteEmitter_0", p);
    e.outer = 1;
    b.add_export_with(e);

    let mut p = ints(&[0]);
    p.extend(b.object_tag("RequiredModule", 4));
    p.extend(b.object_tag("SpawnModule", 5));
    p.extend(b.array_tag("Modules", 2, &ints(&[6, 8])));
    p.extend(b.bool_tag("bEnabled", true));
    p.extend(b.none());
    let mut e = Export::new(c_lod, "ParticleLODLevel_0", p);
    e.outer = 2;
    b.add_export_with(e);

    // An 8-byte prefix: at 4 the stream would end at once with bytes left over, so 8 is the exact fit.
    let mut p = ints(&[0, 0]);
    p.extend(b.int_tag("SubImages_Horizontal", 4));
    p.extend(b.none());
    let mut e = Export::new(c_required, "ParticleModuleRequired_0", p);
    e.outer = 1;
    b.add_export_with(e);

    let mut p = ints(&[0]);
    let rate = raw_float(&mut b, Some((1, 1, 1)), &[17.0, 17.0, 17.0, 17.0], 0.0, 0);
    p.extend(b.struct_tag("Rate", "RawDistributionFloat", &rate));
    p.extend(b.none());
    let mut e = Export::new(c_spawn, "ParticleModuleSpawn_0", p);
    e.outer = 1;
    b.add_export_with(e);

    let mut p = ints(&[0]);
    let life = raw_float(&mut b, None, &[1.0, 3.0, 1.0, 3.0, 1.0, 3.0], 0.0, 0);
    p.extend(b.struct_tag("Lifetime", "RawDistributionFloat", &life));
    p.extend(b.none());
    let mut e = Export::new(c_lifetime, "ParticleModuleLifetime_0", p);
    e.outer = 1;
    e.archetype = 7;
    b.add_export_with(e);

    let mut p = ints(&[0]);
    let life = raw_float(&mut b, Some((2, 2, 2)), &[0.0; 6], 0.0, 0);
    p.extend(b.struct_tag("Lifetime", "RawDistributionFloat", &life));
    p.extend(b.bool_tag("bSpawnModule", true));
    p.extend(b.none());
    b.add_export(c_lifetime, "Default__ParticleModuleLifetime", p);

    let mut p = ints(&[0]);
    let alpha = raw_float(&mut b, None, &[], 0.0, 9);
    p.extend(b.struct_tag("AlphaOverLife", "RawDistributionFloat", &alpha));
    p.extend(b.none());
    let mut e = Export::new(c_colour, "ParticleModuleColorOverLife_0", p);
    e.outer = 1;
    b.add_export_with(e);

    let mut p = ints(&[0]);
    let mut points = point(&mut b, 0.0, 0.0, "CIM_Linear");
    points.extend(point(&mut b, 1.0, 2.0, "CIM_Linear"));
    let mut curve = b.array_tag("Points", 2, &points);
    curve.extend(b.none());
    p.extend(b.struct_tag("ConstantCurve", "InterpCurveFloat", &curve));
    p.extend(b.none());
    let mut e = Export::new(c_curve, "DistributionFloatConstantCurve_0", p);
    e.outer = 8;
    b.add_export_with(e);

    let package = Package::from_decoded(PathBuf::from("/synthetic/Synth.upk"), "Synth".into(), b.build()).unwrap();
    let mut store = PackageStore::new_empty();
    let id = store.adopt(Arc::new(package)).unwrap();
    (store, id)
}

#[test]
fn a_system_reads_into_the_typed_model() {
    let (mut store, id) = synthetic();
    let mut r = Resolver::new(&mut store);
    let def = read_system(&mut r, id, 1).unwrap();
    assert_eq!(def.issues, Vec::<String>::new());
    assert_eq!(def.fields.f32("UpdateTime_FPS"), Some(60.0));
    assert_eq!(def.emitters.len(), 1);
    let e = &def.emitters[0];
    assert_eq!((e.name.as_str(), e.class.as_str(), e.lods.len()), ("Spark", "ParticleSpriteEmitter", 1));
    let lod = &e.lods[0];
    assert!(lod.enabled);
    assert_eq!(lod.required.as_ref().unwrap().fields.i32("SubImages_Horizontal"), Some(4));
    assert_eq!(lod.modules.len(), 2);
    assert_eq!(def.modules().count(), 4);
    assert_eq!(r.prefixes.get(&8), Some(&1));
    let rate = lod.spawn.as_ref().unwrap().distribution("Rate").unwrap();
    assert_eq!(rate.kind(), "table:one:constant");
    assert_eq!(rate.eval_float(0.7, 0.3), Some(17.0));
}

#[test]
fn the_class_default_supplies_the_header_and_merges_field_by_field() {
    let (mut store, id) = synthetic();
    let mut r = Resolver::new(&mut store);
    let def = read_system(&mut r, id, 1).unwrap();
    let life = &def.emitters[0].lods[0].modules[0];
    assert_eq!(life.fields.bool("bSpawnModule"), Some(true));
    let d = life.distribution("Lifetime").unwrap();
    assert_eq!((d.table.op, d.table.elements, d.table.chunk), (Op::Random, 2, 2));
    assert_eq!(d.table.values, vec![1.0, 3.0, 1.0, 3.0, 1.0, 3.0]);
    assert_eq!(d.eval_float(0.0, 0.0), Some(1.0));
    assert_eq!(d.eval_float(0.0, 0.5), Some(2.0));
    assert_eq!(d.eval_float(0.0, 1.0), Some(3.0));
}

#[test]
fn a_kept_curve_object_is_evaluated_when_there_is_no_table() {
    let (mut store, id) = synthetic();
    let mut r = Resolver::new(&mut store);
    let def = read_system(&mut r, id, 1).unwrap();
    let colour = &def.emitters[0].lods[0].modules[1];
    let d = colour.distribution("AlphaOverLife").unwrap();
    assert_eq!(d.object_class.as_deref(), Some("DistributionFloatConstantCurve"));
    assert_eq!(d.source(), distribution::Source::Object);
    assert_eq!(d.eval_float(0.25, 0.0), Some(0.5));
    assert_eq!(d.eval_float(2.0, 0.0), Some(2.0));
    assert_eq!(colour.distributions().len(), 1);
    assert!(dump(&def).contains("emitter 0 \"Spark\""));
}

#[test]
fn a_wrong_class_is_refused() {
    let (mut store, id) = synthetic();
    let mut r = Resolver::new(&mut store);
    assert!(matches!(read_system(&mut r, id, 2), Err(ParticleError::WrongClass { .. })));
}

#[test]
fn the_census_reads_every_system_of_the_levels() {
    let (mut store, id) = synthetic();
    let mut r = Resolver::new(&mut store);
    let c = census::census_levels(&mut r, "Synth", &[("Synth".into(), id)], Vec::new());
    assert_eq!((c.level_systems, c.systems.len(), c.failures.len()), (1, 1, 0));
    let text = census::report(&c, &r);
    assert!(text.contains("baked table check: 1 kinds, 2 total"), "{text}");
}

fn table(op: u8, elements: u8, chunk: u8, time_scale: f32, values: &[f32]) -> LookupTable {
    LookupTable { type_: 0, op: Op::from_byte(op), elements, chunk, time_scale, start_time: 0.0, values: values.to_vec() }
}

#[test]
fn the_table_oracle_checks_layout_and_range() {
    // A curve of three entries at t = 0, 0.5, 1.
    let curve = table(1, 1, 1, 2.0, &[0.0, 4.0, 0.0, 4.0, 2.0]);
    assert!(check_table(&curve, Width::Float).is_empty());
    // 2 + 3 floats do not split into chunks of 2.
    assert!(!check_layout(&table(2, 2, 2, 0.0, &[0.0, 1.0, 0.0, 1.0, 0.5]), Width::Float).is_empty());
    // A chunk that is not elements x width.
    assert!(!check_layout(&table(1, 1, 2, 0.0, &[0.0, 1.0, 0.0, 1.0, 0.0, 1.0]), Width::Float).is_empty());
    // Three entries with no time scale.
    assert!(!check_layout(&table(1, 1, 1, 0.0, &[0.0, 1.0, 0.0, 1.0, 1.0]), Width::Float).is_empty());
    // A range that does not bound the entries.
    assert!(!check_range(&table(1, 1, 1, 0.0, &[0.0, 1.0, 5.0, 5.0]), Width::Float).is_empty());
    // A pair range wider than the entries is its own failure, and the table is still evaluated.
    let wide = table(3, 2, 2, 0.0, &[-10.0, 10.0, 1.0, 2.0, 1.0, 2.0]);
    assert!(check_range(&wide, Width::Float)[0].starts_with("pair range wider"));
    assert!(check_layout(&wide, Width::Float).is_empty());
}

#[test]
fn a_table_curve_lerps_between_entries_and_clamps() {
    let d = RawDistribution {
        width: Width::Float,
        table: table(1, 1, 1, 2.0, &[0.0, 4.0, 0.0, 4.0, 2.0]),
        object_path: None,
        object_class: None,
        object: None,
        object_error: None,
    };
    assert_eq!(d.eval_float(0.25, 0.0), Some(2.0));
    assert_eq!(d.eval_float(0.5, 0.0), Some(4.0));
    assert_eq!(d.eval_float(0.75, 0.0), Some(3.0));
    assert_eq!(d.eval_float(-1.0, 0.0), Some(0.0));
    assert_eq!(d.eval_float(9.0, 0.0), Some(2.0));
    assert_eq!(d.kind(), "table:one:curve");
}

#[test]
fn vector_pairs_take_one_random_per_axis_and_extreme_picks_an_end() {
    let mut d = RawDistribution {
        width: Width::Vector,
        table: table(2, 2, 6, 0.0, &[0.0, 8.0, 0.0, 0.0, 0.0, 2.0, 4.0, 8.0, 0.0, 0.0, 0.0, 2.0, 4.0, 8.0]),
        object_path: None,
        object_class: None,
        object: None,
        object_error: None,
    };
    assert_eq!(d.eval_vector(0.0, [0.5, 0.0, 1.0]), Some([1.0, 0.0, 8.0]));
    d.table.op = Op::Extreme;
    assert_eq!(d.eval_vector(0.0, [0.4, 0.6, 1.0]), Some([0.0, 4.0, 8.0]));
}

#[test]
fn curve_modes() {
    let p = |x: f32, y: f32, t: f32, mode: &str| CurvePoint {
        in_val: x,
        out_val: vec![y],
        arrive: vec![t],
        leave: vec![t],
        mode: mode.into(),
    };
    assert_eq!(eval_curve(&[p(0.0, 1.0, 0.0, "CIM_Constant"), p(1.0, 3.0, 0.0, "CIM_Linear")], 0.9), Some(vec![1.0]));
    // Hermite with zero tangents: smoothstep, half way at the middle.
    let h = eval_curve(&[p(0.0, 0.0, 0.0, "CIM_CurveAuto"), p(2.0, 4.0, 0.0, "CIM_CurveAuto")], 1.0).unwrap();
    assert!((h[0] - 2.0).abs() < 1e-6);
    // Hermite with tangent 1 on a unit line is the line itself.
    let h = eval_curve(&[p(0.0, 0.0, 1.0, "CIM_CurveUser"), p(1.0, 1.0, 1.0, "CIM_CurveUser")], 0.3).unwrap();
    assert!((h[0] - 0.3).abs() < 1e-6);
    assert_eq!(eval_curve(&[], 0.0), None);
}

#[test]
fn seeded_random_is_deterministic_and_in_range() {
    let a: Vec<f32> = (0..1000).map(|k| seeded_random(7, k)).collect();
    let b: Vec<f32> = (0..1000).map(|k| seeded_random(7, k)).collect();
    assert_eq!(a, b);
    assert!(a.iter().all(|x| (0.0..1.0).contains(x)));
    let mean = a.iter().sum::<f32>() / a.len() as f32;
    assert!((mean - 0.5).abs() < 0.05, "{mean}");
    assert_ne!(seeded_random(7, 0), seeded_random(8, 0));
}
