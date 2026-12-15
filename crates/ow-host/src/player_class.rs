//! BL2_MMO fork (decision 2026-12-15-13; AI-assisted, Claude Code): the player's character class for the host's own
//! play side (movement numbers, first-person arms, holds, melee), the same class the script player starts as
//! (`world::character`): `OW_CHARACTER`, else the class the save handed over names, else Maya.

use std::sync::Mutex;

use ow_defs::DefStore;
use ow_object::heap::ObjectSpace;

/// The class definition path.
pub fn class_path() -> String {
    crate::world::character::chosen_class_path()
}

/// Whether the class is Maya's (the only class whose action skill, Phaselock, is ported).
pub fn is_maya() -> bool {
    class_path().eq_ignore_ascii_case(ow_assets::movement::pawn_data::MAYA_CLASS)
}

/// (class path, body class path) last resolved.
static BODY: Mutex<Option<(String, String)>> = Mutex::new(None);

/// The class's body class path (its pawn archetype's `BodyClass`), read once per class; Maya's when it does not read
/// (reported on stderr).
pub fn body_class(defs: &mut DefStore, space: &mut ObjectSpace) -> String {
    let class = class_path();
    if let Ok(g) = BODY.lock()
        && let Some((c, b)) = g.as_ref()
        && *c == class
    {
        return b.clone();
    }
    match ow_assets::movement::pawn_data::body_class_of(defs, space, &class) {
        Ok(body) => {
            if let Ok(mut g) = BODY.lock() {
                *g = Some((class, body.clone()));
            }
            body
        }
        Err(e) => {
            eprintln!("player class: the body class of {class} did not read here ({e}); Maya's is used");
            crate::weapon::view::BODY_CLASS.to_string()
        }
    }
}
