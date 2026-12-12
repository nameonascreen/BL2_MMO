//! Lane V7-HUD: the HUD's write plan and change check, with invented values (rule 9).

use super::*;

fn find<'a>(calls: &'a [Call], target: &str, op: &str) -> Vec<&'a Call> {
    calls.iter().filter(|c| c.target == target && c.op == op).collect()
}

fn set_value(calls: &[Call], target: &str, member: &str) -> Option<Ext> {
    calls
        .iter()
        .find(|c| c.target == target && c.op == "set" && c.a == Ext::String(member.into()))
        .and_then(|c| c.b.clone())
}

#[test]
fn bars_run_from_frame_one_full_to_frame_one_hundred_empty() {
    assert_eq!(bar_frame(1.0), 1.0);
    assert_eq!(bar_frame(0.0), 100.0);
    assert_eq!(bar_frame(0.5), 51.0); // 1 + round(49.5)
    assert_eq!(bar_frame(2.0), 1.0);
    assert_eq!(bar_frame(-1.0), 100.0);
    assert_eq!(bar_frame(f64::NAN), 100.0);
}

#[test]
fn pool_texts_round_to_the_nearest_integer() {
    assert_eq!(pool_text(250.4), "250");
    assert_eq!(pool_text(250.6), "251");
    assert_eq!(pool_text(0.0), "0");
}

#[test]
fn the_ammo_text_has_no_break_spaces_around_the_slash() {
    let t = ammo_text(&Ammo { magazine: 12, magazine_size: 20, reserve: 340 });
    assert_eq!(t, "12\u{a0}/\u{a0}340");
}

#[test]
fn health_and_shield_drive_their_bars_and_texts() {
    let calls = plan(&HudInputs { health: Some((75.0, 100.0)), shield: Some((10.4, 40.0)), ..Default::default() });
    let health = format!("{P1}.health");
    assert_eq!(find(&calls, &health, "gotoAndStop")[0].a, Ext::Number(bar_frame(0.75)));
    assert_eq!(set_value(&calls, &format!("{health}.health_disp"), "text"), Some(Ext::String("75".into())));
    assert_eq!(set_value(&calls, &health, "_visible"), Some(Ext::Bool(true)));
    let shield = format!("{P1}.shield");
    assert_eq!(find(&calls, &shield, "gotoAndStop")[0].a, Ext::Number(bar_frame(10.4 / 40.0)));
    assert_eq!(set_value(&calls, &format!("{shield}.shield_disp"), "text"), Some(Ext::String("10".into())));
}

#[test]
fn a_shield_of_no_capacity_shows_the_none_label() {
    let calls = plan(&HudInputs { shield: Some((0.0, 0.0)), ..Default::default() });
    let shield = format!("{P1}.shield");
    assert_eq!(find(&calls, &shield, "gotoAndStop")[0].a, Ext::String("none".into()));
}

#[test]
fn what_has_no_input_is_hidden_or_left_alone() {
    let calls = plan(&HudInputs::default());
    for clip in ["health", "shield", "bullets"] {
        assert_eq!(set_value(&calls, &format!("{P1}.{clip}"), "_visible"), Some(Ext::Bool(false)), "{clip}");
    }
    // No weapon type: the crosshair keeps the movie's own frames; no yaw: the compass is not written.
    assert!(calls.iter().all(|c| !c.target.contains("crosshairs") && !c.target.contains("minimap")));
}

#[test]
fn ammo_drives_the_bullets_panel_when_given() {
    let a = Ammo { magazine: 5, magazine_size: 10, reserve: 77 };
    let calls = plan(&HudInputs { ammo: Some(a), weapon_type: Some("pistol".into()), ..Default::default() });
    let bullets = format!("{P1}.bullets");
    assert_eq!(find(&calls, &bullets, "gotoAndStop")[0].a, Ext::Number(bar_frame(0.5)));
    assert_eq!(set_value(&calls, &format!("{bullets}.bullet_c"), "text"), Some(Ext::String(ammo_text(&a))));
    assert_eq!(find(&calls, &format!("{P1}.crosshairs.outer"), "gotoAndStop")[0].a, Ext::Number(3.0));
    assert_eq!(find(&calls, &format!("{P1}.crosshairs.outer.weapon"), "gotoAndStop")[0].a, Ext::Number(9.0));
    assert_eq!(find(&calls, &format!("{bullets}.bullet_icon"), "gotoAndStop")[0].a, Ext::Number(3.0));
    // A type whose frames were not read leaves the crosshair alone.
    let other = plan(&HudInputs { weapon_type: Some("sniper".into()), ..Default::default() });
    assert!(other.iter().all(|c| !c.target.contains("crosshairs")));
}

#[test]
fn the_compass_turns_with_the_view() {
    assert_eq!(wrap180(180.0), -180.0);
    assert_eq!(wrap180(-90.0), -90.0);
    assert_eq!(wrap180(270.0), -90.0);
    assert_eq!(yaw_degrees(16384), 90.0);
    // Facing north (yaw 0): "N" at the top edge's middle, plus the offset.
    assert_eq!(north_marker(0.0), (twip(-16.0), twip(-48.0 - 18.800003051757812)));
    // Facing east (yaw 90, world +Y): north is to the left, on the left edge.
    let (x, y) = north_marker(90.0);
    assert_eq!((x, y), (twip(-58.0 - 16.0), twip(-18.800003051757812)));
    let calls = plan(&HudInputs { view_yaw: Some(16384), ..Default::default() });
    assert_eq!(set_value(&calls, &format!("{MINIMAP}.mapPlaceholder"), "_rotation"), Some(Ext::Number(-90.0)));
    assert_eq!(set_value(&calls, &format!("{MINIMAP}.north"), "_x"), Some(Ext::Number(x)));
    assert_eq!(set_value(&calls, &format!("{MINIMAP}.DirArrow"), "_rotation"), Some(Ext::Number(0.0)));
}

#[test]
fn twips_round_down() {
    assert_eq!(twip(1.04), 1.0);
    assert_eq!(twip(1.05), 1.05);
    assert_eq!(twip(-1.01), -1.05);
}

#[test]
fn only_changed_writes_are_sent_and_a_new_movie_starts_over() {
    let mut d = HudDriver::default();
    let (a, b) = ((1, 0), (2, 0));
    let i = HudInputs { health: Some((50.0, 100.0)), view_yaw: Some(0), ..Default::default() };
    let first = d.changes(a, &i);
    assert_eq!(first.len(), plan(&i).len());
    assert!(d.changes(a, &i).is_empty(), "a still HUD sends nothing");
    let moved = HudInputs { health: Some((40.0, 100.0)), ..i.clone() };
    let second = d.changes(a, &moved);
    assert_eq!(second.len(), 2, "the bar frame and the text: {second:?}");
    assert_eq!(d.changes(b, &moved).len(), plan(&moved).len());
}

#[test]
fn the_movie_is_painted_over_the_frame_as_premultiplied_alpha() {
    // A 2 x 1 movie (opaque red, half-transparent premultiplied white) over a 4 x 2 grey frame.
    let src = [255, 0, 0, 255, 128, 128, 128, 128];
    let mut dst = vec![100u8; 4 * 2 * 4];
    for px in dst.chunks_mut(4) {
        px[3] = 255;
    }
    composite(&mut dst, 4, 2, &src, 2, 1);
    assert_eq!(&dst[0..4], &[255, 0, 0, 255]);
    assert_eq!(&dst[8..12], &[177, 177, 177, 255]); // 128 + 100 * 127 / 255
    assert_eq!(&dst[16..20], &[255, 0, 0, 255], "the second row samples the same movie row");
}

#[test]
fn the_root_goes_to_the_label_of_the_stage_ratio() {
    assert_eq!(root_label(1280, 720), "16_9");
    assert_eq!(root_label(1024, 768), "4_3");
    assert_eq!(root_label(1280, 800), "16_9");
    let calls = plan(&HudInputs::default());
    assert_eq!(calls[0], Call { target: "_level1".into(), op: "gotoAndStop", a: Ext::String("16_9".into()), b: None });
}

#[test]
fn clips_without_input_are_hidden_whatever_the_inputs() {
    for i in [HudInputs::default(), HudInputs { health: Some((1.0, 2.0)), view_yaw: Some(5), ..Default::default() }] {
        let calls = plan(&i);
        for clip in HIDDEN_WITHOUT_INPUT {
            assert_eq!(set_value(&calls, &format!("{P1}.{clip}"), "_visible"), Some(Ext::Bool(false)), "{clip}");
        }
    }
}

// Lane R7-POLISH: the grenade panel from the grenade pool (invented counts).
#[test]
fn the_grenade_panel_shows_the_pool_and_hides_without_one() {
    let calls = plan(&HudInputs { grenades: Some((2, 3.0)), ..Default::default() });
    assert_eq!(set_value(&calls, GRENADES, "_visible"), Some(Ext::Bool(true)));
    assert_eq!(find(&calls, GRENADES, "gotoAndStop")[0].a, Ext::Number(bar_frame(2.0 / 3.0)));
    assert_eq!(set_value(&calls, &format!("{GRENADES}.grenadesDisp"), "text"), Some(Ext::String("2\u{a0}/\u{a0}3".into())));
    for none in [None, Some((0, 0.0))] {
        let calls = plan(&HudInputs { grenades: none, ..Default::default() });
        assert_eq!(set_value(&calls, GRENADES, "_visible"), Some(Ext::Bool(false)), "{none:?}");
        assert!(find(&calls, GRENADES, "gotoAndStop").is_empty());
    }
    assert_eq!(grenade_text(0, 5.9), "0\u{a0}/\u{a0}5");
}

#[test]
fn the_level_is_zero_padded_and_the_xp_bar_takes_its_percent_frame() {
    let calls = plan(&HudInputs { level: Some(7), xp: Some(0.5), ..Default::default() });
    let text = format!("{calls:?}");
    assert!(text.contains("levelClassMod.level") && text.contains("\"07\""), "{text}");
    assert!(text.contains("xpbar"), "{text}");
    assert_eq!(super::xp_frame(0.0), 1.0);
    assert_eq!(super::xp_frame(0.504), 50.0);
    assert_eq!(super::xp_frame(1.0), 100.0);
}
