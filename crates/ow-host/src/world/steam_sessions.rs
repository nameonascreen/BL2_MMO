//! BL2_MMO fork (decision 2026-12-14-09): the game interface's session natives with Steam signed in
//! (`OnlineGameInterfaceSteamworks`, which inherits them from `IpDrv.OnlineGameInterfaceImpl`). AI-assisted
//! (Claude Code).
//!
//! In our words from the executable (read locally with Ghidra; listings under ignored `local/`). With Steam
//! initialised, each exec wrapper calls the Steamworks game interface's own virtual. A session is an entry of the
//! owning subsystem's `Sessions` (a `NamedSession`: `SessionName`, `SessionInfo`, `GameSettings`, ...), found by name.
//!
//! - **`CreateOnlineGame(HostingPlayerNum, SessionName, NewGameSettings)`**: fails when a session of that name already
//!   exists. Otherwise it adds the session with the settings and a new session info, and sets the settings'
//!   `NumOpenPublicConnections` / `NumOpenPrivateConnections` to the public / private counts. It sets
//!   `OwningPlayerId` to the host's id, and `OwningPlayerName` to the host's name when that is empty. Then it creates a
//!   LAN beacon (`bIsLanMatch`) or a Steam game server / lobby, which completes later. It calls
//!   `CreateOnlineGameCompleteDelegates(SessionName, bWasSuccessful)` when done, and returns true when done or pending.
//! - **`StartOnlineGame(SessionName)`**: with the session, its settings and its info: a LAN match goes to
//!   `OGS_InProgress` (3) at once; otherwise a session in `OGS_Pending` (1) or `OGS_Ended` (5) starts its Steam server
//!   (pending). Then `StartOnlineGameCompleteDelegates(SessionName, bWasSuccessful)`. No session: failure.
//! - **`EndOnlineGame(SessionName)`**: a non-LAN session in `OGS_InProgress` ends its server; any other non-LAN state
//!   fails. The state becomes `OGS_Ending` (4) while pending, else `OGS_Ended` (5); then
//!   `EndOnlineGameCompleteDelegates`.
//! - **`DestroyOnlineGame(SessionName)`**: unregisters, stops the server or LAN beacon, removes the session from the
//!   subsystem, then `DestroyOnlineGameCompleteDelegates`.
//!
//! - **`UpdateOnlineGame(SessionName, UpdatedGameSettings, bShouldRefreshOnlineData)`**: needs the session, its
//!   settings and new settings; when the new settings are another object it takes them into the session. With
//!   `bShouldRefreshOnlineData` and a network, it pushes them to the Steam server of the game it hosts. Then
//!   `UpdateOnlineGameCompleteDelegates(SessionName, bWasSuccessful)`. Here the session's `GameSettings` becomes the new
//!   object (whether the native copies into the old object instead was not read: UNVERIFIED); there is no server to
//!   push to.
//!
//! **What the host does.** There is no Steam game server, lobby or LAN beacon yet (no networking), so the Steam step
//! completes at once and successfully: the session's bookkeeping and the delegates are as above. For `StartOnlineGame`
//! the state after the server's start completes is taken to be `OGS_InProgress`. The completion callback was not read:
//! UNVERIFIED. Nobody else can see or join the session until the networking is ported (decision 2026-12-14-09).

use std::rc::Rc;

use ow_object::ids::{ObjRef, PropAddr};
use ow_object::value::Value;
use ow_vm::api::{NativeCall, Vm};
use ow_vm::error::VmError;

/// `EOnlineGameState`.
const OGS_PENDING: u8 = 1;
const OGS_IN_PROGRESS: u8 = 3;
const OGS_ENDING: u8 = 4;
const OGS_ENDED: u8 = 5;

fn bad(what: String) -> VmError {
    VmError::Script { function: "steam sessions".into(), message: what }
}

fn read(vm: &Vm, o: ObjRef, name: &str) -> Option<Value> {
    let class = vm.space.heap.get(o).ok()?.class;
    let p = vm.space.prop(class, name)?;
    vm.space.read(o, PropAddr::scalar(p)).ok().cloned()
}

fn write(vm: &mut Vm, o: ObjRef, name: &str, v: Value) -> Result<(), VmError> {
    let class = vm.space.heap.get(o)?.class;
    let p = vm.space.prop(class, name).ok_or_else(|| bad(format!("no property {name}")))?;
    vm.space.write(o, PropAddr::scalar(p), v)?;
    Ok(())
}

/// A field of a struct value by name.
fn field(vm: &Vm, v: &Value, name: &str) -> Option<Value> {
    let Value::Struct(st) = v else { return None };
    let layout = vm.space.classes.struct_layout(st.ty)?;
    let id = vm.space.names.find(name)?;
    let (i, _) = layout.field(id)?;
    st.fields.get(i as usize).cloned()
}

/// The game interface's owning subsystem.
fn subsystem(vm: &Vm, game: ObjRef) -> Option<ObjRef> {
    match read(vm, game, "OwningSubsystem") {
        Some(Value::Object(Some(s))) => Some(s),
        _ => None,
    }
}

/// The index and settings of the subsystem's session named `name`.
fn session(vm: &Vm, sub: ObjRef, name: ow_object::ids::NameId) -> Option<(usize, Option<ObjRef>)> {
    let Some(Value::Array(list)) = read(vm, sub, "Sessions") else { return None };
    list.iter().enumerate().find_map(|(i, s)| {
        matches!(field(vm, s, "SessionName"), Some(Value::Name(n)) if n == name).then(|| {
            let settings = match field(vm, s, "GameSettings") {
                Some(Value::Object(o)) => o,
                _ => None,
            };
            (i, settings)
        })
    })
}

/// Calls each delegate of the array property `array` on `owner` with `args` (an unbound one runs on `owner`).
pub fn fire_all(vm: &mut Vm, owner: ObjRef, array: &str, args: Vec<Value>) -> Result<usize, VmError> {
    let Some(Value::Array(list)) = read(vm, owner, array) else { return Ok(0) };
    fire_list(vm, owner, &list, args)
}

/// Calls each delegate of `list` (its own object, else `owner`) with `args`; how many ran.
pub fn fire_list(vm: &mut Vm, owner: ObjRef, list: &[Value], args: Vec<Value>) -> Result<usize, VmError> {
    let mut n = 0;
    for d in list.iter() {
        let Value::Delegate(Some(d)) = d else { continue };
        let target = d.object.unwrap_or(owner);
        let fname = vm.space.names.text(d.function).to_string();
        let (class, state) = {
            let o = vm.space.heap.get(target)?;
            (o.class, o.state)
        };
        if let Some(f) = vm.find_method(class, &fname, state)? {
            vm.call(f, Some(target), args.clone())?;
            n += 1;
        }
    }
    Ok(n)
}

fn name_arg(c: &NativeCall<'_>, i: usize) -> Result<ow_object::ids::NameId, VmError> {
    match c.arg(i)? {
        Value::Name(n) => Ok(*n),
        other => Err(bad(format!("a {} for the session name", other.kind_name()))),
    }
}

fn bool_flag(vm: &Vm, o: ObjRef, name: &str) -> bool {
    matches!(read(vm, o, name), Some(Value::Bool(true)))
}

/// Ends a call: the delegates with the result, then the result.
fn finish(c: &mut NativeCall<'_>, game: ObjRef, array: &str, name: ow_object::ids::NameId, ok: bool) -> Result<Value, VmError> {
    fire_all(c.vm, game, array, vec![Value::Name(name), Value::Bool(ok)])?;
    Ok(Value::Bool(ok))
}

fn create(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let name = name_arg(c, 1)?;
    let settings = match c.arg(2)? {
        Value::Object(o) => *o,
        _ => None,
    };
    let Some(game) = c.this else { return Ok(Value::Bool(false)) };
    let (Some(sub), Some(settings)) = (subsystem(c.vm, game), settings) else {
        return finish(c, game, "CreateOnlineGameCompleteDelegates", name, false);
    };
    if session(c.vm, sub, name).is_some() {
        return finish(c, game, "CreateOnlineGameCompleteDelegates", name, false);
    }
    // The session entry: a zeroed `NamedSession` with its name and settings.
    let class = c.vm.space.heap.get(sub)?.class;
    let p = c.vm.space.prop(class, "Sessions").ok_or_else(|| bad("no Sessions".into()))?;
    let kind = c.vm.space.classes.decl(p).map(|d| d.kind.clone()).ok_or_else(|| bad("Sessions has no kind".into()))?;
    let ow_object::layout::PropKind::Array(inner) = kind else { return Err(bad("Sessions is not an array".into())) };
    let Value::Struct(zero) = c.vm.space.classes.zero_value(&inner) else { return Err(bad("Sessions holds no struct".into())) };
    let layout = c.vm.space.classes.struct_layout(zero.ty).ok_or_else(|| bad("no NamedSession layout".into()))?;
    let mut fields = zero.fields.clone();
    for (n, v) in [("SessionName", Value::Name(name)), ("GameSettings", Value::Object(Some(settings)))] {
        let id = c.vm.space.names.find(n).ok_or_else(|| bad(format!("no name {n}")))?;
        let (i, _) = layout.field(id).ok_or_else(|| bad(format!("NamedSession has no {n}")))?;
        fields[i as usize] = v;
    }
    let entry = Value::structure(zero.ty, fields);
    let mut list = match c.vm.space.read(sub, PropAddr::scalar(p))?.clone() {
        Value::Array(a) => a.as_ref().clone(),
        _ => Vec::new(),
    };
    list.push(entry);
    c.vm.space.write(sub, PropAddr::scalar(p), Value::array(list))?;
    // The settings, as the native fills them.
    for (open, all) in [("NumOpenPublicConnections", "NumPublicConnections"), ("NumOpenPrivateConnections", "NumPrivateConnections")] {
        if let Some(v) = read(c.vm, settings, all) {
            write(c.vm, settings, open, v)?;
        }
    }
    if let Some(id) = read(c.vm, sub, "LoggedInPlayerId") {
        write(c.vm, settings, "OwningPlayerId", id)?;
    }
    if matches!(read(c.vm, settings, "OwningPlayerName"), Some(Value::Str(s)) if s.is_empty())
        && let Some(n) = read(c.vm, sub, "LoggedInPlayerName")
    {
        write(c.vm, settings, "OwningPlayerName", n)?;
    }
    write(c.vm, settings, "GameState", Value::Byte(OGS_PENDING))?;
    finish(c, game, "CreateOnlineGameCompleteDelegates", name, true)
}

fn start(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let name = name_arg(c, 0)?;
    let Some(game) = c.this else { return Ok(Value::Bool(false)) };
    let found = subsystem(c.vm, game).and_then(|s| session(c.vm, s, name)).and_then(|(_, g)| g);
    let ok = match found {
        Some(g) if bool_flag(c.vm, g, "bIsLanMatch") => true,
        Some(g) => matches!(read(c.vm, g, "GameState"), Some(Value::Byte(OGS_PENDING | OGS_ENDED))),
        None => false,
    };
    if ok && let Some(g) = found {
        write(c.vm, g, "GameState", Value::Byte(OGS_IN_PROGRESS))?;
    }
    finish(c, game, "StartOnlineGameCompleteDelegates", name, ok)
}

fn end(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let name = name_arg(c, 0)?;
    let Some(game) = c.this else { return Ok(Value::Bool(false)) };
    let found = subsystem(c.vm, game).and_then(|s| session(c.vm, s, name)).and_then(|(_, g)| g);
    let ok = match found {
        Some(g) if bool_flag(c.vm, g, "bIsLanMatch") => true,
        Some(g) => matches!(read(c.vm, g, "GameState"), Some(Value::Byte(OGS_IN_PROGRESS))),
        None => false,
    };
    if let Some(g) = found {
        // The server's end completes at once here, so the state passes `OGS_Ending` to `OGS_Ended`.
        let _ = OGS_ENDING;
        write(c.vm, g, "GameState", Value::Byte(OGS_ENDED))?;
    }
    finish(c, game, "EndOnlineGameCompleteDelegates", name, ok)
}

fn destroy(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let name = name_arg(c, 0)?;
    let Some(game) = c.this else { return Ok(Value::Bool(false)) };
    let ok = match subsystem(c.vm, game) {
        Some(sub) => match session(c.vm, sub, name) {
            Some((i, _)) => {
                let class = c.vm.space.heap.get(sub)?.class;
                let p = c.vm.space.prop(class, "Sessions").ok_or_else(|| bad("no Sessions".into()))?;
                let mut list = match c.vm.space.read(sub, PropAddr::scalar(p))?.clone() {
                    Value::Array(a) => a.as_ref().clone(),
                    _ => Vec::new(),
                };
                list.remove(i);
                c.vm.space.write(sub, PropAddr::scalar(p), Value::array(list))?;
                true
            }
            None => false,
        },
        None => false,
    };
    finish(c, game, "DestroyOnlineGameCompleteDelegates", name, ok)
}

fn update(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let name = name_arg(c, 0)?;
    let new = match c.arg(1)? {
        Value::Object(o) => *o,
        _ => None,
    };
    let Some(game) = c.this else { return Ok(Value::Bool(false)) };
    let Some(sub) = subsystem(c.vm, game) else { return finish(c, game, "UpdateOnlineGameCompleteDelegates", name, false) };
    let ok = match (session(c.vm, sub, name), new) {
        (Some((i, Some(old))), Some(new)) => {
            if old != new {
                let class = c.vm.space.heap.get(sub)?.class;
                let p = c.vm.space.prop(class, "Sessions").ok_or_else(|| bad("no Sessions".into()))?;
                let mut list = match c.vm.space.read(sub, PropAddr::scalar(p))?.clone() {
                    Value::Array(a) => a.as_ref().clone(),
                    _ => Vec::new(),
                };
                if let Some(Value::Struct(st)) = list.get(i).cloned() {
                    let layout = c.vm.space.classes.struct_layout(st.ty).ok_or_else(|| bad("no NamedSession layout".into()))?;
                    let id = c.vm.space.names.find("GameSettings").ok_or_else(|| bad("no name GameSettings".into()))?;
                    let (slot, _) = layout.field(id).ok_or_else(|| bad("NamedSession has no GameSettings".into()))?;
                    let mut fields = st.fields.clone();
                    fields[slot as usize] = Value::Object(Some(new));
                    list[i] = Value::structure(st.ty, fields);
                    c.vm.space.write(sub, PropAddr::scalar(p), Value::array(list))?;
                }
            }
            true
        }
        _ => false,
    };
    finish(c, game, "UpdateOnlineGameCompleteDelegates", name, ok)
}

/// Binds the session natives (module notes).
pub fn register(vm: &mut Vm) -> Result<(), VmError> {
    vm.register_native("OnlineGameInterfaceImpl.CreateOnlineGame(byte,name,object)", Rc::new(create))?;
    vm.register_native("OnlineGameInterfaceImpl.StartOnlineGame(name)", Rc::new(start))?;
    vm.register_native("OnlineGameInterfaceImpl.EndOnlineGame(name)", Rc::new(end))?;
    vm.register_native("OnlineGameInterfaceImpl.DestroyOnlineGame(name)", Rc::new(destroy))?;
    vm.register_native("OnlineGameInterfaceSteamworks.UpdateOnlineGame(name,object,bool)", Rc::new(update))?;
    Ok(())
}
