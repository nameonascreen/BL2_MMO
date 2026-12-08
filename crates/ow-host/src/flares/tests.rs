//! Lane V4-FLARES tests: invented values only (AGENTS.md rule 9).

use super::*;
use crate::fog::FogValue;

fn shaft_export(values: Vec<(&str, FogValue)>) -> FlareExport {
    FlareExport {
        level: String::from("Test_Light"),
        path: String::from("TheWorld.PersistentLevel.LightShafts_9.LightShaftComponent_9"),
        class: String::from("Engine.LightShaftComponent"),
        rotation: Some(Rotator::new(-8192, 16384, 0)),
        actor: String::from("TheWorld.PersistentLevel.LightShafts_9"),
        values: values.into_iter().map(|(n, v)| (n.to_string(), v)).collect(),
        error: None,
    }
}

fn full_values() -> Vec<(&'static str, FogValue)> {
    vec![
        ("bEnabled", FogValue::Bool(true)),
        ("bRenderLightShafts", FogValue::Bool(true)),
        ("OcclusionDepthRange", FogValue::Float(5000.0)),
        ("OcclusionMaskDarkness", FogValue::Float(0.5)),
        ("BloomScale", FogValue::Float(1.5)),
        ("BloomThreshold", FogValue::Float(0.25)),
        ("BloomScreenBlendThreshold", FogValue::Float(4.0)),
        ("BloomTint", FogValue::Color([255, 0, 255, 255])),
        ("RadialBlurPercent", FogValue::Float(50.0)),
    ]
}

fn settings() -> ShaftSettings {
    ShaftSettings::of(&shaft_export(full_values())).unwrap()
}

#[test]
fn settings_read_every_shaft_property_and_the_tint_as_linear() {
    let s = settings();
    assert_eq!(s.occlusion_depth_range, 5000.0);
    assert_eq!(s.occlusion_mask_darkness, 0.5);
    assert_eq!(s.bloom_scale, 1.5);
    assert_eq!(s.bloom_threshold, 0.25);
    assert_eq!(s.bloom_screen_blend_threshold, 4.0);
    assert_eq!(s.radial_blur_percent, 50.0);
    assert_eq!(s.bloom_tint, [1.0, 0.0, 1.0]);
}

#[test]
fn a_disabled_or_non_rendering_component_draws_no_shafts() {
    let mut v = full_values();
    v[0].1 = FogValue::Bool(false);
    assert_eq!(ShaftSettings::of(&shaft_export(v)).unwrap_err(), "bEnabled is false");
    let mut v = full_values();
    v[1].1 = FogValue::Bool(false);
    assert_eq!(ShaftSettings::of(&shaft_export(v)).unwrap_err(), "bRenderLightShafts is false");
    let v: Vec<_> = full_values().into_iter().filter(|(n, _)| *n != "BloomScale").collect();
    assert_eq!(ShaftSettings::of(&shaft_export(v)).unwrap_err(), "no float BloomScale");
    let mut e = shaft_export(full_values());
    e.error = Some(String::from("bad"));
    assert!(ShaftSettings::of(&e).unwrap_err().starts_with("not read"));
}

#[test]
fn tracks_set_the_shaft_fields_and_nothing_else() {
    let mut s = settings();
    assert!(s.set("BloomScale", [3.0, 9.0, 9.0]));
    assert!(s.set("BloomTint", [0.1, 0.2, 0.3]));
    assert!(!s.set("Brightness", [7.0; 3]));
    assert_eq!(s.bloom_scale, 3.0);
    assert_eq!(s.bloom_tint, [0.1, 0.2, 0.3]);
    let source = ShaftSource { path: String::new(), toward: [1.0, 0.0, 0.0], settings: settings(), tracks: Vec::new() };
    assert_eq!(source.at(12.0), settings());
}

fn view_proj(rotation: Rotator) -> Mat4 {
    let view = frame::view_matrix([0.0, 0.0, 0.0], rotation).unwrap();
    frame::perspective_reverse_z_infinite(70.0, 16.0 / 9.0, 7.5).unwrap().mul(&view)
}

#[test]
fn the_source_projects_as_a_direction_and_fades_with_the_angle() {
    let vp = view_proj(Rotator::new(0, 0, 0));
    let ahead = screen_source(&vp, [1.0, 0.0, 0.0]).unwrap();
    assert!((ahead.uv[0] - 0.5).abs() < 1e-5 && (ahead.uv[1] - 0.5).abs() < 1e-5);
    assert!((ahead.fade - 1.0).abs() < 1e-5);
    assert!(screen_source(&vp, [-1.0, 0.0, 0.0]).is_none());
    // +Y is the camera's right and +Z its up: right of centre, above it (uv y grows downward).
    let h = std::f32::consts::FRAC_1_SQRT_2;
    let right = screen_source(&vp, [h, h, 0.0]).unwrap();
    assert!(right.uv[0] > 0.5 && (right.uv[1] - 0.5).abs() < 1e-5);
    assert!((right.fade - h).abs() < 1e-5);
    let up = screen_source(&vp, [0.9, 0.0, 0.1]).unwrap();
    assert!(up.uv[1] < 0.5);
}

#[test]
fn the_near_plane_reads_from_the_view_projection() {
    let vp = view_proj(Rotator::new(1000, -5000, 0));
    assert!((near_of(&vp) - 7.5).abs() < 1e-5);
}

#[test]
fn the_bright_pass_keeps_the_part_above_the_threshold_by_luminance() {
    assert_eq!(bright([0.1, 0.1, 0.1], 0.5), [0.0; 3]);
    let b = bright([2.0, 2.0, 2.0], 1.0);
    for c in b {
        assert!((c - 1.0).abs() < 1e-5);
    }
    assert_eq!(bright([0.0; 3], 0.0), [0.0; 3]);
}

#[test]
fn the_composite_darkens_occluded_pixels_and_adds_bloom_near_the_source_only() {
    let s = settings();
    let scene = [0.5, 0.5, 0.5];
    // Beyond the falloff: unchanged.
    assert_eq!(composite(scene, [1.0; 3], 0.0, FALLOFF_RADIUS * 1.5, 1.0, &s), scene);
    // At the source, fully occluded, no bloom: darkened to OcclusionMaskDarkness.
    let d = composite(scene, [0.0; 3], 0.0, 0.0, 1.0, &s);
    assert!((d[0] - 0.25).abs() < 1e-5);
    // Unoccluded with bloom: not darkened, bloom times scale, tint and the screen blend factor added.
    let lit = composite(scene, [1.0; 3], 1.0, 0.0, 1.0, &s);
    let screen = 1.0 - 0.5 / 4.0;
    assert!((lit[0] - (0.5 + 1.5 * screen)).abs() < 1e-4);
    assert!((lit[1] - 0.5).abs() < 1e-5, "the tint's green is 0");
    // A zero fade changes nothing.
    assert_eq!(composite(scene, [1.0; 3], 0.0, 0.0, 0.0, &s), scene);
}

#[test]
fn a_frame_draws_only_with_the_source_in_front_and_something_to_do() {
    let s = settings();
    let front = Some(ScreenSource { uv: [0.5, 0.5], fade: 0.8 });
    assert!(draws(&s, front));
    assert!(!draws(&s, None));
    assert!(!draws(&s, Some(ScreenSource { uv: [0.5, 0.5], fade: 0.0 })));
    let idle = ShaftSettings { bloom_scale: 0.0, occlusion_mask_darkness: 1.0, ..s };
    assert!(!draws(&idle, front));
}

#[test]
fn the_uniform_is_six_vec4s_with_the_blur_as_a_fraction() {
    let b = params_bytes(&settings(), ScreenSource { uv: [0.25, 0.75], fade: 0.5 }, 7.5, 0.125, (1280, 720), true);
    assert_eq!(b.len() as u64, PARAMS_BYTES);
    let f = |i: usize| f32::from_le_bytes(b[i * 4..i * 4 + 4].try_into().unwrap());
    assert_eq!([f(0), f(1), f(2), f(3)], [0.25, 0.75, 0.5, 7.5]);
    assert_eq!(f(9), 0.5);
    assert_eq!(f(10), 0.125);
    assert_eq!(f(11), 1.0);
    assert_eq!([f(16), f(17), f(18), f(19)], [1280.0, 720.0, 640.0, 360.0]);
    assert_eq!(small_size((1281, 1)), (641, 1));
}

#[test]
fn the_census_of_a_scene_without_flares_or_shafts_says_so() {
    let lines = SceneFlares { map: String::from("Test_P"), ..SceneFlares::default() }.census();
    assert_eq!(
        lines[0],
        "flares Test_P: 0 lens flare exports, 0 lens flare class imports, 0 light shaft exports; by class: none"
    );
    assert!(lines.iter().any(|l| l == "flares drawn light shaft: none"));
}

#[test]
fn choose_draws_the_first_rendering_component_toward_its_actors_backward_axis() {
    let mut f = SceneFlares {
        exports: vec![shaft_export(full_values()), shaft_export(full_values())],
        ..SceneFlares::default()
    };
    f.exports[1].path.push('2');
    f.choose(&DynamicLights::default());
    let s = f.source.as_ref().unwrap();
    // Pitch -45 degrees, yaw 90: the actor shines down along +Y; the source is up along -Y.
    let h = std::f32::consts::FRAC_1_SQRT_2;
    assert!(s.toward[0].abs() < 1e-4 && (s.toward[1] + h).abs() < 1e-4 && (s.toward[2] - h).abs() < 1e-4);
    assert_eq!(f.skipped.len(), 1);
    assert!(f.skipped[0].ends_with("past the 1 light shaft drawn"));
}
