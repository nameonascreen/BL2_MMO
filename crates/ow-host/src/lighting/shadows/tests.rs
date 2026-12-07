//! Lane V3-SHADOWS: the fit, the caster rule and the uniform, on invented values (rule 9).

use super::*;

fn fields(pairs: &[(&str, Field)]) -> Fields {
    Fields(pairs.iter().map(|(n, v)| (n.to_string(), Some(v.clone()), Some(Source::Serialized))).collect())
}

#[test]
fn the_fit_puts_every_sphere_inside_the_box_and_depth_increases_away_from_the_light() {
    let spheres = [
        Sphere { centre: [100.0, 50.0, 0.0], radius: 40.0 },
        Sphere { centre: [-300.0, 20.0, 80.0], radius: 60.0 },
    ];
    let toward = [0.3, 0.2, 0.9];
    let f = fit(toward, &spheres).expect("a fit");
    for s in &spheres {
        let c = f.view_proj.apply([s.centre[0], s.centre[1], s.centre[2], 1.0]);
        assert!(c[0].abs() <= 1.0 && c[1].abs() <= 1.0, "{c:?}");
        assert!(c[2] > 0.0 && c[2] < 1.0, "{c:?}");
        assert!((c[3] - 1.0).abs() < 1e-6);
    }
    // A point moved away from the light (along -toward) gets a larger depth.
    let near = f.view_proj.apply([0.0, 0.0, 100.0, 1.0]);
    let far = f.view_proj.apply([-30.0, -20.0, 10.0, 1.0]);
    assert!(far[2] > near[2]);
    assert!(f.texel > 0.0);
}

#[test]
fn no_caster_or_no_direction_fits_nothing() {
    assert!(fit([0.0, 0.0, 1.0], &[]).is_none());
    assert!(fit([0.0, 0.0, 0.0], &[Sphere { centre: [0.0; 3], radius: 1.0 }]).is_none());
    // Straight down still fits (the helper axis changes).
    assert!(fit([0.0, 0.0, 1.0], &[Sphere { centre: [5.0, 5.0, 5.0], radius: 2.0 }]).is_some());
}

#[test]
fn the_caster_rule_follows_the_flags() {
    let yes = fields(&[("CastShadow", Field::Bool(true)), ("bCastDynamicShadow", Field::Bool(true))]);
    assert!(casts(&yes).is_ok());
    let no_dynamic = fields(&[("bCastDynamicShadow", Field::Bool(false))]);
    assert_eq!(casts(&no_dynamic), Err("bCastDynamicShadow false"));
    let no_shadow = fields(&[("CastShadow", Field::Bool(false))]);
    assert_eq!(casts(&no_shadow), Err("CastShadow false"));
    let self_only = fields(&[("bSelfShadowOnly", Field::Bool(true))]);
    assert_eq!(casts(&self_only), Err("bSelfShadowOnly"));
    // Not declared: UE3's defaults (casting).
    assert!(casts(&Fields::default()).is_ok());
}

#[test]
fn modes_and_filter_qualities_are_read_by_name() {
    assert!(is_modulated("LightShadow_Modulate"));
    assert!(is_modulated("SLS_ModShadow"));
    assert!(!is_modulated("LightShadow_Normal"));
    assert!(!is_modulated("SLS_ShadowDepth"));
    assert_eq!(pcf_radius("SFQ_Low"), 0);
    assert_eq!(pcf_radius("SFQ_Medium"), 1);
    assert_eq!(pcf_radius("SFQ_High"), 2);
}

#[test]
fn settings_derive_from_the_fields() {
    let mut s = ShadowSettings {
        light: Some((String::from("L"), String::from("C"))),
        fields: fields(&[
            ("LightShadowMode", Field::Enum(String::from("LightShadow_Modulate"))),
            ("ModShadowColor", Field::Colour([255, 0, 0, 255])),
            ("WholeSceneDynamicShadowRadius", Field::Float(1500.0)),
            ("CastDynamicShadows", Field::Bool(true)),
        ]),
        ..Default::default()
    };
    s.derive();
    assert!(s.enabled && s.modulated);
    assert_eq!(s.mod_colour, [1.0, 0.0, 0.0]);
    assert_eq!(s.fade_distance, 1500.0);
    s.fields = fields(&[("CastDynamicShadows", Field::Bool(false))]);
    s.derive();
    assert!(!s.enabled);
    assert_eq!(s.fade_distance, DEFAULT_FADE_DISTANCE);
}

#[test]
fn the_uniform_has_its_size_and_the_default_draws_no_shadow() {
    let f = ShadowFrame::default();
    let b = f.bytes();
    assert_eq!(b.len(), SHADOW_BYTES);
    assert_eq!(&b[64..68], &0.0f32.to_le_bytes());
    let on = ShadowFrame { enabled: true, ..f };
    assert_eq!(&on.bytes()[64..68], &1.0f32.to_le_bytes());
}

#[test]
fn a_world_sphere_scales_by_the_longest_axis() {
    let mut m = Mat4::IDENTITY;
    m.cols[0][0] = 2.0;
    m.cols[2][2] = 3.0;
    m.cols[3] = [10.0, 0.0, 0.0, 1.0];
    let s = world_sphere(&m, [1.0, 0.0, 0.0], 5.0);
    assert_eq!(s.centre, [12.0, 0.0, 0.0]);
    assert_eq!(s.radius, 15.0);
}
