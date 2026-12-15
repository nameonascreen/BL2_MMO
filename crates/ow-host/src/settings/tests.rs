//! Lane V7-OPTIONS: the settings file and the engine-command mapping, with invented values.

use super::*;

#[test]
fn seeds_hold_every_listed_option() {
    let s = Settings::seeded();
    for o in SYSTEM_OPTIONS.iter().filter(|o| o.count > 0) {
        assert_eq!(s.choice(o.name), Some(o.seed), "{}", o.name);
        assert!((0..o.count).contains(&o.seed), "{} seed in range", o.name);
    }
    for o in PROFILE_OPTIONS {
        assert_eq!(s.profile_int(o.id), Some(o.seed), "{}", o.name);
    }
    assert!(s.fxaa());
    assert_eq!(s.ambient_occlusion(), Some(true));
}

#[test]
fn the_file_round_trips() {
    let mut s = Settings::seeded();
    assert!(s.set_choice("FXAA", 1));
    assert!(s.set_choice("ViewDistance", 3));
    assert!(!s.set_choice("ViewDistance", 4), "out of range is refused");
    assert!(!s.set_choice("NoSuchOption", 0));
    s.profile.insert(ids::PLAYER_FOV, ProfileValue::Int(104));
    s.profile.insert(9001, ProfileValue::Text("a \"quoted\" text".into()));
    s.window = WindowSettings { width: 1600, height: 900, fullscreen: false, windowed_fullscreen: true };
    s.steam_achievements = true;
    s.unknown.push("mystery line".into());
    let text = s.to_text();
    let (back, problems) = Settings::parse(&text);
    assert_eq!(problems.len(), 1, "the kept unknown line is reported again: {problems:?}");
    assert_eq!(back, s);
    assert!(!back.fxaa());
    assert_eq!(back.window.mode(), 2);
    assert_eq!(back.fov_h_deg(), 104.0);
    assert!(back.steam_achievements);
}

/// Decision 2026-12-14-17: achievements stay off unless the file turns them on.
#[test]
fn steam_achievements_are_off_by_default() {
    assert!(!Settings::seeded().steam_achievements);
    let (s, problems) = Settings::parse("steam.achievements = 1\n");
    assert!(problems.is_empty() && s.steam_achievements);
    let (s, problems) = Settings::parse("steam.achievements = maybe\n");
    assert_eq!(problems.len(), 1);
    assert!(!s.steam_achievements);
}

#[test]
fn bad_values_are_kept_and_reported() {
    let (s, problems) = Settings::parse("system.FXAA = 7\nprofile.x = 1\nwindow.width = 0\nnonsense\n");
    assert_eq!(problems.len(), 4);
    assert_eq!(s.unknown.len(), 4);
    assert!(s.fxaa(), "a refused value leaves the seed");
    assert_eq!(s.window.width, WindowSettings::default().width);
}

#[test]
fn save_and_load_through_a_folder() {
    let dir = std::env::temp_dir().join(format!("ow_settings_test_{}", std::process::id()));
    let path = dir.join(FILE_NAME);
    let _ = std::fs::remove_dir_all(&dir);
    let first = Settings::load(&path).unwrap();
    assert!(first.created);
    let mut s = first.settings;
    s.set_choice("DepthOfField", 1);
    s.save(&path).unwrap();
    let again = Settings::load(&path).unwrap();
    assert!(!again.created);
    assert_eq!(again.settings, s);
    assert_eq!(again.settings.depth_of_field(), Some(false));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn every_scale_set_maps_back_to_its_choice() {
    for o in SYSTEM_OPTIONS {
        for choice in 0..o.count {
            let cmds = scale_set_for(o.name, choice);
            if let Some((key, value)) = cmds.first() {
                assert_eq!(choice_from_scale_set(key, value), Some((o.name, choice)), "{} {choice}", o.name);
            }
        }
    }
    assert_eq!(scale_set_for("MaxAnisotropy", 3), vec![("MaxAnisotropy", "8".to_string())]);
    assert_eq!(scale_set_for("GameDetail", 0), vec![("PopulationAdjustment", "-40".to_string())]);
    assert_eq!(scale_set_for("TextureQuality", 2), vec![("TextureQuality", "0".to_string())]);
    assert_eq!(choice_from_scale_set("UseVsync", "FALSE"), Some(("VSync", 1)));
    assert_eq!(choice_from_scale_set("DynamicDecals", "TRUE"), None);
}

#[test]
fn console_commands_parse() {
    assert_eq!(parse_command("SCALE SET FXAA FALSE"), Command::ScaleSet("FXAA".into(), "FALSE".into()));
    assert_eq!(parse_command("SetRes 1600x900w"), Command::SetRes { width: 1600, height: 900, mode: Some('w') });
    assert_eq!(parse_command("setres 800x600"), Command::SetRes { width: 800, height: 600, mode: None });
    assert_eq!(parse_command("gamma 2.2"), Command::Gamma(2.2));
    assert!(matches!(parse_command("open Sanctuary_P"), Command::Other(_)));
}

#[test]
fn window_modes_follow_the_menu_order() {
    let mut w = WindowSettings::default();
    for mode in 0..3 {
        w.set_mode(mode);
        assert_eq!(w.mode(), mode);
    }
}

#[test]
fn the_resolution_list_holds_the_window_size() {
    let list = resolutions((1234, 567));
    assert!(list.contains(&(1234, 567)));
    let areas: Vec<u64> = list.iter().map(|&(w, h)| u64::from(w) * u64::from(h)).collect();
    assert!(areas.windows(2).all(|p| p[0] <= p[1]));
}

#[test]
fn mouse_scale_is_one_at_the_seed() {
    let mut s = Settings::seeded();
    assert_eq!(s.mouse_scale(), 1.0);
    s.profile.insert(ids::MOUSE_SENSITIVITY, ProfileValue::Int(seed_of(ids::MOUSE_SENSITIVITY) * 2));
    assert_eq!(s.mouse_scale(), 2.0);
}
