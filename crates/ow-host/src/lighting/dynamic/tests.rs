//! Lane V3-DYNLIGHTS: synthetic tests (invented values only).

use super::*;
use crate::material::animated::Clock;
use crate::world::matinee::track::{Curve, Key, Mode};

fn identity() -> Mat4 {
    Mat4 { cols: [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]] }
}

fn point(index: i32, position: [f32; 3], treatment: Treatment, pawn: bool) -> LightRecord {
    LightRecord {
        level: "L".into(),
        index,
        path: format!("TheWorld.PersistentLevel.C.Light_{index}"),
        class: "Engine.PointLightComponent".into(),
        owner_class: LIGHT_COLLECTION.into(),
        brightness: 2.0,
        colour: [1.0, 0.5, 0.25],
        radius: 100.0,
        falloff: 2.0,
        enabled: true,
        position: Some(position),
        treatment: Some(treatment),
        pawn,
        ..LightRecord::default()
    }
}

fn line(keys: &[(f32, f32)]) -> Curve {
    Curve {
        keys: keys
            .iter()
            .map(|&(time, v)| Key { time, value: [v, v, v], arrive: [0.0; 3], leave: [0.0; 3], mode: Mode::Linear })
            .collect(),
        broken: false,
    }
}

#[test]
fn radial_attenuation_follows_the_public_formula() {
    assert_eq!(radial_attenuation(0.0, 100.0, 2.0), 1.0);
    assert!((radial_attenuation(50.0, 100.0, 2.0) - 0.5625).abs() < 1e-6); // (1 - 0.25)^2
    assert!((radial_attenuation(50.0, 100.0, 1.0) - 0.75).abs() < 1e-6);
    assert_eq!(radial_attenuation(100.0, 100.0, 2.0), 0.0);
    assert_eq!(radial_attenuation(150.0, 100.0, 2.0), 0.0);
    assert_eq!(radial_attenuation(10.0, 0.0, 2.0), 0.0);
}

#[test]
fn spot_cone_is_full_inside_the_inner_angle_and_zero_past_the_outer() {
    assert_eq!(spot_attenuation(1.0, 10.0, 40.0), 1.0);
    assert_eq!(spot_attenuation(50f32.to_radians().cos(), 10.0, 40.0), 0.0);
    let mid = spot_attenuation(25f32.to_radians().cos(), 10.0, 40.0);
    assert!(mid > 0.0 && mid < 1.0);
    // The inner angle is kept inside the outer.
    let (ci, co) = cone_cosines(60.0, 30.0);
    assert_eq!(ci, co);
}

#[test]
fn the_uniform_layout_is_count_then_four_vec4s_per_light() {
    let mut list = LightList::default();
    list.lights[0] = GpuLight {
        position: [1.0, 2.0, 3.0],
        radius: 4.0,
        colour: [5.0, 6.0, 7.0],
        falloff: 8.0,
        direction: [0.0, 0.0, -1.0],
        cos_inner: 0.9,
        cos_outer: 0.5,
        spot: true,
        world: false,
        pawn: true,
    };
    list.count = 1;
    let b = list.bytes();
    assert_eq!(b.len(), DYNAMIC_BYTES);
    let f = |i: usize| f32::from_le_bytes(b[4 * i..4 * i + 4].try_into().unwrap());
    assert_eq!(f(0), 1.0);
    assert_eq!([f(4), f(5), f(6), f(7)], [1.0, 2.0, 3.0, 4.0]);
    assert_eq!([f(8), f(9), f(10), f(11)], [5.0, 6.0, 7.0, 8.0]);
    assert_eq!([f(16), f(17), f(18), f(19)], [0.5, 1.0, 0.0, 1.0]);
    assert_eq!(f(20), 0.0);
}

#[test]
fn the_cpu_twin_lights_world_and_pawn_fragments_by_their_flags() {
    let mut list = LightList::default();
    list.lights[0] = GpuLight { position: [0.0, 0.0, 50.0], radius: 100.0, colour: [1.0; 3], falloff: 2.0, world: true, ..Default::default() };
    list.lights[1] = GpuLight { position: [0.0, 0.0, 50.0], radius: 100.0, colour: [2.0; 3], falloff: 2.0, pawn: true, ..Default::default() };
    list.count = 2;
    let world = list.diffuse_at([0.0; 3], [0.0, 0.0, 1.0], false);
    let pawn = list.diffuse_at([0.0; 3], [0.0, 0.0, 1.0], true);
    assert!((world[0] - 0.5625).abs() < 1e-5);
    assert!((pawn[0] - 1.125).abs() < 1e-5);
    // Facing away: nothing.
    assert_eq!(list.diffuse_at([0.0; 3], [0.0, 0.0, -1.0], false), [0.0; 3]);
}

#[test]
fn baked_is_the_rule_and_reach_follows_the_classification() {
    let mut r = point(1, [0.0; 3], Treatment::Baked, false);
    r.use_direct_light_map = true;
    assert!(r.rule_static_lighting());
    assert!(r.baked());
    r.guid = Some([1, 2, 3, 4]); // the light maps' answer is reported, not used
    assert!(r.baked());
    r.owner_class = "Engine.PointLightToggleable".into();
    r.owner_static = Some(false);
    assert!(!r.rule_static_lighting());
    r.classification = "LAC_STATIC_AFFECTING".into();
    assert!(r.reaches_world(&[]));
    assert!(r.reaches_pawns());
    r.allow_dle = Some(false);
    assert!(!r.reaches_pawns());
    r.classification = "LAC_USER_SELECTED".into();
    r.channels = vec!["Unnamed_2".into()];
    assert!(!r.reaches_world(&["BSP".into()]));
    assert!(!r.reaches_pawns());
    r.channels = vec!["Dynamic".into(), "BSP".into()];
    assert!(r.reaches_world(&["BSP".into()]));
    assert!(r.reaches_pawns());
}

#[test]
fn guid_scan_finds_each_guid_at_any_offset() {
    let g = [0x0102_0304, -5, 77, i32::MIN];
    let mut bytes = vec![0u8; 40];
    bytes[7..23].copy_from_slice(&guid_bytes(g));
    let mut map = HashMap::new();
    map.insert(guid_bytes(g), vec![3usize]);
    assert_eq!(find_guids(&bytes, &map), vec![(7, 3)]);
    assert!(find_guids(&bytes[..20], &map).is_empty());
}

#[test]
fn the_frame_list_keeps_the_nearest_lights_up_to_the_cap_and_counts_the_rest() {
    let mut d = DynamicLights::default();
    for i in 0..(MAX_LIGHTS as i32 + 5) {
        d.records.push(point(i, [0.0, 0.0, 0.1 * i as f32], Treatment::RunTime, false));
    }
    d.records.push(point(999, [0.0; 3], Treatment::Baked, false)); // neither run time nor pawn: not a candidate
    d.records.push(point(1000, [0.0; 3], Treatment::RunTime, false));
    d.records.last_mut().unwrap().enabled = false; // still a candidate by treatment; classify makes it Disabled
    d.records.last_mut().unwrap().treatment = Some(Treatment::Disabled);
    let (lit, stats) = d.apply(&Lighting::viewer(), 0.0, &identity(), [0.0, 0.0, 0.0]);
    assert_eq!(stats.candidates, MAX_LIGHTS + 5);
    assert_eq!(stats.in_view, MAX_LIGHTS + 5);
    assert_eq!(stats.drawn, MAX_LIGHTS);
    assert_eq!(stats.dropped_by_cap, 5);
    assert_eq!(lit.dynamic.count, MAX_LIGHTS);
    assert_eq!(lit.dynamic.lights[0].position, [0.0; 3]);
    assert!(lit.dynamic.lights[0].world && !lit.dynamic.lights[0].pawn);
    // Deterministic.
    assert_eq!(d.apply(&Lighting::viewer(), 0.0, &identity(), [0.0; 3]).0, lit);
}

#[test]
fn a_light_wholly_outside_a_side_plane_is_not_in_view() {
    let planes = side_planes(&identity());
    assert!(sphere_in_view(&planes, [0.0, 0.0, 0.0], 0.1));
    assert!(sphere_in_view(&planes, [1.5, 0.0, 0.0], 0.6));
    assert!(!sphere_in_view(&planes, [3.0, 0.0, 0.0], 0.5));
}

#[test]
fn tracks_drive_the_sun_and_a_light_and_a_gate_holds_them() {
    let mut d = DynamicLights::default();
    d.records.push(point(0, [0.0; 3], Treatment::Sun, false));
    d.records.push(point(1, [0.0; 3], Treatment::RunTime, true));
    d.sun = Some((0, [1.0, 1.0, 1.0], 3.0));
    let clock = Clock { start: 0.0, rate: 1.0, length: 10.0, looping: true, normalize: false, pause_at: None };
    let driver = |parameter: &str, curve: Curve, gate: Option<animated::Gate>| Driver {
        source: Source::Matinee { level: "L".into(), track: "T".into(), op: "O".into() },
        parameter: parameter.into(),
        vector: false,
        curve,
        clock,
        gate,
    };
    let track = |target: TrackTarget, property: &str, d: Driver| PropertyTrack {
        level: "L".into(),
        path: "T".into(),
        group: "G".into(),
        actor: "A".into(),
        property_name: property.into(),
        property: property.into(),
        target,
        driver: Some(d),
    };
    d.tracks.push(track(TrackTarget::Sun(0), "Brightness", driver("Brightness", line(&[(0.0, 2.0), (10.0, 12.0)]), None)));
    let gate = animated::Gate { master: clock, keys: vec![(0.5, false), (5.0, true)], by: "M".into() };
    d.tracks.push(track(TrackTarget::Light(1), "Radius", driver("Radius", line(&[(0.0, 50.0), (10.0, 50.0)]), Some(gate))));
    let (lit, stats) = d.apply(&Lighting::viewer(), 1.0, &identity(), [0.0; 3]);
    assert!((lit.sun[0] - 3.0).abs() < 1e-5); // brightness 3 at t 1, colour white
    assert_eq!(stats.tracks_applied, 1);
    assert_eq!(stats.tracks_gated_off, 1);
    assert_eq!(lit.dynamic.lights[0].radius, 100.0);
    let (lit, stats) = d.apply(&Lighting::viewer(), 6.0, &identity(), [0.0; 3]);
    assert_eq!(stats.tracks_applied, 2);
    assert_eq!(lit.dynamic.lights[0].radius, 50.0);
    assert!(lit.dynamic.lights[0].pawn && lit.dynamic.lights[0].world);
}

#[test]
fn overrides_set_only_the_fields_their_target_has() {
    let mut o = Overrides::default();
    assert!(o.set("Brightness", [4.0, 0.0, 0.0], false));
    assert!(o.set("LightColor", [2.0, 0.5, -1.0], false));
    assert_eq!(o.colour, Some([1.0, 0.5, 0.0]));
    assert!(!o.set("LowerBrightness", [1.0; 3], false));
    assert!(o.set("LowerBrightness", [1.0; 3], true));
    assert!(!o.set("TimeOfDayDiffuseBrightness", [1.0; 3], false));
}

#[test]
fn kinds_come_from_the_class_leaf() {
    assert_eq!(Kind::of_class("Engine.SpotLightComponent"), Kind::Spot);
    assert_eq!(Kind::of_class("Engine.DominantSpotLightComponent"), Kind::Spot);
    assert_eq!(Kind::of_class("Engine.PointLightComponent"), Kind::Point);
    assert_eq!(Kind::of_class("Engine.DominantDirectionalLightComponent"), Kind::Directional);
    assert_eq!(Kind::of_class("Engine.SkyLightComponent"), Kind::Sky);
}

#[test]
fn census_arguments_need_a_game_and_a_map() {
    let a = |v: &[&str]| v.iter().map(std::ffi::OsString::from).collect::<Vec<_>>();
    assert!(parse_args(&a(&["--game", "g", "--lights-census"])).is_err());
    let ok = parse_args(&a(&["--game", "g", "--lights-census", "Sanctuary_P", "Frost_P"])).unwrap();
    assert_eq!(ok.maps, vec!["Sanctuary_P".to_string(), "Frost_P".to_string()]);
}
