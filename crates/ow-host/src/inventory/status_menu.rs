//! Lane R8-UPINV (BL2_MMO fork, AI-assisted, Claude Code). Opening the inventory the game's way: the game's own
//! `WillowPlayerController.ShowStatusMenu_Inventory` runs on the local controller, and the game's script opens the
//! StatusMenu movie through the fork's movie path (`crate::world::movies`). Decision: [`crate::inventory::RECORD`].
//!
//! **What the script does** (read with `research/script_disasm.py`; listings under ignored `local/analysis/`, none
//! reproduced): `ShowStatusMenu_Inventory` sets the controller's `QuickAccessScreen` to the inventory screen and calls
//! `ShowStatusMenu`, which asks `CanShowModalMenu`, cancels a trade, sets `bStatusMenuOpen` and calls the viewport
//! client's `ViewportUI.RunStatusMenu`. The HUD's `RunStatusMenu` closes the HUD movie and sets a 0.1 s timer for
//! `PlayStatusMovie`, which plays `HUDDefinition.StatusMenuDefinition` through the controller's `GFxUIManager` and keeps
//! it in `WillowHUD.StatusMenuExMovie`. The movie's own `HandleInputKey` closes it again (`ScreenExitKey`, read from the
//! `StatusMenu` action), as do Escape through `WillowHUD.CloseStatusMenu`.
//!
//! **Here:** a request ([`request_open`]: the window's key, a play script's `inventory` segment, or
//! `OW_INVENTORY_AFTER_TICKS=N` for headless runs) is carried out on the world thread after the next world step: the
//! function runs on the local controller and its outcome is counted. Whether the movie came up is read back from
//! `myHUD.StatusMenuExMovie` each tick ([`StatusMenu::lines`]). Which natives the script stops at is the run's
//! report, not a claim here. Every rule is **UNVERIFIED** in the running game (no bl-sdk session on this machine).

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use ow_core::DetMap;
use ow_object::ids::{ObjRef, PropAddr};
use ow_object::value::Value;
use ow_vm::api::Vm;

/// The script function a request runs on the local controller.
pub const OPEN_FUNCTION: &str = "WillowGame.WillowPlayerController.ShowStatusMenu_Inventory";
/// The HUD's close function (Escape when the movie does not take the key itself).
pub const CLOSE_FUNCTION: &str = "WillowGame.WillowHUD.CloseStatusMenu";

static OPEN_REQUESTS: AtomicU32 = AtomicU32::new(0);
/// BL2_MMO fork (decision 2026-12-14-25): which screen the last open request asked for ([`SCREENS`]; 0 is the
/// inventory).
static OPEN_SCREEN: AtomicU32 = AtomicU32::new(0);
static PAUSE_REQUESTS: AtomicU32 = AtomicU32::new(0);
/// BL2_MMO fork (decision 2026-12-15-02): the flag `SetGFxPauseMenuOpenState` sets.
pub static PAUSE_MENU_OPEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// The pause menu's script entry (the `PauseMenu` action).
pub const PAUSE_FUNCTION: &str = "WillowGame.WillowPlayerController.ShowPauseMenu";

/// BL2_MMO fork (decision 2026-12-14-25): the status menu's screens by the action bound to their key, each opened by
/// the controller's own script function (each sets `QuickAccessScreen` and calls `ShowStatusMenu`).
pub const SCREENS: [(&str, &str); 6] = [
    ("Inventory", OPEN_FUNCTION),
    ("StatusMenu", "WillowGame.WillowPlayerController.ShowStatusMenu"),
    ("Skills", "WillowGame.WillowPlayerController.ShowStatusMenu_Skills"),
    ("Logs", "WillowGame.WillowPlayerController.ShowStatusMenu_Logs"),
    ("Map", "WillowGame.WillowPlayerController.ShowMap"),
    ("Challenges", "WillowGame.WillowPlayerController.ShowStatusMenu_Challenges"),
];

/// Asks for the status menu to open at the screen of `action` (a [`SCREENS`] action name; carried out on the world
/// thread). Returns whether the action names a screen.
pub fn request_screen(action: &str) -> bool {
    let Some(i) = SCREENS.iter().position(|(a, _)| *a == action) else { return false };
    OPEN_SCREEN.store(i as u32, Ordering::Relaxed);
    OPEN_REQUESTS.fetch_add(1, Ordering::Relaxed);
    true
}

/// Asks for the game's pause menu (the controller's `ShowPauseMenu`; carried out on the world thread).
pub fn request_pause() {
    PAUSE_REQUESTS.fetch_add(1, Ordering::Relaxed);
}
static CLOSE_REQUESTS: AtomicU32 = AtomicU32::new(0);
/// Whether the StatusMenu movie was open at the last world tick (the window's input and the play screenshots read it).
static OPEN: AtomicBool = AtomicBool::new(false);

/// Asks for the inventory to open (carried out on the world thread).
pub fn request_open() {
    OPEN_SCREEN.store(0, Ordering::Relaxed);
    OPEN_REQUESTS.fetch_add(1, Ordering::Relaxed);
}

/// Asks for the open StatusMenu to close through the HUD's own `CloseStatusMenu`.
pub fn request_close() {
    CLOSE_REQUESTS.fetch_add(1, Ordering::Relaxed);
}

/// Whether the game's StatusMenu movie was open at the last world tick.
pub fn is_open() -> bool {
    OPEN.load(Ordering::Relaxed)
}

/// BL2_MMO fork: how often another movie's list cells are read, world ticks.
const LIST_CELL_TICKS: u64 = 5;

/// What happened, by kind (a VM service), for the run's report.
#[derive(Debug, Default)]
pub struct StatusMenu {
    pub counts: DetMap<String, u64>,
    pub ticks: u64,
    /// The StatusMenu movie object while it is open.
    pub movie: Option<ObjRef>,
    /// The first tick it was seen open.
    pub opened_at: Option<u64>,
    /// What the feed wrote into it (`crate::inventory::feed`).
    pub fed: super::feed::Fed,
    /// Lane R9-INVENTORY: the world items' report lines (`crate::inventory::world_items`), refreshed each tick.
    pub extra: Vec<String>,
}

impl StatusMenu {
    pub fn count(&mut self, key: impl Into<String>) {
        *self.counts.entry(key.into()).or_default() += 1;
    }

    pub fn lines(&self) -> Vec<String> {
        let mut out: Vec<String> = self.counts.iter().map(|(k, n)| format!("inventory (R8-UPINV) {k} x{n}")).collect();
        out.push(format!(
            "inventory (R8-UPINV) StatusMenu movie {} (first seen open at tick {})",
            if self.movie.is_some() { "open" } else { "not open" },
            self.opened_at.map_or_else(|| "none".to_string(), |t| t.to_string())
        ));
        out.extend(self.extra.iter().cloned()); // Lane R9-INVENTORY
        out
    }
}

fn read(vm: &Vm, o: ObjRef, name: &str) -> Option<Value> {
    let class = vm.space.heap.get(o).ok()?.class;
    let p = vm.space.prop(class, name)?;
    vm.space.read(o, PropAddr::scalar(p)).ok().cloned()
}

fn object(vm: &Vm, o: ObjRef, name: &str) -> Option<ObjRef> {
    match read(vm, o, name)? {
        Value::Object(Some(x)) => Some(x),
        _ => None,
    }
}

/// The controller's HUD's `StatusMenuExMovie`, when one is open.
pub fn status_movie(vm: &Vm, controller: ObjRef) -> Option<ObjRef> {
    let hud = object(vm, controller, "myHUD");
    if let Some(m) = hud.and_then(|h| object(vm, h, "StatusMenuExMovie")) {
        return Some(m);
    }
    // Lane R9-INVENTORY: with the world's weapons given, `WillowHUD.PlayStatusMovie` can stop after
    // `WillowGFxUIManager.PlayMovie` has started the movie and before it stores it in `StatusMenuExMovie`; the movie is
    // then still one of the controller's UI manager's `ScreenMovies`, where `PlayMovie` keeps it. Read from there.
    let manager = object(vm, controller, "GFxUIManager")?;
    let wanted = vm.space.classes.by_path("WillowGame.StatusMenuExGFxMovie")?;
    match read(vm, manager, "ScreenMovies")? {
        Value::Array(a) => a.iter().find_map(|v| match v {
            Value::Object(Some(o)) if vm.space.heap.get(*o).is_ok_and(|x| vm.space.classes.is_child_of(x.class, wanted)) => Some(*o),
            _ => None,
        }),
        _ => None,
    }
}

/// `WillowGameViewportClient.ViewportUI`, which `ShowStatusMenu` goes through: the client's own `Init` sets it to its
/// `UIController` cast to `WillowUIInteraction` (script), but the fork makes the viewport client without running that
/// `Init` (`crate::world::controller::set_up_engine_players`). So, when it is unset and the `UIController` the fork
/// made is a `WillowUIInteraction`, it is set here the way that line of `Init` sets it (a stand-in for the one line;
/// the rest of `Init`, the online delegates, is not run). Returns what was done, once.
fn ensure_viewport_ui(vm: &mut Vm, pc: ObjRef) -> Option<String> {
    let client = object(vm, pc, "Player").and_then(|p| object(vm, p, "ViewportClient"))?;
    if object(vm, client, "ViewportUI").is_some() {
        return None;
    }
    let Some(ui) = object(vm, client, "UIController") else {
        return Some("ViewportUI unset and the viewport client has no UIController".into());
    };
    let wanted = vm.find_class("WillowGame.WillowUIInteraction").ok()?;
    let class = vm.space.heap.get(ui).ok()?.class;
    if !vm.space.classes.is_child_of(class, wanted) {
        return Some(format!("ViewportUI unset: the UIController is a {}, not a WillowUIInteraction", ow_attr::eval::class_path(&vm.space, ui)));
    }
    let cclass = vm.space.heap.get(client).ok()?.class;
    let p = vm.space.prop(cclass, "ViewportUI")?;
    match vm.space.write(client, PropAddr::scalar(p), Value::Object(Some(ui))) {
        Ok(_) => Some("ViewportUI set to the UIController (WillowGameViewportClient.Init's line; stand-in)".into()),
        Err(e) => Some(format!("ViewportUI not set: {e}")),
    }
}

/// What the script's path reads, for the report: `bStatusMenuOpen` (set once `CanShowModalMenu` passed), the
/// viewport client and its `ViewportUI`, the HUD and its class.
fn diagnosis(vm: &Vm, pc: ObjRef) -> String {
    let flag = match read(vm, pc, "bStatusMenuOpen") {
        Some(Value::Bool(b)) => b.to_string(),
        _ => "unread".into(),
    };
    let player = object(vm, pc, "Player");
    let client = player.and_then(|p| object(vm, p, "ViewportClient"));
    let ui = client.and_then(|c| object(vm, c, "ViewportUI"));
    let hud = object(vm, pc, "myHUD");
    let class = |o: Option<ObjRef>| o.map_or_else(|| "None".to_string(), |o| ow_attr::eval::class_path(&vm.space, o));
    format!(
        "bStatusMenuOpen {flag}, Player {}, ViewportClient {}, ViewportUI {}, myHUD {}",
        class(player),
        class(client),
        class(ui),
        class(hud)
    )
}

/// Calls `function` on `on` with no arguments and counts the outcome under `what`.
fn run(vm: &mut Vm, svc: &std::rc::Rc<std::cell::RefCell<StatusMenu>>, function: &str, on: ObjRef, what: &str) {
    match vm.find_function(function) {
        Ok(f) => match vm.call(f, Some(on), Vec::new()) {
            Ok(_) => svc.borrow_mut().count(format!("{what} ran")),
            Err(e) => {
                let msg = e.to_string().lines().next().unwrap_or_default().chars().take(200).collect::<String>();
                svc.borrow_mut().count(format!("{what} stopped: {msg}"));
            }
        },
        Err(_) => svc.borrow_mut().count(format!("{what}: no {function}")),
    }
}

/// Void natives the StatusMenu's open path reaches, bound as counted no-ops (their bodies were not read: no
/// executable analysis on this machine). Each call is counted in the report, so the gap stays visible; a native with
/// a return value or an out parameter is never bound here (checked at bind time), so no value is invented. What each
/// would do in the game, by its name only (UNVERIFIED): `HUDIsClosing` tells the HUD's native side its movie is
/// closing; `SortContainer` sorts the backpack list (the backpack sort is native, AGENTS.md); `SetDissimilarCells`
/// marks cells that differ from the compared item; `UpdateCardPanel` fills the item card from the selected item (the
/// fork's feed writes the card instead, `crate::inventory::feed`); `UpdateMissionTextList` fills the mission log;
/// `SaveTabView` stores the 3D menu's tab view; `CleanupDestroyedMovies` (called when a movie hides the HUD) frees
/// movies destroyed earlier (the fork's movie service drops a closed movie itself); `OverridePostProcessSettings` and
/// `ClearPostProcessSettingsOverride` blend the 3D menu's post-process look in and out (the fork's post chain takes
/// no override: the menu's own look is not applied).
pub const NOOP_NATIVES: &[&str] = &[
    "WillowGame.WillowHUD.HUDIsClosing",
    "WillowGame.StatusMenuExGFxMovie.SortContainer",
    "WillowGame.StatusMenuExGFxMovie.SetDissimilarCells",
    "WillowGame.StatusMenuExGFxMovie.UpdateCardPanel",
    "WillowGame.StatusMenuExGFxMovie.UpdateMissionTextList",
    "WillowGame.WillowGFxThirdPersonMovie.SaveTabView",
    "WillowGame.WillowGFxMovie.CleanupDestroyedMovies",
    "Engine.LocalPlayer.OverridePostProcessSettings",
    "Engine.LocalPlayer.ClearPostProcessSettingsOverride",
];

/// Binds [`NOOP_NATIVES`] (void ones only, an existing binding kept), each call counted in the [`StatusMenu`] report.
pub fn register(vm: &mut Vm) -> Result<(), ow_vm::error::VmError> {
    if vm.service::<StatusMenu>().is_none() {
        vm.add_service(StatusMenu::default())?;
    }
    // BL2_MMO fork (decision 2026-12-15-02): `WillowPlayerController.SetGFxPauseMenuOpenState(bool)`, read in the
    // executable (own-words note in the decision): it keeps the bool as a single flag bit on an engine-wide object,
    // not on the controller, and does nothing else. The host keeps it in [`PAUSE_MENU_OPEN`]; nothing reads it yet.
    ow_combat::hit::bind_fn(vm, "WillowGame.WillowPlayerController.SetGFxPauseMenuOpenState", |c| {
        let open = matches!(c.arg(0), Ok(Value::Bool(true)));
        PAUSE_MENU_OPEN.store(open, Ordering::Relaxed);
        Ok(Value::None)
    })?;
    // `WillowGFxUIManager.ModalGameMenuCount()` (not read): a stand-in from its name and its script callers
    // (`PlayMovie` lets a modal definition spawn only while it answers 0; `ScreenMovie_OnClosed` reacts when it falls
    // to 0): the manager's `ScreenMovies` whose definition (`MyDefinition`) has `bIsModalGameMenu` set. UNVERIFIED.
    ow_combat::hit::bind_fn(vm, "WillowGame.WillowGFxUIManager.ModalGameMenuCount", |c| {
        let Some(me) = c.this else { return Ok(Value::Int(0)) };
        let movies = match read(c.vm, me, "ScreenMovies") {
            Some(Value::Array(a)) => a.iter().filter_map(|v| if let Value::Object(Some(o)) = v { Some(*o) } else { None }).collect::<Vec<_>>(),
            _ => Vec::new(),
        };
        let n = movies
            .into_iter()
            .filter(|m| object(c.vm, *m, "MyDefinition").is_some_and(|d| matches!(read(c.vm, d, "bIsModalGameMenu"), Some(Value::Bool(true)))))
            .count();
        if let Some(s) = c.vm.service::<StatusMenu>()
            && let Ok(mut s) = s.try_borrow_mut()
        {
            s.count(format!("native ModalGameMenuCount (stand-in) answered {n}"));
        }
        Ok(Value::Int(i32::try_from(n).unwrap_or(i32::MAX)))
    })?;
    // `WillowPlayerController.WantsThirdPersonMenu()` (not read): false, a stand-in. The fork has no third-person menu
    // stage (the camera moving to face the player's pawn), so the 3D menu movie's `Start` takes its script's other
    // branch (`bSuppressingThirdPersonMenu`, the first-person hands lowered). In the game it is likely true on PC with
    // the menu stage enabled: UNVERIFIED either way.
    ow_combat::hit::bind_fn(vm, "WillowGame.WillowPlayerController.WantsThirdPersonMenu", |c| {
        if let Some(s) = c.vm.service::<StatusMenu>()
            && let Ok(mut s) = s.try_borrow_mut()
        {
            s.count("native WantsThirdPersonMenu (stand-in) answered false");
        }
        Ok(Value::Bool(false))
    })?;
    // `StatusMenuExGFxMovie.StaticFilterMissions(out Missions)` (not read): drops, by its name, the missions the menu
    // should not list. Stand-in: nothing is dropped (the out array is left as the script passed it). UNVERIFIED.
    ow_combat::hit::bind_fn(vm, "WillowGame.StatusMenuExGFxMovie.StaticFilterMissions", |c| {
        if let Some(s) = c.vm.service::<StatusMenu>()
            && let Ok(mut s) = s.try_borrow_mut()
        {
            s.count("native StaticFilterMissions (stand-in) filtered nothing");
        }
        Ok(Value::None)
    })?;
    // `WillowPlayerController.CanHoldWeapon(Weapon, ?, ?)` (not read; reached when the 3D menu lowers the first-person
    // hands): a stand-in from its name and the controller's own restriction flag (`QueryRestricted` reports
    // `bWeaponsRestricted`): true unless `bWeaponsRestricted` is set. UNVERIFIED.
    ow_combat::hit::bind_fn(vm, "WillowGame.WillowPlayerController.CanHoldWeapon", |c| {
        let restricted = c.this.is_some_and(|pc| matches!(read(c.vm, pc, "bWeaponsRestricted"), Some(Value::Bool(true))));
        if let Some(s) = c.vm.service::<StatusMenu>()
            && let Ok(mut s) = s.try_borrow_mut()
        {
            s.count(format!("native CanHoldWeapon (stand-in) answered {}", !restricted));
        }
        Ok(Value::Bool(!restricted))
    })?;
    for path in NOOP_NATIVES {
        let Ok(id) = vm.find_function(path) else { continue };
        let Some(decl) = vm.function(id) else { continue };
        if decl.result.is_some() || decl.params.iter().any(|p| p.is_out()) {
            continue;
        }
        let what = format!("native {} (not read; counted no-op)", path.rsplit('.').next().unwrap_or(path));
        ow_combat::hit::bind_fn(vm, path, move |c| {
            if let Some(s) = c.vm.service::<StatusMenu>()
                && let Ok(mut s) = s.try_borrow_mut()
            {
                s.count(what.clone());
            }
            Ok(Value::None)
        })?;
    }
    Ok(())
}

/// A vector struct's X, Y and Z.
fn vector(vm: &Vm, v: &Value) -> Option<[f32; 3]> {
    let Value::Struct(s) = v else { return None };
    let layout = vm.space.classes.struct_layout(s.ty)?;
    let mut out = [0.0; 3];
    for (k, n) in ["X", "Y", "Z"].iter().enumerate() {
        let (i, _) = layout.fields().find(|(_, d)| vm.space.names.text(d.name).eq_ignore_ascii_case(n))?;
        out[k] = match s.fields.get(i as usize)? {
            Value::Float(f) => *f,
            _ => return None,
        };
    }
    Some(out)
}

/// The tick at which the world's chests and vending machines are listed (after the population points spawned theirs).
const USABLES_AT_TICK: u64 = 120;

/// The world's interactive objects (and vending machines), with their definition and where they stand
/// (for the report, and for placing a run next to one; a census, no behaviour).
pub fn usables(vm: &Vm) -> Vec<String> {
    let actors: Vec<ObjRef> = match vm.service::<ow_world::actors::Actors>() {
        Some(a) => match a.try_borrow() {
            Ok(a) => a.list().to_vec(),
            Err(_) => return Vec::new(),
        },
        None => return Vec::new(),
    };
    let mut out = Vec::new();
    for a in actors {
        if ow_world::actors::is_destroyed(&vm.space, a).unwrap_or(true) {
            continue;
        }
        let class = ow_attr::eval::class_path(&vm.space, a);
        let def = object(vm, a, "InteractiveObjectDefinition").and_then(|d| ow_vm::path_name::path_name(vm, d).ok());
        let text = class.to_ascii_lowercase();
        if !(text.contains("interactiveobject") || text.contains("vending")) {
            continue;
        }
        let at = read(vm, a, "Location").and_then(|v| vector(vm, &v)).map_or_else(|| "unread".to_string(), |p| format!("{:.0} {:.0} {:.0}", p[0], p[1], p[2]));
        out.push(format!("usable {class} {} at {at}", def.as_deref().unwrap_or("(no definition)")));
    }
    out
}

/// One world tick (after the step, before the movies advance): carries out the requests and reads back whether the
/// StatusMenu is open.
pub fn tick(vm: &mut Vm, controller: Option<ObjRef>) {
    if vm.service::<StatusMenu>().is_none() && register(vm).is_err() {
        return;
    }
    let Some(svc) = vm.service::<StatusMenu>() else { return };
    let ticks = {
        let mut s = svc.borrow_mut();
        s.ticks += 1;
        s.ticks
    };
    // A headless test input, as `OW_USE_AFTER_TICKS` is for use: one open request on the N-th tick.
    static AFTER: std::sync::OnceLock<Option<u64>> = std::sync::OnceLock::new();
    let after = *AFTER.get_or_init(|| std::env::var("OW_INVENTORY_AFTER_TICKS").ok().and_then(|v| v.parse::<u64>().ok()));
    if after == Some(ticks) {
        request_open();
    }
    if ticks == USABLES_AT_TICK {
        let lines = usables(vm);
        let mut s = svc.borrow_mut();
        lines.into_iter().for_each(|l| s.count(l));
    }
    // Lane R9-INVENTORY: the loadout's weapons given to the world's inventory manager, then read back.
    super::world_items::tick(vm, controller);
    if let Some(w) = vm.service::<super::world_items::WorldItems>() {
        let lines = w.borrow().lines();
        svc.borrow_mut().extra = lines;
    }
    let Some(pc) = controller else {
        OPEN.store(false, Ordering::Relaxed);
        if OPEN_REQUESTS.swap(0, Ordering::Relaxed) > 0 {
            svc.borrow_mut().count("open asked with no local controller");
        }
        return;
    };
    let open_asked = OPEN_REQUESTS.swap(0, Ordering::Relaxed) > 0;
    let close_asked = CLOSE_REQUESTS.swap(0, Ordering::Relaxed) > 0;
    let movie = status_movie(vm, pc);
    if open_asked && movie.is_none() {
        if let Some(note) = ensure_viewport_ui(vm, pc) {
            svc.borrow_mut().count(note);
        }
        let (_, function) = SCREENS[(OPEN_SCREEN.load(Ordering::Relaxed) as usize).min(SCREENS.len() - 1)];
        let label = function.rsplit('.').next().unwrap_or(function);
        run(vm, &svc, function, pc, label);
        let d = diagnosis(vm, pc);
        svc.borrow_mut().count(format!("after {label}: {d}"));
    } else if open_asked {
        svc.borrow_mut().count("open asked while the StatusMenu is open (ignored)");
    }
    // BL2_MMO fork (decision 2026-12-14-25): the pause menu, by the game's own entry, when no status menu is open.
    if PAUSE_REQUESTS.swap(0, Ordering::Relaxed) > 0 {
        if movie.is_none() {
            run(vm, &svc, PAUSE_FUNCTION, pc, "ShowPauseMenu");
        } else {
            svc.borrow_mut().count("pause asked while the StatusMenu is open (the menu takes the key)");
        }
    }
    if close_asked && movie.is_some() {
        if let Some(hud) = object(vm, pc, "myHUD") {
            run(vm, &svc, CLOSE_FUNCTION, hud, "CloseStatusMenu");
        }
    }
    let movie = status_movie(vm, pc);
    match movie {
        Some(m) => {
            let inv = super::model::published();
            let mut fed = std::mem::take(&mut svc.borrow_mut().fed);
            let mut notes = Vec::new();
            super::feed::tick(vm, m, inv.as_ref(), &mut fed, &mut |n| notes.push(n));
            let mut s = svc.borrow_mut();
            s.fed = fed;
            notes.into_iter().for_each(|n| s.count(n));
        }
        None => {
            // BL2_MMO fork (decision 2026-12-11-18): another movie's inventory lists (a vending machine's) get the same
            // cell thumbnails; the cells are read every few ticks while such a list is open (and kept in between).
            if super::list::listed(vm).is_empty() {
                super::feed::closed();
            } else if ticks % LIST_CELL_TICKS == 0 {
                let mut notes = Vec::new();
                super::feed::backpack_cells(vm, &mut |n| notes.push(n));
                let mut s = svc.borrow_mut();
                notes.into_iter().for_each(|n| s.count(format!("other list: {n}")));
            }
        }
    }
    let mut s = svc.borrow_mut();
    if movie.is_some() && s.opened_at.is_none() {
        s.opened_at = Some(ticks);
    }
    s.movie = movie;
    OPEN.store(movie.is_some(), Ordering::Relaxed);
}
