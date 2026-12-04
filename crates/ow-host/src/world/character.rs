//! BL2_MMO fork (AI-assisted, Claude Code): which Vault Hunter the script player starts as.
//!
//! With no save game (the save format waits on decision D9), the controller's new-character path takes its class from
//! its own `DefaultPlayerCharacterClassName`: `GBXDefinition.GetDefinition(PlayerClassDefinition, that name)`, whose
//! `PawnArchetypePath` it then loads and spawns. A save would carry the class instead (`PlayerSaveGame.
//! PlayerClassDefinition`), and so would the character select. Here the host writes the chosen class's path into
//! that field on the play controller class's default object before the login, so the controller the login spawns
//! starts from it; everything after (the lookup, the pawn-data load, the spawn) is the game's own path. This stands in
//! for the character select, UNVERIFIED as engine behaviour.
//!
//! The choice: `OW_CHARACTER` (a short name below, a full `PlayerClassDefinition` path, or `default` for the class
//! default's own value); unset, Maya, the vertical slice's character (AGENTS.md, "Priority"). A path that names no
//! loadable `PlayerClassDefinition` is reported and the default is left as it is.

use ow_object::value::Value;
use ow_vm::api::Vm;
use ow_vm::error::VmError;

/// The short names, by the class definitions' object paths. Only Maya's path is used elsewhere in the project
/// (`ow_mission::bridge::PLAYER_CLASS_PATH`); the others are by name and checked against the packages at run time.
pub const CHARACTERS: &[(&str, &str)] = &[
    ("maya", ow_mission::bridge::PLAYER_CLASS_PATH),
    ("siren", ow_mission::bridge::PLAYER_CLASS_PATH),
    ("axton", "GD_Soldier.Character.CharClass_Soldier"),
    ("soldier", "GD_Soldier.Character.CharClass_Soldier"),
    ("salvador", "GD_Mercenary.Character.CharClass_Mercenary"),
    ("gunzerker", "GD_Mercenary.Character.CharClass_Mercenary"),
    ("zero", "GD_Assassin.Character.CharClass_Assassin"),
    ("assassin", "GD_Assassin.Character.CharClass_Assassin"),
    ("gaige", "GD_Tulip_Mechromancer.Character.CharClass_Mechromancer"),
    ("mechromancer", "GD_Tulip_Mechromancer.Character.CharClass_Mechromancer"),
    ("krieg", "GD_Lilac_PlayerClass.Character.CharClass_LilacPlayerClass"),
    ("psycho", "GD_Lilac_PlayerClass.Character.CharClass_LilacPlayerClass"),
];

/// The class path `choice` names: a short name, else the text itself when it has a package part; `None` for
/// `default`.
pub fn resolve(choice: &str) -> Option<String> {
    let c = choice.trim();
    if c.eq_ignore_ascii_case("default") {
        return None;
    }
    CHARACTERS
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(c))
        .map(|(_, p)| (*p).to_string())
        .or_else(|| c.contains('.').then(|| c.to_string()))
}

/// Writes the chosen class into the play controller class's default `DefaultPlayerCharacterClassName` (module
/// notes). Returns the report line.
pub fn choose(vm: &mut Vm, game: ow_object::ids::ObjRef) -> Result<String, VmError> {
    let choice = std::env::var("OW_CHARACTER").unwrap_or_else(|_| "maya".into());
    let Some(path) = resolve(&choice) else {
        return Ok(format!("character: the class default's own (OW_CHARACTER={choice})"));
    };
    let err = |m: String| VmError::Script { function: "the character choice".into(), message: m };
    // The class must load as a PlayerClassDefinition before anything is written.
    let parsed = ow_core::ObjectPath::parse(&path).map_err(|e| err(format!("{path:?}: {e}")))?;
    let found = vm.defs.find(&mut vm.space, &parsed);
    vm.log.extend(vm.defs.take_log());
    let Some(def) = found.map_err(VmError::Def)? else {
        return Ok(format!("character: {path} not found in the packages; the class default's own is kept"));
    };
    let def_class = ow_attr::eval::class_path(&vm.space, def);
    if !def_class.ends_with(".PlayerClassDefinition") {
        return Ok(format!("character: {path} is a {def_class}, not a PlayerClassDefinition; the default is kept"));
    }
    let gclass = vm.space.heap.get(game)?.class;
    let p = vm.space.prop(gclass, "PlayerControllerClass").ok_or_else(|| err("the game declares no PlayerControllerClass".into()))?;
    let Value::Class(Some(pc_class)) = vm.space.read(game, ow_object::ids::PropAddr::scalar(p))?.clone() else {
        return Err(err("the game's PlayerControllerClass is None".into()));
    };
    let pc_path = vm
        .space
        .classes
        .get_layout(pc_class)
        .map(|l| l.path().as_str().to_string())
        .ok_or_else(|| err("the play controller class has no layout".into()))?;
    let made = vm.defs.class_default(&mut vm.space, &pc_path);
    vm.log.extend(vm.defs.take_log());
    let defaults = made.map_err(VmError::Def)?;
    let p = vm
        .space
        .prop(pc_class, "DefaultPlayerCharacterClassName")
        .ok_or_else(|| err(format!("{pc_path} declares no DefaultPlayerCharacterClassName")))?;
    let addr = ow_object::ids::PropAddr::scalar(p);
    let before = match vm.space.read(defaults, addr)? {
        Value::Str(s) => s.to_string(),
        other => return Err(err(format!("DefaultPlayerCharacterClassName holds {}, not a string", other.kind_name()))),
    };
    vm.space.write(defaults, addr, Value::Str(path.as_str().into()))?;
    Ok(format!("character: {path} (OW_CHARACTER={choice}; the class default had {before:?})"))
}

#[cfg(test)]
mod tests {
    use super::resolve;

    #[test]
    fn short_names_paths_and_default() {
        assert_eq!(resolve("Maya").as_deref(), Some(ow_mission::bridge::PLAYER_CLASS_PATH));
        assert_eq!(resolve(" krieg ").as_deref(), Some("GD_Lilac_PlayerClass.Character.CharClass_LilacPlayerClass"));
        assert_eq!(resolve("Pkg.Group.Name").as_deref(), Some("Pkg.Group.Name"));
        assert_eq!(resolve("default"), None);
        assert_eq!(resolve("nobody"), None);
    }
}
