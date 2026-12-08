//! Lane V7-OPTIONS: the console commands the options script sends, applied to the live settings (no file: the live
//! state has no path in tests). One test, as the live state is process-wide.

use super::*;

#[test]
fn the_options_commands_reach_the_settings() {
    console_command("SCALE SET FXAA FALSE");
    assert!(!settings::current().fxaa());
    console_command("SCALE SET FXAA TRUE");
    assert!(settings::current().fxaa());
    console_command("SCALE SET TextureQuality 1");
    assert_eq!(settings::current().choice("TextureQuality"), Some(1));
    // An unconfirmed resolution changes the window now, not the saved one.
    let before = settings::current().window;
    console_command("SetRes 1600x900f");
    let (saved, now) = settings::with_live(|l| (l.saved.window, l.window_now));
    assert_eq!(saved, before);
    assert_eq!((now.width, now.height, now.mode()), (1600, 900, 0));
    console_command("SCALE SET ResX 1600");
    console_command("SCALE SET ResY 900");
    console_command("SCALE SET Fullscreen TRUE");
    let saved = settings::current().window;
    assert_eq!((saved.width, saved.height, saved.mode()), (1600, 900, 0));
    console_command("SCALE SET UseVsync FALSE");
    assert!(!settings::current().vsync());
    assert!(!settings::with_live(|l| l.vsync_now));
    assert!(console_command("SCALE SET NoSuchKey 1").contains("not applied"));
    assert!(console_command("open Somewhere").contains("not hosted"));
}
