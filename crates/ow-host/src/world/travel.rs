//! Owner: BL2_MMO fork. Map travel requested by the game's script (AI-assisted, Claude Code).
//!
//! **What the script does** (read with `research/script_disasm.py`): `WillowPlayerController.openlArg(URL)` (the front
//! end's New Game ends with it) gives the destination to `WillowSeqAct_PrepareMapChangeFromDefinition.SetPersistentMap`
//! and calls `WorldInfo.ServerTravel` with the level dependency list's loader map; `ServerTravel` and
//! `GameInfo.ProcessServerTravel` (script) set `WorldInfo.NextURL`, which the engine acts on.
//!
//! **What this does:** `SetPersistentMap(Map)` (native, not read) keeps the map name; after each world tick, a
//! non-empty `WorldInfo.NextURL`, or a call of `WorldInfo.SeamlessTravel(URL, ...)` (kept), is a travel request: to the kept persistent map, else the URL's map part (before
//! `?`). The request names the character too: the local controller's `DefaultPlayerCharacterClassName` (what
//! `WillowGameInfo.StartNewGame` loads a new character from when there is no save). UNVERIFIED stand-in: the loader
//! map, the streaming and the seamless travel are not modelled.
//!
//! **Carrying it out** (lane R6-TRAVEL, decision `2026-12-09-03-in-process-level-travel-behind-a-loading-screen`): the
//! window changes level in the same process behind a loading screen (`crate::level_load`); what the new process used
//! to get through its environment (the character, the save, the map left) is handed over in-process ([`hand_over`],
//! read back with [`var`]). [`relaunch`] (the old way: start this program again on the destination, the window closes
//! and reopens) stays as the fallback the host takes when the in-process load fails.

use ow_object::ids::PropAddr;
use ow_object::value::Value;
use ow_vm::api::Vm;
use ow_vm::error::VmError;

/// The map `SetPersistentMap` named last, if any, and the URL `SeamlessTravel` was given, if it was called.
#[derive(Debug, Default)]
pub struct PersistentMap(pub Option<String>, pub Option<String>);

/// The map this process loaded (its `--map`, as given), set by the host after the load (BL2_MMO fork).
#[derive(Debug, Default)]
pub struct LoadedMap(pub String);

/// A travel the script asked for: the destination map and the character's class path, when known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TravelTo {
    pub map: String,
    pub character: Option<String>,
    /// The save file of the character the first local player has loaded (BL2_MMO fork, `saves::cached_file`): the
    /// new process loads it again, as the game keeps the loaded save across a travel.
    pub save: Option<std::path::PathBuf>,
    /// The map this process loaded, which the travel leaves (BL2_MMO fork: the destination's arrival station is the
    /// one leading back to it, `ow_assets::movement::sanctuary::travel_arrival`).
    pub from: Option<String>,
}

/// The engine's default map, the front end (`[URL] Map=MenuMap.umap` in the install's `DefaultEngine.ini`).
pub const DEFAULT_MAP: &str = "MenuMap";

/// Binds `SetPersistentMap` and installs the kept name.
pub fn register(vm: &mut Vm) -> Result<(), VmError> {
    if vm.service::<PersistentMap>().is_none() {
        vm.add_service(PersistentMap::default())?;
    }
    ow_combat::hit::bind_fn(vm, "WillowGame.WillowSeqAct_PrepareMapChangeFromDefinition.SetPersistentMap", |c| {
        let name = match c.arg(0)? {
            Value::Name(n) => c.vm.space.names.text(*n).to_string(),
            Value::Str(s) => s.to_string(),
            _ => String::new(),
        };
        if let Some(cell) = c.vm.service::<PersistentMap>() {
            cell.borrow_mut().0 = (!name.is_empty() && !name.eq_ignore_ascii_case("None")).then_some(name);
        }
        Ok(Value::None)
    })?;
    // WorldInfo.GetStreamingPersistentMapName(): the persistent map's name, which in this host is the map the process
    // loaded (`LoadedMap`; the host streams no persistent map of its own). As a string. UNVERIFIED that the native
    // strips nothing (an extension or a path), which the `--map` name does not carry anyway.
    ow_combat::hit::bind_fn(vm, "Engine.WorldInfo.GetStreamingPersistentMapName", |c| {
        let name = c.vm.service::<LoadedMap>().map(|m| m.borrow().0.clone()).unwrap_or_default();
        Ok(Value::string(&name))
    })?;
    // WorldInfo.IsPreparingMapChange(): whether a level change's packages are loading (stock UE3's meaning). The host
    // loads a map whole when it starts, so none is: false (UNVERIFIED stand-in).
    ow_combat::hit::bind_fn(vm, "Engine.WorldInfo.IsPreparingMapChange", |_| Ok(Value::Bool(false)))?;
    // WorldInfo.SeamlessTravel(URL, bAbsolute, MapPackageGuid): not read; the travel is carried out by the host from
    // its URL, kept here (`ProcessServerTravel` clears `NextURL` after a seamless travel; UNVERIFIED stand-in).
    ow_combat::hit::bind_fn(vm, "Engine.WorldInfo.SeamlessTravel", |c| {
        let url = match c.arg(0)? {
            Value::Str(s) => s.to_string(),
            _ => String::new(),
        };
        if let Some(cell) = c.vm.service::<PersistentMap>() {
            cell.borrow_mut().1 = Some(url);
        }
        Ok(Value::None)
    })?;
    // WillowGameInfo.TravelToStation(StationDefinition, optional bool) (BL2_MMO fork, no record): the destination
    // station's level (`TravelStationDefinition.StationLevelName`, its definition loaded first) is asked for as a
    // travel, as `SeamlessTravel` is (the host changes to that map, `crate::level_load`; the arrival is the station leading back to the map
    // left, `ow_assets::movement::sanctuary::travel_arrival`). The level transitions' and the fast travel's script ends
    // here (`InitiateTravel`). The station itself, the loading screen and the co-op countdown are not modelled.
    // UNVERIFIED.
    ow_combat::hit::bind_fn(vm, "WillowGame.WillowGameInfo.TravelToStation", |c| {
        let Value::Object(Some(station)) = c.arg(0)?.clone() else { return Ok(Value::None) };
        if c.vm.defs.is_unloaded(&c.vm.space, station) {
            let _ = c.vm.defs.ensure_loaded(&mut c.vm.space, station);
            let log = c.vm.defs.take_log();
            c.vm.log.extend(log);
        }
        let level = match read(c.vm, station, "StationLevelName") {
            Some(Value::Name(n)) => c.vm.space.names.text(n).to_string(),
            Some(Value::Str(s)) => s.to_string(),
            _ => String::new(),
        };
        if level.is_empty() || level.eq_ignore_ascii_case("None") {
            return Err(ow_core::NotYet::not_read("WillowGameInfo.TravelToStation: a station without a level name", "docs/fork/FORK_NOTES.md").into());
        }
        if let Some(cell) = c.vm.service::<PersistentMap>() {
            let mut m = cell.borrow_mut();
            m.0 = Some(level.clone());
            m.1 = Some(level);
        }
        Ok(Value::None)
    })?;
    // PlayerController.ClientTravel(URL, TravelType, bSeamless, MapPackageGuid) (BL2_MMO fork, decision 2026-12-15-09;
    // stock UE3 behaviour, not read in this executable): the client is sent to `URL`. The host has no server, so the
    // URL is a travel request like `SeamlessTravel`'s: its map part (before `?`). A URL with no map part (the quit to
    // the title screen sends `?closed`) is the engine's default map, the install's `[URL] Map` (`MenuMap`), as a
    // closed connection takes a UE3 client there. UNVERIFIED stand-in.
    ow_combat::hit::bind_fn(vm, "Engine.PlayerController.ClientTravel", |c| {
        let url = match c.arg(0)? {
            Value::Str(s) => s.to_string(),
            _ => String::new(),
        };
        let map = url.split('?').next().unwrap_or_default().trim().to_string();
        let map = if map.is_empty() { DEFAULT_MAP.to_string() } else { map };
        if let Some(cell) = c.vm.service::<PersistentMap>() {
            let mut m = cell.borrow_mut();
            m.0 = Some(map.clone());
            m.1 = Some(map);
        }
        Ok(Value::None)
    })?;
    // Actor.GetPackageGuid(PackageName): not read; the travel tells clients the map's package GUID, and this standalone
    // world has no clients: the zero GUID (UNVERIFIED stand-in).
    ow_combat::hit::bind_fn(vm, "Engine.Actor.GetPackageGuid", |c| {
        Ok(c.vm.function(c.function).and_then(|d| d.result.as_ref()).map_or(Value::None, |r| c.vm.space.classes.zero_value(&r.kind)))
    })
}

fn read(vm: &Vm, o: ow_object::ids::ObjRef, name: &str) -> Option<Value> {
    let class = vm.space.heap.get(o).ok()?.class;
    let p = vm.space.prop(class, name)?;
    vm.space.read(o, PropAddr::scalar(p)).ok().cloned()
}

/// The travel the world asks for after a tick (module notes), if any.
pub fn pending(vm: &Vm) -> Option<TravelTo> {
    let actors = vm.service::<ow_world::actors::Actors>()?;
    let (wi, pc) = {
        let a = actors.try_borrow().ok()?;
        (a.world_info()?, a.local_players().first().copied())
    };
    let (kept, seamless) = vm.service::<PersistentMap>().map(|m| (m.borrow().0.clone(), m.borrow().1.clone())).unwrap_or_default();
    let url = match (read(vm, wi, "NextURL"), seamless) {
        (Some(Value::Str(s)), _) if !s.is_empty() => s.to_string(),
        (_, Some(u)) => u,
        _ => return None,
    };
    let map = kept.unwrap_or_else(|| url.split('?').next().unwrap_or_default().to_string());
    if map.is_empty() {
        return None;
    }
    let save = crate::world::saves::cached_file(vm, 0);
    // With a loaded save, the character is the save's class (BL2_MMO fork: the new process spawns the pawn from it
    // before the save load applies; a body built for another class would need the rebuild that is not ported).
    let from_save = save.as_deref().and_then(crate::world::saves::class_of_file);
    let character = from_save.or_else(|| {
        pc.and_then(|pc| match read(vm, pc, "DefaultPlayerCharacterClassName") {
            Some(Value::Str(s)) if !s.is_empty() => Some(s.to_string()),
            _ => None,
        })
    });
    let from = vm.service::<LoadedMap>().map(|m| m.borrow().0.clone()).filter(|m| !m.is_empty());
    Some(TravelTo { map, character, save, from })
}

/// What a travel hands to the next level in this process (lane R6-TRAVEL): `OW_CHARACTER`, the save file
/// ([`crate::world::saves::SAVE_FILE_ENV`]) and the map left (`ow_assets::movement::sanctuary::TRAVEL_FROM_ENV`), the
/// values [`relaunch`] puts in the new process's environment.
static HANDED_OVER: std::sync::Mutex<Vec<(&'static str, Option<String>)>> = std::sync::Mutex::new(Vec::new());

/// Hands `t`'s character, save and map left to the next level loaded in this process (lane R6-TRAVEL), as [`relaunch`]
/// sets them for a new process: a character or save the travel does not name keeps the one before, the map left is
/// always replaced (none when the travel names none).
pub fn hand_over(t: &TravelTo) {
    merge(&mut HANDED_OVER.lock().unwrap_or_else(std::sync::PoisonError::into_inner), t);
}

/// [`hand_over`] on a list of settings.
fn merge(h: &mut Vec<(&'static str, Option<String>)>, t: &TravelTo) {
    let mut set = |name: &'static str, value: Option<String>, keep: bool| {
        if keep && value.is_none() {
            return;
        }
        h.retain(|(n, _)| *n != name);
        h.push((name, value));
    };
    set("OW_CHARACTER", t.character.clone(), true);
    set(crate::world::saves::SAVE_FILE_ENV, t.save.as_ref().map(|p| p.display().to_string()), true);
    set(ow_assets::movement::sanctuary::TRAVEL_FROM_ENV, t.from.clone(), false);
}

/// The value of setting `name` (one [`hand_over`] sets) for this level: the in-process travel's when one handed it over
/// (`None` there means unset), else the environment's (lane R6-TRAVEL).
pub fn var(name: &str) -> Option<String> {
    let h = HANDED_OVER.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    lookup(&h, name).unwrap_or_else(|| std::env::var(name).ok())
}

/// The handed-over value of `name`: `Some(value)` when a travel set it, `None` when none did.
fn lookup(h: &[(&'static str, Option<String>)], name: &str) -> Option<Option<String>> {
    h.iter().find(|(n, _)| *n == name).map(|(_, v)| v.clone())
}

/// Starts this program again on the travel's map (the same arguments, `--map` replaced or added, `OW_CHARACTER` set
/// to the character), for the window to exit after. The new process is a child of this one only until this exits.
pub fn relaunch(t: &TravelTo) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("this program's path: {e}"))?;
    let args = travel_args(std::env::args().skip(1).collect(), &t.map);
    let mut cmd = std::process::Command::new(exe);
    cmd.args(&args);
    if let Some(c) = &t.character {
        cmd.env("OW_CHARACTER", c);
    }
    if let Some(f) = &t.save {
        cmd.env(crate::world::saves::SAVE_FILE_ENV, f);
    }
    match &t.from {
        Some(from) => cmd.env(ow_assets::movement::sanctuary::TRAVEL_FROM_ENV, from),
        None => cmd.env_remove(ow_assets::movement::sanctuary::TRAVEL_FROM_ENV),
    };
    // BL2_MMO fork, Windows: when this run's output goes to a file (a batch file's log), the new process is detached
    // from the console, so closing the console after this process exits does not end it; it keeps writing to the same
    // file. With the output on a console it stays attached (a detached process has no console to print to).
    #[cfg(windows)]
    {
        use std::io::IsTerminal;
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        if !std::io::stdout().is_terminal() {
            cmd.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
        }
    }
    cmd.spawn().map(|_| ()).map_err(|e| format!("starting {}: {e}", t.map))
}

/// `args` with the value after `--map` replaced by `map`, or `--map map` added when there is none.
pub fn travel_args(mut args: Vec<String>, map: &str) -> Vec<String> {
    match args.iter().position(|a| a == "--map") {
        Some(i) if i + 1 < args.len() => args[i + 1] = map.to_string(),
        _ => {
            args.retain(|a| a != "--map");
            args.push("--map".into());
            args.push(map.to_string());
        }
    }
    args
}

#[cfg(test)]
mod tests {
    use super::travel_args;

    fn v(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn a_travel_hands_over_what_it_names_and_keeps_the_rest() {
        use super::{TravelTo, lookup, merge};
        let from = ow_assets::movement::sanctuary::TRAVEL_FROM_ENV;
        let save = crate::world::saves::SAVE_FILE_ENV;
        let t = |c: Option<&str>, s: Option<&str>, f: Option<&str>| TravelTo {
            map: "Next_P".into(),
            character: c.map(str::to_string),
            save: s.map(std::path::PathBuf::from),
            from: f.map(str::to_string),
        };
        let mut h = Vec::new();
        assert_eq!(lookup(&h, "OW_CHARACTER"), None);
        merge(&mut h, &t(Some("GD_Test.Class_A"), Some("/tmp/x/Save0001.sav"), Some("First_P")));
        assert_eq!(lookup(&h, "OW_CHARACTER"), Some(Some("GD_Test.Class_A".into())));
        assert_eq!(lookup(&h, save), Some(Some("/tmp/x/Save0001.sav".into())));
        assert_eq!(lookup(&h, from), Some(Some("First_P".into())));
        merge(&mut h, &t(None, None, None));
        assert_eq!(lookup(&h, "OW_CHARACTER"), Some(Some("GD_Test.Class_A".into())));
        assert_eq!(lookup(&h, save), Some(Some("/tmp/x/Save0001.sav".into())));
        assert_eq!(lookup(&h, from), Some(None));
    }

    #[test]
    fn the_map_argument_is_replaced_or_added() {
        assert_eq!(travel_args(v(&["--game", "G", "--map", "Menu", "--x"]), "Next_P"), v(&["--game", "G", "--map", "Next_P", "--x"]));
        assert_eq!(travel_args(v(&["--game", "G"]), "Next_P"), v(&["--game", "G", "--map", "Next_P"]));
        assert_eq!(travel_args(v(&["--game", "G", "--map"]), "Next_P"), v(&["--game", "G", "--map", "Next_P"]));
    }
}
