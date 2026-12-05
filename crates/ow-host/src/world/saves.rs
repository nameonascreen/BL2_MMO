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

fn read(vm: &Vm, o: ObjRef, name: &str) -> Option<Value> {
    let class = vm.space.heap.get(o).ok()?.class;
    let p = vm.space.prop(class, name)?;
    vm.space.read(o, PropAddr::scalar(p)).ok().cloned()
}

fn write(vm: &mut Vm, o: ObjRef, name: &str, v: Value) -> Result<(), VmError> {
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
fn build_struct(vm: &Vm, kind: &PropKind, values: &[(&str, Value)]) -> Option<Value> {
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

fn prop_kind(vm: &Vm, o: ObjRef, name: &str) -> Option<PropKind> {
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
    let class = c.vm.find_class("WillowGame.PlayerSaveGame")?;
    let save = ow_vm::interp::instantiate_from_defaults(c.vm, class)?;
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
    write(c.vm, save, "PlayerClassDefinition", Value::Object(def))?;
    write(c.vm, save, "ExpLevel", Value::Int(s.level))?;
    write(c.vm, save, "ExpPoints", Value::Int(s.exp))?;
    write(c.vm, save, "PlaythroughsCompleted", Value::Int(s.playthroughs_completed))?;
    write(c.vm, save, "SaveGameId", Value::Int(if s.save_id > 0 { s.save_id } else { file_id(&path) }))?;
    write(c.vm, save, "LastSavedDate", Value::string(&s.last_saved))?;
    if let Some(Value::Struct(_)) = read(c.vm, save, "UIPreferences")
        && let Some(kind) = prop_kind(c.vm, save, "UIPreferences")
        && let Some(v) = build_struct(c.vm, &kind, &[("CharacterName", Value::string(&s.name))])
    {
        // Only the name is set; the struct's other fields keep the class defaults' zero.
        write(c.vm, save, "UIPreferences", v)?;
    }
    svc.borrow_mut().loaded.insert(save, (path, m));
    // The loaded save is the controller's cached one from here: `FinishSaveGameLoad` reads it back through
    // `GetCachedSaveGame` without setting it (UNVERIFIED: that the native caches it is read from that use).
    let id = int_arg(c, 0);
    svc.borrow_mut().cached.insert(id, save);
    svc.borrow_mut().count("made a PlayerSaveGame from a save (level, class and name; not skills, items or missions)");
    Ok(Value::Object(Some(save)))
}

/// The checked fields of `save` written into `m` (module notes, `SaveGame`).
fn fill_message(vm: &Vm, save: ObjRef, m: &mut Message) {
    use ow_save::model as f;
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

fn save_game(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let Some(me) = c.this else { return Ok(Value::None) };
    let Ok(Value::Object(Some(save))) = c.arg(1).cloned() else { return Ok(Value::None) };
    let file = str_arg(c, 2);
    let svc = service(c.vm)?;
    let (from, mut m) = svc.borrow().loaded.get(&save).cloned().map_or((None, Message::default()), |(p, m)| (Some(p), m));
    let dir = svc.borrow().dir.clone();
    let path = {
        let p = PathBuf::from(&file);
        if p.is_absolute() { p } else if let Some(d) = &dir { d.join(p.file_name().unwrap_or_default()) } else { p }
    };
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

/// Binds the manager natives and installs the service (module notes).
pub fn register(vm: &mut Vm) -> Result<(), VmError> {
    use ow_combat::hit::bind_fn;
    if vm.service::<Saves>().is_none() {
        vm.add_service(Saves { dir: save_dir(), ..Saves::default() })?;
    }
    const M: &str = "WillowGame.WillowSaveGameManager.";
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
        Ok(Value::Object(service(c.vm)?.borrow().cached.get(&id).copied()))
    })?;
    bind_fn(vm, &format!("{M}HasCachedPlayerSaveGame"), |c| {
        let id = int_arg(c, 0);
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
        for (list, def_class) in [
            ("FastTravelStationLookupList", "WillowGame.FastTravelStationDefinition"),
            ("LevelTravelStationLookupList", "WillowGame.LevelTravelStationDefinition"),
        ] {
            let paths = c.vm.defs.exports_of_class(def_class).map_err(VmError::Def)?;
            let mut objs = Vec::new();
            for p in paths {
                let found = c.vm.defs.find(&mut c.vm.space, &p);
                c.vm.log.extend(c.vm.defs.take_log());
                if let Ok(Some(o)) = found {
                    let _ = c.vm.defs.ensure_loaded(&mut c.vm.space, o);
                    objs.push(Value::Object(Some(o)));
                }
            }
            counts.push(objs.len());
            write(c.vm, l, list, Value::Array(std::rc::Rc::new(objs)))?;
        }
        if matches!(read(c.vm, me, "MasterFastTravelStationList"), Some(Value::Object(None))) {
            let _ = write(c.vm, me, "MasterFastTravelStationList", Value::Object(Some(l)));
        }
        service(c.vm)?.borrow_mut().count(format!("built the travel station lookup: {} fast travel, {} level stations", counts[0], counts[1]));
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
                        return Ok(Value::Object(Some(*o)));
                    }
                }
            }
            Ok(Value::Object(None))
        })?;
    }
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
