//! Lane V5-GRADE tests: synthetic values only (rule 9). AI-assisted (Claude Code). BL2_MMO fork.

use super::*;

fn close(a: [f32; 3], b: [f32; 3], eps: f32) -> bool {
    (0..3).all(|i| (a[i] - b[i]).abs() <= eps)
}

fn settings(fields: &[(&str, Field)]) -> Settings {
    Settings { fields: fields.iter().map(|(n, f)| (n.to_string(), f.clone())).collect() }
}

fn xyz(v: f32) -> Field {
    Field::Struct(settings(&[("X", Field::Float(v)), ("Y", Field::Float(v)), ("Z", Field::Float(v))]))
}

/// An invented Uber entry: own tone (desaturation 0.5, scale 3), a Filmic tonemapper.
fn uber(use_world: Option<bool>) -> ChainEffect {
    let mut e = ChainEffect::recorded().remove(3);
    e.path = "Test.Chain.Uber".into();
    e.use_world_settings = use_world;
    e.values = vec![
        ("SceneShadows".into(), xyz(0.0)),
        ("SceneHighLights".into(), xyz(1.0)),
        ("SceneMidTones".into(), xyz(1.0)),
        ("SceneDesaturation".into(), Field::Float(0.5)),
        ("SceneColorize".into(), xyz(1.0)),
        ("TonemapperType".into(), Field::Byte(1, Some("Tonemapper_Filmic".into()))),
        ("TonemapperRange".into(), Field::Float(4.0)),
        ("TonemapperToeFactor".into(), Field::Float(0.25)),
        ("TonemapperScale".into(), Field::Float(3.0)),
    ];
    e
}

/// Invented resolved settings: midtones 1.2 and scale 2, both flagged; desaturation 0.9, not flagged.
fn world(enabled: bool) -> Settings {
    settings(&[
        ("bOverride_Scene_MidTones", Field::Bool(true)),
        ("bOverride_Scene_TonemapperScale", Field::Bool(true)),
        ("bOverride_Scene_Desaturation", Field::Bool(false)),
        ("bEnableSceneEffect", Field::Bool(enabled)),
        ("Scene_Shadows", xyz(0.0)),
        ("Scene_HighLights", xyz(1.0)),
        ("Scene_MidTones", xyz(1.2)),
        ("Scene_Desaturation", Field::Float(0.9)),
        ("Scene_Colorize", xyz(1.0)),
        ("Scene_TonemapperScale", Field::Float(2.0)),
    ])
}

fn inputs(e: ChainEffect) -> GradeInputs {
    GradeInputs { tonemap: UberGrade::of(&e).unwrap(), uber: e, luts: Vec::new() }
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
fn the_tonemapper_comes_from_the_entry() {
    let t = UberGrade::of(&uber(Some(true))).unwrap();
    assert_eq!((t.tonemapper, t.range, t.toe), (Tonemapper::Filmic, 4.0, 0.25));
    let mut e = uber(None);
    e.values.retain(|(n, _)| n != "TonemapperRange");
    assert!(UberGrade::of(&e).is_err());
}

#[test]
fn the_chains_override_flags_choose_between_the_settings_and_the_entry() {
    let g = inputs(uber(Some(true))).settings(&world(true)).unwrap();
    assert_eq!(g.tone.midtones, [1.2; 3], "flagged: the resolved setting");
    assert_eq!(g.scale, 2.0);
    assert_eq!(g.tone.desaturation, 0.5, "not flagged: the entry's own value");
    assert_eq!(g.tonemapper, Tonemapper::Filmic);
    let own = inputs(uber(Some(false))).settings(&world(true)).unwrap();
    assert_eq!((own.tone.midtones, own.scale), ([1.0; 3], 3.0), "bUseWorldSettings False: the entry's own");
    let off = inputs(uber(Some(true))).settings(&world(false)).unwrap();
    assert_eq!(off.tone, SceneTone::NEUTRAL);
    assert!(inputs(uber(Some(true))).settings(&Settings::default()).is_ok(), "unset fields fall to the entry's");
}

#[test]
fn a_table_is_drawn_only_where_its_override_flag_is_set() {
    let e = uber(None);
    let named = |flag: bool| {
        settings(&[(LUT_OVERRIDE, Field::Bool(flag)), (LUT_FIELD, Field::Text("Test.Tables.Warm".into()))])
    };
    assert_eq!(lookup_table(&named(true), &e).as_deref(), Some("Test.Tables.Warm"));
    assert_eq!(lookup_table(&named(false), &e), None);
    let none = settings(&[(LUT_OVERRIDE, Field::Bool(true)), (LUT_FIELD, Field::Text("None".into()))]);
    assert_eq!(lookup_table(&none, &e), None);
    assert_eq!(lookup_table(&named(true), &uber(Some(false))), None);
}

#[test]
fn no_grade_without_a_read_chain() {
    assert!(GradeInputs::of(&PostInputs::default()).is_err());
    let read = PostInputs { chain: Some(Ok(vec![uber(Some(true))])), ..PostInputs::default() };
    assert!(GradeInputs::of(&read).is_ok());
    let no_uber = PostInputs { chain: Some(Ok(Vec::new())), ..PostInputs::default() };
    assert!(GradeInputs::of(&no_uber).is_err());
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
