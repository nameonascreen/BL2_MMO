//! Lane V5-GRADE tests: synthetic values only (rule 9). AI-assisted (Claude Code). BL2_MMO fork.

use super::*;

fn close(a: [f32; 3], b: [f32; 3], eps: f32) -> bool {
    (0..3).all(|i| (a[i] - b[i]).abs() <= eps)
}

fn uber(use_world: bool) -> UberGrade {
    UberGrade {
        path: String::from("Test.Chain.Uber"),
        use_world_settings: use_world,
        tone: SceneTone { desaturation: 0.5, ..SceneTone::NEUTRAL },
        tonemapper: Tonemapper::Off,
        range: 4.0,
        toe: 1.0,
        scale: 3.0,
        values: Vec::new(),
    }
}

fn cube(lo: [f64; 3], hi: [f64; 3]) -> Vec<Brush> {
    let mut points = Vec::new();
    for k in 0..8 {
        points.push([0, 1, 2].map(|a| if (k >> a) & 1 == 1 { hi[a] } else { lo[a] }));
    }
    vec![Brush::from_hull(&points, &[], 0).unwrap()]
}

fn volume(priority: f32, lo: [f64; 3], hi: [f64; 3], settings: PpSettings) -> GradeVolume {
    GradeVolume {
        level: String::from("Test_P"),
        path: format!("TheWorld.PersistentLevel.PostProcessVolume_{priority}"),
        priority,
        enabled: true,
        settings,
        brushes: Ok(cube(lo, hi)),
    }
}

#[test]
fn neutral_settings_change_nothing() {
    let s = GradeSettings::neutral();
    for c in [[0.0, 0.0, 0.0], [0.02, 0.2, 0.7], [1.0, 0.5, 0.25]] {
        assert!(close(s.apply(c), c, 1e-4), "{c:?} -> {:?}", s.apply(c));
    }
}

#[test]
fn filmic_is_the_documented_curve() {
    assert!((filmic(1.0) - 1.035 / 1.187).abs() < 1e-6);
    assert_eq!(filmic(-1.0), 0.0);
    let g = tonemap(Tonemapper::Filmic, [0.5, 0.5, 0.5], 1.0, 1.0);
    assert!((g[0] - 0.5 / 0.687 * 1.035).abs() < 1e-6);
}

#[test]
fn customizable_toe_one_is_normalised_filmic_and_toe_zero_keeps_darks_linear() {
    let white = filmic(8.0);
    let g = tonemap(Tonemapper::Customizable, [0.3; 3], 8.0, 1.0);
    assert!((g[0] - filmic(0.3) / white).abs() < 1e-6);
    // White at the range.
    assert!((tonemap(Tonemapper::Customizable, [8.0; 3], 8.0, 0.0)[0] - 1.0).abs() < 1e-6);
    // Toe 0: near black the curve stays near the plain encode.
    let x = 0.002;
    let d = tonemap(Tonemapper::Customizable, [x; 3], 8.0, 0.0)[0];
    let lin = crate::colour::linear_to_srgb(x);
    assert!((d - lin).abs() < (filmic(x) / white - lin).abs());
}

#[test]
fn full_desaturation_gives_grey_and_colorize_tints() {
    let s = GradeSettings {
        tone: SceneTone { desaturation: 1.0, colorize: [1.0, 0.5, 1.0], ..SceneTone::NEUTRAL },
        ..GradeSettings::neutral()
    };
    let out = s.apply([0.8, 0.1, 0.3]);
    assert!((out[0] - out[2]).abs() < 1e-5);
    assert!(out[1] < out[0]);
}

#[test]
fn shadows_highlights_midtones_follow_the_udk_formula() {
    let s = GradeSettings {
        tone: SceneTone { shadows: [0.1; 3], highlights: [0.8; 3], midtones: [2.0; 3], ..SceneTone::NEUTRAL },
        ..GradeSettings::neutral()
    };
    let c = 0.5f32;
    let g = crate::colour::linear_to_srgb(c);
    let want = crate::colour::srgb_to_linear((((g - 0.1) / 0.8).max(0.0)).powf(2.0).clamp(0.0, 1.0));
    assert!((s.apply([c; 3])[0] - want).abs() < 1e-5);
}

#[test]
fn world_settings_choose_the_tone_source() {
    let world = PpSettings {
        tone: SceneTone { midtones: [1.2; 3], ..SceneTone::NEUTRAL },
        tonemapper_scale: 2.0,
        ..PpSettings::default()
    };
    let a = GradeSettings::combine(&uber(true), &world);
    assert_eq!(a.tone.midtones, [1.2; 3]);
    assert_eq!(a.scale, 2.0);
    let b = GradeSettings::combine(&uber(false), &world);
    assert_eq!(b.tone.desaturation, 0.5);
    assert_eq!(b.scale, 3.0);
    let off = PpSettings { enable_scene_effect: false, ..world };
    assert_eq!(GradeSettings::combine(&uber(true), &off).tone, SceneTone::NEUTRAL);
}

#[test]
fn the_highest_priority_volume_overrides_only_its_flagged_fields() {
    let base = PpSettings { tone: SceneTone { midtones: [1.1; 3], ..SceneTone::NEUTRAL }, ..PpSettings::default() };
    let mut low = PpSettings::default();
    low.tone.desaturation = 0.9;
    low.overrides[4] = true;
    let mut high = PpSettings::default();
    high.tone.shadows = [0.2; 3];
    high.tonemapper_scale = 5.0;
    high.overrides[1] = true;
    let g = SceneGrade {
        map: String::from("Test_P"),
        uber: Some(uber(true)),
        world: Some(base),
        volumes: vec![
            volume(1.0, [-100.0; 3], [100.0; 3], low),
            volume(5.0, [0.0; 3], [100.0; 3], high),
        ],
        ..SceneGrade::default()
    };
    let (s, v) = g.world_at([50.0, 50.0, 50.0]);
    assert_eq!(v, Some(1));
    assert_eq!(s.tone.shadows, [0.2; 3]);
    assert_eq!(s.tone.midtones, [1.1; 3]);
    assert_eq!(s.tone.desaturation, 0.0, "the lower volume does not apply");
    assert_eq!(s.tonemapper_scale, 1.0, "not flagged");
    let (s, v) = g.world_at([-50.0, -50.0, -50.0]);
    assert_eq!(v, Some(0));
    assert_eq!(s.tone.desaturation, 0.9);
    let (_, v) = g.world_at([500.0, 0.0, 0.0]);
    assert_eq!(v, None);
    assert!(g.settings_at([0.0; 3]).is_some());
    assert!(SceneGrade { no_uber: true, ..g }.settings_at([0.0; 3]).is_none());
}

#[test]
fn an_identity_table_changes_nothing() {
    let n = 4u32;
    let mut rgba = Vec::new();
    for y in 0..n {
        for z in 0..n {
            for x in 0..n {
                let v = |i: u32| (i * 255 / (n - 1)) as u8;
                rgba.extend_from_slice(&[v(x), v(y), v(z), 255]);
            }
        }
    }
    let lut = Lut { size: n, rgba };
    let c = [0.2, 0.55, 0.9];
    assert!(close(lut.sample(c), c, 1.0 / 255.0 + 1e-5));
}

#[test]
fn the_uniform_has_its_declared_size() {
    assert_eq!(GradeSettings::neutral().bytes().len() as u64, PARAMS_BYTES);
}
