//! Owner: BL2_MMO fork. Natives whose whole effect, by every record we have, is on a part of the engine this host
//! does not keep: a renderer cache, editor sprites, shadow grouping. In `ParityMode::Off` each is bound to do nothing
//! and return nothing, and **every call is counted by name** ([`HostNoops`], reported as `play world host no-op ...`
//! lines), so the gap stays visible in every run instead of stopping the world. AI-assisted (Claude Code, BL2_MMO
//! fork).
//!
//! This is the fork's policy (docs/fork/FORK_NOTES.md): a gap is reported, never silently stood in for. Only a native
//! whose parameters are all inputs and whose return is void goes here (checked at bind time, [`register`]), so no
//! value is invented for a caller to read. Each entry says why the host has nothing to do. **UNVERIFIED**: none of
//! these was read in the executable; if one turns out to write script-visible state that matters, it leaves this list
//! for a real port. One entry is known to write fields (`WillowHUD.LoadBuildInfo`): its reason names them and their
//! only reader.

use std::cell::RefCell;
use std::rc::Rc;

use ow_core::DetMap;
use ow_object::value::Value;
use ow_vm::api::Vm;
use ow_vm::error::VmError;

/// The Leviathan telemetry service's event natives: each a no-op, counted, as upstream's telemetry ruling R3 answers its
/// own telemetry events with nothing (the host has no telemetry service). The binder skips a name the packages lack.
pub const LEVIATHAN: &[&str] = &[
    "RecordBlackMarketUpgradePurchasedEventForPlayer",
    "RecordCharacterCreatedEventForPlayer",
    "RecordCharacterDeletedEventForPlayer",
    "RecordCharacterDownEventForPlayer",
    "RecordCharacterKilledEventForPlayer",
    "RecordCharacterLoadedEventForPlayer",
    "RecordCharacterRevivedEventForPlayer",
    "RecordCustomizeCharacterEventForPlayer",
    "RecordDeclinedDuelEventForPlayer",
    "RecordDestroyVehicleEventForPlayer",
    "RecordDiagnosticEventForPlayer",
    "RecordDiscoverLocationEventForPlayer",
    "RecordDuelEndedEventForPlayer",
    "RecordItemFromInventoryEventForPlayer",
    "RecordItemMovedInInventoryEventForPlayer",
    "RecordItemSpawnedEventForAllPlayers",
    "RecordItemSpawnedEventForPlayer",
    "RecordItemToInventoryEventForPlayer",
    "RecordLocationPulseEventForPlayer",
    "RecordMinorActionEventForPlayer",
    "RecordMissionFastForwardEventForPlayer",
    "RecordMissionObjectiveChangedEventForPlayer",
    "RecordMissionObjectiveSetActivatedEventForPlayer",
    "RecordMissionStatusChangedEventForPlayer",
    "RecordPartnerJoinedGameEventForAllPlayers",
    "RecordPartnerJoinedGameEventForPlayer",
    "RecordPartnerLeftGameEventForAllPlayers",
    "RecordPartnerLeftGameEventForPlayer",
    "RecordPlayerCharacterGainedLevelEventForPlayer",
    "RecordPointsEarnedEventForPlayer",
    "RecordPointsResetEventForPlayer",
    "RecordPointsSpentEventForPlayer",
    "RecordSpawnVehicleEventForPlayer",
    "RecordTeleportedToVehicleEventForPlayer",
    "RecordWieldedWeaponChangedEventForPlayer",
    "NewPlaySession",
    "EndPlaySession",
];

/// When an entry is a no-op.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Guard {
    /// Every call.
    Always,
    /// Only when argument 0 (an object) is None; otherwise `NotYet { NotRead }` naming the native.
    FirstArgNone,
    /// Only in a standalone world (`WorldInfo.NetMode` 0); otherwise `NotYet { NotRead }` naming the native.
    Standalone,
}

/// The natives, when each is a no-op, and why the host has nothing to do for them.
pub const NOOPS: &[(&str, Guard, &str)] = &[
    (
        "WillowGame.WillowPlayerController.DirtyViewPoint",
        Guard::Always,
        "marks the controller's cached view point stale (by name); the host computes the view every frame and keeps no cache",
    ),
    (
        "Engine.Actor.SetShadowParentOnAllAttachedComponents",
        Guard::Always,
        "groups attached components' shadows under one parent (by name); the host renders no dynamic shadows",
    ),
    (
        "Engine.Trigger.TriggerDetachSprites",
        Guard::Always,
        "detaches a trigger's editor sprite components (by name); the host draws no editor sprites",
    ),
    (
        "WillowGame.WillowBaseStats.TryAndSpawnReplicationChannel",
        Guard::FirstArgNone,
        "spawns a stats replication channel for a network connection (by name); a local player passes no connection",
    ),
    (
        "WillowGame.WillowPlayerController.WillowShowLoadingMovie",
        Guard::Always,
        "shows or hides the engine's loading movie (by name and its callers); the host has no loading movie",
    ),
    (
        "Engine.Actor.SetForcedInitialReplicatedProperty",
        Guard::Standalone,
        "makes the server send a property's value on the actor's first replication even when it equals the default \
         (by name and its callers, which pass the property object and True); a standalone world replicates nothing",
    ),
    (
        "Engine.Pylon.OnPylonStatusChange",
        Guard::Always,
        "tells the engine's navigation network that the pylon was enabled or disabled (by name); the host's path query \
         (crates/ow-host/src/nav.rs, a stand-in) reads the navigation mesh from the package data and keeps no pylon \
         network",
    ),
    (
        "Engine.GBXNavMesh.FixupOldVersions",
        Guard::Always,
        "upgrades navigation mesh data saved by older builds (by name); the host reads the shipped data in its own \
         format (docs/verification/NAVMESH_FORMAT.md) and keeps no engine-side copy to upgrade",
    ),
    (
        "Engine.DecalManager.SetNumberOfDecals",
        Guard::Always,
        "sizes the decal manager's pool of decals (by name; called when the manager is spawned); the host draws no \
         decals",
    ),
    (
        "Engine.SkeletalMeshComponent.SetClothFrozen",
        Guard::Always,
        "freezes or unfreezes the component's cloth simulation (by name); the host simulates no cloth",
    ),
    (
        "WillowGame.WillowPopulationPoint.InitializeRBPhys",
        Guard::Always,
        "makes the rigid bodies of the spawner's built body (by name; the pickup ruling R3 of \
         NATIVE_L5_LOOT_TOSS_AND_PICKUP_SPAWN.md answers the pickups' set-up the same way); the host keeps no \
         rigid-body physics layer, so no body is made",
    ),
    (
        "WillowGame.Perch.InitializeRBPhys",
        Guard::Always,
        "makes the rigid bodies of the perch's built body (by name); the host keeps no rigid-body physics layer",
    ),
    (
        "WillowGame.WillowInteractiveObject.ApplyMaxDrawDistanceOverride",
        Guard::Always,
        "applies the definition's maximum draw distance to the object's mesh components (by name); the host's renderer \
         keeps no per-component cull distance (BL2_MMO fork)",
    ),
    (
        "WillowGame.WillowInteractiveObject.InitializeRelevanceDistance",
        Guard::Standalone,
        "sets how far away the object stays network-relevant from its definition's distance setting (by name and its \
         caller); a standalone world replicates nothing (BL2_MMO fork)",
    ),
    (
        "WillowGame.TravelStation.UpdateCollideAsEncroacher",
        Guard::Always,
        "updates whether the station moves through the engine's collision as an encroacher (by name); the host's \
         collision is built from the placements at load and keeps no encroacher list (BL2_MMO fork)",
    ),
    (
        "WillowGame.WillowInteractiveObject.UpdateCollideAsEncroacher",
        Guard::Always,
        "updates whether the object moves through the engine's collision as an encroacher (by name); the host's \
         collision is built from the placements at load and keeps no encroacher list (BL2_MMO fork)",
    ),
    (
        "Engine.ApexDestructibleActor.CacheFractureEffects",
        Guard::Always,
        "caches the fracture particle and sound effects of a destructible's chunks (by name); the host simulates no \
         APEX destruction and plays no fracture effects (BL2_MMO fork)",
    ),
    (
        "WillowGame.WillowInteractiveObject.InitializeRBPhys",
        Guard::Always,
        "makes the rigid bodies of the object's built body (by name; its pair TerminateRBPhys and the perch's and \
         population point's InitializeRBPhys are no-ops here for the same reason); the host keeps no rigid-body physics \
         layer (BL2_MMO fork)",
    ),
    (
        "WillowGame.WillowInteractiveObject.TerminateRBPhys",
        Guard::Always,
        "removes the object's rigid bodies (by name); the host keeps no rigid-body physics layer, so there are none",
    ),
    (
        "WillowGame.WillowItem.CacheItemCard",
        Guard::Always,
        "builds the item's card data for the pickup and inventory item cards (by name and its callers); the host does \
         not drive item cards yet (HUD_PARITY.md: the pickup item card is missing)",
    ),
    (
        "WillowGame.WillowLeviathanService.PublishEvents",
        Guard::Always,
        "sends the queued telemetry events to Gearbox's service (by name and its callers); the host sends no telemetry",
    ),
    (
        "WillowGame.WillowPlayerController.SetLoadingMovieSkipEnabled",
        Guard::Always,
        "allows or blocks skipping the loading movie (by name); the host has no loading movie",
    ),
    (
        "WillowGame.WillowPlayerController.ClientPlayBinkMovie",
        Guard::Always,
        "plays a full-screen Bink video (the intro cinematic and the like); the host has no Bink decoder, so the video \
         is skipped as if it had been played through",
    ),
    (
        "WillowGame.WillowPlayerController.UpdateLcdMissionStatus",
        Guard::Always,
        "updates a Logitech keyboard's LCD panel (by name); the host drives no keyboard display",
    ),
    (
        "WillowGame.WillowPlayerController.UpdateLcdExp",
        Guard::Always,
        "updates a Logitech keyboard's LCD panel (by name); the host drives no keyboard display",
    ),
    (
        "WillowGame.WillowPlayerController.UpdateLcdFriendsList",
        Guard::Always,
        "updates a Logitech keyboard's LCD panel (by name); the host drives no keyboard display",
    ),
    (
        "WillowGame.WillowPlayerController.ApplyGatewayDLCStations",
        Guard::Always,
        "adds the DLC campaigns' gateway stations to the fast-travel list (by name); not read, so no DLC gateway is \
         listed until it is",
    ),
    (
        "WillowGame.WillowHUD.LoadBuildInfo",
        Guard::Always,
        "fills BuildNumber, BuildTag and BuildChangelist, read only by WillowHUD.DrawBuildInfo (the developer overlay the \
         BuildInfo command toggles); they stay empty",
    ),
    (
        "Engine.SeqAct_Interp.AddPlayerToDirectorTracks",
        Guard::Always,
        "adds a player to a Matinee's director (camera-cut) groups (by name); the host's Matinee runtime plays no \
         director track (its report counts them as tracks not played)",
    ),
    (
        "GearboxFramework.GearboxPlayerController.TryAndSpawnLeviathanChannel",
        Guard::FirstArgNone,
        "spawns a network channel for a connection (by name, as the stats channel); a local player passes none",
    ),
    (
        "Engine.WorldSoundManager.StaticSetState",
        Guard::Always,
        "sets a Wwise sound state (by name); the host plays no Wwise audio yet",
    ),
    (
        "WillowGame.BlackMarketUpgradeManager.InitAllBlackMarketUpgrades",
        Guard::Always,
        "sets up the black market upgrades; the manager declares no script-visible field of its own, so its state is \
         native-only and only unported natives would read it (black market upgrades are not applied yet)",
    ),
    (
        "Engine.WorldInfo.NotifyMatchStarted",
        Guard::Always,
        "fires the level-startup Kismet events (stock UE3); the fork's Kismet runtime fires the level-load events itself \
         on its first tick, so firing them here would fire them twice",
    ),
    (
        "WillowGame.WillowPlayerPawnDataManager.ReferenceHasBeenApplied",
        Guard::Always,
        "the pawn data manager's reference bookkeeping for loaded pawn data (by name); the host never unloads it",
    ),
    (
        "Core.Object.ScriptTrace",
        Guard::Always,
        "writes the script call stack to the engine log (stock UE3); the host keeps no engine log",
    ),
    (
        "Engine.Pawn.ClearPathStep",
        Guard::Always,
        "clears the pawn's native path-step state (by name, not script-visible); the host keeps none for it",
    ),
    (
        "WillowGame.WillowPawn.RefreshPawnGearLikenessComponents",
        Guard::Always,
        "refreshes the pawn's gear-likeness components (its visible gear meshes, by name); the host draws the pawn from \
         its own data",
    ),
    (
        "Engine.PlayerController.ResetTimeMargin",
        Guard::Standalone,
        "resets the network movement time margin (the speed-hack check for a remote client); a standalone world has none",
    ),
    (
        "WillowGame.WillowPlayerController.ReloadDefaultSaveGame",
        Guard::Always,
        "the new-character branch of LoadCachedSaveGame (no cached save); the controller is fresh, at its defaults, and \
         the host has no save system yet (D9); applying the default save is not read",
    ),
    (
        "GearboxFramework.GearboxPlayerController.GenerateNewSessionGuid",
        Guard::Always,
        "makes a new play-session id (telemetry; its one script use is a bare call in StartNewPlaySession); the host has \
         no telemetry",
    ),
    (
        "Engine.SkeletalMeshComponent.Blink",
        Guard::Always,
        "plays an eye blink on the mesh over the two durations it is given (by name and by its one caller, the pawn's \
         repeating TryBlink timer; a render step); the host does not draw the game pawn's mesh yet",
    ),
    (
        "WillowGame.WillowPlayerPawn.MarkDLEsForUpdate",
        Guard::Always,
        "marks the pawn's dynamic light environments for an update (by name, a render step); the host lights the pawn \
         its own way",
    ),
    (
        "WillowGame.VehicleLifetimeManager.NotifySetCinematicMode",
        Guard::Always,
        "tells the vehicle lifetime manager about cinematic mode (by name); no vehicle exists in this world yet",
    ),
    (
        "WillowGame.WillowPlayerController.CreateSaveGameReplicationChannel",
        Guard::Standalone,
        "the co-op save transport (NATIVE_SAVE_LOAD.md: no channel in standalone or on the host; not read)",
    ),
];

/// Natives that return a value whose only use, in every script caller read, is a choice the host makes no use of:
/// each answers the value given and every call is counted, like the no-ops. The reason says why the value cannot
/// change what the host does.
pub const HOST_ANSWERS: &[(&str, Answer, Guard, &str)] = &[
    (
        "Engine.WorldInfo.AddNavMeshToList",
        Answer::Bool(true),
        Guard::Always,
        "adds a navigation mesh to the engine's list of loaded meshes (by name); the host's path query finds the meshes \
         in the package data and keeps no such list. Its one script caller (GBXNavMesh.PostBeginPlay) discards the \
         answer (read with research/script_disasm.py), so the value is never read",
    ),
    (
        "WillowGame.WillowGFxUIManager.GetPlayingMovie",
        Answer::NoObject,
        Guard::Always,
        "the UI manager's current screen movie; SpawnPlayerMovie makes none in this host (no Scaleform player), so none \
         is playing",
    ),
    (
        "GearboxFramework.GFxMovieDefinition.SpawnPlayerMovie",
        Answer::NoObject,
        Guard::Always,
        "spawns a Scaleform UI movie; the host has no Scaleform player (its own HUD draws instead), so no movie",
    ),
    (
        "WillowGame.WillowPlayerController.UseScaleformLoadingMovie",
        Answer::Bool(false),
        Guard::Always,
        "picks the loading movie's name for WillowHUD.InitHud's call that hides it (bShowMovie false); the host has \
         no loading movie",
    ),
    (
        "WillowGame.LockoutDefinition.ComputePackedSystemTime",
        Answer::Int(0),
        Guard::Always,
        "its one script use is ComputeLockoutTimeAdjust's argument (below); the packing is not read",
    ),
    (
        "WillowGame.WillowPlayerController.ComputeLockoutTimeAdjust",
        Answer::Int(0),
        Guard::Standalone,
        "the client-to-server clock adjust, stored in ClientLockoutTimeAdjust, which no script reads; in a standalone \
         world the two clocks are one",
    ),
];

/// A host answer's value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Bool(bool),
    Int(i32),
    NoObject,
}

impl Answer {
    fn value(self) -> Value {
        match self {
            Answer::Bool(b) => Value::Bool(b),
            Answer::Int(i) => Value::Int(i),
            Answer::NoObject => Value::Object(None),
        }
    }
}

fn guard_ok(c: &ow_vm::api::NativeCall<'_>, guard: Guard, name: &str) -> Result<(), VmError> {
    if guard == Guard::FirstArgNone && ow_combat::hit::arg_object(c, 0)?.is_some() {
        return Err(ow_core::NotYet::not_read(format!("{name} with an argument set"), "docs/fork/FORK_NOTES.md").into());
    }
    if guard == Guard::Standalone && !super::controller::standalone(c.vm) {
        return Err(ow_core::NotYet::not_read(format!("{name} outside a standalone world"), "docs/fork/FORK_NOTES.md").into());
    }
    Ok(())
}

/// The fork's state-code step (Off): upstream's state machine (`ow_vm::states::process_state`, lane W5-STATES, with
/// labels and latent actions), which upstream's world never wired. A refusal inside an actor's state code is counted
/// by its first line (`state code stopped ...`) and that actor's state code is not run again, so a partial run is not
/// repeated every tick; the world goes on (the fork's policy). UNVERIFIED in game, as the state machine is.
pub fn install_state_step(world: &mut ow_world::world::World) -> Result<(), String> {
    let counts: Rc<RefCell<HostNoops>> = match world.vm.service::<HostNoops>() {
        Some(c) => c,
        None => world.vm.add_service(HostNoops::default()).map_err(|e| e.to_string())?,
    };
    let stopped: Rc<RefCell<std::collections::BTreeSet<ow_object::ids::ObjRef>>> = Rc::default();
    world
        .set_state_step(Rc::new(move |vm: &mut Vm, actor, dt| {
            if stopped.borrow().contains(&actor) {
                return Ok(());
            }
            if let Err(e) = ow_vm::states::process_state(vm, actor, dt) {
                let class = vm.space.heap.get(actor).map(|x| vm.space.classes.layout(x.class).path().to_string()).unwrap_or_default();
                let text: String = e.to_string().lines().next().unwrap_or_default().chars().take(200).collect();
                if let Ok(mut c) = counts.try_borrow_mut() {
                    *c.calls.entry(format!("state code stopped on {class}: {text}")).or_default() += 1;
                }
                stopped.borrow_mut().insert(actor);
            }
            Ok(())
        }))
        .map_err(|e| e.to_string())
}

/// Calls per native, for the report.
#[derive(Debug, Default)]
pub struct HostNoops {
    pub calls: DetMap<String, usize>,
    /// Distinct VM log texts tallied so far (`world::step`).
    pub log_kinds: usize,
}

impl HostNoops {
    pub fn lines(&self) -> Vec<String> {
        self.calls
            .iter()
            .map(|(n, c)| match n.strip_prefix("log: ") {
                Some(text) => format!("vm log x{c}: {text}"),
                None => format!("host no-op {n} x{c}"),
            })
            .collect()
    }
}

/// Binds each entry of [`NOOPS`] the package set declares native, void and input-only (keep-existing: an upstream
/// binding wins). Installs the counter service.
pub fn register(vm: &mut Vm) -> Result<(), VmError> {
    let counts: Rc<RefCell<HostNoops>> = match vm.service::<HostNoops>() {
        Some(c) => c,
        None => vm.add_service(HostNoops::default())?,
    };
    for &(path, answer, guard, _) in HOST_ANSWERS {
        let counts = counts.clone();
        let name = format!("{path} (answered {answer:?})");
        ow_combat::hit::bind_fn(vm, path, move |c| {
            guard_ok(c, guard, &name)?;
            if let Ok(mut c) = counts.try_borrow_mut() {
                *c.calls.entry(name.clone()).or_default() += 1;
            }
            Ok(answer.value())
        })?;
    }
    let leviathan: Vec<(String, Guard)> =
        LEVIATHAN.iter().map(|n| (format!("WillowGame.WillowLeviathanService.{n}"), Guard::Always)).collect();
    let all: Vec<(String, Guard)> =
        NOOPS.iter().map(|&(p, g, _)| (p.to_string(), g)).chain(leviathan).collect();
    for (path, guard) in all {
        let path = path.as_str();
        let Ok(id) = vm.find_function(path) else { continue };
        let Some(decl) = vm.function(id) else { continue };
        if decl.result.is_some() || decl.params.iter().any(|p| p.is_out()) {
            // A bulk Leviathan entry that is not void and input-only is left unbound (its callers meet the native).
            if path.contains("WillowLeviathanService.") {
                continue;
            }
            eprintln!("host no-op refused at bind: {path} (result {:?})", decl.result.as_ref().map(|r| r.kind.kind_name()));
            return Err(VmError::Script {
                function: path.into(),
                message: "a host no-op must be void and take inputs only".into(),
            });
        }
        let counts = counts.clone();
        let name = path.to_string();
        ow_combat::hit::bind_fn(vm, path, move |c| {
            guard_ok(c, guard, &name)?;
            if let Ok(mut c) = counts.try_borrow_mut() {
                *c.calls.entry(name.clone()).or_default() += 1;
            }
            Ok(Value::None)
        })?;
    }
    Ok(())
}
