//! Lane R2-OPTIONS (BL2_MMO fork, AI-assisted, Claude Code): the keyboard bindings by the game's own action names,
//! and the key rebinding the options' keyboard page stores.
//!
//! **Defaults.** The game's PC devices (`GlobalsDefinition.InputDeviceCollection`, an `InputDeviceCollectionDefinition`:
//! its `PCInputDevices`, each device's `Buttons` with their `KeyName` and their press, tap and hold actions'
//! `ActionName`s, and its `Axes` with their `AxisName` and `ActionName`) give each action its default key, as the
//! keyboard page's own script reads them (`InitDeviceCollection`, `AddButtonBinding`, `GetActionNameForButton`). The
//! world thread reads them from the packages (`crate::menu::options`) and sets them here ([`set_defaults`]).
//!
//! **The rebinding text** (profile 149) is what the page's script builds when it is left (`OnPop`): for every action
//! whose key differs from its default, `default,new`, the pairs joined by commas; `SetKeyRebinding` then hands it to
//! the native `WillowPlayerInput.SetKeyRebindings` and stores it, and the reset button sends an empty text. So the text
//! is the whole difference from the defaults. How the native applies it is not read: here a pair moves the action(s)
//! whose default key is `default` to `new` (UNVERIFIED). Applied on the page's leaving and at start-up (the original
//! applies it in `SetSettingsFromProfile`).
//!
//! **Play** reads keys by these names: a key's engine name gives the actions bound to it now ([`actions_for_key`]),
//! and the play mode acts on the action names it implements (`crate::play`). With no defaults read (a run without the
//! world's packages), play keeps its own keys.

use std::collections::BTreeMap;
use std::sync::Mutex;

/// One action's default binding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DefaultBinding {
    pub action: String,
    pub key: String,
}

/// The defaults and the rebinding in effect.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Bindings {
    pub defaults: Vec<DefaultBinding>,
    /// Default key -> the key it was moved to.
    pub moved: BTreeMap<String, String>,
}

/// The pairs of a rebinding text (`default,new,default,new,...`); an odd last name is dropped, empty names skipped.
pub fn parse_rebinding(text: &str) -> Vec<(String, String)> {
    let names: Vec<&str> = text.split(',').map(str::trim).collect();
    names
        .chunks_exact(2)
        .filter(|p| !p[0].is_empty() && !p[1].is_empty())
        .map(|p| (p[0].to_string(), p[1].to_string()))
        .collect()
}

impl Bindings {
    /// Replaces the rebinding with `text`'s pairs (an empty text is the defaults).
    pub fn apply_rebinding(&mut self, text: &str) {
        self.moved = parse_rebinding(text).into_iter().filter(|(a, b)| !a.eq_ignore_ascii_case(b)).collect();
    }

    /// The rebinding text the page would build now (the moved pairs in the defaults' order).
    pub fn rebinding_text(&self) -> String {
        let mut out = Vec::new();
        let mut seen = std::collections::BTreeSet::new();
        for d in &self.defaults {
            if let Some(to) = self.moved.get(&d.key)
                && seen.insert(d.key.clone())
            {
                out.push(format!("{},{to}", d.key));
            }
        }
        out.join(",")
    }

    fn current_key<'a>(&'a self, default: &'a str) -> &'a str {
        self.moved.get(default).map_or(default, String::as_str)
    }

    /// An action's key: its default (`default` true) or the one it has now.
    pub fn key_for_action(&self, action: &str, default: bool) -> Option<&str> {
        let d = self.defaults.iter().find(|d| d.action.eq_ignore_ascii_case(action))?;
        Some(if default { d.key.as_str() } else { self.current_key(&d.key) })
    }

    /// BL2_MMO fork (decision 2026-12-16-01): every key an action has now (its defaults in order, each moved by the
    /// rebinding), gamepad keys included.
    pub fn keys_for_action(&self, action: &str) -> Vec<&str> {
        self.defaults
            .iter()
            .filter(|d| d.action.eq_ignore_ascii_case(action))
            .map(|d| self.current_key(&d.key))
            .collect()
    }

    /// The actions a key (engine name) is bound to now, in the defaults' order.
    pub fn actions_for_key(&self, key: &str) -> Vec<&str> {
        self.defaults
            .iter()
            .filter(|d| self.current_key(&d.key).eq_ignore_ascii_case(key))
            .map(|d| d.action.as_str())
            .collect()
    }
}

/// A keyboard key's engine name (public UE3 key names, as the game's device data spells them: `SpaceBar`,
/// `LeftShift`, `One`, `Underscore`; UNVERIFIED for keys the data does not name). `None` for a key with no name here.
pub fn key_name(code: winit::keyboard::KeyCode) -> Option<&'static str> {
    use winit::keyboard::KeyCode as K;
    const LETTERS: [&str; 26] =
        ["A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "M", "N", "O", "P", "Q", "R", "S", "T", "U", "V", "W", "X", "Y", "Z"];
    const LETTER_CODES: [K; 26] = [
        K::KeyA, K::KeyB, K::KeyC, K::KeyD, K::KeyE, K::KeyF, K::KeyG, K::KeyH, K::KeyI, K::KeyJ, K::KeyK, K::KeyL, K::KeyM,
        K::KeyN, K::KeyO, K::KeyP, K::KeyQ, K::KeyR, K::KeyS, K::KeyT, K::KeyU, K::KeyV, K::KeyW, K::KeyX, K::KeyY, K::KeyZ,
    ];
    if let Some(i) = LETTER_CODES.iter().position(|c| *c == code) {
        return Some(LETTERS[i]);
    }
    Some(match code {
        K::Digit1 => "One",
        K::Digit2 => "Two",
        K::Digit3 => "Three",
        K::Digit4 => "Four",
        K::Digit5 => "Five",
        K::Digit6 => "Six",
        K::Digit7 => "Seven",
        K::Digit8 => "Eight",
        K::Digit9 => "Nine",
        K::Digit0 => "Zero",
        K::Space => "SpaceBar",
        K::Tab => "Tab",
        K::Escape => "Escape",
        K::Enter | K::NumpadEnter => "Enter",
        K::Backspace => "BackSpace",
        K::ShiftLeft => "LeftShift",
        K::ShiftRight => "RightShift",
        K::ControlLeft => "LeftControl",
        K::ControlRight => "RightControl",
        K::AltLeft => "LeftAlt",
        K::AltRight => "RightAlt",
        K::ArrowUp => "Up",
        K::ArrowDown => "Down",
        K::ArrowLeft => "Left",
        K::ArrowRight => "Right",
        K::Minus => "Underscore",
        K::Equal => "Equals",
        K::Comma => "Comma",
        K::Period => "Period",
        K::Slash => "Slash",
        K::Semicolon => "Semicolon",
        K::Quote => "Quote",
        K::BracketLeft => "LeftBracket",
        K::BracketRight => "RightBracket",
        K::Backslash => "Backslash",
        K::Backquote => "Tilde",
        K::CapsLock => "CapsLock",
        K::Insert => "Insert",
        K::Delete => "Delete",
        K::Home => "Home",
        K::End => "End",
        K::PageUp => "PageUp",
        K::PageDown => "PageDown",
        _ => return None,
    })
}

/// Lane R3-MOVE: the action names the game's devices give the crouch key (read from the input actions'
/// `ActionName`s, decision R3-MOVE); play crouches on a key bound to any of them.
pub const CROUCH_ACTIONS: [&str; 1] = ["Crouch"];

/// Lane R3-MOVE: whether `action` is a crouch action ([`CROUCH_ACTIONS`]).
pub fn is_crouch_action(action: &str) -> bool {
    CROUCH_ACTIONS.iter().any(|a| a.eq_ignore_ascii_case(action))
}

static BINDINGS: Mutex<Option<Bindings>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut Option<Bindings>) -> R) -> R {
    let mut g = BINDINGS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    f(&mut g)
}

/// Sets the defaults read from the packages, with `rebinding` (profile 149's text) applied.
pub fn set_defaults(defaults: Vec<DefaultBinding>, rebinding: &str) {
    with(|b| {
        let mut n = Bindings { defaults, moved: BTreeMap::new() };
        n.apply_rebinding(rebinding);
        *b = Some(n);
    });
}

/// Whether the defaults were read.
pub fn have_bindings() -> bool {
    with(|b| b.as_ref().is_some_and(|b| !b.defaults.is_empty()))
}

/// Applies a rebinding text (`SetKeyRebindings`).
pub fn apply_rebinding(text: &str) {
    with(|b| {
        if let Some(b) = b.as_mut() {
            b.apply_rebinding(text);
        }
    });
}

/// `GetKeyForAction`: the action's default or current key.
pub fn key_for_action(action: &str, default: bool) -> Option<String> {
    with(|b| b.as_ref().and_then(|b| b.key_for_action(action, default).map(str::to_string)))
}

/// BL2_MMO fork (decision 2026-12-16-01): the keys an action has now (empty when the defaults were not read).
pub fn keys_for_action(action: &str) -> Vec<String> {
    with(|b| b.as_ref().map(|b| b.keys_for_action(action).into_iter().map(str::to_string).collect()).unwrap_or_default())
}

/// The actions bound to a key now (empty when the defaults were not read).
pub fn actions_for_key(key: &str) -> Vec<String> {
    with(|b| b.as_ref().map(|b| b.actions_for_key(key).into_iter().map(str::to_string).collect()).unwrap_or_default())
}

/// BL2_MMO fork: the actions whose default key is `key` (engine name) and that the rebinding moved elsewhere.
pub fn actions_for_default_key_moved(key: &str) -> Vec<String> {
    with(|b| {
        b.as_ref().map_or_else(Vec::new, |b| {
            b.defaults
                .iter()
                .filter(|d| d.key.eq_ignore_ascii_case(key) && !b.current_key(&d.key).eq_ignore_ascii_case(key))
                .map(|d| d.action.clone())
                .collect()
        })
    })
}

/// A copy of the bindings (report lines and tests).
pub fn bindings() -> Option<Bindings> {
    with(|b| b.clone())
}

#[cfg(test)]
mod tests;
