//! Owner: BL2_MMO fork (AI-assisted, Claude Code). The game's save manager over the player's own `.sav` files
//! (maintainer decision 2026-12-05-01: the fork reads and writes real BL2 saves). The file format is
//! `ow_save::sav` / `ow_save::proto`; what the fields mean, as far as checked, is `ow_save::model`.
//!
//! NATIVE_SAVE_LOAD.md, "WillowSaveGameManager natives": the natives are thin front ends over a platform storage
//! object, and its implementer checklist (a cache keyed by controller id; `SaveGame` writes and fires `OnSaveComplete`;
//! `BeginLoadGame` / `EndLoadGame` return the loaded object and fire `OnLoadComplete`) is what this follows.
//!
//! **Where the saves are:** `OW_SAVE_DIR` when set; else, on Windows, the folder under
//! `%USERPROFILE%\Documents\My Games\Borderlands 2\WillowGame\SaveData` holding the most recently written `.sav`
//! (one folder per Steam account). None found: an empty list, and nothing is written.
//!
//! **What this host does (UNVERIFIED stand-ins, by the natives' names and the script that calls them):**
//! - `WillowGlobals.GetWillowSaveGameManager()`: one `WillowSaveGameManager` made from its class defaults.
//! - `GetSaveGameList(ControllerId, PS3UserNum, Prefix)`: the paths of `<Prefix>*.sav` in the folder, by name.
//! - `BeginGetSaveGameDataFromList(ControllerId, Files, PS3UserNum, bCrossTitle)`: each file read
//!   ([`ow_save::model::SaveSummary`]) into a `PlayerSaveData` (class path and the character name its class
//!   definition gives, level, experience, playthroughs, the player's name, file id, date, play time, teleporter,
//!   path; `bIsUnloadedDlcCharacter` when the class does not load, as a DLC class does not while the host scans only
//!   `CookedPCConsole`); a file that does not read is left out and counted. `OnListLoadComplete(true)` is then called at once (the
//!   game's is asynchronous). `EndGetSaveGameDataFromList` gives the list.
//! - `BeginLoadGame(ControllerId, File, PS3UserNum)`: reads the file, sets `AsyncResult[ControllerId]` (2 read, 4 no
//!   file, 3 a file that does not read: what script `GetResult` returns and `OnLoadSaveGame` tests) and calls
//!   `OnLoadComplete` with whether it read.
//!   `EndLoadGame(ControllerId, Info, Behavior)`: a new `PlayerSaveGame` from the class defaults with the checked
//!   fields set (class, level, experience, playthroughs, the player's name in `UIPreferences`, `SaveGameId`,
//!   `LastSavedDate`), cached for the controller (`FinishSaveGameLoad` reads it back). **Not loaded yet:** skills, items, weapons, missions, challenges and the rest stay at their
//!   defaults, so a loaded character starts with its level and name but nothing else of its progress.
//! - `SaveGame(ControllerId, Save, File, PS3UserNum)`: the message the file was loaded from (or an empty one for a new
//!   character), the checked fields set from the object, written back. Every field this host does not model is kept
//!   as the file had it. Before the first overwrite of a file in a run, the old file is copied to `<file>.owbak`; the
//!   written file is read back, and one that does not give the message back is replaced by that copy.
//!   `OnSaveComplete` is then called.
//! - **Travel** (BL2_MMO fork): a travel starts this program again on the new map (`travel::relaunch`) with the loaded
//!   character's save file in `OW_SAVE_FILE`; the new process loads it into controller 0's cache the first time the
//!   cache is asked for, so the map's `WillowPlayerController.LoadCachedSaveGame` applies it, as the game keeps the
//!   loaded save in memory across a travel.
//! - The cache (`Get/Has/SetCachedPlayerSaveGame`, `ClearCache`) per controller id, `Get/SetNumSaveGames`, and the two
//!   display strings (`GetHumanReadableStringFromSaveDateString`: `yyyy-mm-dd hh:mm`; `...FromTimePlayed`: `h:mm`).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use ow_object::ids::{ObjRef, PropAddr};
use ow_object::layout::PropKind;
use ow_object::value::Value;
use ow_save::proto::{Message, Wire};
use ow_vm::api::{NativeCall, Vm};
use ow_vm::error::VmError;

/// The save manager's state for the run.
#[derive(Debug, Default)]
pub struct Saves {
    manager: Option<ObjRef>,
    dir: Option<PathBuf>,
    num: BTreeMap<i32, i32>,
    cached: BTreeMap<i32, ObjRef>,
    listed: Vec<Value>,
    /// The file a load read last, with its message, until `EndLoadGame` takes it.
    pending: Option<(PathBuf, Message)>,
    /// Each loaded `PlayerSaveGame`'s file and message (what `SaveGame` writes back over).
    loaded: BTreeMap<ObjRef, (PathBuf, Message)>,
    backed_up: BTreeSet<PathBuf>,
    /// The save file a travel handed over (`SAVE_FILE_ENV`), loaded and cached for controller 0 the first time the
    /// cache is asked for, until then.
    handed_over: Option<PathBuf>,
    /// Per loaded save, the repeated fields one of whose entries named an object the install does not hold: they are
    /// not written back, so the file keeps them as they were (`progress`).
    partial: BTreeSet<(ObjRef, u32)>,
    /// Per controller, the level and experience the pre-load fixup read from the save (`GetExpLevelLoadedFromSavedGame`,
    /// `GetExpPointsLoadedFromSavedGame`).
    loaded_values: BTreeMap<ObjRef, (i32, i32)>,
    /// The level-cap upgrade packs the install carries (`level_cap_packs`), set by [`set_game_dir`].
    level_cap_packs: usize,
    /// What the manager did, for the run report.
    pub counts: BTreeMap<String, usize>,
}

impl Saves {
    fn count(&mut self, k: impl Into<String>) {
        *self.counts.entry(k.into()).or_default() += 1;
    }

    /// Report lines (`saves ...`).
    pub fn lines(&self) -> Vec<String> {
        let mut out = vec![format!(
            "saves: folder {}",
            self.dir.as_ref().map_or_else(|| "not found".to_string(), |d| d.display().to_string())
        )];
        for (k, n) in &self.counts {
            out.push(format!("saves {k} x{n}"));
        }
        out
    }
}

/// The save folder (module notes).
pub fn save_dir() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os("OW_SAVE_DIR") {
        return Some(PathBuf::from(d));
    }
    let home = std::env::var_os("USERPROFILE")?;
    let root = Path::new(&home).join("Documents").join("My Games").join("Borderlands 2").join("WillowGame").join("SaveData");
    let mut best: Option<(std::time::SystemTime, PathBuf)> = None;
    for e in std::fs::read_dir(&root).ok()?.flatten() {
        let dir = e.path();
        if !dir.is_dir() {
            continue;
        }
        for f in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let p = f.path();
            if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("sav"))
                && let Ok(t) = f.metadata().and_then(|m| m.modified())
                && best.as_ref().is_none_or(|(b, _)| t > *b)
            {
                best = Some((t, dir.clone()));
            }
        }
    }
    best.map(|(_, d)| d)
}

fn service(vm: &Vm) -> Result<std::rc::Rc<std::cell::RefCell<Saves>>, VmError> {
    vm.service::<Saves>().ok_or_else(|| VmError::Script { function: "saves".into(), message: "the saves service is not installed".into() })
}

/// BL2_MMO fork, HOST STAND-IN (decision 2026-12-12-06): the arrival at the starting station `def` (a travel station
/// definition), from `FastTravelStationsLookup.GetStartingTravelStation`, which both load paths reach for the primary
/// player before the first spawn's `ResurrectPlayer` (`LoadPlayerSaveGame` and the default save, both through
/// `ApplyVisitedTeleporterData`). The level's station of that definition, else the level's fast-travel station (a save
/// from another map: the host loads the map it was asked for), gets `SetStationActivatedState(true, true, false)`,
/// which makes it the respawn checkpoint (`ReplacePreviouslyActivatedStation`). Observed live (SLICE_WORLD_PLACEMENT.md
/// 1e, 2026-11-12): after a load the replication info's checkpoint was the saved station's destination and Maya stood
/// on its first exit point. Which native does that at load is not read (UNVERIFIED). Without it the first spawn finds
/// no active station and takes the nearest New-U, outside Sanctuary's gate. A station already active is left alone.
fn arrive_at_starting_station(vm: &mut Vm, def: ObjRef) -> Result<(), VmError> {
    let named = travel_stations(vm)
        .into_iter()
        .find(|&st| matches!(read(vm, st, "TravelDefinition"), Some(Value::Object(Some(d))) if d == def));
    let Some(st) = named.or_else(|| level_fast_travel_station(vm)) else { return Ok(()) };
    if matches!(read(vm, st, "bIsCurrentlyActive"), Some(Value::Bool(true))) {
        return Ok(());
    }
    if std::env::var_os("OW_STATION_TRACE").is_some() {
        eprintln!("station trace: arriving at the starting station {}", ow_attr::eval::class_path(&vm.space, st));
    }
    let f = vm.find_function("WillowGame.TravelStation.SetStationActivatedState")?;
    vm.call(f, Some(st), vec![Value::Bool(true), Value::Bool(true), Value::Bool(false)])?;
    Ok(())
}

/// The level's placed travel stations (`WillowGame.TravelStation` and its subclasses), in actor order.
fn travel_stations(vm: &mut Vm) -> Vec<ObjRef> {
    let Ok(ts) = vm.find_class("WillowGame.TravelStation") else { return Vec::new() };
    let list = ow_world::actors::actors_of(vm)
        .ok()
        .and_then(|a| a.try_borrow().ok().map(|a| a.list().to_vec()))
        .unwrap_or_default();
    list.into_iter()
        .filter(|&o| vm.space.heap.get(o).is_ok_and(|x| vm.space.classes.is_child_of(x.class, ts)))
        .collect()
}

/// The level's first fast-travel station, if it places one (host stand-in for the saved station, decision
/// 2026-12-12-06).
fn level_fast_travel_station(vm: &mut Vm) -> Option<ObjRef> {
    let ft = vm.find_class("WillowGame.FastTravelStation").ok()?;
    travel_stations(vm).into_iter().find(|&o| vm.space.heap.get(o).is_ok_and(|x| vm.space.classes.is_child_of(x.class, ft)))
}

pub(crate) fn read(vm: &Vm, o: ObjRef, name: &str) -> Option<Value> {
    let class = vm.space.heap.get(o).ok()?.class;
    let p = vm.space.prop(class, name)?;
    vm.space.read(o, PropAddr::scalar(p)).ok().cloned()
}

pub(crate) fn write(vm: &mut Vm, o: ObjRef, name: &str, v: Value) -> Result<(), VmError> {
    let class = vm.space.heap.get(o)?.class;
    if let Some(p) = vm.space.prop(class, name) {
        vm.space.write(o, PropAddr::scalar(p), v)?;
    }
    Ok(())
}

fn int_arg(c: &NativeCall<'_>, i: usize) -> i32 {
    match c.arg(i) {
        Ok(Value::Int(n)) => *n,
        Ok(Value::Byte(b)) => i32::from(*b),
        _ => 0,
    }
}

fn str_arg(c: &NativeCall<'_>, i: usize) -> String {
    match c.arg(i) {
        Ok(Value::Str(s)) => s.to_string(),
        _ => String::new(),
    }
}

/// Calls the manager's delegate `name` (a `__<name>__Delegate` property) with `args`, when it is bound.
fn fire(vm: &mut Vm, manager: ObjRef, name: &str, args: Vec<Value>) -> Result<(), VmError> {
    let Some(Value::Delegate(Some(d))) = read(vm, manager, &format!("__{name}__Delegate")) else { return Ok(()) };
    let target = d.object.unwrap_or(manager);
    let fname = vm.space.names.text(d.function).to_string();
    let (class, state) = {
        let o = vm.space.heap.get(target)?;
        (o.class, o.state)
    };
    if let Some(f) = vm.find_method(class, &fname, state)? {
        vm.call(f, Some(target), args)?;
    }
    Ok(())
}

/// A struct of the type a property's kind names (an array's element type for an array), its fields by name set.
pub(crate) fn build_struct(vm: &Vm, kind: &PropKind, values: &[(&str, Value)]) -> Option<Value> {
    let ty = match kind {
        PropKind::Struct(t) => *t,
        PropKind::Array(inner) => match inner.as_ref() {
            PropKind::Struct(t) => *t,
            _ => return None,
        },
        _ => return None,
    };
    let Value::Struct(zero) = vm.space.classes.zero_value(&PropKind::Struct(ty)) else { return None };
    let layout = vm.space.classes.struct_layout(ty)?;
    let mut fields = zero.fields.clone();
    for (name, v) in values {
        if let Some((slot, _)) = layout.fields().find(|(_, d)| vm.space.names.text(d.name).eq_ignore_ascii_case(name)) {
            if let Some(f) = fields.get_mut(slot as usize) {
                *f = v.clone();
            }
        }
    }
    Some(Value::structure(ty, fields))
}

pub(crate) fn prop_kind(vm: &Vm, o: ObjRef, name: &str) -> Option<PropKind> {
    let class = vm.space.heap.get(o).ok()?.class;
    let p = vm.space.prop(class, name)?;
    vm.space.classes.decl(p).map(|d| d.kind.clone())
}

/// The class definition at `path`, loaded, and the character name its `CharacterNameId` gives.
fn class_def(vm: &mut Vm, path: &str) -> (Option<ObjRef>, String) {
    let Ok(parsed) = ow_core::ObjectPath::parse(path) else { return (None, String::new()) };
    let found = vm.defs.find(&mut vm.space, &parsed);
    vm.log.extend(vm.defs.take_log());
    let Ok(Some(def)) = found else { return (None, String::new()) };
    let _ = vm.defs.ensure_loaded(&mut vm.space, def);
    let name = match read(vm, def, "CharacterNameId") {
        Some(Value::Object(Some(id))) => {
            let _ = vm.defs.ensure_loaded(&mut vm.space, id);
            match read(vm, id, "CharacterName") {
                Some(Value::Str(s)) => s.to_string(),
                _ => String::new(),
            }
        }
        _ => String::new(),
    };
    (Some(def), name)
}

fn manager(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let svc = service(c.vm)?;
    if let Some(m) = svc.borrow().manager {
        return Ok(Value::Object(Some(m)));
    }
    let class = c.vm.find_class("WillowGame.WillowSaveGameManager")?;
    let m = ow_vm::interp::instantiate_from_defaults(c.vm, class)?;
    svc.borrow_mut().manager = Some(m);
    Ok(Value::Object(Some(m)))
}

fn file_id(path: &Path) -> i32 {
    path.file_stem()
        .and_then(|s| s.to_str())
        .map(|s| s.trim_start_matches(|ch: char| !ch.is_ascii_digit()))
        .and_then(|d| i32::from_str_radix(d, 16).ok())
        .unwrap_or(-1)
}

/// A save's `PlayerSaveData` fields (the list's and `EndLoadGame`'s `LoadInfo.CharacterData`), `file` its path as given.
fn save_data_values(
    file: &str,
    path: &std::path::Path,
    s: &ow_save::model::SaveSummary,
    def: Option<ObjRef>,
    character: &str,
) -> Vec<(&'static str, Value)> {
    let id = if s.save_id > 0 { s.save_id } else { file_id(path) };
    vec![
        ("ExpPoints", Value::Int(s.exp)),
        ("SaveGameFileId", Value::Int(id)),
        ("LastSaveDate", Value::string(&s.last_saved)),
        ("TotalPlayTime", Value::Int(s.play_time)),
        ("LastVisitedTeleporter", Value::string(&s.teleporter)),
        ("PlaythroughsCompleted", Value::Int(s.playthroughs_completed)),
        ("UICharacterName", Value::string(&s.name)),
        ("ExpLevel", Value::Int(s.level)),
        ("CharacterName", Value::string(character)),
        ("PlayerClassDefName", Value::string(&s.class)),
        ("FilePath", Value::string(file)),
        // A class the install's scanned packages do not hold (a DLC class: the host does not scan the DLC folders
        // yet) marks the save as an unloaded DLC character, which the script refuses to load.
        ("bIsUnloadedDlcCharacter", Value::Bool(def.is_none())),
    ]
}

fn get_save_game_list(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let prefix = str_arg(c, 2);
    let svc = service(c.vm)?;
    let dir = svc.borrow().dir.clone();
    let mut files: Vec<String> = Vec::new();
    if let Some(dir) = dir {
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let p = e.path();
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_string();
            if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("sav"))
                && name.to_ascii_lowercase().starts_with(&prefix.to_ascii_lowercase())
            {
                files.push(p.display().to_string());
            }
        }
    }
    files.sort();
    svc.borrow_mut().count(format!("listed {} save files", files.len()));
    Ok(Value::Array(std::rc::Rc::new(files.iter().map(|f| Value::string(f)).collect())))
}

fn begin_get_data(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let Some(me) = c.this else { return Ok(Value::None) };
    let files: Vec<String> = match c.arg(1)? {
        Value::Array(a) => a.iter().filter_map(|v| if let Value::Str(s) = v { Some(s.to_string()) } else { None }).collect(),
        _ => Vec::new(),
    };
    let kind = prop_kind(c.vm, me, "SaveDataLoadedFromList");
    let svc = service(c.vm)?;
    let mut list = Vec::new();
    for f in files {
        let path = PathBuf::from(&f);
        let summary = std::fs::read(&path)
            .map_err(|e| e.to_string())
            .and_then(|b| ow_save::sav::read(&b).map_err(|e| e.to_string()))
            .and_then(|m| Message::parse(&m).map_err(|e| e.to_string()))
            .map(|m| ow_save::model::SaveSummary::of(&m));
        let s = match summary {
            Ok(s) => s,
            Err(e) => {
                svc.borrow_mut().count(format!("a save that does not read left out: {e}"));
                continue;
            }
        };
        let (def, character) = class_def(c.vm, &s.class);
        let Some(kind) = &kind else { break };
        let v = build_struct(c.vm, kind, &save_data_values(&f, &path, &s, def, &character));
        if let Some(v) = v {
            list.push(v);
        }
    }
    svc.borrow_mut().count(format!("read {} saves for the list", list.len()));
    if let Some(kind @ PropKind::Array(_)) = &kind {
        let arr = Value::Array(std::rc::Rc::new(list.clone()));
        let _ = kind;
        write(c.vm, me, "SaveDataLoadedFromList", arr)?;
    }
    svc.borrow_mut().listed = list;
    fire(c.vm, me, "OnListLoadComplete", vec![Value::Bool(true)])?;
    Ok(Value::None)
}

fn begin_load(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let Some(me) = c.this else { return Ok(Value::Bool(false)) };
    let file = str_arg(c, 1);
    let svc = service(c.vm)?;
    let path = PathBuf::from(&file);
    let path = if path.is_absolute() || path.exists() {
        path
    } else {
        svc.borrow().dir.as_ref().map_or(path.clone(), |d| d.join(&path))
    };
    let read = std::fs::read(&path)
        .map_err(|e| e.to_string())
        .and_then(|b| ow_save::sav::read(&b).map_err(|e| e.to_string()))
        .and_then(|m| Message::parse(&m).map_err(|e| e.to_string()));
    let missing = !path.exists();
    let ok = match read {
        Ok(m) => {
            svc.borrow_mut().pending = Some((path.clone(), m));
            svc.borrow_mut().count("loaded a save file");
            true
        }
        Err(e) => {
            svc.borrow_mut().count(format!("a save load failed: {e}"));
            false
        }
    };
    // The result the script's `GetResult(ControllerId)` reads back (`AsyncResult[ControllerId]`): 2 a load, 4 no such
    // file, 3 a file that does not read (the three cases `WillowPlayerController.OnLoadSaveGame` tells apart).
    let result = if ok { 2 } else if missing { 4 } else { 3 };
    let id = u32::try_from(int_arg(c, 0)).unwrap_or(0);
    let class = c.vm.space.heap.get(me)?.class;
    if let Some(p) = c.vm.space.prop(class, "AsyncResult")
        && c.vm.space.classes.decl(p).is_some_and(|d| u32::try_from(d.array_dim).is_ok_and(|n| id < n.max(1)))
    {
        c.vm.space.write(me, PropAddr::element(p, id), Value::Int(result))?;
    }
    fire(c.vm, me, "OnLoadComplete", vec![Value::Bool(ok)])?;
    Ok(Value::Bool(ok))
}

fn end_load(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let svc = service(c.vm)?;
    let Some((path, m)) = svc.borrow_mut().pending.take() else { return Ok(Value::Object(None)) };
    let s = ow_save::model::SaveSummary::of(&m);
    let (def, character) = class_def(c.vm, &s.class);
    // The out `LoadInfo`: its `CharacterData` the file's list entry. `WillowPlayerController.OnLoadSaveGame` reads
    // `CharacterData.FilePath`: after a load it saves the character to that path plus ".bak" (the game's own backup
    // copy; the loaded file itself is not rewritten), and after a failed read it loads that ".bak" instead.
    let load_info = c.vm.function(c.function).and_then(|d| d.params.get(1)).map(|p| p.kind.clone());
    let data_kind = match load_info {
        Some(PropKind::Struct(ty)) => c.vm.space.classes.struct_layout(ty).and_then(|layout| {
            layout
                .fields()
                .find(|(_, d)| c.vm.space.names.text(d.name).eq_ignore_ascii_case("CharacterData"))
                .map(|(_, d)| (ty, d.kind.clone()))
        }),
        _ => None,
    };
    if let Some((ty, data_kind)) = data_kind {
        let file = path.display().to_string();
        if let Some(data) = build_struct(c.vm, &data_kind, &save_data_values(&file, &path, &s, def, &character))
            && let Some(info) = build_struct(c.vm, &PropKind::Struct(ty), &[("CharacterData", data)])
        {
            c.set_out(1, info)?;
        }
    }
    let id = int_arg(c, 0);
    let save = make_save_game(c.vm, path, m, id)?;
    Ok(Value::Object(Some(save)))
}

/// A `PlayerSaveGame` from the save file at `path` (its message `m`), cached for controller `id` (module notes).
fn make_save_game(vm: &mut Vm, path: PathBuf, m: Message, id: i32) -> Result<ObjRef, VmError> {
    let s = ow_save::model::SaveSummary::of(&m);
    let class = vm.find_class("WillowGame.PlayerSaveGame")?;
    let save = ow_vm::interp::instantiate_from_defaults(vm, class)?;
    let (def, _) = class_def(vm, &s.class);
    let svc = service(vm)?;
    write(vm, save, "PlayerClassDefinition", Value::Object(def))?;
    write(vm, save, "ExpLevel", Value::Int(s.level))?;
    write(vm, save, "ExpPoints", Value::Int(s.exp))?;
    write(vm, save, "PlaythroughsCompleted", Value::Int(s.playthroughs_completed))?;
    write(vm, save, "SaveGameId", Value::Int(if s.save_id > 0 { s.save_id } else { file_id(&path) }))?;
    write(vm, save, "LastSavedDate", Value::string(&s.last_saved))?;
    write(vm, save, "TotalPlayTime", Value::Int(s.play_time))?;
    // The stations: where Continue starts (`FrontendGFxMovie.LaunchSaveGameEx` travels to the last visited station's
    // level, through `ApplyVisitedTeleporterData`).
    write_text(vm, save, "LastVisitedTeleporter", &s.teleporter)?;
    let visited = m.texts(ow_save::model::VISITED_TELEPORTERS);
    if let Some(PropKind::Array(inner)) = prop_kind(vm, save, "VisitedTeleporters") {
        let items: Vec<Value> = visited.iter().filter_map(|t| text_value(vm, &inner, t)).collect();
        write(vm, save, "VisitedTeleporters", Value::Array(std::rc::Rc::new(items)))?;
    }
    // BL2_MMO fork (decision 2026-12-17-01): the playthrough last played (`ClientPublishCachedSaveGameToPRI` makes it
    // the world's current playthrough).
    if let Some(n) = m.varint(ow_save::model::LAST_PLAYTHROUGH_NUMBER) {
        write(vm, save, "LastPlaythroughNumber", Value::Int(n as i32))?;
    }
    // BL2_MMO fork (decision 2026-12-16-04): the discovered world areas (`ApplyDiscoveredWorldAreaData` copies them to
    // the controller, and the map pages read them for their fog of war).
    if let Some(kind) = prop_kind(vm, save, "WorldDiscoveryList") {
        let mut items = Vec::new();
        for w in m.all(ow_save::model::WORLD_DISCOVERY_LIST) {
            let Wire::Bytes(b) = w else { continue };
            let Ok(entry) = Message::parse(b) else { continue };
            let name = Value::Name(vm.space.names.intern(&entry.text(1).unwrap_or_default()));
            let uncovered = Value::Bool(entry.varint(2).unwrap_or(0) != 0);
            if let Some(v) = build_struct(vm, &kind, &[("DiscoveryName", name), ("HasBeenUncovered", uncovered)]) {
                items.push(v);
            }
        }
        write(vm, save, "WorldDiscoveryList", Value::array(items))?;
    }
    if let Some(Value::Struct(_)) = read(vm, save, "UIPreferences")
        && let Some(kind) = prop_kind(vm, save, "UIPreferences")
        && let Some(v) = build_struct(vm, &kind, &[("CharacterName", Value::string(&s.name))])
    {
        // Only the name is set; the struct's other fields keep the class defaults' zero.
        write(vm, save, "UIPreferences", v)?;
    }
    load_progress(vm, save, &m)?;
    continue_playthrough(vm, &m)?;
    let weapons = load_weapons(vm, save, &m)?;
    svc.borrow_mut().count(format!("save weapons into WeaponData: {} of {}", weapons.0, weapons.1));
    svc.borrow_mut().loaded.insert(save, (path, m));
    // The loaded save is the controller's cached one from here: `FinishSaveGameLoad` reads it back through
    // `GetCachedSaveGame` without setting it (UNVERIFIED: that the native caches it is read from that use).
    svc.borrow_mut().cached.insert(id, save);
    svc.borrow_mut().count("made a PlayerSaveGame from a save (level, class, name, skills, missions, ammo, slots, money, weapons; not items)");
    Ok(save)
}

/// BL2_MMO fork, HOST STAND-IN (decision 2026-12-17-01): the playthrough the front end would launch. In the game the
/// main menu publishes the save to the menu level's replication info (`ClientPublishCachedSaveGameToPRI`:
/// `SetCurrentPlaythrough(LastPlaythroughNumber)` on a menu level), the player confirms it (`LaunchSaveGame`, which sets
/// it again), and the gameplay level's `WillowGameInfo.PreBeginPlay` copies `CurrentPlaythrough` from the old
/// replication info. The host starts in the level without the menu, so the gameplay replication info takes the save's
/// last playthrough directly, held to the playthroughs the save has unlocked (`PlaythroughsCompleted`; UNVERIFIED
/// clamp). Only while it is still 0, so a choice made in the session stands.
fn continue_playthrough(vm: &mut Vm, m: &Message) -> Result<(), VmError> {
    let Some(last) = m.varint(ow_save::model::LAST_PLAYTHROUGH_NUMBER) else { return Ok(()) };
    let unlocked = m.varint(ow_save::model::PLAYTHROUGHS_COMPLETED).unwrap_or(0);
    let pt = last.min(unlocked) as i32;
    let Some(wi) = vm.service::<ow_world::actors::Actors>().and_then(|a| a.try_borrow().ok().and_then(|a| a.world_info()))
    else {
        return Ok(());
    };
    let Some(Value::Object(Some(gri))) = read(vm, wi, "GRI") else { return Ok(()) };
    if pt > 0 && matches!(read(vm, gri, "CurrentPlaythrough"), Some(Value::Int(0))) {
        write(vm, gri, "CurrentPlaythrough", Value::Int(pt))?;
        if std::env::var_os("OW_PLAYTHROUGH_TRACE").is_some() {
            eprintln!("playthrough trace: the save's last playthrough {last} (unlocked {unlocked}) -> {pt}");
        }
    }
    Ok(())
}

// ------------------------------------------------------------------------------------------------- progress
//
// The character's progress the save carries and this host loads (BL2_MMO fork; field meanings in `ow_save::model`):
/// BL2_MMO fork (decision 2026-12-14-11): the save's packed weapons (field 54) into `PlayerSaveGame.WeaponData`, as the
/// original's save loading unpacks them: each serial decoded and its asset-library indices resolved
/// (`crate::world::serials`, decision 2026-12-14-07) into a `WeaponSaveGameData`. That is a `WeaponDefinitionData`
/// (type, balance, manufacturer, grade, the nine parts, prefix, title, game stage, unique id), the entry's `QuickSlot`
/// and its `Mark`. A weapon whose type or balance does not resolve is left out, as the script's
/// `ValidateWeaponDefinition` would refuse it. Returns (written, packed). The script's `ApplyWeaponSaveGameData` does the
/// rest.
fn load_weapons(vm: &mut Vm, save: ObjRef, m: &Message) -> Result<(usize, usize), VmError> {
    let packed = ow_save::model::packed(m, ow_save::model::PACKED_WEAPONS);
    if packed.is_empty() {
        return Ok((0, 0));
    }
    let Some(PropKind::Array(inner)) = prop_kind(vm, save, "WeaponData") else { return Ok((0, packed.len())) };
    let PropKind::Struct(entry_ty) = inner.as_ref().clone() else { return Ok((0, packed.len())) };
    let Some(PropKind::Struct(def_ty)) = member_kind(vm, entry_ty, "WeaponDefinitionData") else { return Ok((0, packed.len())) };
    let mut libs = match super::serials::Libraries::open(&mut vm.defs, &mut vm.space) {
        Ok(l) => l,
        Err(e) => {
            note(vm, &format!("save weapons: the asset libraries did not open: {e}"));
            return Ok((0, packed.len()));
        }
    };
    let mut out = Vec::new();
    for p in &packed {
        let w = match libs.weapon(&mut vm.defs, &mut vm.space, p) {
            Ok(w) => w,
            Err(e) => {
                note(vm, &format!("save weapons: a serial did not decode: {e}"));
                continue;
            }
        };
        let (Some(ty), Some(bal)) = (w.weapon_type.clone(), w.balance.clone()) else { continue };
        // BL2_MMO fork (decision 2026-12-15-08): each definition is loaded with the objects it names directly, as the
        // engine's load of an object loads its imports (a part's `Material` among them); the weapon natives the
        // script then calls read those and never load themselves.
        let obj = |vm: &mut Vm, path: Option<String>| {
            Value::Object(path.and_then(|p| find_object(vm, &p)).inspect(|o| load_references(vm, *o)))
        };
        let mut fields: Vec<(String, Value)> = vec![
            ("WeaponTypeDefinition".into(), obj(vm, Some(ty))),
            ("BalanceDefinition".into(), obj(vm, Some(bal))),
            ("ManufacturerDefinition".into(), obj(vm, w.manufacturer.clone())),
            ("ManufacturerGradeIndex".into(), Value::Int(w.grade as i32)),
            ("GameStage".into(), Value::Int(w.game_stage as i32)),
            ("UniqueId".into(), Value::Int(w.unique_id as i32)),
        ];
        for (slot, path) in &w.parts {
            fields.push((format!("{slot}PartDefinition"), obj(vm, Some(path.clone()))));
        }
        let refs: Vec<(&str, Value)> = fields.iter().map(|(n, v)| (n.as_str(), v.clone())).collect();
        let Some(def) = build_struct(vm, &PropKind::Struct(def_ty), &refs) else { continue };
        let Some(entry) = build_struct(
            vm,
            &PropKind::Struct(entry_ty),
            &[
                ("WeaponDefinitionData", def),
                ("QuickSlot", Value::Byte(u8::try_from(p.quick_slot).unwrap_or(0))),
                ("Mark", Value::Byte(u8::try_from(p.mark).unwrap_or(0))),
            ],
        ) else {
            continue;
        };
        out.push(entry);
    }
    let n = out.len();
    write(vm, save, "WeaponData", Value::Array(std::rc::Rc::new(out)))?;
    Ok((n, packed.len()))
}

// the currencies, the skills, the ammo resources and the inventory slots. Each goes into the `PlayerSaveGame` field of
// the same name, so the game's own load script applies it. Written back only when the object's value differs from the
// file's, and not at all for a list one of whose entries named an object the install does not hold.

/// The elements of the static array property `name` (`int CurrencyOnHand[13]` and the like); a dynamic array's elements
/// when the property is one.
pub(crate) fn read_elements(vm: &Vm, o: ObjRef, name: &str) -> Vec<Value> {
    let Ok(obj) = vm.space.heap.get(o) else { return Vec::new() };
    let Some(p) = vm.space.prop(obj.class, name) else { return Vec::new() };
    let dim = vm.space.classes.decl(p).map_or(1, |d| d.array_dim.max(1)) as u32;
    if let Ok(Value::Array(a)) = vm.space.read(o, PropAddr::scalar(p)) {
        return a.to_vec();
    }
    (0..dim).filter_map(|i| vm.space.read(o, PropAddr::element(p, i)).ok().cloned()).collect()
}

/// Writes `values` into the static array property `name`, element by element (the extra values dropped).
pub(crate) fn write_elements(vm: &mut Vm, o: ObjRef, name: &str, values: &[Value]) -> Result<(), VmError> {
    let class = vm.space.heap.get(o)?.class;
    let Some(p) = vm.space.prop(class, name) else { return Ok(()) };
    let dim = vm.space.classes.decl(p).map_or(1, |d| d.array_dim.max(1)) as u32;
    for (i, v) in values.iter().enumerate().take(dim as usize) {
        vm.space.write(o, PropAddr::element(p, i as u32), v.clone())?;
    }
    Ok(())
}

fn find_object(vm: &mut Vm, path: &str) -> Option<ObjRef> {
    let parsed = ow_core::ObjectPath::parse(path).ok()?;
    let found = vm.defs.find(&mut vm.space, &parsed);
    vm.log.extend(vm.defs.take_log());
    let o = found.ok()??;
    let _ = vm.defs.ensure_loaded(&mut vm.space, o);
    Some(o)
}

/// BL2_MMO fork (decision 2026-12-15-08): loads the objects `o`'s own properties name (one level, arrays and structs
/// not walked), as an approximation of the engine loading an object's imports with it. Failures are left to the
/// readers, which refuse an object not loaded.
fn load_references(vm: &mut Vm, o: ObjRef) {
    let Ok(obj) = vm.space.heap.get(o) else { return };
    let refs: Vec<ObjRef> = obj
        .slots
        .iter()
        .filter_map(|v| match v {
            Value::Object(Some(r)) => Some(*r),
            _ => None,
        })
        .collect();
    for r in refs {
        let _ = vm.defs.ensure_loaded(&mut vm.space, r);
    }
    vm.log.extend(vm.defs.take_log());
}

fn signed(v: u64) -> i32 {
    v as i64 as i32
}

fn wire_int(v: Option<Value>) -> Wire {
    Wire::Varint(as_int(v).unwrap_or(0) as i64 as u64)
}

/// The progress fields of `m` into `save` (module notes above).
fn load_progress(vm: &mut Vm, save: ObjRef, m: &Message) -> Result<(), VmError> {
    use ow_save::model as f;
    // Currencies: packed varints.
    if let Some(Wire::Bytes(b)) = m.get(f::CURRENCY_ON_HAND) {
        let mut at = 0;
        let mut items = Vec::new();
        while at < b.len() {
            match ow_save::proto::read_varint(b, &mut at) {
                Ok(v) => items.push(Value::Int(signed(v))),
                Err(_) => break,
            }
        }
        write_elements(vm, save, "CurrencyOnHand", &items)?;
    }
    // BL2_MMO fork (decision 2026-12-15-09): the black market levels, packed varints (`ow_save::model`). The load's
    // `LoadBlackMarketUpgrades` copies them to the controller, whose list the ammo pools' upgrade-level attributes read.
    if let Some(Wire::Bytes(b)) = m.get(f::BLACK_MARKET_UPGRADES)
        && let Some(PropKind::Array(_)) = prop_kind(vm, save, "BlackMarketUpgrades")
    {
        let mut at = 0;
        let mut items = Vec::new();
        while at < b.len() {
            match ow_save::proto::read_varint(b, &mut at) {
                Ok(v) => items.push(Value::Int(signed(v))),
                Err(_) => break,
            }
        }
        write(vm, save, "BlackMarketUpgrades", Value::Array(std::rc::Rc::new(items)))?;
    }
    // Skills.
    if let Some(kind @ PropKind::Array(_)) = prop_kind(vm, save, "SkillData") {
        let mut items = Vec::new();
        for w in m.all(f::SKILL_DATA).cloned().collect::<Vec<_>>() {
            let Wire::Bytes(b) = w else { continue };
            let Ok(e) = Message::parse(&b) else { continue };
            let def = e.text(1).and_then(|p| find_object(vm, &p));
            if def.is_none() {
                service(vm)?.borrow_mut().partial.insert((save, f::SKILL_DATA));
                continue;
            }
            let vals = [
                ("SkillDefinition", Value::Object(def)),
                ("Grade", Value::Int(e.varint(2).map_or(0, signed))),
                ("GradePoints", Value::Int(e.varint(3).map_or(0, signed))),
                ("EquippedSlotIndex", Value::Int(e.varint(4).map_or(0, signed))),
            ];
            if let Some(v) = build_struct(vm, &kind, &vals) {
                items.push(v);
            }
        }
        write(vm, save, "SkillData", Value::Array(std::rc::Rc::new(items)))?;
    }
    // Ammo resources.
    if let Some(kind @ PropKind::Array(_)) = prop_kind(vm, save, "ResourceData") {
        let mut items = Vec::new();
        for w in m.all(f::RESOURCE_DATA).cloned().collect::<Vec<_>>() {
            let Wire::Bytes(b) = w else { continue };
            let Ok(e) = Message::parse(&b) else { continue };
            let resource = e.text(1).and_then(|p| find_object(vm, &p));
            let pool = e.text(2).and_then(|p| find_object(vm, &p));
            if resource.is_none() || pool.is_none() {
                service(vm)?.borrow_mut().partial.insert((save, f::RESOURCE_DATA));
                continue;
            }
            let amount = match e.get(3) {
                Some(Wire::Fixed32(x)) => f32::from_bits(*x),
                _ => 0.0,
            };
            let vals = [
                ("ResourceDefinition", Value::Object(resource)),
                ("ResourcePoolDefinition", Value::Object(pool)),
                ("Amount", Value::Float(amount)),
                ("UpgradeLevel", Value::Int(e.varint(4).map_or(0, signed))),
            ];
            if let Some(v) = build_struct(vm, &kind, &vals) {
                items.push(v);
            }
        }
        write(vm, save, "ResourceData", Value::Array(std::rc::Rc::new(items)))?;
    }
    // Missions.
    load_missions(vm, save, m)?;
    // Inventory slots.
    if let Some(e) = m.message(f::INVENTORY_SLOT_DATA)
        && let Some(kind) = prop_kind(vm, save, "InventorySlotData")
    {
        let vals = [
            ("InventorySlotMax_Misc", Value::Int(e.varint(1).map_or(0, signed))),
            ("WeaponReadyMax", Value::Int(e.varint(2).map_or(0, signed))),
            ("NumQuickSlotsFlourished", Value::Int(e.varint(3).map_or(0, signed))),
        ];
        if let Some(v) = build_struct(vm, &kind, &vals) {
            write(vm, save, "InventorySlotData", v)?;
        }
    }
    Ok(())
}

/// The element kind of the array field `field` of struct type `ty`.
fn member_kind(vm: &Vm, ty: ow_object::ids::StructId, field: &str) -> Option<PropKind> {
    let layout = vm.space.classes.struct_layout(ty)?;
    layout.fields().find(|(_, d)| vm.space.names.text(d.name).eq_ignore_ascii_case(field)).map(|(_, d)| d.kind.clone())
}

fn packed_ints(w: Option<&Wire>) -> Vec<i32> {
    let Some(Wire::Bytes(b)) = w else { return Vec::new() };
    let mut at = 0;
    let mut out = Vec::new();
    while at < b.len() {
        match ow_save::proto::read_varint(b, &mut at) {
            Ok(v) => out.push(signed(v)),
            Err(_) => break,
        }
    }
    out
}

fn array_objects(vm: &Vm, o: ObjRef, name: &str) -> Vec<Option<ObjRef>> {
    match read(vm, o, name) {
        Some(Value::Array(a)) => a.iter().map(|v| if let Value::Object(x) = v { *x } else { None }).collect(),
        _ => Vec::new(),
    }
}

/// `MissionPlaythroughs` from field 18 (`ow_save::model`).
fn load_missions(vm: &mut Vm, save: ObjRef, m: &Message) -> Result<(), VmError> {
    use ow_save::model as f;
    let Some(kind @ PropKind::Array(_)) = prop_kind(vm, save, "MissionPlaythroughs") else { return Ok(()) };
    let PropKind::Array(inner) = &kind else { return Ok(()) };
    let PropKind::Struct(pt_ty) = **inner else { return Ok(()) };
    let Some(PropKind::Array(md_inner)) = member_kind(vm, pt_ty, "MissionData") else { return Ok(()) };
    let md_kind = PropKind::Array(md_inner);
    let mut playthroughs = Vec::new();
    for (index, w) in m.all(f::MISSION_PLAYTHROUGHS).cloned().collect::<Vec<_>>().into_iter().enumerate() {
        let Wire::Bytes(b) = w else { continue };
        let Ok(pt) = Message::parse(&b) else { continue };
        let mut missions = Vec::new();
        for mw in pt.all(3).cloned().collect::<Vec<_>>() {
            let Wire::Bytes(mb) = mw else { continue };
            let Ok(e) = Message::parse(&mb) else { continue };
            let def = e.text(1).and_then(|p| find_object(vm, &p));
            let Some(def) = def else {
                service(vm)?.borrow_mut().partial.insert((save, f::MISSION_PLAYTHROUGHS));
                continue;
            };
            let sets = array_objects(vm, def, "ObjectiveSetDefs");
            let active = e.varint(6).and_then(|i| sets.get(i as usize).copied().flatten());
            let progress: Vec<Value> = packed_ints(e.get(5)).into_iter().map(Value::Int).collect();
            let vals = [
                ("MissionDef", Value::Object(Some(def))),
                ("Status", Value::Byte(e.varint(2).unwrap_or(0) as u8)),
                ("ObjectivesProgress", Value::Array(std::rc::Rc::new(progress))),
                ("ActiveObjectiveSet", Value::Object(active)),
                ("GameStage", Value::Int(e.varint(11).map_or(0, signed))),
                ("bNeedsRewards", Value::Bool(e.varint(8).unwrap_or(0) != 0)),
                ("bHeardKickoff", Value::Bool(e.varint(10).unwrap_or(0) != 0)),
            ];
            if let Some(v) = build_struct(vm, &md_kind, &vals) {
                missions.push(v);
            }
        }
        let vals = [
            ("PlayThroughNumber", Value::Int(index as i32)),
            ("ActiveMission", Value::string(&pt.text(2).unwrap_or_default())),
            ("MissionData", Value::Array(std::rc::Rc::new(missions))),
        ];
        if let Some(v) = build_struct(vm, &kind, &vals) {
            playthroughs.push(v);
        }
    }
    write(vm, save, "MissionPlaythroughs", Value::Array(std::rc::Rc::new(playthroughs)))?;
    Ok(())
}

/// `MissionPlaythroughs` written back into field 18: each playthrough's message starts from the file's (its other
/// fields kept), its `ActiveMission` and missions set; each mission entry starts from the file's entry for the same
/// mission (its unread fields kept) with the read fields set. The field is replaced only when that changes it.
fn write_missions(vm: &Vm, save: ObjRef, m: &mut Message) {
    use ow_save::model as f;
    let Some(Value::Array(pts)) = read(vm, save, "MissionPlaythroughs") else { return };
    let old: Vec<Message> = m.all(f::MISSION_PLAYTHROUGHS).filter_map(|w| if let Wire::Bytes(b) = w { Message::parse(b).ok() } else { None }).collect();
    let mut out = Vec::new();
    for (i, pt) in pts.iter().enumerate() {
        let mut msg = old.get(i).cloned().unwrap_or_default();
        let old_entries: Vec<Message> = msg.all(3).filter_map(|w| if let Wire::Bytes(b) = w { Message::parse(b).ok() } else { None }).collect();
        let active = match struct_get(vm, pt, "ActiveMission") {
            Some(Value::Str(s)) => s.to_string(),
            _ => String::new(),
        };
        msg.set(2, Wire::Bytes(active.into_bytes()));
        let missions = match struct_get(vm, pt, "MissionData") {
            Some(Value::Array(a)) => a.to_vec(),
            _ => Vec::new(),
        };
        let mut entries = Vec::new();
        for md in missions {
            let Some(path) = path_of(vm, struct_get(vm, &md, "MissionDef")) else { return };
            let mut e = old_entries.iter().find(|x| x.text(1).as_deref() == Some(path.as_str())).cloned().unwrap_or_default();
            let def = match struct_get(vm, &md, "MissionDef") {
                Some(Value::Object(Some(d))) => Some(d),
                _ => None,
            };
            e.set(1, Wire::Bytes(path.into_bytes()));
            e.set(2, wire_int(struct_get(vm, &md, "Status")));
            let mut packed = Vec::new();
            if let Some(Value::Array(p)) = struct_get(vm, &md, "ObjectivesProgress") {
                for v in p.iter() {
                    ow_save::proto::write_varint(&mut packed, as_int(Some(v.clone())).unwrap_or(0) as i64 as u64);
                }
            }
            e.set(5, Wire::Bytes(packed));
            let set_index = match (def, struct_get(vm, &md, "ActiveObjectiveSet")) {
                (Some(d), Some(Value::Object(Some(set)))) => array_objects(vm, d, "ObjectiveSetDefs").iter().position(|x| *x == Some(set)),
                _ => None,
            };
            e.set(6, Wire::Varint(set_index.unwrap_or(0) as u64));
            e.set(8, Wire::Varint(u64::from(matches!(struct_get(vm, &md, "bNeedsRewards"), Some(Value::Bool(true))))));
            e.set(10, Wire::Varint(u64::from(matches!(struct_get(vm, &md, "bHeardKickoff"), Some(Value::Bool(true))))));
            e.set(11, wire_int(struct_get(vm, &md, "GameStage")));
            entries.push(Wire::Bytes(e.encode()));
        }
        msg.set_all(3, entries);
        out.push(Wire::Bytes(msg.encode()));
    }
    set_list_if_changed(m, f::MISSION_PLAYTHROUGHS, out);
}

fn path_of(vm: &Vm, o: Option<Value>) -> Option<String> {
    match o {
        Some(Value::Object(Some(o))) => ow_vm::path_name::path_name(vm, o).ok(),
        _ => None,
    }
}

/// Replaces the repeated field `n` with `entries` when they differ from the file's (module notes above).
fn set_list_if_changed(m: &mut Message, n: u32, entries: Vec<Wire>) {
    let now: Vec<Wire> = m.all(n).cloned().collect();
    if now != entries {
        m.set_all(n, entries);
    }
}

/// The progress fields of `save` written into `m` (module notes above).
fn write_progress(vm: &Vm, save: ObjRef, m: &mut Message) {
    use ow_save::model as f;
    let partial = |n: u32| vm.service::<Saves>().is_some_and(|s| s.try_borrow().is_ok_and(|s| s.partial.contains(&(save, n))));
    let money = read_elements(vm, save, "CurrencyOnHand");
    if !money.is_empty() {
        let mut packed = Vec::new();
        for v in money.iter() {
            ow_save::proto::write_varint(&mut packed, as_int(Some(v.clone())).unwrap_or(0) as i64 as u64);
        }
        if m.get(f::CURRENCY_ON_HAND) != Some(&Wire::Bytes(packed.clone())) {
            m.set(f::CURRENCY_ON_HAND, Wire::Bytes(packed));
        }
    }
    if !partial(f::BLACK_MARKET_UPGRADES)
        && let Some(Value::Array(levels)) = read(vm, save, "BlackMarketUpgrades")
    {
        let mut packed = Vec::new();
        for v in levels.iter() {
            ow_save::proto::write_varint(&mut packed, as_int(Some(v.clone())).unwrap_or(0) as i64 as u64);
        }
        if m.get(f::BLACK_MARKET_UPGRADES) != Some(&Wire::Bytes(packed.clone())) {
            m.set(f::BLACK_MARKET_UPGRADES, Wire::Bytes(packed));
        }
    }
    if !partial(f::SKILL_DATA)
        && let Some(Value::Array(skills)) = read(vm, save, "SkillData")
    {
        let entries: Option<Vec<Wire>> = skills.iter().map(|v| {
            let path = path_of(vm, struct_get(vm, v, "SkillDefinition"))?;
            let mut e = Message::default();
            e.set(1, Wire::Bytes(path.into_bytes()));
            e.set(2, wire_int(struct_get(vm, v, "Grade")));
            e.set(3, wire_int(struct_get(vm, v, "GradePoints")));
            e.set(4, wire_int(struct_get(vm, v, "EquippedSlotIndex")));
            Some(Wire::Bytes(e.encode()))
        }).collect();
        if let Some(entries) = entries {
            set_list_if_changed(m, f::SKILL_DATA, entries);
        }
    }
    if !partial(f::RESOURCE_DATA)
        && let Some(Value::Array(resources)) = read(vm, save, "ResourceData")
    {
        let entries: Option<Vec<Wire>> = resources.iter().map(|v| {
            let r = path_of(vm, struct_get(vm, v, "ResourceDefinition"))?;
            let p = path_of(vm, struct_get(vm, v, "ResourcePoolDefinition"))?;
            let amount = match struct_get(vm, v, "Amount") {
                Some(Value::Float(x)) => x,
                _ => 0.0,
            };
            let mut e = Message::default();
            e.set(1, Wire::Bytes(r.into_bytes()));
            e.set(2, Wire::Bytes(p.into_bytes()));
            e.set(3, Wire::Fixed32(amount.to_bits()));
            e.set(4, wire_int(struct_get(vm, v, "UpgradeLevel")));
            Some(Wire::Bytes(e.encode()))
        }).collect();
        if let Some(entries) = entries {
            set_list_if_changed(m, f::RESOURCE_DATA, entries);
        }
    }
    if !partial(f::MISSION_PLAYTHROUGHS) {
        write_missions(vm, save, m);
    }
    if !partial(f::INVENTORY_SLOT_DATA)
        && let Some(slots) = read(vm, save, "InventorySlotData")
    {
        let mut e = Message::default();
        e.set(1, wire_int(struct_get(vm, &slots, "InventorySlotMax_Misc")));
        e.set(2, wire_int(struct_get(vm, &slots, "WeaponReadyMax")));
        e.set(3, wire_int(struct_get(vm, &slots, "NumQuickSlotsFlourished")));
        if m.message(f::INVENTORY_SLOT_DATA) != Some(e.clone()) {
            m.set(f::INVENTORY_SLOT_DATA, Wire::Bytes(e.encode()));
        }
    }
}

/// `text` as a value of `kind` (a string or a name), when it is one of those.
fn text_value(vm: &mut Vm, kind: &PropKind, text: &str) -> Option<Value> {
    match kind {
        PropKind::Str => Some(Value::string(text)),
        PropKind::Name => Some(Value::Name(vm.space.names.intern(text))),
        _ => None,
    }
}

/// Writes `text` to `o.name` when that is declared as a string or a name.
fn write_text(vm: &mut Vm, o: ObjRef, name: &str, text: &str) -> Result<(), VmError> {
    if let Some(kind) = prop_kind(vm, o, name)
        && let Some(v) = text_value(vm, &kind, text)
    {
        write(vm, o, name, v)?;
    }
    Ok(())
}

/// A string or name value's text.
fn value_text(vm: &Vm, v: &Value) -> Option<String> {
    match v {
        Value::Str(s) => Some(s.to_string()),
        Value::Name(n) => Some(vm.space.names.text(*n).to_string()),
        _ => None,
    }
}

/// The checked fields of `save` written into `m` (module notes, `SaveGame`).
fn fill_message(vm: &Vm, save: ObjRef, m: &mut Message) {
    use ow_save::model as f;
    write_progress(vm, save, m);
    let int = |n: &str| match read(vm, save, n) {
        Some(Value::Int(i)) => Some(i),
        _ => None,
    };
    if let Some(Value::Object(Some(def))) = read(vm, save, "PlayerClassDefinition")
        && let Ok(path) = ow_vm::path_name::path_name(vm, def)
    {
        m.set(f::CLASS, Wire::Bytes(path.into_bytes()));
    }
    for (n, field) in [("ExpLevel", f::EXP_LEVEL), ("ExpPoints", f::EXP_POINTS), ("PlaythroughsCompleted", f::PLAYTHROUGHS_COMPLETED), ("SaveGameId", f::SAVE_GAME_ID)] {
        if let Some(v) = int(n) {
            m.set(field, Wire::Varint(v as i64 as u64));
        }
    }
    if let Some(t) = read(vm, save, "LastVisitedTeleporter").and_then(|v| value_text(vm, &v))
        && !t.is_empty()
    {
        m.set(f::LAST_VISITED_TELEPORTER, Wire::Bytes(t.into_bytes()));
    }
    let kept = |n: u32| vm.service::<Saves>().is_some_and(|s| s.try_borrow().is_ok_and(|s| s.partial.contains(&(save, n))));
    if !kept(f::VISITED_TELEPORTERS)
        && let Some(Value::Array(items)) = read(vm, save, "VisitedTeleporters")
    {
        let list: Vec<String> = items.iter().filter_map(|v| value_text(vm, v)).collect();
        // Written only when the character's list changed, so an unchanged save keeps its fields as they were.
        if list != m.texts(f::VISITED_TELEPORTERS) {
            m.set_all(f::VISITED_TELEPORTERS, list.into_iter().map(|t| Wire::Bytes(t.into_bytes())).collect());
        }
    }
    if let Some(Value::Str(d)) = read(vm, save, "LastSavedDate")
        && !d.is_empty()
    {
        m.set(f::LAST_SAVED_DATE, Wire::Bytes(d.as_bytes().to_vec()));
    }
    if let Some(Value::Struct(prefs)) = read(vm, save, "UIPreferences")
        && let Some(layout) = vm.space.classes.struct_layout(prefs.ty)
        && let Some((slot, _)) = layout.fields().find(|(_, d)| vm.space.names.text(d.name).eq_ignore_ascii_case("CharacterName"))
        && let Some(Value::Str(name)) = prefs.fields.get(slot as usize)
        && !name.is_empty()
    {
        let mut p = m.message(f::UI_PREFERENCES).unwrap_or_default();
        p.set(f::UI_CHARACTER_NAME, Wire::Bytes(name.as_bytes().to_vec()));
        m.set(f::UI_PREFERENCES, Wire::Bytes(p.encode()));
    }
}

/// For a save the game generated (not loaded), marks each list or record the host's natives left empty so the writer
/// keeps the file's own (`partial`, the set a load uses for the same purpose).
fn keep_unfilled(vm: &mut Vm, save: ObjRef) -> Result<(), VmError> {
    use ow_save::model as f;
    let empty = |vm: &Vm, n: &str| !matches!(read(vm, save, n), Some(Value::Array(a)) if !a.is_empty());
    let mut keep = Vec::new();
    for (n, field) in [
        ("SkillData", f::SKILL_DATA),
        ("ResourceData", f::RESOURCE_DATA),
        ("MissionPlaythroughs", f::MISSION_PLAYTHROUGHS),
        ("VisitedTeleporters", f::VISITED_TELEPORTERS),
        ("BlackMarketUpgrades", f::BLACK_MARKET_UPGRADES),
    ] {
        if empty(vm, n) {
            keep.push(field);
        }
    }
    let slots_empty = read(vm, save, "InventorySlotData")
        .is_none_or(|s| matches!(struct_get(vm, &s, "WeaponReadyMax"), None | Some(Value::Int(0))));
    if slots_empty {
        keep.push(f::INVENTORY_SLOT_DATA);
    }
    let svc = service(vm)?;
    let mut svc = svc.borrow_mut();
    for field in keep {
        svc.partial.insert((save, field));
    }
    Ok(())
}

fn save_game(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let Some(me) = c.this else { return Ok(Value::None) };
    let Ok(Value::Object(Some(save))) = c.arg(1).cloned() else { return Ok(Value::None) };
    let file = str_arg(c, 2);
    let svc = service(c.vm)?;
    let (mut from, mut m) = svc.borrow().loaded.get(&save).cloned().map_or((None, Message::default()), |(p, m)| (Some(p), m));
    let dir = svc.borrow().dir.clone();
    let path = {
        let p = PathBuf::from(&file);
        if p.is_absolute() { p } else if let Some(d) = &dir { d.join(p.file_name().unwrap_or_default()) } else { p }
    };
    // BL2_MMO fork (decision 2026-12-15-09): the game saves a new `PlayerSaveGame` (`GeneratePlayerSaveGame` makes one
    // and each `Save...SaveGameData` fills its part), not the object the file was loaded into. Such a save starts from
    // the message of the file it overwrites (a save of the same file loaded in this run, else the file on disk), so
    // every field this host does not model is kept as the file had it. A list or record the host's natives left
    // empty in it is the file's own, kept (`keep_unfilled`): a part not filled yet must not wipe the character's.
    if from.is_none() {
        let same = svc.borrow().loaded.iter().find(|(_, (p, _))| *p == path).map(|(o, (_, m))| (*o, m.clone()));
        // The fields the load could not take whole (a definition this install does not have, such as a DLC mission
        // not loaded): the generated save has only what the load took, so it keeps the file's own.
        let inherited: Vec<u32> = match same {
            Some((o, _)) => svc.borrow().partial.iter().filter(|(x, _)| *x == o).map(|(_, f)| *f).collect(),
            None => Vec::new(),
        };
        let base = same.map(|(_, m)| m).or_else(|| std::fs::read(&path).ok().and_then(|b| ow_save::sav::read(&b).ok()).and_then(|d| Message::parse(&d).ok()));
        if let Some(base) = base {
            m = base;
            from = Some(path.clone());
            keep_unfilled(c.vm, save)?;
            let mut svc = svc.borrow_mut();
            for field in inherited {
                svc.partial.insert((save, field));
            }
        }
    }
    if dir.is_none() && from.is_none() {
        svc.borrow_mut().count("a save not written: no save folder");
        return Ok(Value::None);
    }
    fill_message(c.vm, save, &mut m);
    let bytes = match ow_save::sav::write(&m.encode()) {
        Ok(b) => b,
        Err(e) => {
            svc.borrow_mut().count(format!("a save not written: {e}"));
            return Ok(Value::None);
        }
    };
    if path.exists() && !svc.borrow().backed_up.contains(&path) {
        let mut bak = path.clone().into_os_string();
        bak.push(".owbak");
        if std::fs::copy(&path, PathBuf::from(&bak)).is_err() {
            svc.borrow_mut().count("a save not written: its backup copy failed");
            return Ok(Value::None);
        }
        svc.borrow_mut().backed_up.insert(path.clone());
    }
    // Written, then read back: a file that does not give the message back is replaced by its backup copy.
    let encoded = m.encode();
    let written = std::fs::write(&path, &bytes).map_err(|e| e.to_string()).and_then(|()| {
        let back = std::fs::read(&path).map_err(|e| e.to_string())?;
        match ow_save::sav::read(&back) {
            Ok(msg) if msg == encoded => Ok(()),
            Ok(_) => Err("the written file reads back differently".to_string()),
            Err(e) => Err(e.to_string()),
        }
    });
    match written {
        Ok(()) => {
            svc.borrow_mut().loaded.insert(save, (path.clone(), m));
            svc.borrow_mut().count("wrote a save file");
        }
        Err(e) => {
            let mut bak = path.clone().into_os_string();
            bak.push(".owbak");
            let restored = std::fs::copy(PathBuf::from(&bak), &path).is_ok();
            svc.borrow_mut().count(format!("a save write failed ({e}); {}", if restored { "the backup was put back" } else { "no backup to put back" }));
        }
    }
    fire(c.vm, me, "OnSaveComplete", vec![Value::Float(0.0)])?;
    Ok(Value::None)
}

/// The level cap with no upgrade pack, and what each pack adds, in pack order (NATIVE_LOOT.md, "Level cap": 50, then
/// 11, 11 and 8, the third-playthrough cap's figures; UNVERIFIED that the player's experience cap uses the same).
const BASE_LEVEL_CAP: i32 = 50;
const LEVEL_CAP_STEPS: [i32; 3] = [11, 11, 8];
/// The install's DLC folders taken for the three level-cap packs, in pack order: `Gladiolus` (its startup packages
/// include `GD_Playthrough3Tuning` and its package holds a `DownloadableBalanceModifierDefinition`), `Lobelia` and
/// `Anemone`. UNVERIFIED identification (folder code names, not read from the DLC manager); a pack counts when its
/// folder is there, as every installed DLC is taken as licensed.
const LEVEL_CAP_FOLDERS: [&str; 3] = ["Gladiolus", "Lobelia", "Anemone"];

/// A report line with the first local player's level, experience pool and unspent skill points, once a save has been
/// applied to it (`None` before, or with no player).
pub fn local_player_line(vm: &Vm) -> Option<String> {
    let actors = vm.service::<ow_world::actors::Actors>()?;
    let pc = actors.try_borrow().ok()?.local_players().first().copied()?;
    let applied = vm.service::<Saves>()?.try_borrow().ok()?.loaded_values.contains_key(&pc);
    if !applied {
        return None;
    }
    let pri = match read(vm, pc, "PlayerReplicationInfo") {
        Some(Value::Object(Some(p))) => p,
        _ => return None,
    };
    let int = |o: ObjRef, n: &str| as_int(read(vm, o, n)).unwrap_or(-1);
    let spent = match read(vm, pc, "PlayerSkillTree") {
        Some(Value::Object(Some(tree))) => vm
            .service::<ow_skills::tree::Trees>()
            .and_then(|t| t.try_borrow().ok().and_then(|t| t.get(tree).and_then(|t| t.points_spent().ok())))
            .map_or_else(|| "none".to_string(), |n| n.to_string()),
        _ => "none".to_string(),
    };
    Some(format!(
        "saves the loaded character in the map: level {}, unspent skill points {}, points in the skill tree {spent}",
        int(pri, "ExpLevel"),
        int(pri, "GeneralSkillPoints")
    ))
}

/// Counts `what` in the saves report (for the natives the save load reaches outside this module).
pub fn note(vm: &Vm, what: &str) {
    if let Some(s) = vm.service::<Saves>()
        && let Ok(mut s) = s.try_borrow_mut()
    {
        s.count(what.to_string());
    }
}

/// The environment variable a travel's new process gets the loaded character's save file in (`travel::relaunch`).
pub const SAVE_FILE_ENV: &str = "OW_SAVE_FILE";

/// The character class path a save file names (its summary's class), when the file reads.
pub fn class_of_file(path: &std::path::Path) -> Option<String> {
    let b = std::fs::read(path).ok()?;
    let m = Message::parse(&ow_save::sav::read(&b).ok()?).ok()?;
    let class = ow_save::model::SaveSummary::of(&m).class;
    (!class.is_empty()).then_some(class)
}

/// The file of the save cached for controller `id`, when it came from a file.
pub fn cached_file(vm: &Vm, id: i32) -> Option<PathBuf> {
    let svc = vm.service::<Saves>()?;
    let s = svc.try_borrow().ok()?;
    let save = s.cached.get(&id)?;
    s.loaded.get(save).map(|(p, _)| p.clone())
}

/// Controller 0's cache, filled from the handed-over save file the first time (module notes, "Travel").
fn take_handed_over(vm: &mut Vm, id: i32) -> Result<(), VmError> {
    let svc = service(vm)?;
    if id != 0 || svc.borrow().cached.contains_key(&id) {
        return Ok(());
    }
    let Some(path) = svc.borrow_mut().handed_over.take() else { return Ok(()) };
    let read = std::fs::read(&path)
        .map_err(|e| e.to_string())
        .and_then(|b| ow_save::sav::read(&b).map_err(|e| e.to_string()))
        .and_then(|m| Message::parse(&m).map_err(|e| e.to_string()));
    match read {
        Ok(m) => {
            make_save_game(vm, path, m, id)?;
            svc.borrow_mut().count("loaded the save a travel handed over");
        }
        Err(e) => svc.borrow_mut().count(format!("the save a travel handed over does not read: {e}")),
    }
    Ok(())
}

/// Field `name` of struct value `v`.
pub(crate) fn struct_get(vm: &Vm, v: &Value, name: &str) -> Option<Value> {
    let s = v.as_struct()?;
    let layout = vm.space.classes.struct_layout(s.ty)?;
    let (slot, _) = layout.fields().find(|(_, d)| vm.space.names.text(d.name).eq_ignore_ascii_case(name))?;
    s.fields.get(slot as usize).cloned()
}

/// `v` with its field `name` set to `x` (unchanged when it has no such field).
pub(crate) fn struct_set(vm: &Vm, v: &Value, name: &str, x: Value) -> Value {
    let Some(s) = v.as_struct() else { return v.clone() };
    let Some(layout) = vm.space.classes.struct_layout(s.ty) else { return v.clone() };
    let Some((slot, _)) = layout.fields().find(|(_, d)| vm.space.names.text(d.name).eq_ignore_ascii_case(name)) else {
        return v.clone();
    };
    let mut fields = s.fields.clone();
    if let Some(f) = fields.get_mut(slot as usize) {
        *f = x;
    }
    Value::structure(s.ty, fields)
}

fn as_int(v: Option<Value>) -> Option<i32> {
    match v {
        Some(Value::Int(i)) => Some(i),
        Some(Value::Byte(b)) => Some(i32::from(b)),
        _ => None,
    }
}

/// The player's level cap: 50 plus the packs' steps (`level_cap_packs`).
fn max_level(vm: &Vm) -> i32 {
    let packs = vm.service::<Saves>().and_then(|s| s.try_borrow().ok().map(|s| s.level_cap_packs)).unwrap_or(0);
    BASE_LEVEL_CAP + LEVEL_CAP_STEPS.iter().take(packs).sum::<i32>()
}

/// The currency caps by `CurrencyOnHand` index (NATIVE_SAVE_LOAD.md, the pre-load fixup: 0 money, 1 Eridium, 2 to 12
/// the rest).
fn currency_cap(i: usize) -> i32 {
    match i {
        0 => 99_999_999,
        1 => 500,
        _ => 999,
    }
}

/// `WillowPlayerController.AttemptPreSaveGameLoadFixup(SaveGame)` from NATIVE_SAVE_LOAD.md's implementer checklist
/// (UNVERIFIED in game; medium-high confidence in the note): the loaded level and experience kept for the two getters;
/// the weapon slots raised (to `NumQuickSlotsFlourished + 2`, then the mission rule's floor of 2: the host loads no
/// missions yet, so no mission adds to it); the level, backpack size, bank size and each currency clamped; the unspent
/// skill points recomputed from the level and the saved grades. Fields the save object lacks are left alone.
fn pre_load_fixup(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let (Some(pc), Ok(Value::Object(Some(save)))) = (c.this, c.arg(0).cloned()) else { return Ok(Value::None) };
    let vm = &mut *c.vm;
    let level = as_int(read(vm, save, "ExpLevel")).unwrap_or(1);
    let points = as_int(read(vm, save, "ExpPoints")).unwrap_or(0);
    service(vm)?.borrow_mut().loaded_values.insert(pc, (level, points));
    if let Some(slots) = read(vm, save, "InventorySlotData") {
        let mut slots = slots;
        if let Some(ready) = as_int(struct_get(vm, &slots, "WeaponReadyMax"))
            && ready < 4
        {
            let flourished = as_int(struct_get(vm, &slots, "NumQuickSlotsFlourished")).unwrap_or(0);
            let raised = ready.max(flourished + 2).max(2);
            slots = struct_set(vm, &slots, "WeaponReadyMax", Value::Int(raised));
        }
        if let Some(misc) = as_int(struct_get(vm, &slots, "InventorySlotMax_Misc")) {
            slots = struct_set(vm, &slots, "InventorySlotMax_Misc", Value::Int(misc.clamp(12, 39)));
        }
        write(vm, save, "InventorySlotData", slots)?;
    }
    let level = level.clamp(1, max_level(vm));
    write(vm, save, "ExpLevel", Value::Int(level))?;
    if let Some(bank) = as_int(read(vm, save, "MaxBankSlots")) {
        write(vm, save, "MaxBankSlots", Value::Int(bank.clamp(6, 24)))?;
    }
    let money = read_elements(vm, save, "CurrencyOnHand");
    if !money.is_empty() {
        let clamped: Vec<Value> = money
            .iter()
            .enumerate()
            .map(|(i, v)| match v {
                Value::Int(n) => Value::Int((*n).clamp(0, currency_cap(i))),
                other => other.clone(),
            })
            .collect();
        write_elements(vm, save, "CurrencyOnHand", &clamped)?;
    }
    let total = if level >= 5 { level - 4 } else { 0 };
    let spent: i32 = match read(vm, save, "SkillData") {
        Some(Value::Array(skills)) => skills.iter().filter_map(|s| as_int(struct_get(vm, s, "Grade"))).sum(),
        _ => 0,
    };
    write(vm, save, "GeneralSkillPoints", Value::Int(total - spent.clamp(0, total)))?;
    Ok(Value::None)
}

/// `WillowPlayerController.AttemptPostSaveGameCreateFixup(SaveGame)` (decision 2026-12-15-09), read in the executable
/// (own words; UNVERIFIED in the running game). On the save just generated:
/// 1. `ExpLevel` and `ExpPoints` raised to the level and experience the load kept (`GetExpLevelLoadedFromSavedGame`,
///    `GetExpPointsLoadedFromSavedGame`), never lowered;
/// 2. the backpack size (`InventorySlotData.InventorySlotMax_Misc`) raised to the controller's
///    `MaxBackpackSlotsLoadedFromSavegame`, and `MaxBankSlots` to its `MaxBankSlotsLoadedFromSavegame`;
/// 3. each of the 13 currencies clamped to 0 and its cap (`currency_cap`: the game's table, 99,999,999 cash, 500
///    eridium, 999 for the rest);
/// 4. `GeneralSkillPoints` set to the level's points (level - 4 from level 5, else 0) less the save's spent grades,
///    the spent sum taken as 0 when negative and at most the level's points.
fn post_save_fixup(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let (Some(pc), Ok(Value::Object(Some(save)))) = (c.this, c.arg(0).cloned()) else { return Ok(Value::None) };
    let vm = &mut *c.vm;
    let kept = service(vm)?.borrow().loaded_values.get(&pc).copied();
    let raise = |vm: &mut Vm, o: ObjRef, name: &str, floor: i32| -> Result<(), VmError> {
        if let Some(v) = as_int(read(vm, o, name))
            && v < floor
        {
            write(vm, o, name, Value::Int(floor))?;
        }
        Ok(())
    };
    if let Some((level, points)) = kept {
        raise(vm, save, "ExpLevel", level)?;
        raise(vm, save, "ExpPoints", points)?;
    }
    if let Some(backpack) = as_int(read(vm, pc, "MaxBackpackSlotsLoadedFromSavegame"))
        && let Some(slots) = read(vm, save, "InventorySlotData")
        && let Some(misc) = as_int(struct_get(vm, &slots, "InventorySlotMax_Misc"))
        && misc < backpack
    {
        let slots = struct_set(vm, &slots, "InventorySlotMax_Misc", Value::Int(backpack));
        write(vm, save, "InventorySlotData", slots)?;
    }
    if let Some(bank) = as_int(read(vm, pc, "MaxBankSlotsLoadedFromSavegame")) {
        raise(vm, save, "MaxBankSlots", bank)?;
    }
    let money = read_elements(vm, save, "CurrencyOnHand");
    if !money.is_empty() {
        let clamped: Vec<Value> = money
            .iter()
            .enumerate()
            .map(|(i, v)| match v {
                Value::Int(n) => Value::Int((*n).clamp(0, currency_cap(i))),
                other => other.clone(),
            })
            .collect();
        write_elements(vm, save, "CurrencyOnHand", &clamped)?;
    }
    let level = as_int(read(vm, save, "ExpLevel")).unwrap_or(1);
    let total = if level >= 5 { level - 4 } else { 0 };
    let spent: i32 = match read(vm, save, "SkillData") {
        Some(Value::Array(skills)) => skills.iter().filter_map(|s| as_int(struct_get(vm, s, "Grade"))).sum(),
        _ => 0,
    };
    write(vm, save, "GeneralSkillPoints", Value::Int(total - spent.max(0).min(total)))?;
    Ok(Value::None)
}

/// Records the install's folder: how many level-cap packs it carries (`LEVEL_CAP_FOLDERS`, counted in order up to the
/// first missing one).
pub fn set_game_dir(vm: &mut Vm, game: &std::path::Path) -> Result<(), VmError> {
    let packs = LEVEL_CAP_FOLDERS.iter().take_while(|f| game.join("DLC").join(f).is_dir()).count();
    service(vm)?.borrow_mut().level_cap_packs = packs;
    Ok(())
}

fn xp_err(message: String) -> VmError {
    VmError::Script { function: "WillowPlayerController.GetExpPointsRequiredForLevel".to_string(), message }
}

/// The manager's per-player "needs a profile write" flags (decision 2026-12-14-09).
#[derive(Default)]
pub struct ProfileWrite(pub [bool; 4]);

/// The local player number argument (a byte), within the four players the manager keeps flags for.
fn profile_user(c: &NativeCall<'_>) -> usize {
    match c.arg(0) {
        Ok(Value::Byte(b)) => usize::from(*b).min(3),
        Ok(Value::Int(i)) => (*i).clamp(0, 3) as usize,
        _ => 0,
    }
}

/// Binds the manager natives and installs the service (module notes).
pub fn register(vm: &mut Vm) -> Result<(), VmError> {
    use ow_combat::hit::bind_fn;
    // (The experience and ammo pools' "current value changed" hooks no longer refuse upstream, so loading a save sets
    // those pools without the fork's per-class exemption, which the merge with upstream removed.)
    // The player profile's badass reward values (`BadassAttributeValueResolver`): the profile (`profile.bin`, beside
    // the saves) is not read yet, so every reward answers 0, a fresh profile's value. UNVERIFIED stand-in: the
    // player's own Badass Rank bonuses are not applied until the profile's reward records are read.
    if vm.service::<ow_attr::api::ProfileBadassRanks>().is_none() {
        vm.add_service(ow_attr::api::ProfileBadassRanks { ranks: Vec::new(), unlisted: Some(0.0) })?;
    }
    if vm.service::<Saves>().is_none() {
        let handed_over = super::travel::var(SAVE_FILE_ENV).map(PathBuf::from); // R6-TRAVEL: handed over in-process
        vm.add_service(Saves { dir: save_dir(), handed_over, ..Saves::default() })?;
    }
    // BL2_MMO fork (decision 2026-12-15-09): PlayerSkillTree.SaveSkillSaveGameData(SaveGame), read in the executable
    // (own words): with a save, for each skill record of the tree in the tree's order whose definition is set, one
    // zeroed entry is added to the end of the save's `SkillData` and given that definition and the record's grade
    // (`GradePoints` and `EquippedSlotIndex` stay 0). The list is not emptied first. A busy flag is set around the
    // loop; nothing else is written. The host's records are `ow_skills::tree::Trees`; a tree never initialized adds
    // nothing.
    bind_fn(vm, "WillowGame.PlayerSkillTree.SaveSkillSaveGameData", |c| {
        let (Some(me), Value::Object(Some(save))) = (c.this, c.arg(0)?.clone()) else { return Ok(Value::None) };
        let Some(kind @ PropKind::Array(_)) = prop_kind(c.vm, save, "SkillData") else { return Ok(Value::None) };
        let skills: Vec<(ObjRef, i32)> = match c.vm.service::<ow_skills::tree::Trees>() {
            Some(t) => t.borrow().get(me).map(|t| t.skills().iter().map(|s| (s.definition, s.grade)).collect()).unwrap_or_default(),
            None => Vec::new(),
        };
        let mut items: Vec<Value> = match read(c.vm, save, "SkillData") {
            Some(Value::Array(a)) => a.iter().cloned().collect(),
            _ => Vec::new(),
        };
        for (def, grade) in skills {
            let vals = [("SkillDefinition", Value::Object(Some(def))), ("Grade", Value::Int(grade))];
            if let Some(v) = build_struct(c.vm, &kind, &vals) {
                items.push(v);
            }
        }
        write(c.vm, save, "SkillData", Value::Array(std::rc::Rc::new(items)))?;
        Ok(Value::None)
    })?;
    const M: &str = "WillowGame.WillowSaveGameManager.";
    // BL2_MMO fork (decision 2026-12-15-09): GetCurrentSaveDateString(), read in the executable (own words): the
    // manager's own date helper formats the machine's local time as year, month, day, hour, minute and second, the
    // year in full and the others two digits each, with nothing between them ("YYYYMMDDhhmmss"). The save stores it as
    // its date label. That the time is local, not UTC, is read from the call it makes, UNVERIFIED in the running game.
    bind_fn(vm, &format!("{M}GetCurrentSaveDateString"), |_| {
        let t = local_time();
        Ok(Value::string(&format!("{}{:02}{:02}{:02}{:02}{:02}", t[0], t[1], t[2], t[3], t[4], t[5])))
    })?;
    // BL2_MMO fork (decision 2026-12-14-09): the profile-write flags, in our words from the executable. The manager
    // keeps one "needs a profile write" flag per local player; `GetNeedsProfileWrite(User)` / `SetNeedsProfileWrite(User,
    // b)` read and write it. `NotifyProfileWriteComplete(User, bOk)` records the write's end and, when it succeeded,
    // clears the flag. `AttemptProfileWriteIfNecessary(User)` does nothing while the flag is clear. When it is set, it
    // finds that player's controller and starts the write there by calling a script function (its name is a runtime
    // name, not read; the controller's `WriteProfile` is the candidate), and returns whether it started. The host does
    // not write `profile.bin` yet: the original game's own profile sits in the same folder and the host's encoder is not
    // verified. So the attempt returns false and keeps the flag (reported), a deliberate difference, UNVERIFIED.
    bind_fn(vm, &format!("{M}GetNeedsProfileWrite"), |c| {
        let u = profile_user(c);
        Ok(Value::Bool(c.vm.service::<ProfileWrite>().is_some_and(|p| p.borrow().0[u])))
    })?;
    bind_fn(vm, &format!("{M}SetNeedsProfileWrite"), |c| {
        let u = profile_user(c);
        let b = matches!(c.arg(1)?, Value::Bool(true));
        let svc = match c.vm.service::<ProfileWrite>() {
            Some(p) => p,
            None => c.vm.add_service(ProfileWrite::default())?,
        };
        svc.borrow_mut().0[u] = b;
        Ok(Value::None)
    })?;
    bind_fn(vm, &format!("{M}NotifyProfileWriteComplete"), |c| {
        let u = profile_user(c);
        if matches!(c.arg(1)?, Value::Bool(true))
            && let Some(p) = c.vm.service::<ProfileWrite>()
        {
            p.borrow_mut().0[u] = false;
        }
        Ok(Value::None)
    })?;
    bind_fn(vm, &format!("{M}AttemptProfileWriteIfNecessary"), |c| {
        let u = profile_user(c);
        if c.vm.service::<ProfileWrite>().is_some_and(|p| p.borrow().0[u]) {
            eprintln!("saves: a profile write was asked for player {u}; not written (the host does not write profile.bin yet)");
        }
        Ok(Value::Bool(false))
    })?;
    bind_fn(vm, "WillowGame.WillowGlobals.GetWillowSaveGameManager", manager)?;
    bind_fn(vm, &format!("{M}GetSaveGameList"), get_save_game_list)?;
    bind_fn(vm, &format!("{M}BeginGetSaveGameDataFromList"), begin_get_data)?;
    bind_fn(vm, &format!("{M}EndGetSaveGameDataFromList"), |c| {
        Ok(Value::Array(std::rc::Rc::new(service(c.vm)?.borrow().listed.clone())))
    })?;
    bind_fn(vm, &format!("{M}BeginLoadGame"), begin_load)?;
    bind_fn(vm, &format!("{M}EndLoadGame"), end_load)?;
    bind_fn(vm, &format!("{M}SaveGame"), save_game)?;
    bind_fn(vm, &format!("{M}GetCachedPlayerSaveGame"), |c| {
        let id = int_arg(c, 0);
        take_handed_over(c.vm, id)?;
        Ok(Value::Object(service(c.vm)?.borrow().cached.get(&id).copied()))
    })?;
    bind_fn(vm, &format!("{M}HasCachedPlayerSaveGame"), |c| {
        let id = int_arg(c, 0);
        take_handed_over(c.vm, id)?;
        Ok(Value::Bool(service(c.vm)?.borrow().cached.contains_key(&id)))
    })?;
    bind_fn(vm, &format!("{M}SetCachedPlayerSaveGame"), |c| {
        let id = int_arg(c, 0);
        let svc = service(c.vm)?;
        match c.arg(1)? {
            Value::Object(Some(o)) => svc.borrow_mut().cached.insert(id, *o),
            _ => svc.borrow_mut().cached.remove(&id),
        };
        Ok(Value::None)
    })?;
    bind_fn(vm, &format!("{M}ClearCache"), |c| {
        let id = int_arg(c, 0);
        Ok(Value::Bool(service(c.vm)?.borrow_mut().cached.remove(&id).is_some()))
    })?;
    bind_fn(vm, &format!("{M}SetNumSaveGames"), |c| {
        let (id, n) = (int_arg(c, 0), int_arg(c, 1));
        service(c.vm)?.borrow_mut().num.insert(id, n);
        Ok(Value::None)
    })?;
    bind_fn(vm, &format!("{M}GetNumSaveGames"), |c| {
        let id = int_arg(c, 0);
        Ok(Value::Int(service(c.vm)?.borrow().num.get(&id).copied().unwrap_or(0)))
    })?;
    // The controller's current-playthrough virtual, as `ow_world`'s record reads it (NATIVE_PLAYTHROUGH_QUERY.md
    // section 4); the front end asks it once a save manager exists.
    bind_fn(vm, "WillowGame.WillowPlayerController.GetCurrentPlaythrough", |c| {
        let Some(me) = c.this else { return Ok(Value::Int(0)) };
        Ok(Value::Int(ow_world::world::mission_numbers::current_playthrough(c.vm, me)?))
    })?;
    // WillowGlobals.GetFastTravelStationsLookup(): one `FastTravelStationsLookup` made from its class defaults, its
    // `FastTravelStationLookupList` every `FastTravelStationDefinition` of the install and its
    // `LevelTravelStationLookupList` every `LevelTravelStationDefinition` (the export census, in scan order), kept on the
    // globals' `MasterFastTravelStationList` when that is None. UNVERIFIED stand-in for the game's native build: which
    // stations it leaves out (DLC not owned) and its order are not read.
    bind_fn(vm, "WillowGame.WillowGlobals.GetFastTravelStationsLookup", |c| {
        let Some(me) = c.this else { return Ok(Value::Object(None)) };
        if let Some(Value::Object(Some(l))) = read(c.vm, me, "MasterFastTravelStationList")
            && ow_attr::eval::class_path(&c.vm.space, l).ends_with("FastTravelStationsLookup")
        {
            return Ok(Value::Object(Some(l)));
        }
        let class = c.vm.find_class("WillowGame.FastTravelStationsLookup")?;
        let l = ow_vm::interp::instantiate_from_defaults(c.vm, class)?;
        let mut counts = Vec::new();
        let (mut scan, mut load) = (std::time::Duration::ZERO, std::time::Duration::ZERO);
        for (list, def_class) in [
            ("FastTravelStationLookupList", "WillowGame.FastTravelStationDefinition"),
            ("LevelTravelStationLookupList", "WillowGame.LevelTravelStationDefinition"),
        ] {
            let t = std::time::Instant::now();
            let paths = c.vm.defs.exports_of_class(def_class).map_err(VmError::Def)?;
            scan += t.elapsed();
            let t = std::time::Instant::now();
            let mut objs = Vec::new();
            for p in paths {
                let found = c.vm.defs.find(&mut c.vm.space, &p);
                c.vm.log.extend(c.vm.defs.take_log());
                if let Ok(Some(o)) = found {
                    let _ = c.vm.defs.ensure_loaded(&mut c.vm.space, o);
                    objs.push(Value::Object(Some(o)));
                }
            }
            load += t.elapsed();
            counts.push(objs.len());
            write(c.vm, l, list, Value::Array(std::rc::Rc::new(objs)))?;
        }
        if matches!(read(c.vm, me, "MasterFastTravelStationList"), Some(Value::Object(None))) {
            let _ = write(c.vm, me, "MasterFastTravelStationList", Value::Object(Some(l)));
        }
        service(c.vm)?.borrow_mut().count(format!(
            "built the travel station lookup: {} fast travel, {} level stations (BL2_MMO fork timing: install scan {} ms, station loads {} ms)",
            counts[0],
            counts[1],
            scan.as_millis(),
            load.as_millis()
        ));
        Ok(Value::Object(Some(l)))
    })?;
    // FastTravelStationsLookup.FindTravelStationLookupObject(Name) / FindFastTravelStationLookupObject(Name): the
    // station of that object name (any case) in both lists / in the fast-travel list, else None (UNVERIFIED).
    // GetStartingTravelStation(Name): the station of that name in both lists (the save's last station is where the
    // character starts; what the game does for a send-only or unsafe one is not read). UNVERIFIED stand-in.
    for (native, lists) in [
        ("FindTravelStationLookupObject", &["FastTravelStationLookupList", "LevelTravelStationLookupList"][..]),
        ("FindFastTravelStationLookupObject", &["FastTravelStationLookupList"][..]),
        ("GetStartingTravelStation", &["FastTravelStationLookupList", "LevelTravelStationLookupList"][..]),
    ] {
        bind_fn(vm, &format!("WillowGame.FastTravelStationsLookup.{native}"), move |c| {
            let Some(me) = c.this else { return Ok(Value::Object(None)) };
            let want = match c.arg(0)? {
                Value::Name(n) => c.vm.space.names.text(*n).to_string(),
                Value::Str(s) => s.to_string(),
                _ => return Ok(Value::Object(None)),
            };
            for list in lists {
                let Some(Value::Array(a)) = read(c.vm, me, list) else { continue };
                for v in a.iter() {
                    if let Value::Object(Some(o)) = v
                        && c.vm.space.names.text(c.vm.space.heap.get(*o)?.name).eq_ignore_ascii_case(&want)
                    {
                        let found = *o;
                        if native == "GetStartingTravelStation" {
                            arrive_at_starting_station(c.vm, found)?;
                        }
                        return Ok(Value::Object(Some(found)));
                    }
                }
            }
            // BL2_MMO fork, HOST STAND-IN (decision 2026-12-12-06): with no saved station of that name (a fresh
            // character, whose default save names none), the starting station is this level's fast-travel station,
            // as the retired UE5 host did (SLICE_WORLD_PLACEMENT.md 1e: the observed save named Sanctuary's). What the
            // game's native returns here is not read (UNVERIFIED).
            if native == "GetStartingTravelStation"
                && let Some(st) = level_fast_travel_station(c.vm)
                && let Some(Value::Object(Some(d))) = read(c.vm, st, "TravelDefinition")
            {
                arrive_at_starting_station(c.vm, d)?;
                return Ok(Value::Object(Some(d)));
            }
            Ok(Value::Object(None))
        })?;
    }
    // BL2_MMO fork (decision 2026-12-12-06): `WillowPlayerController.ReloadDefaultSaveGame`, the new-character branch of
    // `LoadCachedSaveGame` (no cached save). Ported so far: the station step, `ApplyVisitedTeleporterData` with a
    // `PlayerSaveGame` at its class defaults, so the first spawn has its starting station (as `LoadPlayerSaveGame`
    // does for a real save, before `ResurrectPlayer`). The rest of the default save (inventory, skills, missions) is
    // not applied yet: the host's loadout gives the inventory. What the native does beyond this is not read
    // (UNVERIFIED). It was a host no-op before.
    bind_fn(vm, "WillowGame.WillowPlayerController.ReloadDefaultSaveGame", |c| {
        let Some(me) = c.this else { return Ok(Value::None) };
        let class = c.vm.find_class("WillowGame.PlayerSaveGame")?;
        let save = ow_vm::interp::instantiate_from_defaults(c.vm, class)?;
        let f = c.vm.find_function("WillowGame.WillowPlayerController.ApplyVisitedTeleporterData")?;
        c.vm.call(f, Some(me), vec![Value::Object(Some(save))])?;
        Ok(Value::None)
    })?;
    // TravelStationIsSafe(Name): whether a station of that name is in the lookup (UNVERIFIED stand-in: the safety rule
    // is not read).
    bind_fn(vm, "WillowGame.FastTravelStationsLookup.TravelStationIsSafe", |c| {
        let f = c.vm.find_function("WillowGame.FastTravelStationsLookup.FindTravelStationLookupObject")?;
        let arg = c.arg(0)?.clone();
        let found = c.vm.call(f, c.this, vec![arg])?.ret;
        Ok(Value::Bool(matches!(found, Value::Object(Some(_)))))
    })?;
    // The replication info's fast-travel list (`FastTravelLocations`, an array of names): `Clear` empties it,
    // `AddFastTravelLocation(Station)` adds the station's object name once (by the names; the bitfield replication copy
    // is not modelled; UNVERIFIED).
    bind_fn(vm, "WillowGame.WillowGameReplicationInfo.ClearFastTravelLocations", |c| {
        if let Some(me) = c.this {
            write(c.vm, me, "FastTravelLocations", Value::Array(std::rc::Rc::new(Vec::new())))?;
        }
        Ok(Value::None)
    })?;
    bind_fn(vm, "WillowGame.WillowGameReplicationInfo.AddFastTravelLocation", |c| {
        let (Some(me), Ok(Value::Object(Some(station)))) = (c.this, c.arg(0).cloned()) else { return Ok(Value::None) };
        let name = c.vm.space.heap.get(station)?.name;
        let mut list = match read(c.vm, me, "FastTravelLocations") {
            Some(Value::Array(a)) => a.as_ref().clone(),
            _ => Vec::new(),
        };
        if !list.contains(&Value::Name(name)) {
            list.push(Value::Name(name));
        }
        write(c.vm, me, "FastTravelLocations", Value::Array(std::rc::Rc::new(list)))?;
        Ok(Value::None)
    })?;
    // WillowGFxMenuHelperSaveGame.SortResults(out Saves): most recently saved first, by `LastSaveDate`
    // (`yyyymmddhhmmss` text sorts as the date); UNVERIFIED: the game's own order is not read.
    bind_fn(vm, "WillowGame.WillowGFxMenuHelperSaveGame.SortResults", |c| {
        let Value::Array(a) = c.arg(0)?.clone() else { return Ok(Value::None) };
        let date = |vm: &Vm, v: &Value| -> String {
            let Value::Struct(sv) = v else { return String::new() };
            let Some(layout) = vm.space.classes.struct_layout(sv.ty) else { return String::new() };
            layout
                .fields()
                .find(|(_, d)| vm.space.names.text(d.name).eq_ignore_ascii_case("LastSaveDate"))
                .and_then(|(i, _)| match sv.fields.get(i as usize) {
                    Some(Value::Str(s)) => Some(s.to_string()),
                    _ => None,
                })
                .unwrap_or_default()
        };
        let mut items: Vec<(String, Value)> = a.iter().map(|v| (date(c.vm, v), v.clone())).collect();
        items.sort_by(|x, y| y.0.cmp(&x.0));
        c.set_out(0, Value::Array(std::rc::Rc::new(items.into_iter().map(|(_, v)| v).collect())))?;
        Ok(Value::None)
    })?;
    // DLC entitlement: not read. A DLC definition the install's packages hold is taken as installed and licensed
    // (`DownloadableContentDefinition.IsLicensed` / `IsInstalled`, `DownloadableCharacterDefinition.CanPlayAs`: true).
    // UNVERIFIED stand-in: the store's license check is not made, so a DLC class the install carries is playable.
    for native in [
        "WillowGame.DownloadableContentDefinition.IsLicensed",
        "WillowGame.DownloadableContentDefinition.IsInstalled",
        "WillowGame.DownloadableCharacterDefinition.CanPlayAs",
    ] {
        bind_fn(vm, native, |_| Ok(Value::Bool(true)))?;
    }
    // The level-cap upgrade packs and the player's level cap (module notes, `level_cap_packs`).
    bind_fn(vm, "WillowGame.WillowDownloadableContentManager.GetNumberOfLicensedLevelCapUpgrades", |c| {
        Ok(Value::Int(service(c.vm)?.borrow().level_cap_packs as i32))
    })?;
    bind_fn(vm, "WillowGame.WillowPlayerController.GetMaxExpLevel", |c| Ok(Value::Int(max_level(c.vm))))?;
    // The highest overpower level: NATIVE_LOOT.md's "capped at 10 (8 plus 2)" read as 8 with the second pack and 2
    // more with the third, none before (UNVERIFIED: which pack brings which is not read).
    bind_fn(vm, "WillowGame.WillowPlayerController.GetMaximumPossibleOverpowerModifier", |c| {
        let packs = service(c.vm)?.borrow().level_cap_packs;
        Ok(Value::Int(match packs {
            0 | 1 => 0,
            2 => 8,
            _ => 10,
        }))
    })?;
    // SetNeedsProfileWrite(ControllerId, bNeeds): marks the player profile for writing. The host does not write
    // `profile.bin` (the player's own profile stays as the game left it), so the mark is counted and nothing is
    // written. UNVERIFIED stand-in.
    bind_fn(vm, &format!("{M}SetNeedsProfileWrite"), |c| {
        if matches!(c.arg(1)?, Value::Bool(true)) {
            service(c.vm)?.borrow_mut().count("a profile write asked for (the host does not write the profile)");
        }
        Ok(Value::None)
    })?;
    // BL2_MMO fork (decision 2026-12-15-09): the save-side fixup and two save natives, read in the executable.
    bind_fn(vm, "WillowGame.WillowPlayerController.AttemptPostSaveGameCreateFixup", post_save_fixup)?;
    // WillowBaseStats.ReportDirtyStats(), read in the executable (own words): with the online stats service present and
    // the stats not already reporting, it builds a report of every stat entry marked changed, sends it to Gearbox's
    // online statistics service and clears the changed marks. The host has no such service (the same answer as the
    // other statistics submits, ruling R3 of NATIVE_MISSION_NUMBERS.md): nothing is sent and the marks stay.
    // UNVERIFIED.
    bind_fn(vm, "WillowGame.WillowBaseStats.ReportDirtyStats", |_| Ok(Value::None))?;
    // SaveStatsSaveGameData(SaveGame): with a save and the controller's `PlayerStats` set, the save's `StatsData` is
    // emptied and the stats object serialized into it (an Unreal archive, not decoded). The host makes no stats object
    // (`PlayerStats` stays None), so this is the native's own "no stats" case: nothing is written, and the file keeps
    // the `StatsData` it had (the writer never touches that field). UNVERIFIED: a stats object, if one is ever set,
    // is left unserialized here and counted.
    bind_fn(vm, "WillowGame.WillowPlayerController.SaveStatsSaveGameData", |c| {
        if let Some(me) = c.this
            && matches!(read(c.vm, me, "PlayerStats"), Some(Value::Object(Some(_))))
        {
            service(c.vm)?.borrow_mut().count("player stats not serialized into the save (the archive format is not ported)");
        }
        Ok(Value::None)
    })?;
    // SaveDLCExpansionData(SaveGame): each entry of the controller's `DLCExpansionData` appended to the save's, a copy
    // of both fields (the 16-byte entry: an int and a string).
    bind_fn(vm, "WillowGame.WillowPlayerController.SaveDLCExpansionData", |c| {
        let (Some(me), Value::Object(Some(save))) = (c.this, c.arg(0)?.clone()) else { return Ok(Value::None) };
        let Some(Value::Array(mine)) = read(c.vm, me, "DLCExpansionData") else { return Ok(Value::None) };
        if mine.is_empty() || prop_kind(c.vm, save, "DLCExpansionData").is_none() {
            return Ok(Value::None);
        }
        let mut items: Vec<Value> = match read(c.vm, save, "DLCExpansionData") {
            Some(Value::Array(a)) => a.iter().cloned().collect(),
            _ => Vec::new(),
        };
        items.extend(mine.iter().cloned());
        write(c.vm, save, "DLCExpansionData", Value::Array(std::rc::Rc::new(items)))?;
        Ok(Value::None)
    })?;
    // The pre-load fixup and the two values it keeps (`pre_load_fixup`).
    bind_fn(vm, "WillowGame.WillowPlayerController.AttemptPreSaveGameLoadFixup", pre_load_fixup)?;
    bind_fn(vm, "WillowGame.WillowPlayerController.GetExpLevelLoadedFromSavedGame", |c| {
        let pc = c.this;
        Ok(Value::Int(pc.and_then(|pc| service(c.vm).ok()?.borrow().loaded_values.get(&pc).map(|v| v.0)).unwrap_or(0)))
    })?;
    bind_fn(vm, "WillowGame.WillowPlayerController.GetExpPointsLoadedFromSavedGame", |c| {
        let pc = c.this;
        Ok(Value::Int(pc.and_then(|pc| service(c.vm).ok()?.borrow().loaded_values.get(&pc).map(|v| v.1)).unwrap_or(0)))
    })?;
    // The experience a level needs: the installed curve (`ow_balance::curve::experience_required`, verified live for
    // levels 1..59 and recorded for 1..80; NATIVE_PROGRESSION.md section 3), evaluated as the mission bridge does.
    bind_fn(vm, "WillowGame.WillowPlayerController.GetExpPointsRequiredForLevel", |c| {
        let level = int_arg(c, 0);
        let path = ow_core::ObjectPath::parse(ow_mission::bridge::CURVE_PATH).map_err(|e| xp_err(e.to_string()))?;
        let found = c.vm.defs.find(&mut c.vm.space, &path);
        c.vm.log.extend(c.vm.defs.take_log());
        let Ok(Some(curve)) = found else {
            return Err(xp_err(format!("the experience curve {} is not in the install", ow_mission::bridge::CURVE_PATH)));
        };
        let _ = c.vm.defs.ensure_loaded(&mut c.vm.space, curve);
        let sys = c.vm.attrs.clone();
        let r = ow_balance::curve::experience_required(
            &sys,
            &mut ow_attr::api::EvalCx::new(c.vm),
            curve,
            ow_balance::types::ExpLevel::new(level),
        )
        .map_err(|e| xp_err(format!("experience for level {level}: {e}")))?;
        Ok(Value::Int(i32::try_from(r).unwrap_or(i32::MAX)))
    })?;
    // A station's level: its `StationLevelName` (every installed station definition carries one; UNVERIFIED that the
    // native adds nothing, such as a DLC level's own name).
    bind_fn(vm, "WillowGame.TravelStationDefinition.GetStationLevelName", |c| {
        let Some(me) = c.this else { return Ok(Value::Name(c.vm.space.names.intern("None"))) };
        let _ = c.vm.defs.ensure_loaded(&mut c.vm.space, me);
        Ok(match read(c.vm, me, "StationLevelName") {
            Some(v @ Value::Name(_)) => v,
            _ => Value::Name(c.vm.space.names.intern("None")),
        })
    })?;
    // Whether a station belongs to a DLC that is not installed: false, as every DLC the install carries is taken as
    // installed and licensed above (UNVERIFIED stand-in; the DLC manager's records are not read).
    bind_fn(vm, "WillowGame.WillowPlayerController.IsStationToUninstalledDlc", |_| Ok(Value::Bool(false)))?;
    // WillowPlayerController.AddExpansionSavedataToUnloadableItemData(SaveGame, optional bool) and
    // ExtractExpansionSavedataFromUnloadableItemData(...) (NATIVE_SAVE_LOAD.md): the save format's overflow markers
    // inside `UnloadableDlcItemData` (the second currency above 99, playthrough bookkeeping, overpower levels, a
    // controller value whose condition is not read). This host loads the save's fields raw and writes back only the
    // lists it models, and only when they changed, so the clamped fields and the marker entries keep the file's own
    // values: extracting on load and adding on save would give the same bytes. Both are a pass-through, counted.
    // Once the host changes one of the clamped values (Eridium above 99, overpower levels), this must become the real
    // pair. UNVERIFIED.
    for name in ["AddExpansionSavedataToUnloadableItemData", "ExtractExpansionSavedataFromUnloadableItemData"] {
        let what = format!("{name}: a pass-through (the host keeps the save's overflow markers as the file has them)");
        bind_fn(vm, &format!("WillowGame.WillowPlayerController.{name}"), move |c| {
            note(c.vm, &what);
            Ok(Value::None)
        })?;
    }
    // The PS3 split-screen user number: not a PS3, 0 (the value the PC path passes through unread).
    bind_fn(vm, "Engine.PlayerController.GetPS3SplitScreenUserNumber", |_| Ok(Value::Int(0)))?;
    bind_fn(vm, &format!("{M}GetHumanReadableStringFromSaveDateString"), |c| Ok(Value::string(&human_date(&str_arg(c, 0)))))?;
    bind_fn(vm, &format!("{M}GetHumanReadableStringFromTimePlayed"), |c| Ok(Value::string(&human_time(int_arg(c, 0)))))?;
    Ok(())
}

/// `yyyymmddhhmmss` as `yyyy-mm-dd hh:mm`; anything else as it is.
pub fn human_date(d: &str) -> String {
    if d.len() == 14 && d.bytes().all(|b| b.is_ascii_digit()) {
        format!("{}-{}-{} {}:{}", &d[..4], &d[4..6], &d[6..8], &d[8..10], &d[10..12])
    } else {
        d.to_string()
    }
}

/// Seconds as `h:mm`.
pub fn human_time(seconds: i32) -> String {
    let s = seconds.max(0);
    format!("{}:{:02}", s / 3600, (s / 60) % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_strings_and_file_ids() {
        assert_eq!(human_date("20000102030405"), "2000-01-02 03:04");
        assert_eq!(human_date("x"), "x");
        assert_eq!(human_time(3_725), "1:02");
        assert_eq!(file_id(Path::new("Save0007.sav")), 7);
        assert_eq!(file_id(Path::new("Save000a.sav")), 10);
    }
}

/// The time now as year, month (1-12), day, hour, minute and second, in UTC. The game formats the machine's local
/// time; local time needs an operating-system call, which is `unsafe` code, and the workspace forbids that outside
/// the FFI crates (`ow-ffmpeg`, `ow-steam`). Where it should live is the maintainer's call, so the label is UTC for
/// now: a known difference of the time-zone offset, recorded in decision 2026-12-15-09.
pub(crate) fn local_time() -> [u32; 6] {
    civil_from_unix(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()))
}

/// Seconds since 1970-01-01 00:00:00 UTC as year, month, day, hour, minute and second.
fn civil_from_unix(secs: u64) -> [u32; 6] {
    let days = i64::try_from(secs / 86_400).unwrap_or(0);
    let rem = secs % 86_400;
    // Days since 1970-01-01 to a civil date (the proleptic Gregorian calendar).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    let u = |v: i64| u32::try_from(v).unwrap_or(0);
    [u(year), u(month), u(day), u32::try_from(rem / 3600).unwrap_or(0), u32::try_from(rem / 60 % 60).unwrap_or(0), u32::try_from(rem % 60).unwrap_or(0)]
}

#[cfg(test)]
mod date_tests {
    use super::civil_from_unix;

    #[test]
    fn unix_seconds_to_a_civil_date() {
        assert_eq!(civil_from_unix(0), [1970, 1, 1, 0, 0, 0]);
        // Invented instants: a leap day and a year end.
        assert_eq!(civil_from_unix(951_782_400 + 3_661), [2000, 2, 29, 1, 1, 1]);
        assert_eq!(civil_from_unix(1_735_689_599), [2024, 12, 31, 23, 59, 59]);
    }
}
