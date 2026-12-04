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
        "WillowGame.WillowLeviathanService.RecordPartnerJoinedGameEventForAllPlayers",
        Guard::Always,
        "a Leviathan telemetry event; the host has no telemetry service (as upstream's telemetry ruling R3)",
    ),
    (
        "WillowGame.WillowLeviathanService.RecordPartnerJoinedGameEventForPlayer",
        Guard::Always,
        "a Leviathan telemetry event; the host has no telemetry service (as upstream's telemetry ruling R3)",
    ),
    (
        "WillowGame.WillowLeviathanService.RecordPartnerLeftGameEventForAllPlayers",
        Guard::Always,
        "a Leviathan telemetry event; the host has no telemetry service (as upstream's telemetry ruling R3)",
    ),
    (
        "WillowGame.WillowLeviathanService.RecordPartnerLeftGameEventForPlayer",
        Guard::Always,
        "a Leviathan telemetry event; the host has no telemetry service (as upstream's telemetry ruling R3)",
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

/// The fork's state-code step (Off): the world's state-code runner is not built (upstream lane W5-STATES), so an actor
/// in a state with code runs its `Tick` and timers but not its state code, and each such step is counted by class and
/// state in the report (`host no-op state code ...`). Nothing is written. UNVERIFIED as a whole: state code (latent
/// `Begin:` labels such as the game info's `PendingMatch` calling `StartMatch`) does run in the game.
pub fn install_state_step(world: &mut ow_world::world::World) -> Result<(), String> {
    let counts: Rc<RefCell<HostNoops>> = match world.vm.service::<HostNoops>() {
        Some(c) => c,
        None => world.vm.add_service(HostNoops::default()).map_err(|e| e.to_string())?,
    };
    world
        .set_state_step(Rc::new(move |vm: &mut Vm, actor, _dt| {
            let (class, state) = {
                let x = vm.space.heap.get(actor)?;
                (x.class, x.state)
            };
            let state_name = state.map(|s| format!("{s:?}")).unwrap_or_default();
            let key = format!("state code not run: {} in {state_name}", vm.space.classes.layout(class).path());
            if let Ok(mut c) = counts.try_borrow_mut() {
                *c.calls.entry(key).or_default() += 1;
            }
            Ok(())
        }))
        .map_err(|e| e.to_string())
}

/// Calls per native, for the report.
#[derive(Debug, Default)]
pub struct HostNoops {
    pub calls: DetMap<String, usize>,
}

impl HostNoops {
    pub fn lines(&self) -> Vec<String> {
        self.calls.iter().map(|(n, c)| format!("host no-op {n} x{c}")).collect()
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
    for &(path, guard, _) in NOOPS {
        let Ok(id) = vm.find_function(path) else { continue };
        let Some(decl) = vm.function(id) else { continue };
        if decl.result.is_some() || decl.params.iter().any(|p| p.is_out()) {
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
