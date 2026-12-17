//! Owner: BL2_MMO fork. Controller natives in `ParityMode::Off` that no NATIVE note covers, ported from the stock UE3
//! (UDK) behaviour as a placeholder, the way NATIVE_ENGINE_CORE.md allows public UE3 behaviour where the executable
//! was not read. AI-assisted (Claude Code, BL2_MMO fork). **UNVERIFIED**: none of this was read in BL2's executable.
//!
//! - `Controller.InitNavigationHandle()`: in stock UE3 this is script: with a `NavigationHandleClass` set and no
//!   `NavigationHandle` yet, the controller gets a new handle of that class, from its class defaults, as script `New`
//!   makes one (from class defaults, the controller as outer; script `New`'s component and per-object-config
//!   preflight is not repeated here). BL2 declares it native; its body is not read. Otherwise nothing.
//! - `PlayerController.SetViewTarget(NewViewTarget, TransitionParams)` (and `WillowPlayerController`'s, both native in
//!   BL2): the stock rule's no-camera case only. With no `PlayerCamera`, `ViewTarget` becomes the argument, or the
//!   controller itself for None. With a `PlayerCamera` set, the camera's own view-target change (its blend by the
//!   transition parameters) is `NotYet { NotRead }`. Any other part of BL2's native (a notification, a replicated
//!   call) is not done. `PlayerController.GetViewTarget()`: the same no-camera case, `ViewTarget`, or the controller for
//!   None; with a `PlayerCamera`, `NotYet { NotRead }`. `WillowPlayerController.GetPlayerViewPoint(out Location, out
//!   Rotation, ...)`: with no camera, the view target's `Location` and the controller's `Rotation` (a placeholder for
//!   the stock no-camera view; the pawn's eye height is not added); with a camera, `NotYet { NotRead }`.
//! - `GearboxGlobals.GetPlatform()`: the entry `GBXPlatform_PC` of the return value's own enum (`EGBXPlatform`), found
//!   by name: this engine runs on the player's PC install. A return type without that entry is a typed error.
//! - `GameInfo.GetNextPlayerID()`: stock UE3's rule as remembered (no record here): 256, or one past the highest
//!   `PlayerID` of a live `PlayerReplicationInfo` in the world when that is higher. Only uniqueness is relied on.
//! - `WorldInfo.IsInSeamlessTravel()`: false. The host loads the map directly and has no seamless travel, so none is
//!   ever in progress (a fact of this host, not a reading of the native).
//! - `PlayerController.HasClientLoadedCurrentWorld()`: in a standalone world every controller's client is this
//!   process, which has loaded the world: true. Elsewhere `NotYet { NotRead }` (a remote client's load state).
//! - `PlayerController.GetPlayerNetworkAddress()`: in a standalone world no controller has a network connection, so
//!   there is no address: the empty string. Elsewhere `NotYet { NotRead }`.
//! - `WorldInfo.IsConsoleBuild(ConsoleType)`: false for every console type: this engine runs the player's PC install.
//! - `WillowPlayerController.ClientPlayBinkMovie(Name, ...)`, `IsBinkMoviePlaying(Name)`, `IsAnyBinkMoviePlaying()`,
//!   `StopAnyBinkMovie()` (BL2_MMO fork, decision 2026-12-12-13): the window's movie queue (`crate::bink`). A movie that
//!   cannot play (no window, no file, no FFmpeg) is skipped and is never "playing", so a script waiting on it goes on.
//! - `WorldInfo.GetGameSequence()`: the persistent level's root Kismet sequence ([`find_game_sequence`]): the one
//!   `Sequence` export of the map file whose outer is the level (sub-sequences have a sequence as their outer). Stock
//!   UE3 answers the level's first game sequence; that this export is it is a structural reading (UNVERIFIED). No
//!   such export, or several, is `NotYet { NotRead }`.
//! - `Sequence.FindSeqObjectsByClass(DesiredClass, bRecursive, out OutputObjects)`: stock UE3's walk as remembered:
//!   the sequence's `SequenceObjects` in order; each non-None object of `DesiredClass` (or a child) is appended to
//!   the array unless already in it; with `bRecursive`, a `Sequence` entry is then walked the same way, depth first.
//!   The array starts from the caller's contents (not emptied). A None class is `NotYet { NotRead }`.
//! - The `GearboxGlobals` manager getters of [`GEARBOX_GLOBALS_GETTERS`]: the globals object's field of the same name
//!   (`GetGFxManager` gives `TheGFxManager`), as upstream's `WillowGlobals` getters answer theirs (`ow_combat::go_down`).
//!   Whether a native creates its manager when the field is None is not read.
//! - `WillowHUD.GetHUDMovie()` and `WillowPlayerController.GetHUDMovie()`: the HUD's `HUDMovie` field (the controller's
//!   through its `myHUD`), or None with no HUD. By name and field (UNVERIFIED); most script callers null-check it.
//! - `Actor.IsInPersistentLevel(bIncludeLevelStreamingPersistent)`: whether the actor's level is the persistent one. A
//!   placed actor's outer is its level file's level and the persistent level is the world info's outer; an actor with
//!   no outer was spawned, which puts it in the persistent level (stock UE3). With the argument set and the answer
//!   false, `NotYet { NotRead }` (which streamed levels count as persistent is not read).
//! - `WillowGameInfo.SetRestartPlayerAfterLogin(PlayerIndex, bRestart)` and `ShouldRestartPlayerAfterLogin(PlayerIndex)`:
//!   a per-player flag kept across map loads ([`RestartAfterLogin`]). The front end sets it when it opens a level for
//!   play (`WillowPlayerController.openlArg`); the host's launch straight into a map stands for that open, so player 0
//!   starts with it set (a harness input, UNVERIFIED). Other players start clear.
//! - `WillowPlayerPawnDataManager.LoadPlayerPawnData(Path, ...)`: the object at the full path `Path`, found in the
//!   installed packages and loaded through the store, or None when no package holds it. The family's natives are not
//!   read (NATIVE_PAWN_DATA.md); this is the synchronous load its name and its one caller (`RestartAfterLogin`, which
//!   passes the player class's pawn archetype path) describe. UNVERIFIED.
//! - `WorldInfo.IsMenuLevel(MapName)`: whether the map (the current one for an empty name) is the install's front-end
//!   map, `Menumap` (compared without case). By the installed file's name; UNVERIFIED.
//! - `MissionTracker.IsDataValid()`: the tracker's `bDataValidated`, nothing else (NATIVE_CONTROLLER_HELPERS.md, "who sets
//!   it" still open: `ValidateData` is its only writer). Keep-existing: `ow_mission`'s bridge wins where it is registered.
//! - `UIRoot.SetDataStoreFieldValue(Markup, FieldValue, Owner)` / `GetDataStoreFieldValue(Markup, out FieldValue,
//!   Owner)` for a `<Registry:Key>` markup: the registry data store as stock UE3's in-memory key/value store, kept for
//!   the run ([`Registry`], keys compared in any case). A write keeps the whole field value and answers true; a read
//!   of a key written before gives it back and answers true, else false with the out value untouched (the store
//!   starts empty in a fresh run). The press-start movie writes `HasBeenThroughTitleScreen` and the like. UNVERIFIED
//!   (stock behaviour as remembered; the native is not read). Any other data store is `NotYet { NotRead }`.
//! - `UIInteraction.GetPlayerCount()`: the engine's local players: the world's list, or 1 before login (the map route
//!   makes the one local player first). More than one is not modelled.
//! - **The engine's player objects** ([`set_up_engine_players`], before the map load): NATIVE_MAP_LOAD.md 6.1 reads the
//!   start-up script: `GameViewportClient.Init` ends with `CreateInitialPlayer`, which makes the local player, sets its
//!   `ViewportClient` and appends it to `Engine.GamePlayers`. Here: a viewport client (the engine's
//!   `GameViewportClientClass`, else the class its `GameViewportClientClassName` names, else `Engine.GameViewportClient`)
//!   with the engine as outer, in `GameEngine.GameViewport`; the local player's `ViewportClient`; `GamePlayers` =
//!   [the local player]; and the viewport's UI controller (its `UIControllerClass`, the viewport as outer, in
//!   `UIController`), the stock UE3 viewport's creation (a placeholder). `UIRoot.GetCurrentUIController()` answers
//!   that controller.
//! - `WillowGameInfo.GetBlackMarketUpgradeManager()`: the game info's `GlobalBlackMarketUpgradeManager`, spawned (an
//!   actor of the field's declared class, owned by the game info) and stored when it is None: its one script caller
//!   (`WillowGameInfo.PostBeginPlay`) calls through the answer without a None check. Create-on-first-use is by fit.
//! - `GameViewportClient.GetViewportSize(out Size)`: the host window's size ([`ViewportSize`], the default window until
//!   the app sets it).
//! - **The pending class switch** ([`apply_pending_class_switch`], once per host frame): `RestartAfterLogin`'s report
//!   (`RunStreamingDataEvent`) only records `PendingClassSwitchDefinition` and `PendingClassSwitchPawnArchetype`; no
//!   script reads the first, so a native (by fit, the controller's tick) acts on it. The script that applies a switch is
//!   `SwitchPlayerClass` (it restarts the player and clears the pending archetype on success). Here, for each local
//!   controller with both set: `SwitchPlayerClass(PendingClassSwitchDefinition)`, then the definition is cleared. An
//!   inference, UNVERIFIED; each call is counted in the report.
//! - `Pawn.SetDesiredRotation(Target, InLock, InUnlockWhenReached, InterpolationTime, bResetRotationRate)`: the stock
//!   UE3 rule as remembered (no note): with `bLockDesiredRotation` set and `InLock` clear, nothing changes and the
//!   answer is false; otherwise `RotationRate` returns to its class default when `bResetRotationRate`, then
//!   `DesiredRotation`, `bLockDesiredRotation`, `bUnlockWhenReached` and `bDesiredRotationSet` (true) are written and
//!   the answer is true. A positive `InterpolationTime` (a rate computed to arrive in that time) is `NotYet`.
//! - `PrimitiveComponent.SetHidden(NewHidden)` and the one-argument setters of [`COMPONENT_SETTERS`]: the like-named
//!   field takes the argument (stock UE3; the render re-attach each triggers there has no counterpart in the host).
//!   UNVERIFIED.
//! - `MeshComponent.SetMaterial(ElementIndex, Material)`: `Materials` grows with None entries to reach the index, then
//!   that entry takes the material; a negative index does nothing (stock UE3). UNVERIFIED.
//! - `GearboxEngineGlobals.GetGearboxEngineGlobals()`: one object of the class, made from its class defaults on the
//!   first call and the same object after ([`EngineGlobals`]); the engine's own creation and its fields' set-up are
//!   not read (UNVERIFIED). Its `GetTargetableList()`: the object's `TheTargetableList` (or `TargetableList`) field, made
//!   from the field's declared class defaults with the globals as outer when it is None (create-on-first-use by fit:
//!   script calls through the answer).
//! - `TargetableList.RegisterTargetable(Targetable)` / `UnregisterTargetable(Targetable)`: a registry of targetables
//!   ([`Targetables`], native state by name: the class keeps no script-visible list): register adds once, in order;
//!   unregister removes. UNVERIFIED; no consumer reads it yet.
//! - `WillowPawn.GetGameStageForSpawnedInventory()` / `SetGameStageForSpawnedInventory(Stage)`: a plain read and write
//!   of the pawn's `GameStageForSpawnedInventory`, as NATIVE_LOOT_SPAWN.md reads `WillowAIPawn`'s getter (field by
//!   meaning, UNVERIFIED); a pawn without that field (the player's) answers its `GameStage` (by fit). Keep-existing.
//! - `WillowPlayerPawn.GetAwesomeLevel()`: the pawn's `AwesomeLevel` field, or 0 when it declares none: upstream's rule
//!   for the AI pawn's key (`ow_combat::death`), applied to the player pawn's.
//! - `WillowLeviathanService.IsLeviathanEnabled()`: false; the host has no Leviathan telemetry (upstream's telemetry
//!   ruling R3 answers its events with nothing).
//! - `Actor.SetTickIsDisabled(bInDisabled)`: `bTickIsDisabled` takes the argument (stock UE3). The world's tick does not
//!   read the flag yet. UNVERIFIED.
//! - `Actor.TouchingActors(BaseClass, out Actor)`: an iterator over the actor's `Touching` list, entries of the class,
//!   in list order (stock UE3). The world makes no touch updates yet, so the list is as the data left it (usually
//!   empty). UNVERIFIED.
//! - `GearboxPlayerController.GetNoTargetPlayers()` / `SetNoTargetPlayers(b)`: the static flag the `NoTarget` console
//!   cheat toggles (its only writer in script), kept by the host ([`NoTargetPlayers`]); false until the cheat runs.
//!   `Actor.SetCanTargetCheat(b)`: true (the cheat off, what `Possess` passes in normal play) leaves the actor
//!   targetable as it is; false is `NotYet { NotRead }` (no targeting rule here honours the cheat yet).
//! - `Actor.CollidingActors(BaseClass, out Actor, Radius, Loc, bUseOverlapCheck, InterfaceClass, HitInfo)`: **a host
//!   stand-in** for the collision-hash query (the world has no collision hash): every live actor of the class with
//!   `bCollideActors` set whose `Location` lies within `Radius` of `Loc` (the receiver's `Location` when omitted),
//!   widened by its collision cylinder's `CollisionRadius` when it has one, in the world's list order. Each call is
//!   counted. `bUseOverlapCheck` true or an `InterfaceClass` given is `NotYet { NotRead }`. UNVERIFIED as the game's
//!   answer; `GetTriggerUseList` (the use key's search) is its caller here.
//! - `PlayerController.IsPrimaryPlayer()`: with at most one local player (single player, no split screen) the
//!   controller is the primary one: true. With more, `NotYet { NotRead }` (the split-screen index rule is not read).
//! - `PlayerController.IsSplitscreenPlayer(out SplitscreenPlayerIndex)`: with at most one local player, false, and the
//!   out index 0 (the only player's place in the list). With more, `NotYet { NotRead }`.
//! - `OnlineSubsystem.UniqueNetIdToString(Id)`: for the empty id (every field zero, the id a world with no online
//!   subsystem gives), stock UE3's format as remembered, `0x` and sixteen hex digits: `0x0000000000000000`. Any other
//!   id is `NotYet { NotRead }` (the field order of the 64-bit value is not read).
//!
//! `PlayerController.IsLocalController()`'s narrow answer lives in `ow_combat::go_down` (the fork's change there).

use ow_object::ids::{ObjRef, PropAddr};
use ow_object::value::Value;
use ow_vm::api::{NativeCall, Vm};
use ow_vm::error::VmError;

fn script(message: String) -> VmError {
    VmError::Script { function: "Controller.InitNavigationHandle".into(), message }
}

fn init_navigation_handle(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let me = c.this.ok_or_else(|| script("called without an object".into()))?;
    let vm = &mut *c.vm;
    let class = vm.space.heap.get(me)?.class;
    let field = |name: &str| vm.space.prop(class, name).ok_or_else(|| script(format!("the controller declares no {name}")));
    let (handle_class, handle) = (field("NavigationHandleClass")?, field("NavigationHandle")?);
    let wanted = match vm.space.read(me, PropAddr::scalar(handle_class))? {
        Value::Class(Some(k)) => *k,
        Value::Class(None) | Value::Object(None) => return Ok(Value::None),
        other => return Err(script(format!("NavigationHandleClass holds {}", other.kind_name()))),
    };
    match vm.space.read(me, PropAddr::scalar(handle))? {
        Value::Object(None) => {}
        Value::Object(Some(_)) => return Ok(Value::None),
        other => return Err(script(format!("NavigationHandle holds {}", other.kind_name()))),
    }
    let made = ow_vm::interp::instantiate_from_defaults(vm, wanted)?;
    vm.space.heap.get_mut(made)?.outer = Some(me);
    vm.space.heap.note_write();
    vm.space.write(me, PropAddr::scalar(handle), Value::Object(Some(made)))?;
    Ok(Value::None)
}

fn set_view_target(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let err = |m: String| VmError::Script { function: "PlayerController.SetViewTarget".into(), message: m };
    let me = c.this.ok_or_else(|| err("called without an object".into()))?;
    let target = ow_combat::hit::arg_object(c, 0)?.unwrap_or(me);
    let vm = &mut *c.vm;
    let class = vm.space.heap.get(me)?.class;
    let camera = vm.space.prop(class, "PlayerCamera").ok_or_else(|| err("the controller declares no PlayerCamera".into()))?;
    let view = vm.space.prop(class, "ViewTarget").ok_or_else(|| err("the controller declares no ViewTarget".into()))?;
    match vm.space.read(me, PropAddr::scalar(camera))? {
        Value::Object(None) => {}
        Value::Object(Some(_)) => {
            return Err(ow_core::NotYet::not_read(
                "PlayerController.SetViewTarget with a PlayerCamera (the camera's view-target change and blend)",
                "docs/fork/FORK_NOTES.md",
            )
            .into());
        }
        other => return Err(err(format!("PlayerCamera holds {}", other.kind_name()))),
    }
    vm.space.write(me, PropAddr::scalar(view), Value::Object(Some(target)))?;
    Ok(Value::None)
}

/// One host frame of the pending class switch (module notes). Returns how many switches ran.
pub fn apply_pending_class_switch(vm: &mut Vm) -> Result<usize, VmError> {
    let players: Vec<ObjRef> = vm
        .service::<ow_world::actors::Actors>()
        .and_then(|a| a.try_borrow().ok().map(|a| a.local_players().to_vec()))
        .unwrap_or_default();
    let mut n = 0;
    for pc in players {
        let def = object_field(vm, pc, "PendingClassSwitchDefinition")?;
        let arch = object_field(vm, pc, "PendingClassSwitchPawnArchetype")?;
        let (Some(def), Some(_)) = (def, arch) else { continue };
        write_field(vm, pc, "PendingClassSwitchDefinition", Value::Object(None))?;
        ow_world::actors::send_event(vm, pc, "SwitchPlayerClass", vec![Value::Object(Some(def))])?;
        n += 1;
    }
    Ok(n)
}

/// The `NoTarget` cheat's flag (module notes).
#[derive(Debug, Default)]
pub struct NoTargetPlayers(pub bool);

/// The targetable registry (module notes).
#[derive(Debug, Default)]
pub struct Targetables(pub Vec<ObjRef>);

/// The `GearboxEngineGlobals` singleton, once made.
#[derive(Debug, Default)]
pub struct EngineGlobals(pub Option<ObjRef>);

/// The host's render size for `GetViewportSize`, in pixels.
#[derive(Debug)]
pub struct ViewportSize(pub u32, pub u32);

/// The UI controller [`set_up_engine_players`] made, for `UIRoot.GetCurrentUIController`.
#[derive(Debug, Default)]
pub struct UiController(pub Option<ObjRef>);

fn class_value(vm: &Vm, o: ObjRef, name: &str) -> Option<ow_object::ids::ClassId> {
    let class = vm.space.heap.get(o).ok()?.class;
    let p = vm.space.prop(class, name)?;
    match vm.space.read(o, PropAddr::scalar(p)).ok()? {
        Value::Class(c) => *c,
        _ => None,
    }
}

fn write_field(vm: &mut Vm, o: ObjRef, name: &str, v: Value) -> Result<(), VmError> {
    let class = vm.space.heap.get(o)?.class;
    let p = vm
        .space
        .prop(class, name)
        .ok_or_else(|| VmError::Script { function: "the engine's player objects".into(), message: format!("no {name}") })?;
    vm.space.write(o, PropAddr::scalar(p), v)?;
    Ok(())
}

/// The engine's player objects (module notes): the viewport client, `GamePlayers` and the UI controller.
pub fn set_up_engine_players(vm: &mut Vm, player: ObjRef) -> Result<(), VmError> {
    let Some(engine) = vm.service::<ow_world::world::online::EngineObject>().and_then(|e| e.try_borrow().ok().map(|e| e.0)) else {
        return Err(ow_core::NotYet::not_read("the engine's player objects with no engine object", "docs/fork/FORK_NOTES.md").into());
    };
    let viewport_class = match class_value(vm, engine, "GameViewportClientClass") {
        Some(c) => c,
        None => {
            let named = {
                let class = vm.space.heap.get(engine)?.class;
                vm.space.prop(class, "GameViewportClientClassName").and_then(|p| match vm.space.read(engine, PropAddr::scalar(p)).ok()? {
                    Value::Str(s) if !s.is_empty() => Some(s.to_string()),
                    _ => None,
                })
            };
            match named.and_then(|n| vm.find_class(&n).ok()) {
                Some(c) => c,
                None => vm.find_class("Engine.GameViewportClient")?,
            }
        }
    };
    let viewport = ow_vm::interp::instantiate_from_defaults(vm, viewport_class)?;
    vm.space.heap.get_mut(viewport)?.outer = Some(engine);
    write_field(vm, engine, "GameViewport", Value::Object(Some(viewport)))?;
    write_field(vm, player, "ViewportClient", Value::Object(Some(viewport)))?;
    write_field(vm, engine, "GamePlayers", Value::Array(std::rc::Rc::new(vec![Value::Object(Some(player))])))?;
    if let Some(ui_class) = class_value(vm, viewport, "UIControllerClass") {
        let ui = ow_vm::interp::instantiate_from_defaults(vm, ui_class)?;
        vm.space.heap.get_mut(ui)?.outer = Some(viewport);
        write_field(vm, viewport, "UIController", Value::Object(Some(ui)))?;
        if let Some(s) = vm.service::<UiController>() {
            s.try_borrow_mut().map_err(|_| VmError::ServiceBorrowed("UiController"))?.0 = Some(ui);
        }
    }
    vm.space.heap.note_write();
    Ok(())
}

/// The startup-teleporter flag (`WillowGameInfo.Should/SetStartupTeleporterAttributeInitialization`): the front end's
/// `LaunchSaveGameEx` sets it when it launches a game and `WillowGameInfo.PostBeginPlay` clears it after use; the host's
/// launch stands for that launch, so it starts set (a harness input, UNVERIFIED).
#[derive(Debug)]
pub struct StartupTeleporter(pub bool);

/// The restart-after-login flags by player index (module notes).
#[derive(Debug)]
pub struct RestartAfterLogin(pub std::collections::BTreeMap<i32, bool>);

impl Default for RestartAfterLogin {
    /// Lane R4-MENUFIX: empty; an unset player 0 answers by the map (`ShouldRestartPlayerAfterLogin`'s binding).
    fn default() -> Self {
        RestartAfterLogin(std::collections::BTreeMap::new())
    }
}

/// The front end's map (`WorldInfo.IsMenuLevel`).
pub const MENU_MAP: &str = "Menumap";

/// Lane R4-MENUFIX: the current map's name: the map this process loaded (`travel::LoadedMap`), else the first part of
/// the world info's object path. Before, only the object path was used, whose first part is the level
/// (`PersistentLevel`), not the map, so `IsMenuLevel` answered false on Menumap too.
pub fn current_map(vm: &Vm) -> String {
    if let Some(m) = vm.service::<super::travel::LoadedMap>()
        && let Ok(m) = m.try_borrow()
        && !m.0.is_empty()
    {
        return m.0.clone();
    }
    let info = vm.service::<ow_world::actors::Actors>().and_then(|a| a.try_borrow().ok().and_then(|a| a.world_info()));
    info.map(|w| ow_attr::eval::object_path(&vm.space, w)).unwrap_or_default().split('.').next().unwrap_or_default().to_string()
}

/// One-argument `PrimitiveComponent` setters and the field each writes (module notes).
pub const COMPONENT_SETTERS: &[(&str, &str)] = &[
    ("SetLightEnvironment", "LightEnvironment"),
    ("SetOwnerNoSee", "bOwnerNoSee"),
    ("SetOnlyOwnerSee", "bOnlyOwnerSee"),
    ("SetCastShadow", "CastShadow"),
    ("SetIgnoreOwnerHidden", "bIgnoreOwnerHidden"),
];

/// `GearboxGlobals` getters and the field each returns (module notes).
pub const GEARBOX_GLOBALS_GETTERS: &[(&str, &str)] = &[
    ("GetGFxManager", "TheGFxManager"),
    ("GetRenderTextureManager", "TheRenderTextureManager"),
    ("GetScreenSpaceManager", "TheScreenSpaceManager"),
    ("GetDialogManager", "TheDialogManager"),
    ("GetMessageManager", "TheMessageManager"),
];

/// The trackers whose mission list `GetAllMissions` built (once each).
#[derive(Debug, Default)]
pub struct BuiltMissionLists(pub std::collections::BTreeSet<ObjRef>);

/// The persistent level's root sequence, as [`find_game_sequence`] found it at load (a VM service).
#[derive(Debug)]
pub struct GameSequence(pub Result<ObjRef, String>);

impl Default for GameSequence {
    fn default() -> Self {
        GameSequence(Err("not looked up".into()))
    }
}

/// The root sequence of map file `map`'s persistent level (module notes), loaded through the store.
pub fn find_game_sequence(vm: &mut Vm, map: &ow_core::PackageName) -> Result<ObjRef, String> {
    let package = vm.defs.code_mut().1.load(map).map_err(|e| e.to_string())?;
    let pkg = vm.defs.packages().get(package);
    let level = pkg
        .find_export(ow_world::world::mapload::LEVEL_PATH)
        .map_err(|e| e.to_string())?
        .ok_or("no persistent level")?;
    let mut found = Vec::new();
    for (k, e) in pkg.exports.iter().enumerate() {
        if e.outer != level || e.class == 0 {
            continue;
        }
        let class = pkg.object(e.class).map(|c| c.name.clone()).unwrap_or_default();
        if class == "Sequence" {
            found.push(i32::try_from(k + 1).map_err(|_| "an export index past i32")?);
        }
    }
    let [r] = found[..] else {
        return Err(format!("{} Sequence exports have the level as outer", found.len()));
    };
    let handle = vm
        .defs
        .resolve_ref(&mut vm.space, package, r)
        .map_err(|e| e.to_string())?
        .ok_or("the root sequence's reference is null")?;
    let o = vm.defs.load(&mut vm.space, handle).map_err(|e| e.to_string());
    vm.log.extend(vm.defs.take_log());
    o
}

/// Whether the world is standalone (`WorldInfo.NetMode` 0).
pub fn standalone(vm: &Vm) -> bool {
    let info = vm.service::<ow_world::actors::Actors>().and_then(|a| a.try_borrow().ok().and_then(|a| a.world_info()));
    info.and_then(|w| {
        let class = vm.space.heap.get(w).ok()?.class;
        let p = vm.space.prop(class, "NetMode")?;
        Some(matches!(vm.space.read(w, PropAddr::scalar(p)).ok()?, Value::Byte(0)))
    })
    .unwrap_or(false)
}

fn get_platform(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let err = |m: &str| VmError::Script { function: "GearboxGlobals.GetPlatform".into(), message: m.into() };
    let vm = &*c.vm;
    let result = vm.function(c.function).and_then(|d| d.result.clone()).ok_or_else(|| err("declares no return value"))?;
    let ow_object::layout::PropKind::Byte { enum_: Some(e) } = result.kind else {
        return Err(err("does not return an enum byte"));
    };
    let index = vm
        .space
        .names
        .find("GBXPlatform_PC")
        .and_then(|n| vm.space.classes.enum_layout(e).and_then(|l| l.index_of(n)))
        .ok_or_else(|| err("its enum has no GBXPlatform_PC"))?;
    Ok(Value::Byte(u8::try_from(index).map_err(|_| err("GBXPlatform_PC is past a byte"))?))
}

fn next_player_id(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let vm = &*c.vm;
    let list: Vec<ow_object::ids::ObjRef> = match vm.service::<ow_world::actors::Actors>() {
        Some(a) => a.try_borrow().map_err(|_| VmError::ServiceBorrowed("Actors"))?.list().to_vec(),
        None => Vec::new(),
    };
    let Some(pri) = vm.space.classes.by_path("Engine.PlayerReplicationInfo") else { return Ok(Value::Int(256)) };
    let mut next = 256_i32;
    for o in list {
        let class = vm.space.heap.get(o)?.class;
        if !vm.space.classes.is_child_of(class, pri) || ow_world::actors::is_destroyed(&vm.space, o)? {
            continue;
        }
        if let Some(p) = vm.space.prop(class, "PlayerID") {
            if let Value::Int(id) = vm.space.read(o, PropAddr::scalar(p))? {
                next = next.max(id.saturating_add(1));
            }
        }
    }
    Ok(Value::Int(next))
}

/// `answer` in a standalone world, else `NotYet { NotRead }` naming `what`.
fn standalone_only(c: &NativeCall<'_>, what: &'static str, answer: Value) -> Result<Value, VmError> {
    if standalone(c.vm) {
        return Ok(answer);
    }
    Err(ow_core::NotYet::not_read(format!("{what} outside a standalone world"), "docs/fork/FORK_NOTES.md").into())
}

fn find_seq_objects_by_class(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let err = |m: String| VmError::Script { function: "Sequence.FindSeqObjectsByClass".into(), message: m };
    let me = c.this.ok_or_else(|| err("called without an object".into()))?;
    let Value::Class(Some(wanted)) = c.arg(0)?.clone() else {
        return Err(ow_core::NotYet::not_read("Sequence.FindSeqObjectsByClass with a None class", "docs/fork/FORK_NOTES.md").into());
    };
    let recursive = ow_combat::hit::arg_truth(c, 1)?;
    let mut out: Vec<Value> = match c.arg(2)? {
        Value::Array(a) => a.as_ref().clone(),
        _ => Vec::new(),
    };
    let sequence = c.vm.space.classes.by_path("Engine.Sequence");
    fn walk(
        vm: &mut Vm,
        seq: ObjRef,
        wanted: ow_object::ids::ClassId,
        recursive: bool,
        sequence: Option<ow_object::ids::ClassId>,
        out: &mut Vec<Value>,
        depth: usize,
    ) -> Result<(), VmError> {
        if depth > 64 {
            return Err(VmError::Script { function: "Sequence.FindSeqObjectsByClass".into(), message: "sequences nest past 64".into() });
        }
        let loaded = vm.defs.ensure_loaded(&mut vm.space, seq);
        vm.log.extend(vm.defs.take_log());
        loaded.map_err(|e| VmError::Script { function: "Sequence.FindSeqObjectsByClass".into(), message: e.to_string() })?;
        let class = vm.space.heap.get(seq)?.class;
        let Some(p) = vm.space.prop(class, "SequenceObjects") else { return Ok(()) };
        let items = match vm.space.read(seq, PropAddr::scalar(p))? {
            Value::Array(a) => a.as_ref().clone(),
            _ => return Ok(()),
        };
        for item in items {
            let Value::Object(Some(o)) = item else { continue };
            let loaded = vm.defs.ensure_loaded(&mut vm.space, o);
            vm.log.extend(vm.defs.take_log());
            if loaded.is_err() {
                continue;
            }
            let oc = vm.space.heap.get(o)?.class;
            if vm.space.classes.is_child_of(oc, wanted) && !out.contains(&Value::Object(Some(o))) {
                out.push(Value::Object(Some(o)));
            }
            if recursive && sequence.is_some_and(|s| vm.space.classes.is_child_of(oc, s)) {
                walk(vm, o, wanted, recursive, sequence, out, depth + 1)?;
            }
        }
        Ok(())
    }
    walk(c.vm, me, wanted, recursive, sequence, &mut out, 0)?;
    c.set_out(2, Value::Array(std::rc::Rc::new(out)))?;
    Ok(Value::None)
}

/// The registry data store's values for the run (module notes), by lower-cased key.
#[derive(Debug, Default)]
pub struct Registry(pub ow_core::DetMap<String, Value>);

/// The key of a `<Registry:Key>` markup (lower case), else `None`.
pub fn registry_key(markup: &str) -> Option<String> {
    let m = markup.trim();
    let lower = m.to_ascii_lowercase();
    let rest = lower.strip_prefix("<registry:")?;
    Some(rest.strip_suffix('>').unwrap_or(rest).to_string())
}

/// A registry value's `StringValue` (the field the string helpers use), if the key was written.
pub fn registry_string(vm: &Vm, key: &str) -> Option<String> {
    let r = vm.service::<Registry>()?;
    let r = r.borrow();
    let Value::Struct(s) = r.0.get(&key.to_ascii_lowercase())? else { return None };
    let layout = vm.space.classes.struct_layout(s.ty)?;
    layout.fields().find_map(|(slot, d)| {
        (vm.space.names.text(d.name).eq_ignore_ascii_case("StringValue")).then(|| match s.fields.get(slot as usize) {
            Some(Value::Str(x)) => Some(x.to_string()),
            _ => None,
        })?
    })
}

/// A struct of type `ty`, zeroed, with the named fields set.
fn set_fields(vm: &Vm, ty: ow_object::ids::StructId, values: &[(&str, Value)]) -> Value {
    let Value::Struct(zero) = vm.space.classes.zero_value(&ow_object::layout::PropKind::Struct(ty)) else { return Value::None };
    let mut fields = zero.fields.clone();
    if let Some(layout) = vm.space.classes.struct_layout(ty) {
        for (n, v) in values {
            if let Some(id) = vm.space.names.find(n)
                && let Some((i, _)) = layout.field(id)
            {
                fields[i as usize] = v.clone();
            }
        }
    }
    Value::structure(ty, fields)
}

/// The first of the engine's local players' controllers (`GamePlayers[0].Actor`), if any.
fn first_local_controller(vm: &Vm) -> Result<Option<ObjRef>, VmError> {
    let Some(engine) = vm.service::<ow_world::world::online::EngineObject>().and_then(|e| e.try_borrow().ok().map(|e| e.0)) else {
        return Ok(None);
    };
    let class = vm.space.heap.get(engine)?.class;
    let Some(p) = vm.space.prop(class, "GamePlayers") else { return Ok(None) };
    let Value::Array(players) = vm.space.read(engine, PropAddr::scalar(p))? else { return Ok(None) };
    for lp in players.iter() {
        if let Value::Object(Some(lp)) = lp
            && let Some(pc) = object_field(vm, *lp, "Actor")?
        {
            return Ok(Some(pc));
        }
    }
    Ok(None)
}

fn object_field(vm: &Vm, o: ObjRef, name: &str) -> Result<Option<ObjRef>, VmError> {
    let class = vm.space.heap.get(o)?.class;
    match vm.space.prop(class, name) {
        Some(p) => match vm.space.read(o, PropAddr::scalar(p))? {
            Value::Object(x) => Ok(*x),
            other => Err(VmError::Script { function: name.into(), message: format!("{name} holds {}", other.kind_name()) }),
        },
        None => Ok(None),
    }
}

fn set_desired_rotation(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let err = |m: String| VmError::Script { function: "Pawn.SetDesiredRotation".into(), message: m };
    let me = c.this.ok_or_else(|| err("no pawn".into()))?;
    let target = c.arg(0)?.clone();
    let lock = ow_combat::hit::arg_truth(c, 1)?;
    let unlock = ow_combat::hit::arg_truth(c, 2)?;
    let time = if c.arg_count() > 3 { ow_combat::hit::arg_number(c, 3)? } else { -1.0 };
    let reset = if c.arg_count() > 4 { ow_combat::hit::arg_truth(c, 4)? } else { true };
    if time > 0.0 {
        return Err(ow_core::NotYet::not_read("Pawn.SetDesiredRotation with an interpolation time", "docs/fork/FORK_NOTES.md").into());
    }
    let vm = &mut *c.vm;
    let class = vm.space.heap.get(me)?.class;
    let prop = |n: &str| vm.space.prop(class, n).ok_or_else(|| err(format!("the pawn declares no {n}")));
    let (p_locked, p_desired, p_unlock, p_set, p_rate) =
        (prop("bLockDesiredRotation")?, prop("DesiredRotation")?, prop("bUnlockWhenReached")?, prop("bDesiredRotationSet")?, prop("RotationRate")?);
    if matches!(vm.space.read(me, PropAddr::scalar(p_locked))?, Value::Bool(true)) && !lock {
        return Ok(Value::Bool(false));
    }
    if reset {
        let path = vm.space.classes.layout(class).path().to_string();
        let made = vm.defs.class_default(&mut vm.space, &path);
        vm.log.extend(vm.defs.take_log());
        let defaults = made.map_err(|e| err(e.to_string()))?;
        let rate = vm.space.read(defaults, PropAddr::scalar(p_rate))?.clone();
        vm.space.write(me, PropAddr::scalar(p_rate), rate)?;
    }
    vm.space.write(me, PropAddr::scalar(p_desired), target)?;
    vm.space.write(me, PropAddr::scalar(p_locked), Value::Bool(lock))?;
    vm.space.write(me, PropAddr::scalar(p_unlock), Value::Bool(unlock))?;
    vm.space.write(me, PropAddr::scalar(p_set), Value::Bool(true))?;
    Ok(Value::Bool(true))
}

fn colliding_actors(c: &mut NativeCall<'_>) -> Result<ow_vm::api::IteratorResult, VmError> {
    let err = |m: &str| VmError::Script { function: "Actor.CollidingActors".into(), message: m.into() };
    let me = c.this.ok_or_else(|| err("no actor"))?;
    let base = match c.arg(0)? {
        Value::Class(k) => *k,
        _ => None,
    };
    let radius = ow_combat::hit::arg_number(c, 2)?;
    let overlap = c.arg_count() > 4 && ow_combat::hit::arg_truth(c, 4)?;
    let iface = c.arg_count() > 5 && matches!(c.arg(5)?, Value::Class(Some(_)));
    if overlap || iface {
        return Err(ow_core::NotYet::not_read(
            "Actor.CollidingActors with the overlap check or an interface class",
            "docs/fork/FORK_NOTES.md",
        )
        .into());
    }
    let vector = |v: &Value| ow_world::fork_pose::vector(v);
    let read = |vm: &Vm, o: ObjRef, n: &str| -> Option<Value> {
        let class = vm.space.heap.get(o).ok()?.class;
        let p = vm.space.prop(class, n)?;
        vm.space.read(o, PropAddr::scalar(p)).ok().cloned()
    };
    let given = if c.arg_count() > 3 { vector(c.arg(3)?) } else { None };
    let given = given.filter(|g| g.iter().any(|x| *x != 0.0));
    let at = match given {
        Some(g) => g,
        None => read(c.vm, me, "Location").as_ref().and_then(vector).ok_or_else(|| err("no Location"))?,
    };
    let list: Vec<ObjRef> = c
        .vm
        .service::<ow_world::actors::Actors>()
        .and_then(|a| a.try_borrow().ok().map(|a| a.list().to_vec()))
        .unwrap_or_default();
    let mut items = Vec::new();
    for o in list {
        if o == me || ow_world::actors::is_destroyed(&c.vm.space, o)? {
            continue;
        }
        let class = c.vm.space.heap.get(o)?.class;
        if base.is_some_and(|b| !c.vm.space.classes.is_child_of(class, b)) {
            continue;
        }
        if !matches!(read(c.vm, o, "bCollideActors"), Some(Value::Bool(true))) {
            continue;
        }
        let Some(loc) = read(c.vm, o, "Location").as_ref().and_then(vector) else { continue };
        let extra = match read(c.vm, o, "CollisionComponent") {
            Some(Value::Object(Some(cc))) => match read(c.vm, cc, "CollisionRadius") {
                Some(Value::Float(r)) => f64::from(r),
                _ => 0.0,
            },
            _ => 0.0,
        };
        let d = [loc[0] - at[0], loc[1] - at[1], loc[2] - at[2]];
        let dist = ow_core::num::sqrt_f64(d[0] * d[0] + d[1] * d[1] + d[2] * d[2]);
        if dist <= radius + extra {
            items.push(Value::Object(Some(o)));
        }
    }
    if let Some(n) = c.vm.service::<super::host_noops::HostNoops>() {
        if let Ok(mut n) = n.try_borrow_mut() {
            *n.calls.entry("Actor.CollidingActors (host stand-in: by distance)".into()).or_default() += 1;
        }
    }
    Ok(ow_vm::api::IteratorResult::new(1, items))
}

/// Delivers every pending skill tree definition request (see `InitPlayerSkillTree` in `register`).
fn deliver_skill_tree_loads(vm: &mut Vm) -> Result<(), VmError> {
    let requests = std::mem::take(&mut ow_skills::tree::init::pending(vm)?.borrow_mut().requests);
    for r in requests {
        let Ok(path) = ow_core::ObjectPath::parse(&r.path) else { continue };
        let found = vm.defs.find(&mut vm.space, &path);
        vm.log.extend(vm.defs.take_log());
        let Ok(Some(def)) = found else { continue };
        let _ = vm.defs.ensure_loaded(&mut vm.space, def);
        let (class, state) = {
            let o = vm.space.heap.get(r.player_context)?;
            (o.class, o.state)
        };
        let Some(f) = vm.find_method(class, "RunStreamingDataEvent", state)? else { continue };
        let params: Vec<(String, ow_object::layout::PropKind)> = vm
            .function(f)
            .map(|d| d.params.iter().map(|p| (vm.space.names.text(p.name).to_string(), p.kind.clone())).collect())
            .unwrap_or_default();
        let event = vm.space.names.intern(&r.event);
        let args: Vec<Value> = params
            .iter()
            .map(|(name, kind)| match name.to_ascii_lowercase().as_str() {
                "eventname" => Value::Name(event),
                "eventinstigator" => Value::Object(Some(r.instigator)),
                "othereventparticipantobject" => Value::Object(Some(def)),
                "payload" => Value::Object(r.payload),
                "intparam" => Value::Int(r.int_param),
                "floatparam" => Value::Float(r.float_param),
                _ => vm.space.classes.zero_value(kind),
            })
            .collect();
        vm.call(f, Some(r.player_context), args)?;
    }
    Ok(())
}

// ------------------------------------------------------------------------------------------------- missions
//
// `MissionTracker.InitializeWorldMissionState(MissionList, FilteredMissions, WPC)` (NATIVE_SAVE_LOAD.md, BL2_MMO fork;
// every rule UNVERIFIED in game), the steps ported:
// 2. every record reset (status NotStarted, empty progress, no sets, flags cleared, `bFiltered` for a filtered
//    definition), each definition's `bGameStageLocked` cleared and `GameStage` zeroed;
// 3. `DependentMissions` emptied, `bDataValidated` set;
// 4. the saved list applied in order: an entry whose definition is None or has no record is skipped; its progress must
//    have one value per `ObjectiveDefs` entry (a Failed entry with empty progress passes too); a definition whose
//    `Dependencies` have a record that is not initialised and Complete is deferred into `DependentMissions`, and so is
//    one with an `ObjectiveDependency` whose owner's record is not initialised and Complete (a narrowing of the
//    record's objective rule, which asks only for that objective: UNVERIFIED shortcut); an owner that is not a mission
//    drops the entry;
// 5. the apply: the definition locked at the entry's `GameStage`; status, progress, active set, sub-sets and
//    `bHeardKickoff` copied; the record initialised; then the deferred entries tried again until none applies. The
//    record's forward-step rule for a record already applied in this call is kept;
// 7. every record initialised. True.
// Not ported, counted in the run report: the activation part of the apply for Active and RequiredObjectivesComplete
// missions (objective stat listeners, the mission weapon, starting the first set), the tracked-objective refresh,
// re-evaluation and blocking (step 5's tail); step 6's controller helper; step 7's region stage lowering; step 8's
// behavior replay and step 9's observer notification.

/// Builds tracker `me`'s `MissionList` once (upstream's `ow_mission::mission_list::build`), on its first use.
fn ensure_mission_list(vm: &mut Vm, me: ObjRef) -> Result<(), VmError> {
    if vm.service::<BuiltMissionLists>().is_none() {
        vm.add_service(BuiltMissionLists::default())?;
    }
    let cell = vm
        .service::<BuiltMissionLists>()
        .ok_or_else(|| VmError::Script { function: "GetAllMissions".into(), message: "no list service".into() })?;
    if !cell.borrow().0.contains(&me) {
        cell.borrow_mut().0.insert(me);
        let mut ran = false;
        ow_mission::mission_list::build(vm, me, &mut ran)?;
    }
    Ok(())
}

/// The mission observers each tracker keeps, per mission, in registration order (a VM service; the game keeps them in
/// the tracker's `MissionObservers`, NATIVE_BEHAVIOR_POPULATION.md).
#[derive(Debug, Default)]
pub struct MissionObservers(pub std::collections::BTreeMap<(ObjRef, ObjRef), Vec<ObjRef>>);

fn mission_observers(vm: &mut Vm) -> Result<std::rc::Rc<std::cell::RefCell<MissionObservers>>, VmError> {
    if vm.service::<MissionObservers>().is_none() {
        vm.add_service(MissionObservers::default())?;
    }
    vm.service::<MissionObservers>()
        .ok_or_else(|| VmError::Script { function: "RegisterMissionObserver".into(), message: "no observer service".into() })
}

/// The status byte of tracker `me`'s record for `mission` (NotStarted, 0, when there is none).
pub(crate) fn record_status(vm: &Vm, me: ObjRef, mission: ObjRef) -> u8 {
    let Some(Value::Array(list)) = prop_value(vm, me, "MissionList") else { return 0 };
    for r in list.iter() {
        if obj_value(struct_field(vm, r, "MissionDef")) == Some(mission) {
            return byte_of(struct_field(vm, r, "Status"));
        }
    }
    0
}

/// Calls `observer`'s `MissionReactionLevelLoad(Tracker, Mission)` by name (the interface thunk's path). An observer
/// without the function is skipped.
fn level_load_reaction(vm: &mut Vm, observer: ObjRef, tracker: ObjRef, mission: ObjRef) -> Result<(), VmError> {
    let Ok(class) = vm.space.heap.get(observer).map(|o| o.class) else { return Ok(()) };
    let Some(f) = vm.find_method(class, "MissionReactionLevelLoad", None)? else { return Ok(()) };
    vm.call(f, Some(observer), vec![Value::Object(Some(tracker)), Value::Object(Some(mission))])?;
    Ok(())
}

/// Whether tracker `me` is the authority copy (`Role` 3; a tracker without a byte `Role` is taken as one).
fn tracker_is_authority(vm: &Vm, me: ObjRef) -> bool {
    !matches!(prop_value(vm, me, "Role"), Some(Value::Byte(r)) if r != 3)
}

/// Kind 0 of the tracker's notifications after a load: every stored observer of every record told "level load", in
/// list order then registration order; an observer that is gone is dropped.
fn notify_level_load(vm: &mut Vm, me: ObjRef) -> Result<usize, VmError> {
    let missions: Vec<ObjRef> = match prop_value(vm, me, "MissionList") {
        Some(Value::Array(list)) => list.iter().filter_map(|r| obj_value(struct_field(vm, r, "MissionDef"))).collect(),
        _ => Vec::new(),
    };
    let cell = mission_observers(vm)?;
    let mut told = 0;
    for m in missions {
        let list = cell.borrow().0.get(&(me, m)).cloned().unwrap_or_default();
        let mut kept = Vec::new();
        for o in list {
            if vm.space.heap.get(o).is_err() {
                continue;
            }
            kept.push(o);
            level_load_reaction(vm, o, me, m)?;
            told += 1;
        }
        cell.borrow_mut().0.insert((me, m), kept);
    }
    Ok(told)
}

/// Tracker `me`'s record for `mission`, if it has one.
fn record_of(vm: &Vm, me: ObjRef, mission: ObjRef) -> Option<Value> {
    let Some(Value::Array(list)) = prop_value(vm, me, "MissionList") else { return None };
    list.iter().find(|r| obj_value(struct_field(vm, r, "MissionDef")) == Some(mission)).cloned()
}

/// The mission that owns objective or set `o` (its `Outer`), when that is a mission definition.
fn owning_mission(vm: &mut Vm, o: ObjRef) -> Option<ObjRef> {
    let _ = vm.defs.ensure_loaded(&mut vm.space, o);
    let outer = vm.space.heap.get(o).ok()?.outer?;
    let mission_class = vm.space.classes.by_path("WillowGame.MissionDefinition")?;
    let class = vm.space.heap.get(outer).ok()?.class;
    vm.space.classes.is_child_of(class, mission_class).then_some(outer)
}

/// The objective's progress in `record` as a count (its slot in the mission's `ObjectiveDefs`), translated through the
/// objective's `TranslateObjectiveCount` when it has `bRememberItemsWithinObjective`. None when the objective is not
/// one of the mission's.
fn objective_count_in(vm: &mut Vm, mission: ObjRef, record: &Value, objective: ObjRef) -> Result<Option<i32>, VmError> {
    let _ = vm.defs.ensure_loaded(&mut vm.space, mission);
    let Some(Value::Array(defs)) = prop_value(vm, mission, "ObjectiveDefs") else { return Ok(None) };
    let Some(i) = defs.iter().position(|d| matches!(d, Value::Object(Some(o)) if *o == objective)) else { return Ok(None) };
    let raw = match struct_field(vm, record, "ObjectivesProgress") {
        Some(Value::Array(p)) => match p.get(i) {
            Some(Value::Int(v)) => *v,
            _ => 0,
        },
        _ => 0,
    };
    if !matches!(prop_value(vm, objective, "bRememberItemsWithinObjective"), Some(Value::Bool(true))) {
        return Ok(Some(raw));
    }
    let class = vm.space.heap.get(objective)?.class;
    let Some(f) = vm.find_method(class, "TranslateObjectiveCount", None)? else { return Ok(Some(raw)) };
    Ok(Some(match vm.call(f, Some(objective), vec![Value::Int(raw)])?.ret {
        Value::Int(v) => v,
        _ => raw,
    }))
}

fn objective_target(vm: &Vm, objective: ObjRef) -> i32 {
    match prop_value(vm, objective, "ObjectiveCount") {
        Some(Value::Int(v)) => v,
        _ => 0,
    }
}

/// The tracker's "can this objective be updated" test (NATIVE_OBJECTIVE_TRIGGERS.md; UNVERIFIED).
fn objective_active(vm: &mut Vm, me: ObjRef, objective: ObjRef) -> Result<bool, VmError> {
    let Some(mission) = owning_mission(vm, objective) else { return Ok(false) };
    let Some(record) = record_of(vm, me, mission) else { return Ok(false) };
    if !matches!(byte_of(struct_field(vm, &record, "Status")), 1 | 2) {
        return Ok(false);
    }
    let Some(set) = obj_value(struct_field(vm, &record, "ActiveObjectiveSet")) else { return Ok(false) };
    let Some(count) = objective_count_in(vm, mission, &record, objective)? else { return Ok(false) };
    let class = vm.space.heap.get(set)?.class;
    let Some(f) = vm.find_method(class, "ContainsObjective", None)? else { return Ok(false) };
    if !matches!(vm.call(f, Some(set), vec![Value::Object(Some(objective))])?.ret, Value::Bool(true)) {
        return Ok(false);
    }
    Ok(count < objective_target(vm, objective))
}

/// The waypoint components each tracker keeps, per mission (a VM service; the game's `MissionWaypoints`).
#[derive(Debug, Default)]
pub struct MissionWaypoints(pub std::collections::BTreeMap<(ObjRef, ObjRef), Vec<ObjRef>>);

fn mission_status_rank(status: u8) -> u8 {
    status
}

fn struct_field(vm: &Vm, v: &Value, name: &str) -> Option<Value> {
    let s = v.as_struct()?;
    let layout = vm.space.classes.struct_layout(s.ty)?;
    let (slot, _) = layout.fields().find(|(_, d)| vm.space.names.text(d.name).eq_ignore_ascii_case(name))?;
    s.fields.get(slot as usize).cloned()
}

fn struct_with(vm: &Vm, v: &Value, values: &[(&str, Value)]) -> Value {
    let Some(s) = v.as_struct() else { return v.clone() };
    let Some(layout) = vm.space.classes.struct_layout(s.ty) else { return v.clone() };
    let mut fields = s.fields.clone();
    for (name, x) in values {
        if let Some((slot, _)) = layout.fields().find(|(_, d)| vm.space.names.text(d.name).eq_ignore_ascii_case(name))
            && let Some(f) = fields.get_mut(slot as usize)
        {
            *f = x.clone();
        }
    }
    Value::structure(s.ty, fields)
}

fn obj_value(v: Option<Value>) -> Option<ObjRef> {
    match v {
        Some(Value::Object(o)) => o,
        _ => None,
    }
}

fn prop_value(vm: &Vm, o: ObjRef, name: &str) -> Option<Value> {
    let class = vm.space.heap.get(o).ok()?.class;
    let p = vm.space.prop(class, name)?;
    vm.space.read(o, PropAddr::scalar(p)).ok().cloned()
}

fn set_prop(vm: &mut Vm, o: ObjRef, name: &str, v: Value) -> Result<(), VmError> {
    let class = vm.space.heap.get(o)?.class;
    if let Some(p) = vm.space.prop(class, name) {
        vm.space.write(o, PropAddr::scalar(p), v)?;
    }
    Ok(())
}

fn byte_of(v: Option<Value>) -> u8 {
    match v {
        Some(Value::Byte(b)) => b,
        Some(Value::Int(i)) => i as u8,
        _ => 0,
    }
}

fn count_note(vm: &mut Vm, what: &str) {
    super::saves::note(vm, what);
}

fn initialize_world_mission_state(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    const COMPLETE: u8 = 4;
    const FAILED: u8 = 5;
    let Some(me) = c.this else { return Ok(Value::Bool(false)) };
    let saved: Vec<Value> = match c.arg(0)? {
        Value::Array(a) => a.to_vec(),
        _ => Vec::new(),
    };
    let filtered: Vec<ObjRef> = match c.arg(1)? {
        Value::Array(a) => a.iter().filter_map(|v| if let Value::Object(Some(o)) = v { Some(*o) } else { None }).collect(),
        _ => Vec::new(),
    };
    let vm = &mut *c.vm;
    // The list is built on first use (`GetAllMissions` above); a save restored before any such call builds it here,
    // since the restore needs one record per mission (the record's step 4 reads the list). When the game's build runs
    // is low confidence in NATIVE_MISSION_LIST_BUILD.md: UNVERIFIED.
    ensure_mission_list(vm, me)?;
    let Some(Value::Array(list)) = prop_value(vm, me, "MissionList") else { return Ok(Value::Bool(true)) };
    // 2. The reset.
    let mut records: Vec<Value> = Vec::with_capacity(list.len());
    let mut defs: Vec<Option<ObjRef>> = Vec::with_capacity(list.len());
    for r in list.iter() {
        let Value::Struct(sv) = r else {
            records.push(r.clone());
            defs.push(None);
            continue;
        };
        let Value::Struct(zero) = vm.space.classes.zero_value(&ow_object::layout::PropKind::Struct(sv.ty)) else { continue };
        let def = obj_value(struct_field(vm, r, "MissionDef"));
        let fresh = struct_with(vm, &Value::Struct(zero), &[
            ("MissionDef", Value::Object(def)),
            ("bFiltered", Value::Bool(def.is_some_and(|d| filtered.contains(&d)))),
        ]);
        records.push(fresh);
        defs.push(def);
    }
    for d in defs.iter().flatten() {
        set_prop(vm, *d, "bGameStageLocked", Value::Bool(false))?;
        set_prop(vm, *d, "GameStage", Value::Int(0))?;
    }
    // 3.
    set_prop(vm, me, "bDataValidated", Value::Bool(true))?;
    let mut deferred: Vec<Value> = Vec::new();
    let mut applied = 0usize;
    let mut activation_skipped = 0usize;
    let index_of = |defs: &[Option<ObjRef>], d: ObjRef| defs.iter().position(|x| *x == Some(d));
    let complete = |vm: &Vm, records: &[Value], defs: &[Option<ObjRef>], d: ObjRef| -> Option<bool> {
        let i = defs.iter().position(|x| *x == Some(d))?;
        Some(
            matches!(struct_field(vm, &records[i], "bInitialized"), Some(Value::Bool(true)))
                && byte_of(struct_field(vm, &records[i], "Status")) == COMPLETE,
        )
    };
    // Whether `entry` can be applied now: Some(true) apply, Some(false) defer, None drop.
    let ready = |vm: &mut Vm, records: &[Value], defs: &[Option<ObjRef>], def: ObjRef| -> Option<bool> {
        let _ = vm.defs.ensure_loaded(&mut vm.space, def);
        if let Some(Value::Array(deps)) = prop_value(vm, def, "Dependencies") {
            for dep in deps.iter() {
                if let Value::Object(Some(d)) = dep
                    && complete(vm, records, defs, *d) == Some(false)
                {
                    return Some(false);
                }
            }
        }
        if let Some(dep) = prop_value(vm, def, "ObjectiveDependency")
            && let Some(objective) = obj_value(struct_field(vm, &dep, "Objective"))
        {
            let _ = vm.defs.ensure_loaded(&mut vm.space, objective);
            let owner = vm.space.heap.get(objective).ok().and_then(|o| o.outer);
            let mission_class = vm.space.classes.by_path("WillowGame.MissionDefinition");
            let owner = owner.filter(|o| {
                let class = vm.space.heap.get(*o).map(|x| x.class).ok();
                matches!((class, mission_class), (Some(c), Some(m)) if vm.space.classes.is_child_of(c, m))
            });
            let Some(owner) = owner else { return None };
            if complete(vm, records, defs, owner) != Some(true) {
                return Some(false);
            }
        }
        Some(true)
    };
    let apply = |vm: &mut Vm, records: &mut [Value], defs: &[Option<ObjRef>], entry: &Value, def: ObjRef, skipped: &mut usize| -> Result<bool, VmError> {
        let Some(i) = defs.iter().position(|x| *x == Some(def)) else { return Ok(false) };
        let status = byte_of(struct_field(vm, entry, "Status"));
        let already = matches!(struct_field(vm, &records[i], "bInitialized"), Some(Value::Bool(true)));
        if already {
            let now = byte_of(struct_field(vm, &records[i], "Status"));
            let forward = match now {
                0 | FAILED => true,
                COMPLETE => false,
                _ => mission_status_rank(status) >= mission_status_rank(now),
            };
            if !forward {
                return Ok(false);
            }
        }
        let stage = struct_field(vm, entry, "GameStage").unwrap_or(Value::Int(0));
        set_prop(vm, def, "bGameStageLocked", Value::Bool(true))?;
        set_prop(vm, def, "GameStage", stage)?;
        let mut values: Vec<(&str, Value)> = vec![("bInitialized", Value::Bool(true))];
        for name in ["Status", "ObjectivesProgress", "ActiveObjectiveSet", "SubObjectiveSets", "bHeardKickoff"] {
            if let Some(v) = struct_field(vm, entry, name) {
                values.push((name, v));
            }
        }
        records[i] = struct_with(vm, &records[i], &values);
        if status == 1 || status == 2 {
            *skipped += 1;
        }
        Ok(true)
    };
    for entry in &saved {
        let Some(def) = obj_value(struct_field(vm, entry, "MissionDef")) else { continue };
        if index_of(&defs, def).is_none() {
            continue;
        }
        let _ = vm.defs.ensure_loaded(&mut vm.space, def);
        let objectives = match prop_value(vm, def, "ObjectiveDefs") {
            Some(Value::Array(a)) => a.len(),
            _ => 0,
        };
        let progress = match struct_field(vm, entry, "ObjectivesProgress") {
            Some(Value::Array(a)) => a.len(),
            _ => 0,
        };
        let status = byte_of(struct_field(vm, entry, "Status"));
        if progress != objectives && !(status == FAILED && progress == 0) {
            continue;
        }
        match ready(vm, &records, &defs, def) {
            None => continue,
            Some(false) => {
                deferred.push(entry.clone());
                continue;
            }
            Some(true) => {}
        }
        if apply(vm, &mut records, &defs, entry, def, &mut activation_skipped)? {
            applied += 1;
            // The dependent pass: retry the deferred entries until none applies.
            loop {
                let mut progressed = false;
                let mut keep = Vec::new();
                for d in std::mem::take(&mut deferred) {
                    let Some(dd) = obj_value(struct_field(vm, &d, "MissionDef")) else { continue };
                    match ready(vm, &records, &defs, dd) {
                        Some(true) => {
                            if apply(vm, &mut records, &defs, &d, dd, &mut activation_skipped)? {
                                applied += 1;
                                progressed = true;
                            }
                        }
                        Some(false) => keep.push(d),
                        None => {}
                    }
                }
                deferred = keep;
                if !progressed {
                    break;
                }
            }
        }
    }
    // 7. Every record initialised.
    let records: Vec<Value> = records.iter().map(|r| struct_with(vm, r, &[("bInitialized", Value::Bool(true))])).collect();
    set_prop(vm, me, "MissionList", Value::Array(std::rc::Rc::new(records)))?;
    set_prop(vm, me, "DependentMissions", Value::Array(std::rc::Rc::new(deferred.clone())))?;
    count_note(vm, &format!("missions restored from the save: {applied} applied, {} waiting on dependencies", deferred.len()));
    // 9. Observers told "level load" (kind 0), every record. Step 8's behavior replay, which the record puts first, is
    // not ported (counted).
    let told = notify_level_load(vm, me)?;
    count_note(vm, &format!("mission observers told level load after the restore: {told}"));
    count_note(vm, "mission state replay (behavior events) after the restore: not ported, skipped");
    if activation_skipped > 0 {
        count_note(
            vm,
            &format!("missions restored as active without their activation (objective listeners, mission weapon, first set): {activation_skipped}"),
        );
    }
    Ok(Value::Bool(true))
}

pub fn register(vm: &mut Vm) -> Result<(), VmError> {
    use ow_combat::hit::bind_fn;
    bind_fn(vm, "Engine.Pawn.SetDesiredRotation", set_desired_rotation)?;
    if vm.find_function("Engine.Actor.CollidingActors").is_ok() {
        let _ = vm.register_iterator(
            "Actor.CollidingActors(class,object,float,vector,bool,class,tracehitinfo)",
            std::rc::Rc::new(colliding_actors),
        );
    }
    // BL2_MMO fork (decision 2026-12-15-09): ResourcePoolManager.AllResourcePools(Manager, out Pool, out Definition),
    // read in the executable (own words): the manager's 16 pool slots in order, empty slots skipped; each step sets
    // `Pool` to the slot's pool (and the third parameter to that pool's `Definition`, which the one installed caller,
    // `SaveResourceSaveGameData`, leaves out; the host's iterator gives the pool alone). No manager: nothing.
    if vm.find_function("Engine.ResourcePoolManager.AllResourcePools").is_ok() {
        let _ = vm.register_iterator(
            "ResourcePoolManager.AllResourcePools(object,object,object)",
            std::rc::Rc::new(|c: &mut NativeCall<'_>| {
                let items = match c.arg(0)? {
                    Value::Object(Some(m)) => ow_world::pools::pools_of(&c.vm.space, *m)?
                        .into_iter()
                        .map(|(_, p)| Value::Object(Some(p)))
                        .collect(),
                    _ => Vec::new(),
                };
                Ok(ow_vm::api::IteratorResult::new(1, items))
            }),
        );
    }
    // ResourcePool.WasCreatedAndNotModified(), read in the executable (own words): the pool's `bCreatedAndNotModified`
    // flag; on a network client (net mode 3) a set flag is first cleared when `CurrentValue` differs from the value at
    // creation. The host is never a client, so it is the flag as it stands. UNVERIFIED in the running game.
    bind_fn(vm, "Engine.ResourcePool.WasCreatedAndNotModified", |c| {
        let Some(me) = c.this else { return Ok(Value::Bool(false)) };
        Ok(Value::Bool(matches!(prop_value(c.vm, me, "bCreatedAndNotModified"), Some(Value::Bool(true)))))
    })?;
    if vm.find_function("Engine.Actor.TouchingActors").is_ok() {
        let _ = vm.register_iterator(
            "Actor.TouchingActors(class,object)",
            std::rc::Rc::new(|c: &mut NativeCall<'_>| {
                let me = c.this.ok_or_else(|| VmError::Script { function: "Actor.TouchingActors".into(), message: "no actor".into() })?;
                let base = match c.arg(0)? {
                    Value::Class(k) => *k,
                    _ => None,
                };
                let class = c.vm.space.heap.get(me)?.class;
                let list = match c.vm.space.prop(class, "Touching") {
                    Some(p) => match c.vm.space.read(me, PropAddr::scalar(p))? {
                        Value::Array(a) => a.as_ref().clone(),
                        _ => Vec::new(),
                    },
                    None => Vec::new(),
                };
                let items = list
                    .into_iter()
                    .filter(|v| match (v, base) {
                        (Value::Object(Some(o)), Some(b)) => {
                            c.vm.space.heap.get(*o).is_ok_and(|x| c.vm.space.classes.is_child_of(x.class, b))
                        }
                        (Value::Object(Some(_)), None) => true,
                        _ => false,
                    })
                    .collect();
                Ok(ow_vm::api::IteratorResult::new(1, items))
            }),
        );
    }
    bind_fn(vm, "WillowGame.WillowPawn.GetGameStageForSpawnedInventory", |c| {
        let me = c.this.ok_or_else(|| VmError::Script { function: "GetGameStageForSpawnedInventory".into(), message: "no pawn".into() })?;
        let class = c.vm.space.heap.get(me)?.class;
        // The pawn's own field when it declares one (the AI pawn), else `WillowPawn.GameStage` (by fit: the AI pawn
        // overrides the getter with its dedicated field; UNVERIFIED for the player pawn).
        let p = ["GameStageForSpawnedInventory", "GameStage"]
            .iter()
            .find_map(|n| c.vm.space.prop(class, n))
            .ok_or_else(|| VmError::Script {
                function: "GetGameStageForSpawnedInventory".into(),
                message: "the pawn declares neither GameStageForSpawnedInventory nor GameStage".into(),
            })?;
        Ok(c.vm.space.read(me, PropAddr::scalar(p))?.clone())
    })?;
    bind_fn(vm, "WillowGame.WillowPawn.SetGameStageForSpawnedInventory", |c| {
        let me = c.this.ok_or_else(|| VmError::Script { function: "SetGameStageForSpawnedInventory".into(), message: "no pawn".into() })?;
        let v = c.arg(0)?.clone();
        write_field(c.vm, me, "GameStageForSpawnedInventory", v)?;
        Ok(Value::None)
    })?;
    bind_fn(vm, "WillowGame.WillowLeviathanService.IsLeviathanEnabled", |_| Ok(Value::Bool(false)))?;
    bind_fn(vm, "WillowGame.WillowPlayerPawn.GetAwesomeLevel", |c| {
        let me = c.this.ok_or_else(|| VmError::Script { function: "GetAwesomeLevel".into(), message: "no pawn".into() })?;
        let class = c.vm.space.heap.get(me)?.class;
        Ok(match c.vm.space.prop(class, "AwesomeLevel") {
            Some(p) => c.vm.space.read(me, PropAddr::scalar(p))?.clone(),
            None => Value::Int(0),
        })
    })?;
    bind_fn(vm, "Engine.Actor.SetTickIsDisabled", |c| {
        let me = c.this.ok_or_else(|| VmError::Script { function: "Actor.SetTickIsDisabled".into(), message: "no actor".into() })?;
        let v = ow_combat::hit::arg_truth(c, 0)?;
        write_field(c.vm, me, "bTickIsDisabled", Value::Bool(v))?;
        Ok(Value::None)
    })?;
    for path in ["Engine.GearboxEngineGlobals.GetTargetableList", "GearboxFramework.GearboxEngineGlobals.GetTargetableList"] {
        bind_fn(vm, path, |c| {
            let err = |m: &str| VmError::Script { function: "GearboxEngineGlobals.GetTargetableList".into(), message: m.into() };
            let me = c.this.ok_or_else(|| err("no globals"))?;
            let class = c.vm.space.heap.get(me)?.class;
            let p = ["TheTargetableList", "TargetableList"]
                .iter()
                .find_map(|n| c.vm.space.prop(class, n))
                .ok_or_else(|| err("the globals declare no targetable list"))?;
            if let Value::Object(Some(l)) = c.vm.space.read(me, PropAddr::scalar(p))? {
                return Ok(Value::Object(Some(*l)));
            }
            let decl = c.vm.space.classes.decl(p).cloned().ok_or_else(|| err("no declaration"))?;
            let ow_object::layout::PropKind::Object { class: list_class } = decl.kind else { return Err(err("not an object field")) };
            let made = ow_vm::interp::instantiate_from_defaults(c.vm, list_class)?;
            c.vm.space.heap.get_mut(made)?.outer = Some(me);
            c.vm.space.write(me, PropAddr::scalar(p), Value::Object(Some(made)))?;
            Ok(Value::Object(Some(made)))
        })?;
    }
    if vm.service::<NoTargetPlayers>().is_none() {
        vm.add_service(NoTargetPlayers::default())?;
    }
    bind_fn(vm, "GearboxFramework.GearboxPlayerController.GetNoTargetPlayers", |c| {
        Ok(Value::Bool(c.vm.service::<NoTargetPlayers>().and_then(|f| f.try_borrow().ok().map(|f| f.0)).unwrap_or(false)))
    })?;
    bind_fn(vm, "GearboxFramework.GearboxPlayerController.SetNoTargetPlayers", |c| {
        let b = ow_combat::hit::arg_truth(c, 0)?;
        if let Some(f) = c.vm.service::<NoTargetPlayers>() {
            f.try_borrow_mut().map_err(|_| VmError::ServiceBorrowed("NoTargetPlayers"))?.0 = b;
        }
        Ok(Value::None)
    })?;
    bind_fn(vm, "Engine.Actor.SetCanTargetCheat", |c| {
        if ow_combat::hit::arg_truth(c, 0)? {
            return Ok(Value::None);
        }
        Err(ow_core::NotYet::not_read("Actor.SetCanTargetCheat(false): the no-target cheat", "docs/fork/FORK_NOTES.md").into())
    })?;
    if vm.service::<Targetables>().is_none() {
        vm.add_service(Targetables::default())?;
    }
    for (name, register) in [("RegisterTargetable", true), ("UnregisterTargetable", false)] {
        for package in ["Engine", "GearboxFramework"] {
            bind_fn(vm, &format!("{package}.TargetableList.{name}"), move |c| {
                let t = match c.arg(0)? {
                    Value::Object(o) | Value::Interface(o) => *o,
                    _ => None,
                };
                let Some(t) = t else { return Ok(Value::None) };
                if let Some(list) = c.vm.service::<Targetables>() {
                    let mut list = list.try_borrow_mut().map_err(|_| VmError::ServiceBorrowed("Targetables"))?;
                    if register {
                        if !list.0.contains(&t) {
                            list.0.push(t);
                        }
                    } else {
                        list.0.retain(|x| *x != t);
                    }
                }
                Ok(Value::None)
            })?;
        }
    }
    if vm.service::<EngineGlobals>().is_none() {
        vm.add_service(EngineGlobals::default())?;
    }
    for path in ["Engine.GearboxEngineGlobals.GetGearboxEngineGlobals", "GearboxFramework.GearboxEngineGlobals.GetGearboxEngineGlobals"] {
        bind_fn(vm, path, |c| {
            let have = c.vm.service::<EngineGlobals>().and_then(|g| g.try_borrow().ok().and_then(|g| g.0));
            if let Some(g) = have {
                return Ok(Value::Object(Some(g)));
            }
            let class = c.vm.space.heap.get(c.this.ok_or_else(|| VmError::Script {
                function: "GetGearboxEngineGlobals".into(),
                message: "no class object".into(),
            })?)?.class;
            let made = ow_vm::interp::instantiate_from_defaults(c.vm, class)?;
            if let Some(g) = c.vm.service::<EngineGlobals>() {
                g.try_borrow_mut().map_err(|_| VmError::ServiceBorrowed("EngineGlobals"))?.0 = Some(made);
            }
            Ok(Value::Object(Some(made)))
        })?;
    }
    for &(setter, field) in COMPONENT_SETTERS {
        bind_fn(vm, &format!("Engine.PrimitiveComponent.{setter}"), move |c| {
            let me = c.this.ok_or_else(|| VmError::Script { function: format!("PrimitiveComponent.{setter}"), message: "no component".into() })?;
            let v = c.arg(0)?.clone();
            write_field(c.vm, me, field, v)?;
            Ok(Value::None)
        })?;
    }
    bind_fn(vm, "Engine.MeshComponent.SetMaterial", |c| {
        let me = c.this.ok_or_else(|| VmError::Script { function: "MeshComponent.SetMaterial".into(), message: "no component".into() })?;
        let index = ow_combat::hit::arg_number(c, 0)? as i64;
        let material = ow_combat::hit::arg_object(c, 1)?;
        if index < 0 {
            return Ok(Value::None);
        }
        let class = c.vm.space.heap.get(me)?.class;
        let p = c.vm.space.prop(class, "Materials").ok_or_else(|| VmError::Script { function: "MeshComponent.SetMaterial".into(), message: "no Materials".into() })?;
        let mut list = match c.vm.space.read(me, PropAddr::scalar(p))? {
            Value::Array(a) => a.as_ref().clone(),
            _ => Vec::new(),
        };
        let i = usize::try_from(index).unwrap_or(0);
        if list.len() <= i {
            list.resize(i + 1, Value::Object(None));
        }
        list[i] = Value::Object(material);
        c.vm.space.write(me, PropAddr::scalar(p), Value::Array(std::rc::Rc::new(list)))?;
        Ok(Value::None)
    })?;
    bind_fn(vm, "Engine.PrimitiveComponent.SetHidden", |c| {
        let me = c.this.ok_or_else(|| VmError::Script { function: "PrimitiveComponent.SetHidden".into(), message: "no component".into() })?;
        let hidden = ow_combat::hit::arg_truth(c, 0)?;
        write_field(c.vm, me, "HiddenGame", Value::Bool(hidden))?;
        Ok(Value::None)
    })?;
    if vm.service::<ViewportSize>().is_none() {
        vm.add_service(ViewportSize(crate::app::WINDOW_SIZE.0, crate::app::WINDOW_SIZE.1))?;
    }
    bind_fn(vm, "Engine.GameViewportClient.GetViewportSize", |c| {
        let (w, h) = c.vm.service::<ViewportSize>().and_then(|v| v.try_borrow().ok().map(|v| (v.0, v.1))).unwrap_or(crate::app::WINDOW_SIZE);
        let mut v = c.arg(0)?.clone();
        let Value::Struct(sv) = &mut v else {
            return Err(VmError::Script { function: "GetViewportSize".into(), message: "the size is not a struct".into() });
        };
        let ty = sv.ty;
        let layout = c.vm.space.classes.struct_layout(ty).cloned();
        let x = c.vm.space.names.find("X");
        let y = c.vm.space.names.find("Y");
        if let (Some(l), Some(x), Some(y)) = (layout, x, y) {
            let m = std::rc::Rc::make_mut(sv);
            if let Some((i, _)) = l.field(x) {
                m.fields[i as usize] = Value::Float(w as f32);
            }
            if let Some((i, _)) = l.field(y) {
                m.fields[i as usize] = Value::Float(h as f32);
            }
        }
        c.set_out(0, v)?;
        Ok(Value::None)
    })?;
    bind_fn(vm, "WillowGame.WillowGameInfo.GetBlackMarketUpgradeManager", |c| {
        let err = |m: &str| VmError::Script { function: "GetBlackMarketUpgradeManager".into(), message: m.into() };
        let me = c.this.ok_or_else(|| err("no game info"))?;
        let class = c.vm.space.heap.get(me)?.class;
        let p = c.vm.space.prop(class, "GlobalBlackMarketUpgradeManager").ok_or_else(|| err("no GlobalBlackMarketUpgradeManager"))?;
        if let Value::Object(Some(m)) = c.vm.space.read(me, PropAddr::scalar(p))? {
            return Ok(Value::Object(Some(*m)));
        }
        let decl = c.vm.space.classes.decl(p).cloned().ok_or_else(|| err("no declaration"))?;
        let ow_object::layout::PropKind::Object { class: made_class } = decl.kind else { return Err(err("not an object field")) };
        let mut req = ow_world::actors::SpawnRequest::new(Some(made_class));
        req.owner = Some(me);
        let made = ow_world::actors::spawn(c.vm, me, &req)?;
        c.vm.space.write(me, PropAddr::scalar(p), Value::Object(made))?;
        Ok(Value::Object(made))
    })?;
    if vm.service::<UiController>().is_none() {
        vm.add_service(UiController::default())?;
    }
    bind_fn(vm, "Engine.UIRoot.GetCurrentUIController", |c| {
        Ok(Value::Object(c.vm.service::<UiController>().and_then(|u| u.try_borrow().ok().and_then(|u| u.0))))
    })?;
    if vm.service::<StartupTeleporter>().is_none() {
        vm.add_service(StartupTeleporter(true))?;
    }
    bind_fn(vm, "WillowGame.WillowGameInfo.ShouldInitializeStartupTeleporterAttribute", |c| {
        Ok(Value::Bool(c.vm.service::<StartupTeleporter>().and_then(|f| f.try_borrow().ok().map(|f| f.0)).unwrap_or(false)))
    })?;
    bind_fn(vm, "WillowGame.WillowGameInfo.SetStartupTeleporterAttributeInitialization", |c| {
        let b = ow_combat::hit::arg_truth(c, 0)?;
        if let Some(f) = c.vm.service::<StartupTeleporter>() {
            f.try_borrow_mut().map_err(|_| VmError::ServiceBorrowed("StartupTeleporter"))?.0 = b;
        }
        Ok(Value::None)
    })?;
    if vm.service::<RestartAfterLogin>().is_none() {
        vm.add_service(RestartAfterLogin::default())?;
    }
    bind_fn(vm, "WillowGame.WillowGameInfo.ShouldRestartPlayerAfterLogin", |c| {
        let i = ow_combat::hit::arg_number(c, 0)? as i32;
        let flags = c.vm.service::<RestartAfterLogin>();
        let set = flags.and_then(|f| f.try_borrow().ok().and_then(|f| f.0.get(&i).copied()));
        // Lane R4-MENUFIX: the host's launch stands for the front end's open of a play level, so player 0 starts set,
        // except on the front end's own map, which the game boots into with no such open: there the controller goes
        // to its lobby state with no pawn (`PlayerWaiting.WaitForGRI`), as the game's front end does.
        Ok(Value::Bool(set.unwrap_or(i == 0 && !current_map(c.vm).eq_ignore_ascii_case(MENU_MAP))))
    })?;
    bind_fn(vm, "WillowGame.WillowGameInfo.SetRestartPlayerAfterLogin", |c| {
        let i = ow_combat::hit::arg_number(c, 0)? as i32;
        let b = ow_combat::hit::arg_truth(c, 1)?;
        if let Some(f) = c.vm.service::<RestartAfterLogin>() {
            f.try_borrow_mut().map_err(|_| VmError::ServiceBorrowed("RestartAfterLogin"))?.0.insert(i, b);
        }
        Ok(Value::None)
    })?;
    bind_fn(vm, "WillowGame.WillowPlayerPawnDataManager.LoadPlayerPawnData", |c| {
        let path = match c.arg(0)? {
            Value::Str(s) => s.to_string(),
            other => return Err(VmError::Script { function: "LoadPlayerPawnData".into(), message: format!("the path holds {}", other.kind_name()) }),
        };
        let Ok(parsed) = ow_core::ObjectPath::parse(&path) else { return Ok(Value::Object(None)) };
        let vm = &mut *c.vm;
        let found = vm.defs.find(&mut vm.space, &parsed);
        vm.log.extend(vm.defs.take_log());
        let Some(o) = found.map_err(|e| VmError::Script { function: "LoadPlayerPawnData".into(), message: e.to_string() })? else {
            return Ok(Value::Object(None));
        };
        let loaded = vm.defs.ensure_loaded(&mut vm.space, o);
        vm.log.extend(vm.defs.take_log());
        loaded.map_err(|e| VmError::Script { function: "LoadPlayerPawnData".into(), message: e.to_string() })?;
        Ok(Value::Object(Some(o)))
    })?;
    bind_fn(vm, "Engine.WorldInfo.IsMenuLevel", |c| {
        let given = match c.arg(0)? {
            Value::Str(s) => s.to_string(),
            _ => String::new(),
        };
        let name = if given.is_empty() { current_map(c.vm) } else { given };
        Ok(Value::Bool(name.eq_ignore_ascii_case(MENU_MAP)))
    })?;
    bind_fn(vm, "WillowGame.MissionTracker.IsDataValid", |c| {
        let me = c.this.ok_or_else(|| VmError::Script { function: "MissionTracker.IsDataValid".into(), message: "no tracker".into() })?;
        let class = c.vm.space.heap.get(me)?.class;
        let p = c.vm.space.prop(class, "bDataValidated").ok_or_else(|| VmError::Script {
            function: "MissionTracker.IsDataValid".into(),
            message: "the tracker declares no bDataValidated".into(),
        })?;
        Ok(c.vm.space.read(me, PropAddr::scalar(p))?.clone())
    })?;
    bind_fn(vm, "Engine.UIRoot.GetDataStoreFieldValue", |c| {
        let markup = match c.arg(0)? {
            Value::Str(s) => s.to_string(),
            _ => String::new(),
        };
        if let Some(key) = registry_key(&markup) {
            let stored = c.vm.service::<Registry>().and_then(|r| r.borrow().0.get(&key).cloned());
            return Ok(Value::Bool(match stored {
                Some(v) => {
                    c.set_out(1, v)?;
                    true
                }
                None => false,
            }));
        }
        Err(ow_core::NotYet::not_read(format!("UIRoot.GetDataStoreFieldValue of {markup}"), "docs/fork/FORK_NOTES.md").into())
    })?;
    bind_fn(vm, "Engine.UIRoot.SetDataStoreFieldValue", |c| {
        let markup = match c.arg(0)? {
            Value::Str(s) => s.to_string(),
            _ => String::new(),
        };
        if let Some(key) = registry_key(&markup) {
            let value = c.arg(1)?.clone();
            let svc = match c.vm.service::<Registry>() {
                Some(r) => r,
                None => c.vm.add_service(Registry::default())?,
            };
            svc.borrow_mut().0.insert(key, value);
            return Ok(Value::Bool(true));
        }
        Err(ow_core::NotYet::not_read(format!("UIRoot.SetDataStoreFieldValue of {markup}"), "docs/fork/FORK_NOTES.md").into())
    })?;
    // BL2_MMO fork (decision 2026-12-14-09): the player controller's string helpers,
    // `GearboxPlayerController.GetDataStoreStringValue(Markup)` / `SetDataStoreStringValue(Markup, Value)` (Willow's
    // inherit them). In our words from the executable: the getter finds the engine's data store client and resolves the
    // markup to its field value's string, an empty string when it does not resolve. For a `<Registry:Key>` markup that
    // is the registry above: read its `StringValue`, as `UIRoot.GetDataStoreStringValue` does. The setter stores what
    // `UIRoot.SetDataStoreStringValue`'s script stores, a `UIProviderScriptFieldValue` with `StringValue` and
    // `PropertyType` 0, so both paths see one value. The setter's native was not read: UNVERIFIED that it is this.
    // Any other data store is `NotYet { NotRead }`.
    for class in ["GearboxFramework.GearboxPlayerController", "WillowGame.WillowPlayerController"] {
        bind_fn(vm, &format!("{class}.GetDataStoreStringValue"), |c| {
            let markup = match c.arg(0)? {
                Value::Str(s) => s.to_string(),
                _ => String::new(),
            };
            if let Some(key) = registry_key(&markup) {
                return Ok(Value::Str(registry_string(c.vm, &key).unwrap_or_default().into()));
            }
            Err(ow_core::NotYet::not_read(format!("GetDataStoreStringValue of {markup}"), "docs/fork/FORK_NOTES.md").into())
        })?;
        bind_fn(vm, &format!("{class}.SetDataStoreStringValue"), |c| {
            let markup = match c.arg(0)? {
                Value::Str(s) => s.to_string(),
                _ => String::new(),
            };
            let text = match c.arg(1)? {
                Value::Str(s) => s.clone(),
                other => return Err(VmError::Script { function: "SetDataStoreStringValue".into(), message: format!("a {} value", other.kind_name()) }),
            };
            let Some(key) = registry_key(&markup) else {
                return Err(ow_core::NotYet::not_read(format!("SetDataStoreStringValue of {markup}"), "docs/fork/FORK_NOTES.md").into());
            };
            let ty = c.vm.space.classes.struct_by_path("Engine.UIRoot.UIProviderScriptFieldValue").ok_or_else(|| VmError::Script {
                function: "SetDataStoreStringValue".into(),
                message: "UIRoot.UIProviderScriptFieldValue is not loaded".into(),
            })?;
            let Value::Struct(zero) = c.vm.space.classes.zero_value(&ow_object::layout::PropKind::Struct(ty)) else {
                return Ok(Value::None);
            };
            let layout = c.vm.space.classes.struct_layout(ty).ok_or_else(|| VmError::Script {
                function: "SetDataStoreStringValue".into(),
                message: "no layout for UIProviderScriptFieldValue".into(),
            })?;
            let mut fields = zero.fields.clone();
            for (slot, d) in layout.fields() {
                let n = c.vm.space.names.text(d.name);
                if n.eq_ignore_ascii_case("StringValue") {
                    fields[slot as usize] = Value::Str(text.clone());
                } else if n.eq_ignore_ascii_case("PropertyType") {
                    fields[slot as usize] = Value::Byte(0);
                }
            }
            let svc = match c.vm.service::<Registry>() {
                Some(r) => r,
                None => c.vm.add_service(Registry::default())?,
            };
            svc.borrow_mut().0.insert(key, Value::structure(ty, fields));
            Ok(Value::None)
        })?;
    }
    // BL2_MMO fork (decision 2026-12-14-09): `WillowGameViewportClient.IsPCSplitscreenEnabled()` returns a global flag
    // (read from the executable); its writer was not found, so the flag's default, false (no PC split-screen):
    // UNVERIFIED.
    bind_fn(vm, "WillowGame.WillowGameViewportClient.IsPCSplitscreenEnabled", |_c| Ok(Value::Bool(false)))?;
    // BL2_MMO fork (decision 2026-12-14-09): `WillowOnlineGameSettings_DataStore.GetLevel()` / `GetPlaythrough()`, in
    // our words from the executable. GetLevel: the first of the engine's local players whose controller is a
    // `WillowPlayerController` with a replication info gives that info's `ExpLevel` (0 when none). GetPlaythrough: the
    // first local player's controller answers its native `GetCurrentPlaythrough()` (0 when none). Both read through
    // the engine's `GamePlayers` here.
    bind_fn(vm, "WillowGame.WillowOnlineGameSettings_DataStore.GetLevel", |c| {
        let Some(pc) = first_local_controller(c.vm)? else { return Ok(Value::Int(0)) };
        let Some(pri) = object_field(c.vm, pc, "PlayerReplicationInfo")? else { return Ok(Value::Int(0)) };
        let class = c.vm.space.heap.get(pri)?.class;
        Ok(match c.vm.space.prop(class, "ExpLevel") {
            Some(p) => c.vm.space.read(pri, PropAddr::scalar(p))?.clone(),
            None => Value::Int(0),
        })
    })?;
    bind_fn(vm, "WillowGame.WillowOnlineGameSettings_DataStore.GetPlaythrough", |c| {
        let Some(pc) = first_local_controller(c.vm)? else { return Ok(Value::Int(0)) };
        let (class, state) = {
            let o = c.vm.space.heap.get(pc)?;
            (o.class, o.state)
        };
        match c.vm.find_method(class, "GetCurrentPlaythrough", state)? {
            Some(f) => Ok(c.vm.call(f, Some(pc), Vec::new())?.ret),
            None => Ok(Value::Int(0)),
        }
    })?;
    // BL2_MMO fork (decision 2026-12-14-10): `WillowPlayerController.IsMatchmakingDisabled()`, in our words from the
    // executable: the boolean `bDisableMatchmaking` of section `[WillowOnlineConfig]` in a `DLCManager.ini` (a
    // downloaded configuration, under a folder whose exact path was not read), false when the file or key is missing.
    // The install carries no such file: false. UNVERIFIED where a player's copy would live.
    bind_fn(vm, "WillowGame.WillowPlayerController.IsMatchmakingDisabled", |_c| Ok(Value::Bool(false)))?;
    // BL2_MMO fork (decision 2026-12-14-10): `WillowPlayerController.UpdateWillowProperties(out Props, StatusId)`, in our
    // words from the executable. It appends four `SettingsProperty` entries, each an int32 advertised to the online
    // service (`AdvertisementType` 1):
    // - 0x10000001 (EXP_LEVEL): the controller's replication info's `ExpLevel`, only when it has one;
    // - 0x10000009 (PLAYTHROUGH): the current playthrough + 1;
    // - 0x1000000C (CURRMISSION): `GetActiveMissionNumber()` + 1;
    // - 0x10000022: `GetActivePlotCriticalMissionNumber(-1)` + 1.
    // The two mission numbers are the controller's own natives (the host binds them), the playthrough its
    // `GetCurrentPlaythrough()`.
    bind_fn(vm, "WillowGame.WillowPlayerController.UpdateWillowProperties", |c| {
        let Some(pc) = c.this else { return Ok(Value::None) };
        let mut props = match c.arg(0)? {
            Value::Array(a) => a.as_ref().clone(),
            _ => Vec::new(),
        };
        let call = |vm: &mut Vm, name: &str, args: Vec<Value>| -> Result<i32, VmError> {
            let (class, state) = {
                let o = vm.space.heap.get(pc)?;
                (o.class, o.state)
            };
            match vm.find_method(class, name, state)? {
                Some(f) => Ok(match vm.call(f, Some(pc), args)?.ret {
                    Value::Int(i) => i,
                    Value::Byte(b) => i32::from(b),
                    _ => 0,
                }),
                None => Ok(0),
            }
        };
        let mut entries: Vec<(i32, i32)> = Vec::new();
        if let Some(pri) = object_field(c.vm, pc, "PlayerReplicationInfo")? {
            let class = c.vm.space.heap.get(pri)?.class;
            if let Some(p) = c.vm.space.prop(class, "ExpLevel")
                && let Value::Int(l) = c.vm.space.read(pri, PropAddr::scalar(p))?
            {
                entries.push((0x1000_0001, *l));
            }
        }
        let playthrough = call(c.vm, "GetCurrentPlaythrough", Vec::new())?;
        entries.push((0x1000_0009, playthrough + 1));
        let mission = call(c.vm, "GetActiveMissionNumber", Vec::new())?;
        entries.push((0x1000_000C, mission + 1));
        let plot = call(c.vm, "GetActivePlotCriticalMissionNumber", vec![Value::Int(-1)])?;
        entries.push((0x1000_0022, plot + 1));
        let ty = c.vm.space.classes.struct_by_path("Engine.Settings.SettingsProperty").ok_or_else(|| VmError::Script {
            function: "UpdateWillowProperties".into(),
            message: "Settings.SettingsProperty is not loaded".into(),
        })?;
        let dty = c.vm.space.classes.struct_by_path("Engine.Settings.SettingsData").ok_or_else(|| VmError::Script {
            function: "UpdateWillowProperties".into(),
            message: "Settings.SettingsData is not loaded".into(),
        })?;
        for (id, v) in entries {
            let data = set_fields(c.vm, dty, &[("Type", Value::Byte(1)), ("Value1", Value::Int(v))]);
            props.push(set_fields(c.vm, ty, &[("PropertyId", Value::Int(id)), ("Data", data), ("AdvertisementType", Value::Byte(1))]));
        }
        c.set_out(0, Value::array(props))?;
        Ok(Value::None)
    })?;
    // BL2_MMO fork (decision 2026-12-14-10): `WillowPlayerController.UpdateWillowContexts(out Contexts)`, in our words
    // from the executable: with a replication info, it appends one `LocalizedStringSetting`: `Id` 0 (CHARACTER_CLASS),
    // `ValueIndex` the replication info's `CharacterNameIdDef.XlastCharacterIdOffset` (0 without a definition),
    // `AdvertisementType` 1.
    bind_fn(vm, "WillowGame.WillowPlayerController.UpdateWillowContexts", |c| {
        let Some(pc) = c.this else { return Ok(Value::None) };
        let Some(pri) = object_field(c.vm, pc, "PlayerReplicationInfo")? else { return Ok(Value::None) };
        let mut list = match c.arg(0)? {
            Value::Array(a) => a.as_ref().clone(),
            _ => Vec::new(),
        };
        let index = match object_field(c.vm, pri, "CharacterNameIdDef")? {
            Some(def) => {
                let class = c.vm.space.heap.get(def)?.class;
                match c.vm.space.prop(class, "XlastCharacterIdOffset") {
                    Some(p) => match c.vm.space.read(def, PropAddr::scalar(p))? {
                        Value::Int(i) => *i,
                        _ => 0,
                    },
                    None => 0,
                }
            }
            None => 0,
        };
        let ty = c.vm.space.classes.struct_by_path("Engine.Settings.LocalizedStringSetting").ok_or_else(|| VmError::Script {
            function: "UpdateWillowContexts".into(),
            message: "Settings.LocalizedStringSetting is not loaded".into(),
        })?;
        list.push(set_fields(c.vm, ty, &[("Id", Value::Int(0)), ("ValueIndex", Value::Int(index)), ("AdvertisementType", Value::Byte(1))]));
        c.set_out(0, Value::array(list))?;
        Ok(Value::None)
    })?;
    bind_fn(vm, "Engine.UIInteraction.GetPlayerCount", |c| {
        let n = c.vm.service::<ow_world::actors::Actors>().and_then(|a| a.try_borrow().ok().map(|a| a.local_players().len())).unwrap_or(0);
        Ok(Value::Int(i32::try_from(n.max(1)).unwrap_or(1)))
    })?;
    bind_fn(vm, "Engine.Actor.IsInPersistentLevel", |c| {
        let me = c.this.ok_or_else(|| VmError::Script { function: "Actor.IsInPersistentLevel".into(), message: "no actor".into() })?;
        let info = c.vm.service::<ow_world::actors::Actors>().and_then(|a| a.try_borrow().ok().and_then(|a| a.world_info()));
        let Some(info) = info else {
            return Err(ow_core::NotYet::not_read("Actor.IsInPersistentLevel with no world", "docs/fork/FORK_NOTES.md").into());
        };
        let outer = c.vm.space.heap.get(me)?.outer;
        let persistent = c.vm.space.heap.get(info)?.outer;
        let answer = outer.is_none() || outer == persistent;
        if !answer && ow_combat::hit::arg_truth(c, 0)? {
            return Err(ow_core::NotYet::not_read(
                "Actor.IsInPersistentLevel counting streamed levels as persistent",
                "docs/fork/FORK_NOTES.md",
            )
            .into());
        }
        Ok(Value::Bool(answer))
    })?;
    bind_fn(vm, "WillowGame.WillowHUD.GetHUDMovie", |c| {
        let Some(me) = c.this else { return Ok(Value::Object(None)) };
        Ok(Value::Object(object_field(c.vm, me, "HUDMovie")?))
    })?;
    bind_fn(vm, "WillowGame.WillowPlayerController.GetHUDMovie", |c| {
        let Some(me) = c.this else { return Ok(Value::Object(None)) };
        let Some(hud) = object_field(c.vm, me, "myHUD")? else { return Ok(Value::Object(None)) };
        Ok(Value::Object(object_field(c.vm, hud, "HUDMovie")?))
    })?;
    bind_fn(vm, "Engine.Sequence.FindSeqObjectsByClass", find_seq_objects_by_class)?;
    // WillowGlobals.GetLevelDependencyList(): not read; the globals' `MasterLevelDependencyList` when set, else their
    // definition's `LevelDependencyList` (`GD_Globals.General.LevelList`). The DLC lists the game may merge in are not
    // (UNVERIFIED).
    bind_fn(vm, "WillowGame.WillowGlobals.GetLevelDependencyList", |c| {
        let Some(me) = c.this else { return Ok(Value::Object(None)) };
        if let Some(l) = object_field(c.vm, me, "MasterLevelDependencyList")? {
            return Ok(Value::Object(Some(l)));
        }
        // The definition as `GetGlobalsDefinition` (bound elsewhere) answers it.
        let f = c.vm.find_function("WillowGame.WillowGlobals.GetGlobalsDefinition")?;
        let Value::Object(Some(def)) = c.vm.call(f, Some(me), Vec::new())?.ret else {
            return Ok(Value::Object(None));
        };
        Ok(Value::Object(object_field(c.vm, def, "LevelDependencyList")?))
    })?;
    // MissionTracker.GetMissionForNumber(Number): not read; the `MissionDef` of the tracker's `MissionList` entry whose
    // `MissionNumber` is `Number` (the list `ow_mission::mission_list` builds), else None (UNVERIFIED).
    bind_fn(vm, "WillowGame.MissionTracker.GetMissionForNumber", |c| {
        let Some(me) = c.this else { return Ok(Value::Object(None)) };
        let n = match c.arg(0)? {
            Value::Int(n) => *n,
            _ => return Ok(Value::Object(None)),
        };
        let class = c.vm.space.heap.get(me)?.class;
        let Some(p) = c.vm.space.prop(class, "MissionList") else { return Ok(Value::Object(None)) };
        let Value::Array(list) = c.vm.space.read(me, PropAddr::scalar(p))?.clone() else { return Ok(Value::Object(None)) };
        for entry in list.iter() {
            let Value::Struct(sv) = entry else { continue };
            let Some(layout) = c.vm.space.classes.struct_layout(sv.ty) else { continue };
            let slot = |name: &str| {
                layout.fields().find(|(_, d)| c.vm.space.names.text(d.name).eq_ignore_ascii_case(name)).map(|(i, _)| i as usize)
            };
            let (Some(num), Some(def)) = (slot("MissionNumber"), slot("MissionDef")) else { continue };
            if matches!(sv.fields.get(num), Some(Value::Int(x)) if *x == n)
                && let Some(Value::Object(d)) = sv.fields.get(def)
            {
                return Ok(Value::Object(*d));
            }
        }
        Ok(Value::Object(None))
    })?;
    // MissionTracker.InitializeWorldMissionState(MissionList, FilteredMissions, WPC): NATIVE_SAVE_LOAD.md's record
    // (`initialize_world_mission_state` below).
    bind_fn(vm, "WillowGame.MissionTracker.InitializeWorldMissionState", initialize_world_mission_state)?;
    // BL2_MMO fork (decision 2026-12-15-08): MissionTracker.IsMissionFiltered(Mission), read in the executable (own
    // words): the tracker's record for the mission, found by definition; its filtered flag (`bFiltered`, the bit the
    // load sets for a mission in the save's filtered list); no record, or no mission, false.
    bind_fn(vm, "WillowGame.MissionTracker.IsMissionFiltered", |c| {
        let (Some(me), Value::Object(Some(mission))) = (c.this, c.arg(0)?.clone()) else { return Ok(Value::Bool(false)) };
        let Some(Value::Array(list)) = prop_value(c.vm, me, "MissionList") else { return Ok(Value::Bool(false)) };
        for r in list.iter() {
            if obj_value(struct_field(c.vm, r, "MissionDef")) == Some(mission) {
                return Ok(Value::Bool(matches!(struct_field(c.vm, r, "bFiltered"), Some(Value::Bool(true)))));
            }
        }
        Ok(Value::Bool(false))
    })?;
    // BL2_MMO fork (decision 2026-12-15-12): WillowPlayerController.SystemIsSetToKOROrJPNLocale(), read in the executable
    // (own words): whether the operating system's user language is Korean (0x412), Japanese (0x411) or Chinese
    // Traditional (0x7c04). The host runs the English (INT) localization and reads no system language (that needs an
    // operating-system call the workspace keeps out of this crate), so it answers false. UNVERIFIED stand-in.
    bind_fn(vm, "WillowGame.WillowPlayerController.SystemIsSetToKOROrJPNLocale", |_| Ok(Value::Bool(false)))?;
    // BL2_MMO fork (decision 2026-12-15-09): WillowPlayerController.Set/GetWaitingForStorageSelection(b) and
    // Set/GetWaitingForStorageSelectionFailure(b), read in the executable (own words): two process-wide flags per local
    // player, kept in a four-entry table indexed by the player's controller id; the setters store the bool, the getters
    // return it (false until set). The host's player is controller id 0 (`local_slot`).
    for (name, failure, set) in [
        ("SetWaitingForStorageSelection", false, true),
        ("GetWaitingForStorageSelection", false, false),
        ("SetWaitingForStorageSelectionFailure", true, true),
        ("GetWaitingForStorageSelectionFailure", true, false),
    ] {
        bind_fn(vm, &format!("WillowGame.WillowPlayerController.{name}"), move |c| {
            let slot = local_slot(c.vm, c.this);
            let svc = match c.vm.service::<StorageWait>() {
                Some(s) => s,
                None => c.vm.add_service(StorageWait::default())?,
            };
            let mut flags = svc.borrow_mut();
            let table = if failure { &mut flags.failure } else { &mut flags.waiting };
            if set {
                table[slot] = c.arg(0)?.truth(&c.vm.space.names);
                Ok(Value::None)
            } else {
                Ok(Value::Bool(table[slot]))
            }
        })?;
    }
    // BL2_MMO fork (decision 2026-12-15-09): WillowPlayerController.GetLocalActiveMissionNumber(optional int
    // PlaythroughIndex), the rule NATIVE_SAVE_LOAD.md and NATIVE_CONTROLLER_HELPERS.md record (`local_active_mission`).
    // It fills only the save's `ActiveMissionNumber` label, which nothing reads on load. UNVERIFIED.
    bind_fn(vm, "WillowGame.WillowPlayerController.GetLocalActiveMissionNumber", |c| {
        let Some(me) = c.this else { return Ok(Value::Int(0)) };
        let index = match c.arg(0) {
            Ok(Value::Int(i)) => *i,
            _ => -1,
        };
        local_active_mission(c.vm, me, index).map(Value::Int)
    })?;
    // BL2_MMO fork (decision 2026-12-15-08): the tracker natives the status menu's mission log and the save path call,
    // read in the executable (own words in each; `mission_log_natives`).
    mission_log_natives(vm)?;
    // BL2_MMO fork (decision 2026-12-15-08): MissionObjectiveDefinition.TranslateObjectiveCount(Count), the rule
    // `ow_mission::tracker::translate_objective_count` already holds (NATIVE_MISSION_KILL_CREDIT_AND_SECOND_WIND.md
    // section 2.5): the number of set bits with `bRememberItemsWithinObjective`, else the count.
    bind_fn(vm, "WillowGame.MissionObjectiveDefinition.TranslateObjectiveCount", |c| {
        let count = match c.arg(0)? {
            Value::Int(v) => *v,
            _ => 0,
        };
        let remember = c
            .this
            .is_some_and(|me| matches!(prop_value(c.vm, me, "bRememberItemsWithinObjective"), Some(Value::Bool(true))));
        Ok(Value::Int(ow_mission::tracker::translate_objective_count(count, remember)))
    })?;
    // MissionTracker.RegisterMissionObserver(Observer, Mission) (NATIVE_BEHAVIOR_POPULATION.md; UNVERIFIED): nothing for
    // a None observer or mission or a tracker that is not the authority; else the observer's level-load reaction at
    // once, then the observer stored under the mission unless that mission is Complete and not `bRepeatable`.
    bind_fn(vm, "WillowGame.MissionTracker.RegisterMissionObserver", |c| {
        let Some(me) = c.this else { return Ok(Value::None) };
        let (Value::Object(Some(observer)), Value::Object(Some(mission))) = (c.arg(0)?.clone(), c.arg(1)?.clone()) else {
            return Ok(Value::None);
        };
        if !tracker_is_authority(c.vm, me) {
            return Ok(Value::None);
        }
        level_load_reaction(c.vm, observer, me, mission)?;
        let _ = c.vm.defs.ensure_loaded(&mut c.vm.space, mission);
        let repeatable = matches!(prop_value(c.vm, mission, "bRepeatable"), Some(Value::Bool(true)));
        if record_status(c.vm, me, mission) == 4 && !repeatable {
            return Ok(Value::None);
        }
        mission_observers(c.vm)?.borrow_mut().0.entry((me, mission)).or_default().push(observer);
        Ok(Value::None)
    })?;
    // Object.DynamicLoadObject(ObjectName, ObjectClass, optional MayFail) (BL2_MMO fork, decision 2026-12-05-09; no
    // record, stock UE3 by its name and its callers, UNVERIFIED): the object at the path `ObjectName`. With
    // `ObjectClass` the class `Core.Class` the answer is the named class (a class value); otherwise the object the
    // definition store holds at that path, when its class is `ObjectClass` or a child of it. Anything else is None.
    bind_fn(vm, "Core.Object.DynamicLoadObject", |c| {
        let name = match c.arg(0)? {
            Value::Str(s) => s.to_string(),
            _ => return Ok(Value::Object(None)),
        };
        let class_class = c.vm.space.classes.by_path("Core.Class");
        // The class argument: a class value, or a class object (an object whose class is `Core.Class`, as the
        // constant `class'Class'` arrives), taken as the class at its path.
        let want = match c.arg(1)?.clone() {
            Value::Class(k) => k,
            Value::Object(Some(o)) if class_class.is_some() && Some(c.vm.space.heap.get(o)?.class) == class_class => {
                let path = ow_vm::path_name::path_name(c.vm, o).unwrap_or_default();
                c.vm.space.classes.by_path(&path)
            }
            _ => None,
        };
        if name.is_empty() {
            return Ok(Value::Object(None));
        }
        if want.is_some() && want == class_class {
            return Ok(match c.vm.find_class_if_present(&name)? {
                Some(k) => Value::Class(Some(k)),
                None => Value::Class(None),
            });
        }
        let Ok(path) = ow_core::ObjectPath::parse(&name) else { return Ok(Value::Object(None)) };
        let found = c.vm.defs.find(&mut c.vm.space, &path);
        c.vm.log.extend(c.vm.defs.take_log());
        let Ok(Some(o)) = found else { return Ok(Value::Object(None)) };
        if let Some(want) = want {
            let class = c.vm.space.heap.get(o)?.class;
            if !c.vm.space.classes.is_child_of(class, want) {
                return Ok(Value::Object(None));
            }
        }
        Ok(Value::Object(Some(o)))
    })?;
    // MissionTracker.IsMissionObjectiveActive / IsObjectiveSetActive / IsMissionObjectiveComplete
    // (NATIVE_OBJECTIVE_TRIGGERS.md; UNVERIFIED): the three thin natives over the tracker's records.
    bind_fn(vm, "WillowGame.MissionTracker.IsMissionObjectiveActive", |c| {
        let (Some(me), Value::Object(Some(o))) = (c.this, c.arg(0)?.clone()) else { return Ok(Value::Bool(false)) };
        Ok(Value::Bool(objective_active(c.vm, me, o)?))
    })?;
    bind_fn(vm, "WillowGame.MissionTracker.IsObjectiveSetActive", |c| {
        let (Some(me), Value::Object(Some(set))) = (c.this, c.arg(0)?.clone()) else { return Ok(Value::Bool(false)) };
        let Some(mission) = owning_mission(c.vm, set) else { return Ok(Value::Bool(false)) };
        let Some(record) = record_of(c.vm, me, mission) else { return Ok(Value::Bool(false)) };
        if obj_value(struct_field(c.vm, &record, "ActiveObjectiveSet")) == Some(set) {
            return Ok(Value::Bool(true));
        }
        Ok(Value::Bool(matches!(struct_field(c.vm, &record, "SubObjectiveSets"),
            Some(Value::Array(a)) if a.iter().any(|v| matches!(v, Value::Object(Some(o)) if *o == set)))))
    })?;
    bind_fn(vm, "WillowGame.MissionTracker.IsMissionObjectiveComplete", |c| {
        let (Some(me), Value::Object(Some(o))) = (c.this, c.arg(0)?.clone()) else { return Ok(Value::Bool(false)) };
        let Some(mission) = owning_mission(c.vm, o) else { return Ok(Value::Bool(false)) };
        let Some(record) = record_of(c.vm, me, mission) else { return Ok(Value::Bool(false)) };
        if !matches!(byte_of(struct_field(c.vm, &record, "Status")), 1..=4) {
            return Ok(Value::Bool(false));
        }
        let Some(count) = objective_count_in(c.vm, mission, &record, o)? else { return Ok(Value::Bool(false)) };
        Ok(Value::Bool(count == objective_target(c.vm, o)))
    })?;
    // MissionTracker.IsObjectiveBitSet(Objective, Bit): not in the records. Read by its name and by the record's note
    // that a `bRememberItemsWithinObjective` objective stores a mask as its progress: bit `Bit` (0 to 31) of the
    // objective's raw progress in its mission's record; false for None, an unknown mission or objective, or a bit out of
    // range. UNVERIFIED (a name reading, not read from native code).
    bind_fn(vm, "WillowGame.MissionTracker.IsObjectiveBitSet", |c| {
        let (Some(me), Value::Object(Some(o))) = (c.this, c.arg(0)?.clone()) else { return Ok(Value::Bool(false)) };
        let bit = match c.arg(1)? {
            Value::Int(b) => *b,
            Value::Byte(b) => *b as i32,
            _ => return Ok(Value::Bool(false)),
        };
        if !(0..32).contains(&bit) {
            return Ok(Value::Bool(false));
        }
        let Some(mission) = owning_mission(c.vm, o) else { return Ok(Value::Bool(false)) };
        let Some(record) = record_of(c.vm, me, mission) else { return Ok(Value::Bool(false)) };
        let Some(Value::Array(defs)) = prop_value(c.vm, mission, "ObjectiveDefs") else { return Ok(Value::Bool(false)) };
        let Some(i) = defs.iter().position(|d| matches!(d, Value::Object(Some(x)) if *x == o)) else {
            return Ok(Value::Bool(false));
        };
        let raw = match struct_field(c.vm, &record, "ObjectivesProgress") {
            Some(Value::Array(p)) => match p.get(i) {
                Some(Value::Int(v)) => *v,
                _ => 0,
            },
            _ => 0,
        };
        Ok(Value::Bool((raw as u32) & (1u32 << bit) != 0))
    })?;
    // MissionObjectiveSetDefinition.ContainsObjective(Objective): the base set's rule, read as "the objective is in the
    // set's `ObjectiveDefinitions`" (the branching and collection subclasses override it and are not bound here;
    // UNVERIFIED). BL2_MMO fork (decision 2026-12-17-02): the set's property is `ObjectiveDefinitions`; this read
    // `ObjectiveDefs` (the mission's name for its list), which the set does not declare, so it answered false always.
    bind_fn(vm, "WillowGame.MissionObjectiveSetDefinition.ContainsObjective", |c| {
        let (Some(me), Value::Object(Some(o))) = (c.this, c.arg(0)?.clone()) else { return Ok(Value::Bool(false)) };
        let _ = c.vm.defs.ensure_loaded(&mut c.vm.space, me);
        Ok(Value::Bool(matches!(prop_value(c.vm, me, "ObjectiveDefinitions"),
            Some(Value::Array(a)) if a.iter().any(|v| matches!(v, Value::Object(Some(x)) if *x == o)))))
    })?;
    // MissionTracker.RegisterWaypoint(Waypoint, Mission) / UnregisterWaypoint (NATIVE_OBJECTIVE_TRIGGERS.md; UNVERIFIED):
    // ignored for None and for a mission that is Complete and not `bRepeatable`; else the component kept under the
    // mission. The owner-kind skip (not decoded) is not applied, and the marker refresh for the tracked mission is
    // presentation the host does not draw (counted).
    bind_fn(vm, "WillowGame.MissionTracker.RegisterWaypoint", |c| {
        let Some(me) = c.this else { return Ok(Value::None) };
        let (Value::Object(Some(w)), Value::Object(Some(mission))) = (c.arg(0)?.clone(), c.arg(1)?.clone()) else {
            return Ok(Value::None);
        };
        let _ = c.vm.defs.ensure_loaded(&mut c.vm.space, mission);
        let repeatable = matches!(prop_value(c.vm, mission, "bRepeatable"), Some(Value::Bool(true)));
        if record_status(c.vm, me, mission) == 4 && !repeatable {
            return Ok(Value::None);
        }
        if c.vm.service::<MissionWaypoints>().is_none() {
            c.vm.add_service(MissionWaypoints::default())?;
        }
        if let Some(cell) = c.vm.service::<MissionWaypoints>() {
            cell.borrow_mut().0.entry((me, mission)).or_default().push(w);
        }
        count_note(c.vm, "mission waypoints registered (markers not drawn)");
        Ok(Value::None)
    })?;
    bind_fn(vm, "WillowGame.MissionTracker.UnregisterWaypoint", |c| {
        let Some(me) = c.this else { return Ok(Value::None) };
        let (Value::Object(Some(w)), Value::Object(Some(mission))) = (c.arg(0)?.clone(), c.arg(1)?.clone()) else {
            return Ok(Value::None);
        };
        if let Some(cell) = c.vm.service::<MissionWaypoints>()
            && let Some(list) = cell.borrow_mut().0.get_mut(&(me, mission))
        {
            list.retain(|x| *x != w);
        }
        Ok(Value::None)
    })?;
    // MissionTracker.UnregisterMissionObserver(Observer, Mission): the inverse (not read separately; read as removing
    // every stored copy of the observer under the mission, UNVERIFIED).
    bind_fn(vm, "WillowGame.MissionTracker.UnregisterMissionObserver", |c| {
        let Some(me) = c.this else { return Ok(Value::None) };
        let (Value::Object(Some(observer)), Value::Object(Some(mission))) = (c.arg(0)?.clone(), c.arg(1)?.clone()) else {
            return Ok(Value::None);
        };
        if let Some(list) = mission_observers(c.vm)?.borrow_mut().0.get_mut(&(me, mission)) {
            list.retain(|o| *o != observer);
        }
        Ok(Value::None)
    })?;
    // MissionTracker.SetActiveMission(Mission, bFromActivation, WPC): not read beyond NATIVE_MISSION_SCRIPT_BRIDGE.md's
    // table; the tracked mission (`ActiveMission`) becomes `Mission`. The kickoff record, the early-exit gate and the
    // `OnActiveMissionChanged` delegates are not modelled (UNVERIFIED stand-in; the host world has no mission bridge).
    bind_fn(vm, "WillowGame.MissionTracker.SetActiveMission", |c| {
        let Some(me) = c.this else { return Ok(Value::None) };
        let m = match c.arg(0)? {
            Value::Object(o) => *o,
            _ => None,
        };
        let class = c.vm.space.heap.get(me)?.class;
        if let Some(p) = c.vm.space.prop(class, "ActiveMission") {
            c.vm.space.write(me, PropAddr::scalar(p), Value::Object(m))?;
        }
        Ok(Value::None)
    })?;
    // WillowPawn.GetAWillowPawn() (IBodyPawn): a WillowPawn's own answer is itself (the interface's "the WillowPawn
    // this body is"; UNVERIFIED that the pawn's native adds anything). Vehicles keep their own binding, if any.
    bind_fn(vm, "WillowGame.WillowPawn.GetAWillowPawn", |c| Ok(Value::Object(c.this)))?;
    // WillowPawn.SetGameStage(Stage): the pawn's `GameStage` property set (an accessor by its name and the property
    // the class declares; UNVERIFIED that the native does more, such as replication flags).
    bind_fn(vm, "WillowGame.WillowPawn.SetGameStage", |c| {
        if let Some(me) = c.this {
            let stage = match c.arg(0)? {
                Value::Int(i) => *i,
                _ => 0,
            };
            let class = c.vm.space.heap.get(me)?.class;
            if let Some(p) = c.vm.space.prop(class, "GameStage") {
                c.vm.space.write(me, ow_object::ids::PropAddr::scalar(p), Value::Int(stage))?;
            }
        }
        Ok(Value::None)
    })?;
    // WillowPlayerReplicationInfo.InitializeAllCurrencyOnHand(Amounts): each currency's amount set from the save's
    // list by index, clamped to [0, the type's cap] (the caps of NATIVE_CONTROLLER_HELPERS.md and of the pre-load
    // fixup); golden keys (type 3) are kept by the controller, not here, so skipped. UNVERIFIED: read from the name,
    // its one caller (`ServerSetSaveGameData`, with the save's `CurrencyOnHand`) and the currency notes.
    bind_fn(vm, "WillowGame.WillowPlayerReplicationInfo.InitializeAllCurrencyOnHand", |c| {
        let Some(me) = c.this else { return Ok(Value::None) };
        let amounts: Vec<i64> = match c.arg(0)? {
            Value::Array(a) => a.iter().map(|v| if let Value::Int(i) = v { i64::from(*i) } else { 0 }).collect(),
            Value::Int(i) => vec![i64::from(*i)],
            _ => Vec::new(),
        };
        for (ty, amount) in amounts.into_iter().enumerate() {
            let ty = ty as i64;
            if ty >= ow_combat::down::CURRENCY_TYPES || ty == ow_combat::down::GOLDEN_KEYS {
                continue;
            }
            let cap = match ty {
                0 => 99_999_999,
                1 => 500,
                _ => 999,
            };
            // An info without that slot keeps nothing (the save's amount is not lost: the save is unchanged).
            let _ = ow_combat::down::set_currency_on_hand(c.vm, me, ty, amount.clamp(0, cap));
        }
        Ok(Value::None)
    })?;
    // BL2_MMO fork (decision 2026-12-15-09): WillowPlayerReplicationInfo.GetAllCurrencyOnHand(out int Values[13]),
    // read in the executable: each of the 13 `Currency` entries' amount copied into the array, in order. The host
    // keeps no golden-key count on the info (`InitializeAllCurrencyOnHand` above skips that entry, and
    // `GetCurrencyOnHand` answers 0 for it), so that one entry keeps the value the array already held (the save's own
    // count, for the save being written): copying the info's 0 would wipe the player's golden keys from the save.
    bind_fn(vm, "WillowGame.WillowPlayerReplicationInfo.GetAllCurrencyOnHand", |c| {
        let Some(me) = c.this else { return Ok(Value::None) };
        let mut values: Vec<Value> = match c.arg(0)? {
            Value::Array(a) => a.iter().cloned().collect(),
            _ => return Ok(Value::None),
        };
        for (ty, v) in values.iter_mut().enumerate() {
            let ty = ty as i64;
            if ty >= ow_combat::down::CURRENCY_TYPES || ty == ow_combat::down::GOLDEN_KEYS {
                continue;
            }
            let amount = ow_combat::down::currency_on_hand(c.vm, me, ty)?;
            *v = Value::Int(i32::try_from(amount).unwrap_or(i32::MAX));
        }
        c.set_out(0, Value::array(values))?;
        Ok(Value::None)
    })?;
    // WillowPlayerController.ResetSkillTree(bIgnoreProficiencies, optional bIsCharacterLoad) (NATIVE_SKILLS.md 3.1):
    // the controller's tree reset through upstream's `SkillTree::reset` (grades to their defaults, tiers locked, the
    // root's first tier open), the refund returned. A tree the skills service does not hold yet refunds 0. Not
    // ported: the tree listeners' notification (a native on the controller, not read) and, outside a character load,
    // the one-bool client event the note names only as "most likely ClientResetSkillTree" (not sent). UNVERIFIED.
    bind_fn(vm, "WillowGame.WillowPlayerController.ResetSkillTree", |c| {
        let Some(pc) = c.this else { return Ok(Value::Int(0)) };
        let ignore = ow_combat::hit::arg_truth(c, 0)?;
        let class = c.vm.space.heap.get(pc)?.class;
        let tree = match c.vm.space.prop(class, "PlayerSkillTree").map(|p| c.vm.space.read(pc, ow_object::ids::PropAddr::scalar(p))) {
            Some(Ok(Value::Object(Some(t)))) => *t,
            _ => return Ok(Value::Int(0)),
        };
        let trees = ow_skills::tree::install(c.vm)?;
        let refund = match trees.borrow_mut().get_mut(tree) {
            Some(t) => t.reset(ignore).map_err(|e| VmError::Script {
                function: "WillowPlayerController.ResetSkillTree".to_string(),
                message: e.to_string(),
            })?,
            None => 0,
        };
        Ok(Value::Int(refund))
    })?;
    // WillowPlayerController.GetPawnInventoryManager() (NATIVE_CONTROLLER_HELPERS.md; upstream codes it in
    // `ow_inventory::pickup`, whose whole native set the host does not bind yet): the pawn's `InvManager` when it is a
    // `WillowInventoryManager`, else None; None with no pawn. The on-foot rule only (a vehicle's driver is not followed).
    if vm.find_function("WillowGame.WillowPlayerController.GetPawnInventoryManager").is_ok() {
        let _ = vm.register_native(ow_inventory::pickup::GET_PAWN_INVENTORY_MANAGER, std::rc::Rc::new(|c: &mut NativeCall<'_>| {
            let read_obj = |vm: &Vm, o: ObjRef, name: &str| -> Option<ObjRef> {
                let class = vm.space.heap.get(o).ok()?.class;
                let p = vm.space.prop(class, name)?;
                match vm.space.read(o, ow_object::ids::PropAddr::scalar(p)).ok()? {
                    Value::Object(Some(x)) => Some(*x),
                    _ => None,
                }
            };
            let Some(pc) = c.this else { return Ok(Value::Object(None)) };
            let Some(pawn) = read_obj(c.vm, pc, "Pawn") else { return Ok(Value::Object(None)) };
            let Some(manager) = read_obj(c.vm, pawn, "InvManager") else { return Ok(Value::Object(None)) };
            let class = c.vm.space.heap.get(manager)?.class;
            let ok = c
                .vm
                .space
                .classes
                .by_path("WillowGame.WillowInventoryManager")
                .is_some_and(|m| c.vm.space.classes.is_child_of(class, m));
            Ok(Value::Object(ok.then_some(manager)))
        }));
    }
    // Pawn.OnHealthPoolMaxValueModified(NewMax): the pawn's `HealthMaxVar` set to the new maximum
    // (NATIVE_COMBAT_GROUNDWORK.md names this native as where `HealthMaxVar` is refreshed; its body is not read, so
    // UNVERIFIED that it does nothing more, such as moving `HealthVar`).
    bind_fn(vm, "Engine.Pawn.OnHealthPoolMaxValueModified", |c| {
        if let Some(me) = c.this {
            let v = match c.arg(0)? {
                Value::Float(f) => *f,
                Value::Int(i) => *i as f32,
                _ => return Ok(Value::None),
            };
            let class = c.vm.space.heap.get(me)?.class;
            if let Some(p) = c.vm.space.prop(class, "HealthMaxVar") {
                c.vm.space.write(me, ow_object::ids::PropAddr::scalar(p), Value::Float(v))?;
            }
        }
        Ok(Value::None)
    })?;
    // WillowPlayerController.FixupSavedWeapons(out Weapons) (NATIVE_SAVE_LOAD.md), read in the executable (BL2_MMO
    // fork, decision 2026-12-15-06; own-words rule in `fixup_saved_weapon`): each saved weapon whose balance is one
    // of six old definitions gets its current balance or material. Every other weapon is left as it is.
    bind_fn(vm, "WillowGame.WillowPlayerController.FixupSavedWeapons", |c| {
        let Value::Array(a) = c.arg(0)?.clone() else { return Ok(Value::None) };
        let mut items: Vec<Value> = a.iter().cloned().collect();
        let mut changed = false;
        for item in &mut items {
            changed |= fixup_saved_weapon(c.vm, item);
        }
        if changed {
            c.set_out(0, Value::array(items))?;
        }
        Ok(Value::None)
    })?;
    // WillowPlayerController.ValidateWeaponDefinition / ValidateItemDefinition(Def) (BL2_MMO fork, decision
    // 2026-12-15-08), read in the executable: the native checks, in order, that the definition (weapon type or item
    // definition) and its balance are set, that the manufacturer grade is within reach, then that every part named is
    // one the balance allows; a definition that fails is run once through the same fixup as `FixupSavedWeapons` and
    // checked again. The host ports the first check only (definition and balance set) and answers true past it:
    // a save the game wrote passed the game's own check. UNVERIFIED for hand-edited or corrupt saves (the part-list
    // checks are not ported).
    for (path, first) in [
        ("WillowGame.WillowPlayerController.ValidateWeaponDefinition", "WeaponTypeDefinition"),
        ("WillowGame.WillowPlayerController.ValidateItemDefinition", "ItemDefinition"),
    ] {
        bind_fn(vm, path, move |c| {
            let def = c.arg(0)?.clone();
            let set = |n: &str| matches!(crate::inventory::world_items::field(c.vm, &def, n), Some(Value::Object(Some(_))));
            Ok(Value::Bool(set(first) && set("BalanceDefinition")))
        })?;
    }
    // WillowPlayerController.ApplyStatsSaveGameData(SaveGame) (NATIVE_SAVE_LOAD.md): nothing when the save's
    // `StatsData` is empty (the note's own condition); a non-empty blob (Unreal archive format) stops as NotYet.
    bind_fn(vm, "WillowGame.WillowPlayerController.ApplyStatsSaveGameData", |c| {
        let Value::Object(Some(save)) = c.arg(0)?.clone() else { return Ok(Value::None) };
        let class = c.vm.space.heap.get(save)?.class;
        let empty = match c.vm.space.prop(class, "StatsData").map(|p| c.vm.space.read(save, ow_object::ids::PropAddr::scalar(p))) {
            Some(Ok(Value::Array(a))) => a.is_empty(),
            _ => true,
        };
        if !empty {
            return Err(ow_core::NotYet::not_read("ApplyStatsSaveGameData on a saved stats blob", "NATIVE_SAVE_LOAD.md").into());
        }
        Ok(Value::None)
    })?;
    // WillowGlobals.GetPlayerChallenges(optional bool): the globals definition's `ChallengeList.PlayerChallenges` (the
    // installed list of 227 definitions), loaded. UNVERIFIED: the bool's meaning is not read (taken as not adding
    // anything, such as DLC challenges), nor whether the native filters the list.
    bind_fn(vm, "WillowGame.WillowGlobals.GetPlayerChallenges", |c| {
        let read_obj = |vm: &Vm, o: ObjRef, name: &str| -> Option<ObjRef> {
            let class = vm.space.heap.get(o).ok()?.class;
            let p = vm.space.prop(class, name)?;
            match vm.space.read(o, ow_object::ids::PropAddr::scalar(p)).ok()? {
                Value::Object(Some(x)) => Some(*x),
                _ => None,
            }
        };
        let Some(globals) = c.this else { return Ok(Value::Array(std::rc::Rc::new(Vec::new()))) };
        let Some(def) = read_obj(c.vm, globals, "TheGlobalsDefinition") else { return Ok(Value::Array(std::rc::Rc::new(Vec::new()))) };
        let _ = c.vm.defs.ensure_loaded(&mut c.vm.space, def);
        let Some(list) = read_obj(c.vm, def, "ChallengeList") else { return Ok(Value::Array(std::rc::Rc::new(Vec::new()))) };
        let _ = c.vm.defs.ensure_loaded(&mut c.vm.space, list);
        let class = c.vm.space.heap.get(list)?.class;
        let items = match c.vm.space.prop(class, "PlayerChallenges").map(|p| c.vm.space.read(list, ow_object::ids::PropAddr::scalar(p))) {
            Some(Ok(Value::Array(a))) => a.to_vec(),
            _ => Vec::new(),
        };
        for v in &items {
            if let Value::Object(Some(o)) = v {
                let _ = c.vm.defs.ensure_loaded(&mut c.vm.space, *o);
            }
        }
        Ok(Value::Array(std::rc::Rc::new(items)))
    })?;
    // WillowPlayerController.TranslateLevelToBaseName(Level): the level's name without a trailing "_P" (the persistent
    // map suffix), so a map and its persistent level compare equal (challenge `AssociatedMap` against the current
    // map). UNVERIFIED: the body is not read; other suffixes or a lookup table may apply. Answered in the declared
    // result's kind (name or string).
    bind_fn(vm, "WillowGame.WillowPlayerController.TranslateLevelToBaseName", |c| {
        let text = match c.arg(0)? {
            Value::Name(n) => c.vm.space.names.text(*n).to_string(),
            Value::Str(s) => s.to_string(),
            _ => String::new(),
        };
        let base = if text.len() > 2 && text[text.len() - 2..].eq_ignore_ascii_case("_P") { text[..text.len() - 2].to_string() } else { text };
        let kind = c.vm.function(c.function).and_then(|d| d.result.as_ref()).map(|r| r.kind.clone());
        Ok(match kind {
            Some(ow_object::layout::PropKind::Name) => Value::Name(c.vm.space.names.intern(&base)),
            _ => Value::string(&base),
        })
    })?;
    // WillowPlayerController.StatsAreReady(): whether the player's stats are set up. The host builds no player stats
    // object (the stats blob and its notifier are not ported), so false: `ResetStatsListeners` waits on a 0.1 s timer
    // as the game does before its stats are ready. UNVERIFIED reading of the name.
    bind_fn(vm, "WillowGame.WillowPlayerController.StatsAreReady", |_| Ok(Value::Bool(false)))?;
    // WillowPlayerController.ApplyDLCExpansionData(SaveGame): nothing when the save's `DLCExpansionData` is empty (the
    // host does not load it yet); with entries, NotYet (the per-DLC data's application is not read).
    bind_fn(vm, "WillowGame.WillowPlayerController.ApplyDLCExpansionData", |c| {
        let Value::Object(Some(save)) = c.arg(0)?.clone() else { return Ok(Value::None) };
        let class = c.vm.space.heap.get(save)?.class;
        let empty = match c.vm.space.prop(class, "DLCExpansionData").map(|p| c.vm.space.read(save, ow_object::ids::PropAddr::scalar(p))) {
            Some(Ok(Value::Array(a))) => a.is_empty(),
            _ => true,
        };
        if !empty {
            return Err(ow_core::NotYet::not_read("ApplyDLCExpansionData on saved DLC data", "NATIVE_SAVE_LOAD.md").into());
        }
        Ok(Value::None)
    })?;
    // WillowGlobals.IsCodeUnlocked(Code): whether a marketing / promotion code is unlocked on this machine. The host
    // reads no unlock records, so none is: false (UNVERIFIED stand-in; the save keeps its own code fields unchanged).
    bind_fn(vm, "WillowGame.WillowGlobals.IsCodeUnlocked", |_| Ok(Value::Bool(false)))?;
    // Skill.GetEffectInstigator() (NATIVE_SKILL_EFFECTS_AND_CONSTRAINTS.md): `SkillInstigator` when the definition's
    // `EffectSourceInstanceDataName` is None; a named instance-data source (looked up on the instigator) stops as
    // NotYet (that lookup is not ported).
    bind_fn(vm, "WillowGame.Skill.GetEffectInstigator", |c| {
        let read_val = |vm: &Vm, o: ObjRef, name: &str| -> Option<Value> {
            let class = vm.space.heap.get(o).ok()?.class;
            let p = vm.space.prop(class, name)?;
            vm.space.read(o, ow_object::ids::PropAddr::scalar(p)).ok().cloned()
        };
        let Some(me) = c.this else { return Ok(Value::Object(None)) };
        let instigator = match read_val(c.vm, me, "SkillInstigator") {
            Some(Value::Object(o)) => o,
            _ => None,
        };
        if let Some(Value::Object(Some(def))) = read_val(c.vm, me, "Definition") {
            let _ = c.vm.defs.ensure_loaded(&mut c.vm.space, def);
            if let Some(Value::Name(n)) = read_val(c.vm, def, "EffectSourceInstanceDataName")
                && !c.vm.space.names.text(n).eq_ignore_ascii_case("None")
            {
                return Err(ow_core::NotYet::not_read(
                    "Skill.GetEffectInstigator with a named instance-data source",
                    "NATIVE_SKILL_EFFECTS_AND_CONSTRAINTS.md",
                )
                .into());
            }
        }
        Ok(Value::Object(instigator))
    })?;
    // WillowPlayerController.InitPlayerSkillTree(): upstream's rule (`ow_skills::tree::init`), which records the
    // definition request for a later delivery (its assumption A3), then the delivery: each pending request's
    // `SkillTreePath` found and loaded, and the controller's `RunStreamingDataEvent(SkillTreeDefinitionLoaded, ...)`
    // run with it, which initializes the tree (`PlayerSkillTree.Initialize`). Delivered inside the call: the note's
    // case of a definition that loads at once (NATIVE_INIT_PLAYER_SKILL_TREE.md, A1); the host loads packages
    // synchronously. UNVERIFIED that the game delivers before the save is applied (its load path waits for it).
    if let Ok(id) = vm.find_function(ow_skills::tree::init::PATH) {
        vm.replace_native_for(
            id,
            std::rc::Rc::new(|c: &mut NativeCall<'_>| {
                let Some(pc) = c.this else { return Ok(Value::None) };
                ow_skills::tree::init::init_player_skill_tree(c.vm, pc)?;
                deliver_skill_tree_loads(c.vm)?;
                Ok(Value::None)
            }),
        )?;
    }
    // PlayerSkillTree.RegisterListener / UnRegisterListener(Listener): the tree's listener list (NATIVE_SKILLS.md, "Not
    // read yet": their bodies). Kept as nothing here: the only notification the note names (`HandleSkillTreeReset`
    // after a reset) is not sent by this host's `ResetSkillTree` either. UNVERIFIED stand-in.
    for path in ["WillowGame.PlayerSkillTree.RegisterListener", "WillowGame.PlayerSkillTree.UnRegisterListener"] {
        bind_fn(vm, path, |_| Ok(Value::None))?;
    }
    // WillowPlayerController.DetectAndRestoreMissingProfileData(SaveGame): restores player-profile data from a save
    // when the profile lacks it (its name; the body is not read). This host keeps no player profile to restore into
    // (the badass values answer a fresh profile's), so nothing is done. UNVERIFIED stand-in.
    bind_fn(vm, "WillowGame.WillowPlayerController.DetectAndRestoreMissingProfileData", |_| Ok(Value::None))?;
    // WillowPlayerController.NotifyReadyToLoadPendingSavegame(): scheduled by `RunStreamingDataEvent` once the skill
    // tree definition has loaded; by its name it lets a save load that waited for the tree go ahead. In this host the
    // tree is delivered inside `InitPlayerSkillTree` (above), before the spawn applies the cached save, so no load is
    // waiting: nothing is done. UNVERIFIED stand-in (the body is not read).
    bind_fn(vm, "WillowGame.WillowPlayerController.NotifyReadyToLoadPendingSavegame", |_| Ok(Value::None))?;
    // GBXDefinition.GetFullDefinitionName(): the definition's full object path (`Package.Group.Name`), by its name;
    // the save stores definitions by exactly that path (UNVERIFIED that the native formats it the same way).
    bind_fn(vm, "Engine.GBXDefinition.GetFullDefinitionName", |c| {
        let Some(me) = c.this else { return Ok(Value::string("")) };
        Ok(Value::string(&ow_vm::path_name::path_name(c.vm, me).unwrap_or_default()))
    })?;
    // WillowPlayerReplicationInfo.IsRemotePlayer(): in a standalone world every player is local: false (outside one,
    // NotYet).
    bind_fn(vm, "WillowGame.WillowPlayerReplicationInfo.IsRemotePlayer", |c| standalone_only(c, "IsRemotePlayer", Value::Bool(false)))?;
    // MissionTracker.GetAllMissions(out Missions): the tracker's `MissionList` built once by upstream's list build
    // (`ow_mission::mission_list::build`, NATIVE_MISSION_LIST_BUILD.md) on the first call, then its definitions in list
    // order appended to the array (as upstream's bridge answers it).
    bind_fn(vm, "WillowGame.MissionTracker.GetAllMissions", |c| {
        let Some(me) = c.this else { return Ok(Value::None) };
        ensure_mission_list(c.vm, me)?;
        let mut out: Vec<Value> = match c.arg(0)? {
            Value::Array(a) => a.as_ref().clone(),
            _ => Vec::new(),
        };
        out.extend(ow_mission::mission_list::missions(c.vm, me)?);
        c.set_out(0, Value::Array(std::rc::Rc::new(out)))?;
        Ok(Value::None)
    })?;
    // MissionTracker.GetMissionStatus(Mission): the `Status` of the record whose `MissionDef` is `Mission` (found by
    // scanning, not the game's binary search: the same record), else 0, NotStarted (NATIVE_MISSION_SCRIPT_BRIDGE.md's
    // table; UNVERIFIED in game).
    bind_fn(vm, "WillowGame.MissionTracker.GetMissionStatus", |c| {
        let (Some(me), Ok(Value::Object(Some(m)))) = (c.this, c.arg(0).cloned()) else { return Ok(Value::Byte(0)) };
        let class = c.vm.space.heap.get(me)?.class;
        let Some(p) = c.vm.space.prop(class, "MissionList") else { return Ok(Value::Byte(0)) };
        let Value::Array(list) = c.vm.space.read(me, PropAddr::scalar(p))?.clone() else { return Ok(Value::Byte(0)) };
        for r in list.iter() {
            let Value::Struct(sv) = r else { continue };
            let Some(layout) = c.vm.space.classes.struct_layout(sv.ty) else { continue };
            let slot = |n: &str| layout.fields().find(|(_, d)| c.vm.space.names.text(d.name).eq_ignore_ascii_case(n)).map(|(i, _)| i as usize);
            if slot("MissionDef").and_then(|i| sv.fields.get(i)) == Some(&Value::Object(Some(m))) {
                return Ok(match slot("Status").and_then(|i| sv.fields.get(i)) {
                    Some(Value::Byte(b)) => Value::Byte(*b),
                    _ => Value::Byte(0),
                });
            }
        }
        Ok(Value::Byte(0))
    })?;
    // UIInteraction.GetPlayerIndex(ControllerId): not read; the index among the local players of the one whose
    // LocalPlayer has that `ControllerId`, else -1 (stock UE3's meaning of the name; UNVERIFIED).
    bind_fn(vm, "Engine.UIInteraction.GetPlayerIndex", |c| {
        let id = match c.arg(0)? {
            Value::Int(n) => *n,
            _ => -1,
        };
        let players: Vec<ObjRef> = c
            .vm
            .service::<ow_world::actors::Actors>()
            .and_then(|a| a.try_borrow().ok().map(|a| a.local_players().to_vec()))
            .unwrap_or_default();
        for (i, pc) in players.iter().enumerate() {
            let Some(lp) = object_field(c.vm, *pc, "Player")? else { continue };
            let class = c.vm.space.heap.get(lp)?.class;
            if let Some(p) = c.vm.space.prop(class, "ControllerId")
                && matches!(c.vm.space.read(lp, PropAddr::scalar(p))?, Value::Int(x) if *x == id)
            {
                return Ok(Value::Int(i32::try_from(i).unwrap_or(-1)));
            }
        }
        Ok(Value::Int(-1))
    })?;
    super::kismet::register(vm)?;
    super::cinematic::register(vm)?; // BL2_MMO fork: the HUD fade and cinematic stand-ins (decision 2026-12-12-14)
    for &(getter, field) in GEARBOX_GLOBALS_GETTERS {
        bind_fn(vm, &format!("GearboxFramework.GearboxGlobals.{getter}"), move |c| {
            let err = |m: String| VmError::Script { function: format!("GearboxGlobals.{getter}"), message: m };
            let me = c.this.ok_or_else(|| err("called without an object".into()))?;
            let class = c.vm.space.heap.get(me)?.class;
            let p = c.vm.space.prop(class, field).ok_or_else(|| err(format!("the globals declare no {field}")))?;
            Ok(c.vm.space.read(me, PropAddr::scalar(p))?.clone())
        })?;
    }
    bind_fn(vm, "Engine.OnlineSubsystem.UniqueNetIdToString", |c| {
        fn zero(v: &Value) -> bool {
            match v {
                Value::Struct(s) => s.fields.iter().all(zero),
                Value::Int(0) | Value::Byte(0) | Value::Bool(false) => true,
                Value::Float(f) => *f == 0.0,
                _ => false,
            }
        }
        if zero(c.arg(0)?) {
            return Ok(Value::Str("0x0000000000000000".to_string().into()));
        }
        Err(ow_core::NotYet::not_read("OnlineSubsystem.UniqueNetIdToString of a non-empty id", "docs/fork/FORK_NOTES.md").into())
    })?;
    bind_fn(vm, "Engine.PlayerController.IsSplitscreenPlayer", |c| {
        let n = c
            .vm
            .service::<ow_world::actors::Actors>()
            .and_then(|a| a.try_borrow().ok().map(|a| a.local_players().len()))
            .unwrap_or(0);
        if n <= 1 {
            if c.arg_count() > 0 {
                c.set_out(0, Value::Int(0))?;
            }
            return Ok(Value::Bool(false));
        }
        Err(ow_core::NotYet::not_read("PlayerController.IsSplitscreenPlayer with split-screen players", "docs/fork/FORK_NOTES.md").into())
    })?;
    bind_fn(vm, "Engine.PlayerController.IsPrimaryPlayer", |c| {
        let n = c
            .vm
            .service::<ow_world::actors::Actors>()
            .and_then(|a| a.try_borrow().ok().map(|a| a.local_players().len()))
            .unwrap_or(0);
        if n <= 1 {
            return Ok(Value::Bool(true));
        }
        Err(ow_core::NotYet::not_read("PlayerController.IsPrimaryPlayer with split-screen players", "docs/fork/FORK_NOTES.md").into())
    })?;
    bind_fn(vm, "Engine.GameInfo.GetNextPlayerID", next_player_id)?;
    bind_fn(vm, "Engine.WorldInfo.IsInSeamlessTravel", |_| Ok(Value::Bool(false)))?;
    bind_fn(vm, "Engine.WorldInfo.IsConsoleBuild", |_| Ok(Value::Bool(false)))?;
    if vm.service::<GameSequence>().is_none() {
        vm.add_service(GameSequence::default())?;
    }
    bind_fn(vm, "Engine.WorldInfo.GetGameSequence", |c| {
        let found = c.vm.service::<GameSequence>().and_then(|g| g.try_borrow().ok().map(|g| g.0.clone()));
        match found {
            Some(Ok(o)) => Ok(Value::Object(Some(o))),
            Some(Err(why)) => {
                Err(ow_core::NotYet::not_read(format!("WorldInfo.GetGameSequence: {why}"), "docs/fork/FORK_NOTES.md").into())
            }
            None => Err(ow_core::NotYet::not_read("WorldInfo.GetGameSequence: no lookup", "docs/fork/FORK_NOTES.md").into()),
        }
    })?;
    // BL2_MMO fork (decision 2026-12-12-13): the game's Bink movies, played by the window (`crate::bink`).
    bind_fn(vm, "WillowGame.WillowPlayerController.ClientPlayBinkMovie", |c| {
        let name = movie_name(c, 0);
        let queued = crate::bink::request(&name);
        eprintln!("movies: ClientPlayBinkMovie({name}): {}", if queued { "queued for the window" } else { "skipped" });
        Ok(Value::None)
    })?;
    bind_fn(vm, "WillowGame.WillowPlayerController.IsBinkMoviePlaying", |c| {
        let name = movie_name(c, 0);
        Ok(Value::Bool(crate::bink::is_playing(&name)))
    })?;
    bind_fn(vm, "WillowGame.WillowPlayerController.IsAnyBinkMoviePlaying", |_| Ok(Value::Bool(crate::bink::any_playing())))?;
    bind_fn(vm, "WillowGame.WillowPlayerController.StopAnyBinkMovie", |_| {
        crate::bink::request_stop();
        Ok(Value::None)
    })?;
    bind_fn(vm, "Engine.PlayerController.HasClientLoadedCurrentWorld", |c| {
        standalone_only(c, "PlayerController.HasClientLoadedCurrentWorld", Value::Bool(true))
    })?;
    bind_fn(vm, "Engine.PlayerController.GetPlayerNetworkAddress", |c| {
        standalone_only(c, "PlayerController.GetPlayerNetworkAddress", Value::Str(String::new().into()))
    })?;
    bind_fn(vm, "GearboxFramework.GearboxGlobals.GetPlatform", get_platform)?;
    bind_fn(vm, "Engine.Controller.InitNavigationHandle", init_navigation_handle)?;
    bind_fn(vm, "Engine.PlayerController.SetViewTarget", set_view_target)?;
    bind_fn(vm, "WillowGame.WillowPlayerController.GetPlayerViewPoint", |c| {
        let me = c.this.ok_or_else(|| VmError::Script { function: "GetPlayerViewPoint".into(), message: "no controller".into() })?;
        if object_field(c.vm, me, "PlayerCamera")?.is_some() {
            return Err(ow_core::NotYet::not_read("GetPlayerViewPoint with a PlayerCamera", "docs/fork/FORK_NOTES.md").into());
        }
        let target = object_field(c.vm, me, "ViewTarget")?.unwrap_or(me);
        let read = |vm: &Vm, o: ObjRef, n: &str| -> Result<Value, VmError> {
            let class = vm.space.heap.get(o)?.class;
            let p = vm.space.prop(class, n).ok_or_else(|| VmError::Script { function: "GetPlayerViewPoint".into(), message: format!("no {n}") })?;
            Ok(vm.space.read(o, PropAddr::scalar(p))?.clone())
        };
        let location = read(c.vm, target, "Location")?;
        let rotation = read(c.vm, me, "Rotation")?;
        c.set_out(0, location)?;
        c.set_out(1, rotation)?;
        Ok(Value::None)
    })?;
    bind_fn(vm, "Engine.PlayerController.GetViewTarget", |c| {
        let me = c.this.ok_or_else(|| VmError::Script { function: "PlayerController.GetViewTarget".into(), message: "no controller".into() })?;
        if object_field(c.vm, me, "PlayerCamera")?.is_some() {
            return Err(ow_core::NotYet::not_read(
                "PlayerController.GetViewTarget with a PlayerCamera (the camera's view target)",
                "docs/fork/FORK_NOTES.md",
            )
            .into());
        }
        Ok(Value::Object(Some(object_field(c.vm, me, "ViewTarget")?.unwrap_or(me))))
    })?;
    bind_fn(vm, "WillowGame.WillowPlayerController.SetViewTarget", set_view_target)
}

/// BL2_MMO fork (decision 2026-12-12-13): argument `i` of a movie native as a movie name (a string or a name).
fn movie_name(c: &NativeCall<'_>, i: usize) -> String {
    match c.arg(i) {
        Ok(Value::Str(s)) => s.to_string(),
        Ok(Value::Name(n)) => c.vm.space.names.text(*n).to_string(),
        _ => String::new(),
    }
}

/// BL2_MMO fork (decision 2026-12-15-06): `FixupSavedWeapons`' rule for one `WeaponSaveGameData`, written from the
/// executable's code (own words). The native compares the object names of the record's `WeaponTypeDefinition` and
/// `BalanceDefinition`:
/// - balance `SR_Maliwan_4_Aquamarine` on type `WT_SMG_Maliwan`: the balance becomes
///   `GD_Aster_Weapons.SMGs.SMG_Maliwan_4_Aquamarine` and the material
///   `GD_Aster_Weapons.ManufacturerMaterials.Mat_Malwan_4_Aquamarine_SMG` (both only if both load);
/// - balance `RL_<Maker>_4_VeryRare` for Bandit, Maliwan, Tediore, Torgue and Vladof: the material becomes
///   `GD_Weap_Launchers.ManufacturerMaterials.Mat_<Maker>_4` (`Mat_BanditMade_4` for Bandit), if it loads.
/// Returns whether the record changed.
fn fixup_saved_weapon(vm: &mut Vm, item: &mut Value) -> bool {
    use crate::inventory::world_items::{field, set_field};
    let Some(mut data) = field(vm, item, "WeaponDefinitionData") else { return false };
    let name_of = |vm: &Vm, v: Option<Value>| -> Option<String> {
        let Some(Value::Object(Some(o))) = v else { return None };
        let path = crate::population::world::path_of(vm, o);
        Some(path.rsplit('.').next().unwrap_or(&path).to_string())
    };
    let Some(balance) = name_of(vm, field(vm, &data, "BalanceDefinition")) else { return false };
    let kind = name_of(vm, field(vm, &data, "WeaponTypeDefinition"));
    let find = |vm: &mut Vm, path: &str| -> Option<ObjRef> {
        let parsed = ow_core::ObjectPath::parse(path).ok()?;
        let found = vm.defs.find(&mut vm.space, &parsed);
        vm.log.extend(vm.defs.take_log());
        let o = found.ok().flatten()?;
        let _ = vm.defs.ensure_loaded(&mut vm.space, o);
        vm.log.extend(vm.defs.take_log());
        Some(o)
    };
    let mut writes: Vec<(&str, ObjRef)> = Vec::new();
    if balance.eq_ignore_ascii_case("SR_Maliwan_4_Aquamarine") && kind.as_deref().is_some_and(|k| k.eq_ignore_ascii_case("WT_SMG_Maliwan")) {
        let new_balance = find(vm, "GD_Aster_Weapons.SMGs.SMG_Maliwan_4_Aquamarine");
        let material = find(vm, "GD_Aster_Weapons.ManufacturerMaterials.Mat_Malwan_4_Aquamarine_SMG");
        let (Some(b), Some(m)) = (new_balance, material) else { return false };
        writes.push(("BalanceDefinition", b));
        writes.push(("MaterialPartDefinition", m));
    } else {
        let material = match balance.to_ascii_lowercase().as_str() {
            "rl_bandit_4_veryrare" => "GD_Weap_Launchers.ManufacturerMaterials.Mat_BanditMade_4",
            "rl_maliwan_4_veryrare" => "GD_Weap_Launchers.ManufacturerMaterials.Mat_Maliwan_4",
            "rl_tediore_4_veryrare" => "GD_Weap_Launchers.ManufacturerMaterials.Mat_Tediore_4",
            "rl_torgue_4_veryrare" => "GD_Weap_Launchers.ManufacturerMaterials.Mat_Torgue_4",
            "rl_vladof_4_veryrare" => "GD_Weap_Launchers.ManufacturerMaterials.Mat_Vladof_4",
            _ => return false,
        };
        let Some(m) = find(vm, material) else { return false };
        writes.push(("MaterialPartDefinition", m));
    }
    for (name, o) in writes {
        if set_field(vm, &mut data, name, Value::Object(Some(o))).is_err() {
            return false;
        }
    }
    set_field(vm, item, "WeaponDefinitionData", data).is_ok()
}

/// BL2_MMO fork (decision 2026-12-15-08): `MissionTracker`'s mission log natives, read in the executable (own words;
/// every rule UNVERIFIED in game):
/// - `IsMissionBlocked(M)`: true when the tracker's `GlobalMissionBlocker` is set and is not M, or when an entry of its
///   `BlockedMissions` has `BlockedMission` M; else false.
/// - `GetActiveMission()`: the tracker's `ActiveMission`.
/// - `ToggleMissionFiltered(M)`: flips the record's `bFiltered`. The native then also replicates the change and tells
///   the filter-changed listeners; neither is ported (counted).
/// - `GetObjectiveCount(O)`: the objective's progress in its mission's record (`objective_count_in`: translated for an
///   objective that remembers items); 0 without a record.
/// - `GetMissionDescription(M, out Summary, out Description, bShowTurnInDescription)`: see `mission_description`.
fn mission_log_natives(vm: &mut Vm) -> Result<(), VmError> {
    use ow_combat::hit::bind_fn;
    bind_fn(vm, "WillowGame.MissionTracker.IsMissionBlocked", |c| {
        let (Some(me), Value::Object(Some(mission))) = (c.this, c.arg(0)?.clone()) else { return Ok(Value::Bool(false)) };
        if let Some(blocker) = obj_value(prop_value(c.vm, me, "GlobalMissionBlocker"))
            && blocker != mission
        {
            return Ok(Value::Bool(true));
        }
        let blocked = match prop_value(c.vm, me, "BlockedMissions") {
            Some(Value::Array(list)) => {
                list.iter().any(|e| obj_value(struct_field(c.vm, e, "BlockedMission")) == Some(mission))
            }
            _ => false,
        };
        Ok(Value::Bool(blocked))
    })?;
    bind_fn(vm, "WillowGame.MissionTracker.GetActiveMission", |c| {
        let Some(me) = c.this else { return Ok(Value::Object(None)) };
        Ok(prop_value(c.vm, me, "ActiveMission").unwrap_or(Value::Object(None)))
    })?;
    bind_fn(vm, "WillowGame.MissionTracker.ToggleMissionFiltered", |c| {
        let (Some(me), Value::Object(Some(mission))) = (c.this, c.arg(0)?.clone()) else { return Ok(Value::None) };
        let Some(Value::Array(list)) = prop_value(c.vm, me, "MissionList") else { return Ok(Value::None) };
        let mut items: Vec<Value> = list.iter().cloned().collect();
        let Some(r) = items.iter_mut().find(|r| obj_value(struct_field(c.vm, r, "MissionDef")) == Some(mission)) else {
            return Ok(Value::None);
        };
        let now = !matches!(struct_field(c.vm, r, "bFiltered"), Some(Value::Bool(true)));
        crate::inventory::world_items::set_field(c.vm, r, "bFiltered", Value::Bool(now))
            .map_err(|m| VmError::Script { function: "ToggleMissionFiltered".into(), message: m })?;
        set_prop(c.vm, me, "MissionList", Value::array(items))?;
        c.vm.log.push("ToggleMissionFiltered: the replication and the filter-changed listeners are not ported".into());
        Ok(Value::None)
    })?;
    bind_fn(vm, "WillowGame.MissionTracker.GetObjectiveCount", |c| {
        let (Some(me), Value::Object(Some(objective))) = (c.this, c.arg(0)?.clone()) else { return Ok(Value::Int(0)) };
        let Some(mission) = owning_mission(c.vm, objective) else { return Ok(Value::Int(0)) };
        let Some(record) = record_of(c.vm, me, mission) else { return Ok(Value::Int(0)) };
        Ok(Value::Int(objective_count_in(c.vm, mission, &record, objective)?.unwrap_or(0)))
    })?;
    // BL2_MMO fork (decision 2026-12-17-02): MissionTracker.GetCurrentObjectives(Mission, out Objectives, out
    // SubObjectives), read in the executable. With the mission's record, its `ActiveObjectiveSet` and a status other
    // than Complete: the set's `ObjectiveDefinitions` are appended to `Objectives`; then, when the set is a
    // `MissionObjectiveSetCollectionDefinition`, the `ObjectiveDefinitions` of each of the record's `SubObjectiveSets`,
    // and when it is a `MissionObjectiveSetBranchingDefinition`, its `BranchedObjectiveDefinitions`, are added to
    // `SubObjectives` without repeats. UNVERIFIED in the running game.
    bind_fn(vm, "WillowGame.MissionTracker.GetCurrentObjectives", |c| {
        let (Some(me), Value::Object(Some(mission))) = (c.this, c.arg(0)?.clone()) else { return Ok(Value::None) };
        let mut objectives = match c.arg(1)? {
            Value::Array(a) => a.as_ref().clone(),
            _ => Vec::new(),
        };
        let mut subs = match c.arg(2)? {
            Value::Array(a) => a.as_ref().clone(),
            _ => Vec::new(),
        };
        let record = record_of(c.vm, me, mission);
        let set = record.as_ref().and_then(|r| obj_value(struct_field(c.vm, r, "ActiveObjectiveSet")));
        if let (Some(record), Some(set)) = (record, set)
            && record_status(c.vm, me, mission) != 4
        {
            let _ = c.vm.defs.ensure_loaded(&mut c.vm.space, set);
            if let Some(Value::Array(defs)) = prop_value(c.vm, set, "ObjectiveDefinitions") {
                objectives.extend(defs.iter().cloned());
            }
            let class_of = |vm: &mut Vm, o: ObjRef, path: &str| {
                vm.find_class(path).ok().is_some_and(|k| vm.space.heap.get(o).is_ok_and(|x| vm.space.classes.is_child_of(x.class, k)))
            };
            let mut add = |v: &Value| {
                if !subs.contains(v) {
                    subs.push(v.clone());
                }
            };
            if class_of(c.vm, set, "WillowGame.MissionObjectiveSetCollectionDefinition") {
                if let Some(Value::Array(sets)) = struct_field(c.vm, &record, "SubObjectiveSets") {
                    for s in sets.iter() {
                        let Value::Object(Some(s)) = s else { continue };
                        let _ = c.vm.defs.ensure_loaded(&mut c.vm.space, *s);
                        if let Some(Value::Array(defs)) = prop_value(c.vm, *s, "ObjectiveDefinitions") {
                            defs.iter().for_each(&mut add);
                        }
                    }
                }
            } else if class_of(c.vm, set, "WillowGame.MissionObjectiveSetBranchingDefinition")
                && let Some(Value::Array(defs)) = prop_value(c.vm, set, "BranchedObjectiveDefinitions")
            {
                defs.iter().for_each(&mut add);
            }
        }
        c.set_out(1, Value::array(objectives))?;
        c.set_out(2, Value::array(subs))?;
        Ok(Value::None)
    })?;
    bind_fn(vm, "WillowGame.MissionTracker.GetMissionDescription", |c| {
        let (Some(me), Value::Object(Some(mission))) = (c.this, c.arg(0)?.clone()) else { return Ok(Value::None) };
        let turn_in = matches!(c.arg(3)?, Value::Bool(true));
        if let Some((summary, description)) = mission_description(c.vm, me, mission, turn_in)? {
            c.set_out(1, Value::string(&summary))?;
            c.set_out(2, Value::string(&description))?;
        }
        Ok(Value::None)
    })?;
    Ok(())
}

/// BL2_MMO fork (decision 2026-12-15-08): `GetMissionDescription`'s texts for tracker `me`'s record of `mission`, read
/// in the executable (own words). None without a record (the outs are left as they are). Summary starts as the
/// mission's `MissionSummary` and Description as its `MissionDescription`; then by the record's status:
/// - RequiredObjectivesComplete or ReadyToTurnIn with `turn_in`: Description := `TurnInDescription`, then every set of
///   the chain (from `InitialObjectiveSet` by `NextSet`) applies its `MissionSummaryOverride` (when not empty);
/// - Active (and those two statuses without `turn_in`): when the record has an active set, the chain up to and
///   including that set applies its `MissionSummaryOverride` and `MissionDescriptionOverride` (each when not empty);
/// - Complete: every set of the chain applies both overrides, but the walk stops at the first set with
///   `bCanCompleteMission` whose objectives are not all complete.
///
/// Which out each assignment goes to is read from the field names (the decompiled text lost the destination
/// register for the overrides): UNVERIFIED.
fn mission_description(vm: &mut Vm, me: ObjRef, mission: ObjRef, turn_in: bool) -> Result<Option<(String, String)>, VmError> {
    let _ = vm.defs.ensure_loaded(&mut vm.space, mission);
    let Some(record) = record_of(vm, me, mission) else { return Ok(None) };
    let text = |vm: &Vm, o: ObjRef, name: &str| match prop_value(vm, o, name) {
        Some(Value::Str(s)) => s.to_string(),
        _ => String::new(),
    };
    let mut summary = text(vm, mission, "MissionSummary");
    let mut description = text(vm, mission, "MissionDescription");
    let status = byte_of(struct_field(vm, &record, "Status"));
    let active_set = obj_value(struct_field(vm, &record, "ActiveObjectiveSet"));
    let mut chain = Vec::new();
    let mut set = obj_value(prop_value(vm, mission, "InitialObjectiveSet"));
    while let Some(s) = set {
        if chain.contains(&s) || chain.len() > 64 {
            break;
        }
        let _ = vm.defs.ensure_loaded(&mut vm.space, s);
        chain.push(s);
        set = obj_value(prop_value(vm, s, "NextSet"));
    }
    let apply = |vm: &Vm, s: ObjRef, summary: &mut String, description: &mut String, both: bool| {
        let so = text(vm, s, "MissionSummaryOverride");
        if !so.is_empty() {
            *summary = so;
        }
        if both {
            let d = text(vm, s, "MissionDescriptionOverride");
            if !d.is_empty() {
                *description = d;
            }
        }
    };
    match status {
        2 | 3 if turn_in => {
            description = text(vm, mission, "TurnInDescription");
            for s in &chain {
                apply(vm, *s, &mut summary, &mut description, false);
            }
        }
        1..=3 => {
            if let Some(active) = active_set {
                for s in &chain {
                    apply(vm, *s, &mut summary, &mut description, true);
                    if *s == active {
                        break;
                    }
                }
            }
        }
        4 => {
            for s in chain.clone() {
                if matches!(prop_value(vm, s, "bCanCompleteMission"), Some(Value::Bool(true))) {
                    let objectives = match prop_value(vm, s, "ObjectiveDefinitions") {
                        Some(Value::Array(a)) => a.iter().filter_map(|v| obj_value(Some(v.clone()))).collect::<Vec<_>>(),
                        _ => Vec::new(),
                    };
                    for o in objectives {
                        let done = objective_count_in(vm, mission, &record, o)?.unwrap_or(0) >= objective_target(vm, o);
                        if !done {
                            return Ok(Some((summary, description)));
                        }
                    }
                }
                apply(vm, s, &mut summary, &mut description, true);
            }
        }
        _ => {}
    }
    Ok(Some((summary, description)))
}

/// `GetLocalActiveMissionNumber(index)` (decision 2026-12-15-09; NATIVE_SAVE_LOAD.md and NATIVE_CONTROLLER_HELPERS.md,
/// both UNVERIFIED in the running game):
/// 1. a negative index is the current playthrough; one out of range of `MissionPlaythroughs` answers 0;
/// 2. the playthrough's tracked `ActiveMission`, when its record's status is neither NotStarted (0) nor Complete (4)
///    and every mission in its `Dependencies`, recursively, is Complete: its `MissionNumber`. The objective dependency
///    the records also name is not checked here (UNVERIFIED: the tracked mission is one the player could pick);
/// 3. else the lowest `MissionNumber` of a plot-critical, non-DLC record in progress (1, 2, 3), then the lowest of any
///    other record in progress or Failed (1, 2, 3, 5) that is not filtered (`bFiltered`, when the record has one);
/// 4. else `GetActivePlotCriticalMissionNumber` for the same playthrough.
fn local_active_mission(vm: &mut Vm, me: ObjRef, index: i32) -> Result<i32, VmError> {
    let index = if index < 0 { ow_world::world::mission_numbers::current_playthrough(vm, me).unwrap_or(0) } else { index };
    let Some(Value::Array(all)) = prop_value(vm, me, "MissionPlaythroughs") else { return Ok(0) };
    let Some(pt) = usize::try_from(index).ok().and_then(|i| all.get(i)).cloned() else { return Ok(0) };
    let list: Vec<Value> = match struct_field(vm, &pt, "MissionList") {
        Some(Value::Array(l)) => l.iter().cloned().collect(),
        _ => Vec::new(),
    };
    let status_of = |vm: &Vm, def: ObjRef| -> Option<u8> {
        list.iter().find(|r| obj_value(struct_field(vm, r, "MissionDef")) == Some(def)).and_then(|r| match struct_field(vm, r, "Status") {
            Some(Value::Byte(b)) => Some(b),
            _ => None,
        })
    };
    let number = |vm: &mut Vm, def: ObjRef| -> Option<i32> {
        let _ = vm.defs.ensure_loaded(&mut vm.space, def);
        match prop_value(vm, def, "MissionNumber") {
            Some(Value::Int(n)) => Some(n),
            _ => None,
        }
    };
    if let Some(active) = obj_value(struct_field(vm, &pt, "ActiveMission"))
        && let Some(status) = status_of(vm, active)
        && status != 0
        && status != 4
    {
        let mut pending = vec![active];
        let mut seen = std::collections::HashSet::new();
        let mut met = true;
        while let Some(def) = pending.pop() {
            if !seen.insert(def) {
                continue;
            }
            let _ = vm.defs.ensure_loaded(&mut vm.space, def);
            if let Some(Value::Array(deps)) = prop_value(vm, def, "Dependencies") {
                for d in deps.iter() {
                    let Value::Object(Some(d)) = d else { continue };
                    if status_of(vm, *d) != Some(4) {
                        met = false;
                    }
                    pending.push(*d);
                }
            }
        }
        if met && let Some(n) = number(vm, active) {
            return Ok(n);
        }
    }
    let (mut plot, mut side): (Option<i32>, Option<i32>) = (None, None);
    for r in &list {
        let Some(def) = obj_value(struct_field(vm, r, "MissionDef")) else { continue };
        let status = match struct_field(vm, r, "Status") {
            Some(Value::Byte(b)) => b,
            _ => continue,
        };
        let Some(n) = number(vm, def) else { continue };
        let is_plot = matches!(prop_value(vm, def, "bPlotCritical"), Some(Value::Bool(true)))
            && obj_value(prop_value(vm, def, "DlcExpansion")).is_none();
        if is_plot {
            if matches!(status, 1..=3) && plot.is_none_or(|p| n < p) {
                plot = Some(n);
            }
        } else if matches!(status, 1 | 2 | 3 | 5)
            && !matches!(struct_field(vm, r, "bFiltered"), Some(Value::Bool(true)))
            && side.is_none_or(|p| n < p)
        {
            side = Some(n);
        }
    }
    if let Some(n) = plot.or(side) {
        return Ok(n);
    }
    ow_world::world::mission_numbers::plot_critical_mission_number(vm, me, index)
}

/// The storage-selection flags per local player (decision 2026-12-15-09).
#[derive(Default)]
struct StorageWait {
    waiting: [bool; 4],
    failure: [bool; 4],
}

/// `controller`'s place among the local players (0 to 3; 0 when it is not one).
fn local_slot(vm: &Vm, controller: Option<ObjRef>) -> usize {
    let Some(pc) = controller else { return 0 };
    vm.service::<ow_world::actors::Actors>()
        .and_then(|a| a.try_borrow().ok().and_then(|a| a.local_players().iter().position(|p| *p == pc)))
        .unwrap_or(0)
        .min(3)
}
