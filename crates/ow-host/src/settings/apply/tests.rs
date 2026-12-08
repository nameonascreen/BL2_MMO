//! Lane R2-OPTIONS: the typed values of the applied options, with invented settings (no file, no live state).

use super::*;
use crate::settings::ProfileValue;

fn with_choice(name: &str, choice: i32) -> Settings {
    let mut s = Settings::seeded();
    assert!(s.set_choice(name, choice), "{name} {choice}");
    s
}

fn with_profile(id: i32, v: i32) -> Settings {
    let mut s = Settings::seeded();
    s.profile.insert(id, ProfileValue::Int(v));
    s
}

#[test]
fn the_seeds_draw_as_the_host_did() {
    let s = Settings::seeded();
    assert_eq!(s.gamma(), HOST_GAMMA, "brightness 7 is gamma 2.2");
    assert_eq!(output_exponent(s.gamma()), 1.0);
    assert_eq!(s.sampler_quality(), HOST_SAMPLERS);
    assert_eq!(s.draw_scales(), DrawScales::HOST);
    assert_eq!(s.frame_cap(), FrameCap::Unlimited);
    assert!(s.dynamic_decals());
    assert_eq!(s.hud_scale(), HudScale::ONE);
    assert!(s.ui_sway());
    assert_eq!(s.population_adjustment(), 0);
}

#[test]
fn brightness_follows_the_script() {
    assert_eq!(gamma_for_brightness(0), 1.5);
    assert!((gamma_for_brightness(15) - 3.0).abs() < 1e-6);
    let dark = with_profile(ids::BRIGHTNESS, 0);
    let bright = with_profile(ids::BRIGHTNESS, 15);
    // A lower gamma darkens (exponent above 1 on linear colour), a higher one brightens.
    assert!(output_exponent(dark.gamma()) > 1.0);
    assert!(output_exponent(bright.gamma()) < 1.0);
    assert_eq!(output_exponent(0.0), 1.0, "a bad gamma changes nothing");
}

#[test]
fn anisotropy_and_texture_quality_follow_the_script() {
    let expect = [1u16, 2, 4, 8, 16];
    for (c, a) in expect.iter().enumerate() {
        assert_eq!(with_choice("MaxAnisotropy", c as i32).max_anisotropy(), *a);
    }
    // The command the script sends (`scale_set_for`) and the sampler agree: 0 for Off, else 2^choice.
    for c in 1..5 {
        let sent = crate::settings::scale_set_for("MaxAnisotropy", c);
        assert_eq!(sent[0].1, with_choice("MaxAnisotropy", c).max_anisotropy().to_string());
    }
    assert_eq!(with_choice("TextureQuality", 0).texture_lod_bias(), 2);
    assert_eq!(with_choice("TextureQuality", 1).texture_lod_bias(), 1);
    assert_eq!(with_choice("TextureQuality", 2).texture_lod_bias(), 0);
}

#[test]
fn distances_scale_by_view_and_foliage() {
    assert_eq!(with_choice("ViewDistance", 3).draw_scales().view, 2.0, "the shipped ultra high scale");
    assert_eq!(with_choice("ViewDistance", 0).draw_scales().view, 0.5);
    let near = with_choice("FoliageDistance", 0).draw_scales();
    assert_eq!(near.foliage, 0.5);
    assert_eq!(near.factor(true), 0.5);
    assert_eq!(near.factor(false), 1.0, "foliage distance leaves other placements");
    let mut both = with_choice("ViewDistance", 3);
    both.set_choice("FoliageDistance", 0);
    assert_eq!(both.draw_scales().factor(true), 1.0);
}

#[test]
fn frame_caps_follow_the_captions() {
    assert_eq!(with_choice("FramerateLocking", 0).frame_cap(), FrameCap::Smoothed { min: 22.0, max: 62.0 });
    assert_eq!(with_choice("FramerateLocking", 3).frame_cap(), FrameCap::Fixed(60.0));
    assert_eq!(with_choice("FramerateLocking", 5).frame_cap(), FrameCap::Fixed(120.0));
    let mut p = FramePacer::default();
    assert_eq!(p.min_interval(FrameCap::Unlimited, 0.001), None);
    let i = p.min_interval(FrameCap::Fixed(50.0), 0.001).unwrap();
    assert!((i.as_secs_f64() - 0.02).abs() < 1e-9);
    // Smoothed: never above 62 fps, never held below 22 fps.
    let mut fast = FramePacer::default();
    let i = fast.min_interval(FrameCap::Smoothed { min: 22.0, max: 62.0 }, 0.001).unwrap();
    assert!((i.as_secs_f64() - 1.0 / 62.0).abs() < 1e-9);
    let mut slow = FramePacer::default();
    let i = slow.min_interval(FrameCap::Smoothed { min: 22.0, max: 62.0 }, 0.5).unwrap();
    assert!((i.as_secs_f64() - 1.0 / 22.0).abs() < 1e-9);
    // In between, the running average: a steady 40 fps holds 40.
    let mut mid = FramePacer::default();
    let mut last = None;
    for _ in 0..100 {
        last = mid.min_interval(FrameCap::Smoothed { min: 22.0, max: 62.0 }, 0.025);
    }
    assert!((last.unwrap().as_secs_f64() - 0.025).abs() < 1e-9);
}

#[test]
fn decals_follow_the_close() {
    assert!(!with_choice("NumberOfDecals", 0).dynamic_decals());
    assert!(with_choice("NumberOfDecals", 1).dynamic_decals());
    // High sets the high cap without a clear; Normal sets the low cap and clears when it changed; Off leaves both.
    assert_eq!(decal_close(2, MAX_ACTIVE_DECALS), (MAX_ACTIVE_DECALS_HIGH, false));
    assert_eq!(decal_close(1, MAX_ACTIVE_DECALS_HIGH), (MAX_ACTIVE_DECALS_LOW, MAX_ACTIVE_DECALS_HIGH != MAX_ACTIVE_DECALS_LOW));
    assert_eq!(decal_close(1, MAX_ACTIVE_DECALS_LOW), (MAX_ACTIVE_DECALS_LOW, false));
    assert_eq!(decal_close(0, 7), (7, false));
}

#[test]
fn audio_hud_and_gamepad_values_follow_the_script() {
    let mut s = Settings::seeded();
    s.profile.insert(ids::MUSIC_VOLUME, ProfileValue::Int(3));
    s.profile.insert(ids::VOICE_VOLUME, ProfileValue::Int(14));
    s.profile.insert(ids::HUD_SCALE_E, ProfileValue::Int(50));
    s.profile.insert(ids::HUD_SCALE_X, ProfileValue::Int(110));
    s.profile.insert(ids::DISABLE_UI_SWAY, ProfileValue::Int(1));
    s.profile.insert(ids::CONTROLLER_SENSITIVITY_X, ProfileValue::Int(10));
    s.profile.insert(ids::GAMEPAD_INVERT_TURN, ProfileValue::Int(1));
    let a = s.audio();
    assert!((a.music - 0.3).abs() < 1e-6);
    assert_eq!(a.sfx, 1.0);
    assert_eq!(a.voip, 1.0, "VOIP is clamped to 0..1");
    assert!((a.master - 1.2).abs() < 1e-6, "the class default 12 / 10");
    let h = s.hud_scale();
    let (sx, sy) = h.movie_scale();
    assert!((sx - 0.55).abs() < 1e-6 && (sy - 0.5).abs() < 1e-6);
    assert!(!s.ui_sway());
    let g = s.gamepad();
    assert_eq!(g.sensitivity_x, 2.75);
    assert_eq!(g.sensitivity_y, controller_sensitivity(6));
    assert!(g.invert_turn && !g.invert_look);
    assert_eq!(with_choice("GameDetail", 0).population_adjustment(), -40);
}

#[test]
fn the_applied_line_names_each_value() {
    let line = applied_line(&with_choice("ViewDistance", 3));
    assert!(line.contains("view distance x2"), "{line}");
    assert!(line.contains("gamma 2.20"), "{line}");
}
