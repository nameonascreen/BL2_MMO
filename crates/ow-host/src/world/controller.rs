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
//!   call) is not done.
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
//! - `WillowPlayerController.IsBinkMoviePlaying(Name)`: false. The host plays no Bink movies (a fact of this host).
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

/// `GearboxGlobals` getters and the field each returns (module notes).
pub const GEARBOX_GLOBALS_GETTERS: &[(&str, &str)] = &[
    ("GetGFxManager", "TheGFxManager"),
    ("GetRenderTextureManager", "TheRenderTextureManager"),
    ("GetScreenSpaceManager", "TheScreenSpaceManager"),
    ("GetDialogManager", "TheDialogManager"),
    ("GetMessageManager", "TheMessageManager"),
];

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

pub fn register(vm: &mut Vm) -> Result<(), VmError> {
    use ow_combat::hit::bind_fn;
    bind_fn(vm, "Engine.Sequence.FindSeqObjectsByClass", find_seq_objects_by_class)?;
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
    bind_fn(vm, "WillowGame.WillowPlayerController.IsBinkMoviePlaying", |_| Ok(Value::Bool(false)))?;
    bind_fn(vm, "Engine.PlayerController.HasClientLoadedCurrentWorld", |c| {
        standalone_only(c, "PlayerController.HasClientLoadedCurrentWorld", Value::Bool(true))
    })?;
    bind_fn(vm, "Engine.PlayerController.GetPlayerNetworkAddress", |c| {
        standalone_only(c, "PlayerController.GetPlayerNetworkAddress", Value::Str(String::new().into()))
    })?;
    bind_fn(vm, "GearboxFramework.GearboxGlobals.GetPlatform", get_platform)?;
    bind_fn(vm, "Engine.Controller.InitNavigationHandle", init_navigation_handle)?;
    bind_fn(vm, "Engine.PlayerController.SetViewTarget", set_view_target)?;
    bind_fn(vm, "WillowGame.WillowPlayerController.SetViewTarget", set_view_target)
}
