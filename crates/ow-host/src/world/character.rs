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
/// The class the choice below names, as a path (Maya's for `default` or an unknown short name).
pub fn chosen_class_path() -> String {
    let choice = super::travel::var("OW_CHARACTER").or_else(save_class).unwrap_or_else(|| "maya".into());
    resolve(&choice).unwrap_or_else(|| ow_mission::bridge::PLAYER_CLASS_PATH.to_string())
}

pub fn choose(vm: &mut Vm, game: ow_object::ids::ObjRef) -> Result<String, VmError> {
    // BL2_MMO fork (decision 2026-12-15-13): with no `OW_CHARACTER`, a save handed over (`saves::SAVE_FILE_ENV`, the
    // save the front end or a travel loads) names the class: its `PlayerClassDefinition` (field 1), as the save load
    // itself would. Maya only when there is neither.
    let choice = super::travel::var("OW_CHARACTER") // R6-TRAVEL: handed over in-process
        .or_else(save_class)
        .unwrap_or_else(|| "maya".into());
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

/// The class path of the save handed over (field 1 of its message), when there is one and it reads.
fn save_class() -> Option<String> {
    let file = super::travel::var(super::saves::SAVE_FILE_ENV)?;
    let bytes = std::fs::read(file).ok()?;
    let message = ow_save::proto::Message::parse(&ow_save::sav::read(&bytes).ok()?).ok()?;
    message.text(ow_save::model::CLASS).filter(|p| p.contains('.'))
}

/// `WillowGlobals.GetDefaultPlayerSaveGame(CharacterName)`: the save a new character starts from (`LoadGame "default
/// <name>"`, run by the front end when there is no save). Not read; stand-in (UNVERIFIED): the playable class whose
/// `CharacterNameId.CharacterName` is `name` (any case; the paths in [`CHARACTERS`], loaded as needed) gives a new
/// `PlayerSaveGame` from the class defaults with `PlayerClassDefinition` set to it and `SaveGameId` -1 (the new-character
/// mark `WillowGameInfo.StartNewGame` tests); every other field keeps its default. An unknown name gives None (the
/// script then reports the load as failed).
pub fn default_player_save_game(c: &mut ow_vm::api::NativeCall<'_>) -> Result<Value, VmError> {
    let name = match c.arg(0)? {
        Value::Str(s) => s.to_string(),
        _ => String::new(),
    };
    let mut paths: Vec<&str> = CHARACTERS.iter().map(|(_, p)| *p).collect();
    paths.dedup();
    let mut found = None;
    for path in paths {
        let Ok(parsed) = ow_core::ObjectPath::parse(path) else { continue };
        let def = c.vm.defs.find(&mut c.vm.space, &parsed);
        c.vm.log.extend(c.vm.defs.take_log());
        let Ok(Some(def)) = def else { continue };
        if character_name(c.vm, def).is_some_and(|n| n.eq_ignore_ascii_case(name.trim())) {
            found = Some(def);
            break;
        }
    }
    let Some(def) = found else { return Ok(Value::Object(None)) };
    let class = c.vm.find_class("WillowGame.PlayerSaveGame")?;
    let save = ow_vm::interp::instantiate_from_defaults(c.vm, class)?;
    let set = |vm: &mut Vm, field: &str, v: Value| -> Result<(), VmError> {
        let p = vm.space.prop(class, field).ok_or_else(|| VmError::Script {
            function: "GetDefaultPlayerSaveGame".into(),
            message: format!("PlayerSaveGame declares no {field}"),
        })?;
        vm.space.write(save, ow_object::ids::PropAddr::scalar(p), v)?;
        Ok(())
    };
    set(c.vm, "PlayerClassDefinition", Value::Object(Some(def)))?;
    set(c.vm, "SaveGameId", Value::Int(-1))?;
    Ok(Value::Object(Some(save)))
}

/// The playable classes in the order the character select lists them: the base game's four in their release order,
/// then the two DLC classes (UNVERIFIED: the game's own sort is not read).
pub const UI_ORDER: &[&str] = &[
    "GD_Soldier.Character.CharClass_Soldier",
    ow_mission::bridge::PLAYER_CLASS_PATH,
    "GD_Mercenary.Character.CharClass_Mercenary",
    "GD_Assassin.Character.CharClass_Assassin",
    "GD_Tulip_Mechromancer.Character.CharClass_Mechromancer",
    "GD_Lilac_PlayerClass.Character.CharClass_LilacPlayerClass",
];

/// `WillowGlobals.GetUISortedValidPlayerNameIdentifiers(out Identifiers, bool)`: not read; stand-in (UNVERIFIED): the
/// `CharacterNameId` of each class of [`UI_ORDER`] that loads from the install (a DLC class the install lacks is left
/// out), in that order. The flag is not read.
pub fn ui_sorted_player_name_identifiers(c: &mut ow_vm::api::NativeCall<'_>) -> Result<Value, VmError> {
    let mut out = Vec::new();
    for path in UI_ORDER {
        let Ok(parsed) = ow_core::ObjectPath::parse(path) else { continue };
        let def = c.vm.defs.find(&mut c.vm.space, &parsed);
        c.vm.log.extend(c.vm.defs.take_log());
        let Ok(Some(def)) = def else { continue };
        if c.vm.defs.is_unloaded(&c.vm.space, def) {
            let _ = c.vm.defs.ensure_loaded(&mut c.vm.space, def);
        }
        let class = c.vm.space.heap.get(def)?.class;
        let Some(p) = c.vm.space.prop(class, "CharacterNameId") else { continue };
        if let Value::Object(Some(id)) = c.vm.space.read(def, ow_object::ids::PropAddr::scalar(p))?.clone() {
            out.push(Value::Object(Some(id)));
        }
    }
    c.set_out(0, Value::Array(std::rc::Rc::new(out)))?;
    Ok(Value::None)
}

/// The four words of a `SaveGuid` struct (`A`..`D`), by field name.
fn guid_words(vm: &Vm, v: &Value) -> Option<(ow_object::ids::StructId, Vec<(usize, i32)>)> {
    let Value::Struct(s) = v else { return None };
    let layout = vm.space.classes.struct_layout(s.ty)?;
    let words = layout
        .fields()
        .filter_map(|(slot, _)| match s.fields.get(slot as usize) {
            Some(Value::Int(i)) => Some((slot as usize, *i)),
            _ => None,
        })
        .collect();
    Some((s.ty, words))
}

fn save_guid(vm: &Vm, save: ow_object::ids::ObjRef) -> Option<(ow_object::ids::PropId, Value)> {
    let class = vm.space.heap.get(save).ok()?.class;
    let p = vm.space.prop(class, "SaveGuid")?;
    Some((p, vm.space.read(save, ow_object::ids::PropAddr::scalar(p)).ok()?.clone()))
}

/// `WillowPlayerController.GenerateSaveGameGuid(save)` (NATIVE_SAVE_LOAD.md): when the save's `SaveGuid` is all zeros,
/// a new GUID is written and the answer is true; otherwise false and nothing changes. The new words come from the
/// clock and a per-run counter (unique for the run, as the script needs; the game's generator is not modelled).
pub fn generate_save_game_guid(c: &mut ow_vm::api::NativeCall<'_>) -> Result<Value, VmError> {
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let Value::Object(Some(save)) = c.arg(0)?.clone() else { return Ok(Value::Bool(false)) };
    let Some((prop, old)) = save_guid(c.vm, save) else { return Ok(Value::Bool(false)) };
    let Some((ty, words)) = guid_words(c.vm, &old) else { return Ok(Value::Bool(false)) };
    if words.iter().any(|(_, w)| *w != 0) {
        return Ok(Value::Bool(false));
    }
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64);
    let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let mut x = nanos ^ n.rotate_left(32) ^ 0x9E37_79B9_7F4A_7C15;
    let Value::Struct(sv) = &old else { return Ok(Value::Bool(false)) };
    let mut fields = sv.fields.to_vec();
    for (slot, _) in &words {
        // splitmix64 steps: four well-mixed words.
        x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = x;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        fields[*slot] = Value::Int(z as i32);
    }
    c.vm.space.write(save, ow_object::ids::PropAddr::scalar(prop), Value::structure(ty, fields))?;
    Ok(Value::Bool(true))
}

/// `WillowPlayerController.AreSaveGuidsEqual(a, b)` (NATIVE_SAVE_LOAD.md): true when both saves exist and all four
/// words of their `SaveGuid` match.
pub fn are_save_guids_equal(c: &mut ow_vm::api::NativeCall<'_>) -> Result<Value, VmError> {
    let (Value::Object(Some(a)), Value::Object(Some(b))) = (c.arg(0)?.clone(), c.arg(1)?.clone()) else {
        return Ok(Value::Bool(false));
    };
    let words = |vm: &Vm, o| save_guid(vm, o).and_then(|(_, v)| guid_words(vm, &v)).map(|(_, w)| w);
    Ok(Value::Bool(matches!((words(c.vm, a), words(c.vm, b)), (Some(x), Some(y)) if x == y)))
}

/// A `PlayerClassDefinition`'s `CharacterNameId.CharacterName`.
fn character_name(vm: &mut Vm, def: ow_object::ids::ObjRef) -> Option<String> {
    let read = |vm: &mut Vm, o: ow_object::ids::ObjRef, n: &str| -> Option<Value> {
        if vm.defs.is_unloaded(&vm.space, o) {
            let _ = vm.defs.ensure_loaded(&mut vm.space, o);
        }
        let class = vm.space.heap.get(o).ok()?.class;
        let p = vm.space.prop(class, n)?;
        vm.space.read(o, ow_object::ids::PropAddr::scalar(p)).ok().cloned()
    };
    let Some(Value::Object(Some(id))) = read(vm, def, "CharacterNameId") else { return None };
    match read(vm, id, "CharacterName")? {
        Value::Str(s) => Some(s.to_string()),
        _ => None,
    }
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
