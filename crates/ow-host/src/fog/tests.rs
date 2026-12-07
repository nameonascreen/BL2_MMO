//! Lane V3-FOG: synthetic values only (rule 9).

use super::*;

fn export(class: &str, values: Vec<(&str, FogValue)>) -> FogExport {
    FogExport {
        level: String::from("Test_P"),
        path: String::from("TheWorld.PersistentLevel.Fog_0.Component"),
        class: String::from(class),
        location: Some([0.0, 0.0, 50.0]),
        values: values.into_iter().map(|(n, v)| (String::from(n), v)).collect(),
        error: None,
    }
}

fn height_values(enabled: bool, density: f32) -> Vec<(&'static str, FogValue)> {
    vec![
        ("bEnabled", FogValue::Bool(enabled)),
        ("Height", FogValue::Float(100.0)),
        ("Density", FogValue::Float(density)),
        ("LightBrightness", FogValue::Float(2.0)),
        ("LightColor", FogValue::Color([255, 0, 0, 255])),
        ("ExtinctionDistance", FogValue::Float(0.0)),
        ("StartDistance", FogValue::Float(10.0)),
    ]
}

#[test]
fn the_fogged_length_is_the_part_below_the_plane_past_the_start() {
    // Camera above the plane looking straight down 300 units: 100 units lie below z = 0.
    assert!((fogged_length([0.0, 0.0, 200.0], [0.0, 0.0, -100.0], 0.0, 0.0) - 100.0).abs() < 1e-3);
    // Both ends above: none.
    assert_eq!(fogged_length([0.0, 0.0, 200.0], [500.0, 0.0, 300.0], 0.0, 0.0), 0.0);
    // Both below, level ray, start distance 40 of 100.
    assert!((fogged_length([0.0, 0.0, -10.0], [100.0, 0.0, -10.0], 0.0, 40.0) - 60.0).abs() < 1e-3);
    // Camera below looking up through the plane at 50 of 100.
    assert!((fogged_length([0.0, 0.0, -50.0], [0.0, 0.0, 50.0], 0.0, 0.0) - 50.0).abs() < 1e-3);
    // Start past the end: none.
    assert_eq!(fogged_length([0.0, 0.0, -10.0], [100.0, 0.0, -10.0], 0.0, 200.0), 0.0);
}

#[test]
fn a_height_component_becomes_a_layer_with_brightness_applied() {
    let e = export("Engine.HeightFogComponent", height_values(true, 0.01));
    assert!(e.is_height_component() && !e.is_exponential_component());
    let l = HeightLayer::of(&e).unwrap();
    assert_eq!((l.height, l.density, l.start_distance), (100.0, 0.01, 10.0));
    assert!((l.inscatter[0] - 2.0).abs() < 1e-6 && l.inscatter[1] == 0.0);
    // 100 units below the plane past a 10-unit start: exp(-0.01 * 90).
    let t = l.transmittance([0.0, 0.0, 0.0], [100.0, 0.0, 0.0]);
    assert!((t - (-0.9f32).exp()).abs() < 1e-5);
}

#[test]
fn the_extinction_distance_caps_the_transmittance() {
    let mut e = export("Engine.HeightFogComponent", height_values(true, 1e-6));
    e.values.retain(|(n, _)| n != "ExtinctionDistance");
    e.values.push((String::from("ExtinctionDistance"), FogValue::Float(50.0)));
    let l = HeightLayer::of(&e).unwrap();
    assert_eq!(l.transmittance([0.0, 0.0, 0.0], [100.0, 0.0, 0.0]), 0.0);
    assert!((l.transmittance([0.0, 0.0, 0.0], [35.0, 0.0, 0.0]) - 0.5).abs() < 1e-3);
}

#[test]
fn disabled_or_zero_density_fog_is_skipped_with_its_reason() {
    let fog = SceneFog {
        map: String::from("Test_P"),
        exports: vec![
            export("Engine.HeightFogComponent", height_values(false, 0.01)),
            export("Engine.HeightFogComponent", height_values(true, 0.0)),
            export("Engine.HeightFog", vec![]),
            export("Engine.HeightFogComponent", height_values(true, 0.02)),
        ],
        ..SceneFog::default()
    };
    let (u, skipped) = fog.uniform();
    assert_eq!(u.layers.iter().flatten().count(), 1);
    assert_eq!(u.layers[0].unwrap().density, 0.02);
    assert_eq!(skipped.len(), 2);
    assert!(skipped[0].ends_with("bEnabled is false"));
    assert!(skipped[1].ends_with("Density 0"));
    let census = fog.census();
    assert!(census[0].contains("4 fog exports"));
    assert!(census[0].contains("Engine.HeightFogComponent 3 (2 enabled)"));
}

#[test]
fn at_most_four_layers_are_drawn() {
    let fog = SceneFog {
        exports: (0..6).map(|_| export("Engine.HeightFogComponent", height_values(true, 0.01))).collect(),
        ..SceneFog::default()
    };
    let (u, skipped) = fog.uniform();
    assert_eq!(u.layers.iter().flatten().count(), MAX_LAYERS);
    assert_eq!(skipped.len(), 2);
}

#[test]
fn the_uniform_packs_layers_then_the_exponential_term() {
    let layer = HeightLayer {
        height: 1.0,
        density: 2.0,
        start_distance: 3.0,
        extinction_distance: 4.0,
        inscatter: [5.0, 6.0, 7.0],
    };
    let exp = ExponentialFog {
        height: 11.0,
        density: 12.0,
        falloff: 13.0,
        max_opacity: 14.0,
        start_distance: 15.0,
        terminator_degrees: 16.0,
        toward: [17.0, 18.0, 19.0],
        opposite: [20.0, 21.0, 22.0],
    };
    let u = FogUniform { layers: [Some(layer), None, None, None], exponential: Some(exp) };
    let b = u.bytes();
    assert_eq!(b.len(), FOG_BYTES);
    let f: Vec<f32> = b.chunks(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    assert_eq!(&f[0..2], &[1.0, 1.0]);
    assert_eq!(&f[4..11], &[1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0]);
    assert_eq!(&f[36..48], &[11.0, 12.0, 13.0, 14.0, 17.0, 18.0, 19.0, 15.0, 20.0, 21.0, 22.0, 16.0]);
    assert!(FogUniform::default().bytes().iter().all(|&x| x == 0));
}

#[test]
fn an_exponential_component_takes_its_fog_height_else_its_actor_height() {
    let e = export(
        "Engine.ExponentialHeightFogComponent",
        vec![
            ("FogDensity", FogValue::Float(0.02)),
            ("FogHeightFalloff", FogValue::Float(0.2)),
            ("FogMaxOpacity", FogValue::Float(1.0)),
            ("StartDistance", FogValue::Float(0.0)),
            ("LightTerminatorAngle", FogValue::Float(0.0)),
            ("LightInscatteringColor", FogValue::Linear([1.0, 1.0, 1.0, 1.0])),
            ("LightInscatteringBrightness", FogValue::Float(0.5)),
            ("OppositeLightColor", FogValue::Linear([0.0, 0.0, 1.0, 1.0])),
            ("OppositeLightBrightness", FogValue::Float(2.0)),
        ],
    );
    assert!(e.is_exponential_component() && !e.is_height_component());
    let x = ExponentialFog::of(&e).unwrap();
    assert_eq!(x.height, 50.0);
    assert_eq!(x.toward, [0.5, 0.5, 0.5]);
    assert_eq!(x.opposite, [0.0, 0.0, 2.0]);
    let mut with_height = e.clone();
    with_height.values.push((String::from("FogHeight"), FogValue::Float(70.0)));
    assert_eq!(ExponentialFog::of(&with_height).unwrap().height, 70.0);
}
