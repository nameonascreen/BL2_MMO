//! Lane V5-SCREENFX tests: invented values only (rule 9).

use super::*;

fn overlay_settings() -> Settings {
    Settings {
        fields: vec![
            ("bOverride_EnableBloom".into(), Field::Bool(true)),
            ("bOverride_Bloom_Scale".into(), Field::Bool(true)),
            ("bOverride_Scene_Desaturation".into(), Field::Bool(false)),
            ("bEnableBloom".into(), Field::Bool(false)),
            ("Bloom_Scale".into(), Field::Float(2.0)),
            ("Scene_Desaturation".into(), Field::Float(0.8)),
        ],
    }
}

fn base() -> Settings {
    Settings {
        fields: vec![
            ("bEnableBloom".into(), Field::Bool(true)),
            ("Bloom_Scale".into(), Field::Float(1.0)),
            ("Scene_Desaturation".into(), Field::Float(0.1)),
        ],
    }
}

#[test]
fn override_flags_name_their_fields() {
    let o = overlay_settings();
    assert_eq!(overridden_field(&o, "bOverride_Bloom_Scale"), Some("Bloom_Scale"));
    assert_eq!(overridden_field(&o, "bOverride_EnableBloom"), Some("bEnableBloom"));
    assert_eq!(overridden_field(&o, "bOverride_Nothing"), None);
    assert_eq!(overridden_field(&o, "Bloom_Scale"), None);
}

#[test]
fn overlay_moves_only_overridden_fields_by_weight() {
    let out = apply_overlay(&base(), &overlay_settings(), 0.5);
    assert_eq!(out.float("Bloom_Scale"), Some(1.5));
    assert_eq!(out.bool("bEnableBloom"), Some(false));
    // Not overridden: the base's value stays.
    assert_eq!(out.float("Scene_Desaturation"), Some(0.1));
    let full = apply_overlay(&base(), &overlay_settings(), 1.0);
    assert_eq!(full.float("Bloom_Scale"), Some(2.0));
    // Weight 0: untouched.
    assert_eq!(apply_overlay(&base(), &overlay_settings(), 0.0), base());
}

fn overlay(fade: f32) -> Overlay {
    Overlay { fade_in: [fade, fade], hold: [-1.0, -1.0], fade_out: [0.0, 0.0], ..Overlay::default() }
}

#[test]
fn state_follows_injured_and_statuses() {
    let mut s = ScreenState::default();
    let down = Vitals { injured: true, statuses: vec!["Pkg.Status_A".into()], ..Vitals::default() };
    let c = s.update(&down, 0.1);
    assert!(c.went_down && !c.got_up);
    assert_eq!(c.status_started, vec!["Pkg.Status_A".to_string()]);
    assert_eq!(s.overlay_weight(&overlay(2.0)), 0.0);
    s.update(&down, 0.5);
    assert!((s.overlay_weight(&overlay(2.0)) - 0.25).abs() < 1e-6);
    s.update(&down, 5.0);
    assert_eq!(s.overlay_weight(&overlay(2.0)), 1.0);
    assert_eq!(s.overlay_weight(&overlay(0.0)), 1.0);
    let c = s.update(&Vitals::default(), 0.1);
    assert!(c.got_up);
    assert_eq!(c.status_ended, vec!["Pkg.Status_A".to_string()]);
    assert_eq!(s.overlay_weight(&overlay(2.0)), 0.0);
}

fn particle() -> ScreenParticle {
    ScreenParticle { template: Some("Pkg.Sys".into()), depth: 20.0, dims: [16.0, 9.0], ..ScreenParticle::default() }
}

#[test]
fn screen_affine_puts_the_content_in_front_and_fills_the_width() {
    let r = ow_core::units::Rotator::new(0, 0, 0);
    // Vertical 90 degrees, square view: half width at depth 20 is 20, so 16 units scale to 40.
    let a = screen_affine([100.0, 0.0, 50.0], r, 90.0, 1.0, &particle());
    let axes = ow_assets::placement::rotator_axes(r);
    for k in 0..3 {
        assert!((a.translation[k] - ([100.0, 0.0, 50.0][k] + axes[0][k] * 20.0)).abs() < 1e-6);
    }
    let len = |v: [f64; 3]| (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    assert!((len(a.rows[1]) - 2.5).abs() < 1e-6, "{:?}", a.rows);
    // A content edge at local Y = 8 lands on the view's edge: 20 uu to the side at 20 uu ahead.
    let edge = a.point([0.0, 8.0, 0.0]);
    let side: f64 = (0..3).map(|k| (edge[k] - a.translation[k]) * axes[1][k]).sum();
    assert!((side - 20.0).abs() < 1e-6);
}

fn defs() -> ScreenDefs {
    let mut d = ScreenDefs::default();
    d.statuses.insert("Pkg.Status_Fire".into(), particle());
    d.statuses.insert("Pkg.Status_None".into(), ScreenParticle::default());
    d.classes.push(PlayerClassScreen { path: "Pkg.Class".into(), injured: Some("Pkg.Injured".into()), ..PlayerClassScreen::default() });
    d.injured.insert(
        "Pkg.Injured".into(),
        InjuredScreen { path: "Pkg.Injured".into(), particle: Some("Pkg.Down".into()), overlays: vec![Overlay { settings: overlay_settings(), ..overlay(1.0) }] },
    );
    d
}

#[test]
fn capture_spec_names_injured_and_statuses() {
    let v = capture_vitals("injured, status:Status_Fire", &defs()).unwrap();
    assert!(v.injured);
    assert_eq!(v.statuses, vec!["Pkg.Status_Fire".to_string()]);
    assert!(capture_vitals("status:Nope", &defs()).is_err());
    assert!(capture_vitals("bleeding", &defs()).is_err());
}

#[test]
fn templates_and_injured_lookup() {
    let d = defs();
    assert_eq!(d.templates(), ["Pkg.Down".to_string(), "Pkg.Sys".to_string()].into_iter().collect());
    assert_eq!(d.injured_for(Some("pkg.class")).map(|i| i.path.as_str()), Some("Pkg.Injured"));
    assert_eq!(d.injured_for(None).map(|i| i.path.as_str()), Some("Pkg.Injured"));
}

#[test]
fn healthy_frames_cost_no_overlay_and_spawn_nothing() {
    let mut fx = ScreenFx::new(defs(), BTreeMap::new(), Vec::new());
    let r = ow_core::units::Rotator::new(0, 0, 0);
    let mut world = crate::particles::sim::ParticleWorld::new(1);
    let healthy = Vitals::default();
    assert!(fx.frame(Some(&healthy), 0.016, [0.0; 3], r, 70.0, 1.6, Some(&mut world)).is_none());
    assert!(fx.frame(None, 0.016, [0.0; 3], r, 70.0, 1.6, Some(&mut world)).is_none());
    assert!(world.systems.is_empty());
    assert_eq!(fx.counts.spawned, 0);
    // Down: the overlay comes in; with no template read the particle is counted as not drawn, not faked.
    let down = Vitals { injured: true, ..Vitals::default() };
    let first = fx.frame(Some(&down), 0.5, [0.0; 3], r, 70.0, 1.6, Some(&mut world));
    assert!(first.is_none(), "weight 0 on the frame it goes down");
    let (settings, w) = fx.frame(Some(&down), 0.5, [0.0; 3], r, 70.0, 1.6, Some(&mut world)).unwrap();
    assert!((w - 0.5).abs() < 1e-6);
    assert_eq!(settings, overlay_settings());
    assert_eq!(fx.counts.not_drawn, 1);
    assert!(world.systems.is_empty());
}

#[test]
fn a_template_with_no_textured_material_is_not_drawn() {
    let mats = vec!["Pkg.Mat_A".to_string(), "Pkg.Mat_B".to_string()];
    assert!(undrawable_reason(&mats, &|m| Some(m == "Pkg.Mat_B")).is_none());
    assert!(undrawable_reason(&mats, &|_| Some(false)).is_some());
    assert!(undrawable_reason(&mats, &|_| None).is_some());
    assert!(undrawable_reason(&[], &|_| Some(true)).is_some());
}

#[test]
fn injured_stages_by_name() {
    assert!(!injured_stage(Some("INJURED_Not")));
    assert!(injured_stage(Some("INJURED_Injured")));
    assert!(injured_stage(Some("INJURED_Targeted")));
    assert!(injured_stage(Some("INJURED_MostlyDead")));
    assert!(!injured_stage(Some("INJURED_MAX")));
    assert!(!injured_stage(None));
    assert!(!injured_stage(Some("Something")));
}
