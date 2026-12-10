//! Lane R9-INVENTORY (BL2_MMO fork, AI-assisted, Claude Code). The inventory's menu actions in headless play
//! scripts: a segment named `inv key <Name>` presses and releases the engine key `<Name>` (`Enter`, `Left`, `Down`,
//! `Q`, ...) into the topmost movie on the world's next tick, through the same queue as the window's keys
//! (`crate::world::movies::push_window_key`). The StatusMenu's own script decides what the key does (its
//! `HandleInputKey`, the inventory panel's `NormalInputKey`: Enter or E starts an equip, Q drops, Left and Right move
//! between the panels, the arrows move the selection). Nothing here acts on the inventory itself. Decision:
//! [`crate::inventory::RECORD_R9`].

/// The keys a segment name asks for (`inv key <Name> [<Name> ...]`), in order; empty for any other segment.
pub fn keys_of(name: &str) -> Vec<String> {
    let mut words = name.split_whitespace();
    match (words.next(), words.next()) {
        (Some("inv"), Some("key")) => words.map(str::to_string).collect(),
        _ => Vec::new(),
    }
}

/// Lane R10-INVENTORY: whether a segment is `inv use`: one use of what the player is at (the window's E,
/// `crate::world::touch::request_use`; the game's own `WillowPlayerController.Use` decides what it does, a pickup's
/// pick-up among it).
pub fn asks_use(name: &str) -> bool {
    let mut w = name.split_whitespace();
    matches!((w.next(), w.next(), w.next()), (Some("inv"), Some("use"), None))
}

/// Carries out a play script segment's inventory keys (module documentation).
pub fn segment(name: &str) {
    if asks_use(name) {
        println!("inventory (R10-INVENTORY) script use");
        crate::world::touch::request_use();
        return;
    }
    for k in keys_of(name) {
        println!("inventory (R9-INVENTORY) script key {k}");
        crate::world::movies::push_window_key(&k, 0);
        crate::world::movies::push_window_key(&k, 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_inv_key_segments_press_keys() {
        assert_eq!(keys_of("inv key Enter"), vec!["Enter".to_string()]);
        assert_eq!(keys_of("inv key Left Down"), vec!["Left".to_string(), "Down".to_string()]);
        assert!(keys_of("inventory").is_empty());
        assert!(keys_of("inv drop").is_empty());
        assert!(asks_use("inv use") && !asks_use("inv use more") && !asks_use("inv key E") && !asks_use("use"));
    }
}
