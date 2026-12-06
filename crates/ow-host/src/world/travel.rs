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
//! map, the streaming and the seamless travel are not modelled; the host carries the request out by starting itself
//! again on the destination (`crate::play`), so the window closes and reopens.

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
    // travel, as `SeamlessTravel` is (the host restarts on that map; the arrival is the station leading back to the map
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
    fn the_map_argument_is_replaced_or_added() {
        assert_eq!(travel_args(v(&["--game", "G", "--map", "Menu", "--x"]), "Next_P"), v(&["--game", "G", "--map", "Next_P", "--x"]));
        assert_eq!(travel_args(v(&["--game", "G"]), "Next_P"), v(&["--game", "G", "--map", "Next_P"]));
        assert_eq!(travel_args(v(&["--game", "G", "--map"]), "Next_P"), v(&["--game", "G", "--map", "Next_P"]));
    }
}
