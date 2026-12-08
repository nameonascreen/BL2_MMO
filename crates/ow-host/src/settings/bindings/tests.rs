//! Lane R2-OPTIONS: bindings by action name and the rebinding text, with invented actions and keys.

use super::*;

fn sample() -> Bindings {
    let d = |a: &str, k: &str| DefaultBinding { action: a.into(), key: k.into() };
    Bindings { defaults: vec![d("TestForward", "W"), d("TestJump", "SpaceBar"), d("TestUse", "E")], moved: BTreeMap::new() }
}

#[test]
fn the_text_is_pairs_of_default_and_new() {
    assert_eq!(parse_rebinding(""), Vec::<(String, String)>::new());
    assert_eq!(parse_rebinding("W,Up,E,F"), vec![("W".into(), "Up".into()), ("E".into(), "F".into())]);
    assert_eq!(parse_rebinding("W,Up,Odd"), vec![("W".into(), "Up".into())], "an odd last name is dropped");
}

#[test]
fn a_rebinding_moves_actions_and_round_trips() {
    let mut b = sample();
    assert_eq!(b.actions_for_key("W"), vec!["TestForward"]);
    b.apply_rebinding("W,Up,SpaceBar,E,E,SpaceBar");
    assert_eq!(b.actions_for_key("Up"), vec!["TestForward"]);
    assert!(b.actions_for_key("W").is_empty());
    // A swap: jump and use trade keys.
    assert_eq!(b.actions_for_key("E"), vec!["TestJump"]);
    assert_eq!(b.actions_for_key("SpaceBar"), vec!["TestUse"]);
    assert_eq!(b.key_for_action("TestForward", false), Some("Up"));
    assert_eq!(b.key_for_action("TestForward", true), Some("W"));
    assert_eq!(b.rebinding_text(), "W,Up,SpaceBar,E,E,SpaceBar");
    b.apply_rebinding("");
    assert_eq!(b, sample(), "an empty text is the defaults");
}
