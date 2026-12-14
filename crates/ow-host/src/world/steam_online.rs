//! BL2_MMO fork (decision 2026-12-14-08): the engine's online subsystem when Steam is signed in, as the original's
//! `OnlineSubsystemSteamworks` stands after its native `Init` (`DefaultEngine.ini` names it the default subsystem).
//!
//! In our words from the executable (read locally with Ghidra; listings under ignored `local/`): `Init` takes each
//! Steam interface it uses (utils, user, friends, remote storage, user stats, apps, screenshots, networking,
//! matchmaking), falls back to the offline path when any is missing, creates its game interface object
//! (`CachedGameInt`, an `OnlineGameInterfaceSteamworks`) and registers its Steam callbacks; the sign-in then reaches
//! the script through the login status, the logged-in player's name (`GetPlayerNickname` is script: it returns
//! `LoggedInPlayerName`) and id.
//!
//! What this module sets, on a subsystem made from the class defaults:
//! - `LoggedInStatus` 2 (`LS_LoggedIn`) and `LoggedInPlayerNum` 0 when Steam says the player is signed in; the
//!   persona name in `LoggedInPlayerName`; the Steam id in `LoggedInPlayerId.Uid` (low and high 32 bits);
//!   `bHasSteamworksAccount`.
//! - The interface slots, through the game's own script setters (`OnlineSubsystem.Set*Interface(self)`, each a cast
//!   that keeps only an interface the class implements), and `SetGameInterface` with a new game interface object,
//!   also kept in `CachedGameInt`. Which slots the native `Init` writes itself was not traced write by write:
//!   UNVERIFIED that it is exactly these.
//! - The engine's `OnlineSubsystem` slot, and the world's set-up record (`ow_world::world::online::OnlineSetUp`: its
//!   interfaces and its login state filled), so the login path's natives read it.
//!
//! Natives of the subsystem the front end reaches are bound in [`register`], each from what Steam reports.

use std::rc::Rc;

use ow_object::ids::{ObjRef, PropAddr};
use ow_object::value::Value;
use ow_vm::api::{NativeCall, Vm};
use ow_vm::error::VmError;

pub const SUBSYSTEM: &str = "OnlineSubsystemSteamworks.OnlineSubsystemSteamworks";
pub const GAME_INTERFACE: &str = "OnlineSubsystemSteamworks.OnlineGameInterfaceSteamworks";
/// `ELoginStatus.LS_LoggedIn`.
pub const LS_LOGGED_IN: u8 = 2;
/// `EFeaturePrivilegeLevel.FPL_Enabled`.
pub const FPL_ENABLED: u8 = 2;
/// `EFeaturePrivilegeLevel.FPL_Disabled`.
pub const FPL_DISABLED: u8 = 0;

const SETTERS: &[&str] = &[
    "SetAccountInterface",
    "SetPlayerInterface",
    "SetPlayerInterfaceEx",
    "SetSystemInterface",
    "SetContentInterface",
    "SetVoiceInterface",
    "SetStatsInterface",
    "SetNewsInterface",
    "SetPartyChatInterface",
    "SetTitleFileInterface",
    "SetAuthInterface",
];

fn bad(what: String) -> VmError {
    VmError::Script { function: SUBSYSTEM.to_string(), message: what }
}

fn write(vm: &mut Vm, o: ObjRef, name: &str, v: Value) -> Result<(), VmError> {
    let class = vm.space.heap.get(o)?.class;
    let p = vm.space.prop(class, name).ok_or_else(|| bad(format!("{SUBSYSTEM} declares no {name}")))?;
    vm.space.write(o, PropAddr::scalar(p), v)?;
    Ok(())
}

fn call_on(vm: &mut Vm, o: ObjRef, function: &str, args: Vec<Value>) -> Result<Value, VmError> {
    let f = vm.find_function(function)?;
    Ok(vm.call(f, Some(o), args)?.ret)
}

/// The Steam id in a `UniqueNetId` value (its `Uid` QWord: `A` the low 32 bits, `B` the high).
fn with_uid(vm: &Vm, mut id: Value, steam_id: u64) -> Result<Value, VmError> {
    let Value::Struct(s) = &mut id else { return Err(bad("LoggedInPlayerId is not a struct".into())) };
    let layout = vm.space.classes.struct_layout(s.ty).ok_or_else(|| bad("UniqueNetId has no layout".into()))?;
    let (at, _) = layout.field(vm.space.names.find("Uid").ok_or_else(|| bad("no name Uid".into()))?).ok_or_else(|| bad("UniqueNetId has no Uid".into()))?;
    let fields = &mut Rc::make_mut(s).fields;
    let Some(Value::Struct(q)) = fields.get_mut(at as usize) else { return Err(bad("UniqueNetId.Uid is not a struct".into())) };
    let ql = vm.space.classes.struct_layout(q.ty).ok_or_else(|| bad("QWord has no layout".into()))?;
    let a = ql.field(vm.space.names.find("A").ok_or_else(|| bad("no name A".into()))?).map(|(i, _)| i);
    let b = ql.field(vm.space.names.find("B").ok_or_else(|| bad("no name B".into()))?).map(|(i, _)| i);
    let (Some(a), Some(b)) = (a, b) else { return Err(bad("QWord has no A or B".into())) };
    let qf = &mut Rc::make_mut(q).fields;
    qf[a as usize] = Value::Int(steam_id as u32 as i32);
    qf[b as usize] = Value::Int((steam_id >> 32) as u32 as i32);
    Ok(id)
}

/// Makes the signed-in subsystem and puts it in the world's engine object (module notes). `Ok(None)` without a
/// signed-in Steam client, or in a package set without the Steamworks classes: the slot stays empty (offline).
pub fn install(vm: &mut Vm) -> Result<Option<ObjRef>, VmError> {
    let Some(client) = crate::steam::client().filter(|c| c.logged_on()) else { return Ok(None) };
    let Some(engine) = vm.service::<ow_world::world::online::EngineObject>().and_then(|e| e.try_borrow().ok().map(|e| e.0)) else {
        return Ok(None);
    };
    let (Some(class), Some(game_class)) = (vm.find_class_if_present(SUBSYSTEM)?, vm.find_class_if_present(GAME_INTERFACE)?) else {
        return Ok(None);
    };
    let sub = ow_vm::interp::instantiate_from_defaults(vm, class)?;
    write(vm, sub, "LoggedInStatus", Value::Byte(LS_LOGGED_IN))?;
    write(vm, sub, "LoggedInPlayerNum", Value::Int(0))?;
    write(vm, sub, "LoggedInPlayerName", Value::Str(client.persona_name().into()))?;
    write(vm, sub, "bHasSteamworksAccount", Value::Bool(true))?;
    let id_prop = vm.space.prop(class, "LoggedInPlayerId").ok_or_else(|| bad("no LoggedInPlayerId".into()))?;
    let id = vm.space.read(sub, PropAddr::scalar(id_prop))?.clone();
    let id = with_uid(vm, id, client.steam_id())?;
    vm.space.write(sub, PropAddr::scalar(id_prop), id)?;
    let game = ow_vm::interp::instantiate_from_defaults(vm, game_class)?;
    write(vm, sub, "CachedGameInt", Value::Object(Some(game)))?;
    write(vm, game, "OwningSubsystem", Value::Object(Some(sub)))?;
    let mut set = Vec::new();
    for s in SETTERS {
        let f = format!("Engine.OnlineSubsystem.{s}");
        if matches!(call_on(vm, sub, &f, vec![Value::Object(Some(sub))])?, Value::Bool(true)) {
            set.push(*s);
        }
    }
    if matches!(call_on(vm, sub, "Engine.OnlineSubsystem.SetGameInterface", vec![Value::Object(Some(game))])?, Value::Bool(true)) {
        set.push("SetGameInterface");
    }
    let eclass = vm.space.heap.get(engine)?.class;
    let slot = vm.space.prop(eclass, "OnlineSubsystem").ok_or_else(|| bad("GameEngine declares no OnlineSubsystem".into()))?;
    vm.space.write(engine, PropAddr::scalar(slot), Value::Object(Some(sub)))?;
    vm.add_service(ow_world::world::online::OnlineSetUp { interfaces: vec![sub], login_state: vec![sub] })?;
    eprintln!(
        "steam online: OnlineSubsystemSteamworks signed in as \"{}\"{}; interfaces {}",
        client.persona_name(),
        if client.is_stand_in() { " (stand-in)" } else { "" },
        set.join(", ")
    );
    Ok(Some(sub))
}

/// The receiver's `LoggedInStatus` is `LS_LoggedIn` and `LocalUserNum` its `LoggedInPlayerNum`.
fn signed_in(c: &mut NativeCall<'_>, user: i32) -> Result<bool, VmError> {
    let Some(this) = c.this else { return Ok(false) };
    let class = c.vm.space.heap.get(this)?.class;
    let read = |vm: &Vm, n: &str| -> Option<Value> { vm.space.prop(class, n).and_then(|p| vm.space.read(this, PropAddr::scalar(p)).ok().cloned()) };
    let status = matches!(read(c.vm, "LoggedInStatus"), Some(Value::Byte(LS_LOGGED_IN)));
    let num = matches!(read(c.vm, "LoggedInPlayerNum"), Some(Value::Int(n)) if n == user);
    Ok(status && num)
}

fn user_arg(c: &NativeCall<'_>) -> i32 {
    match c.arg(0) {
        Ok(Value::Byte(b)) => i32::from(*b),
        Ok(Value::Int(i)) => *i,
        _ => 0,
    }
}

/// Binds the subsystem's natives the front end reaches (module notes). Each is UNVERIFIED against the running game
/// beyond what its note says.
pub fn register(vm: &mut Vm) -> Result<(), VmError> {
    // `CanPlayOnline(LocalUserNum)`: the online privilege; a signed-in Steam account has no parental or account
    // restriction the game reads (none of the Steam interfaces `Init` takes reports one), so `FPL_Enabled` when signed
    // in, else `FPL_Disabled` (UNVERIFIED).
    let privilege = |c: &mut NativeCall<'_>| -> Result<Value, VmError> {
        let u = user_arg(c);
        Ok(Value::Byte(if signed_in(c, u)? { FPL_ENABLED } else { FPL_DISABLED }))
    };
    vm.register_native("OnlineGameInterfaceSteamworks.GetGameSettings(name)", Rc::new(get_game_settings))?;
    for f in ["CanPlayOnline", "CanCommunicate", "CanDownloadUserContent", "CanPurchaseContent", "CanViewPlayerProfiles", "CanShowPresenceInformation"] {
        vm.register_native(&format!("OnlineSubsystemSteamworks.{f}(byte)"), Rc::new(privilege))?;
    }
    Ok(())
}

fn read_prop(vm: &Vm, o: ObjRef, name: &str) -> Option<Value> {
    let class = vm.space.heap.get(o).ok()?.class;
    let p = vm.space.prop(class, name)?;
    vm.space.read(o, PropAddr::scalar(p)).ok().cloned()
}

/// `OnlineGameInterfaceSteamworks.GetGameSettings(SessionName)`, in our words from the executable: with Steam
/// initialised, the `GameSettings` of the owning subsystem's `Sessions` entry whose `SessionName` is the argument, or
/// None when no entry has it. (Without Steam the native returns the interface's own `GameSettings`; the host makes
/// this interface only with Steam signed in.)
fn get_game_settings(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let want = match c.arg(0)? {
        Value::Name(n) => *n,
        other => return Err(bad(format!("GetGameSettings: a {} for the session name", other.kind_name()))),
    };
    let Some(this) = c.this else { return Ok(Value::Object(None)) };
    let Some(Value::Object(Some(sub))) = read_prop(c.vm, this, "OwningSubsystem") else { return Ok(Value::Object(None)) };
    let Some(Value::Array(sessions)) = read_prop(c.vm, sub, "Sessions") else { return Ok(Value::Object(None)) };
    for s in sessions.iter() {
        let Value::Struct(st) = s else { continue };
        let Some(layout) = c.vm.space.classes.struct_layout(st.ty) else { continue };
        let field = |n: &str| c.vm.space.names.find(n).and_then(|id| layout.field(id)).and_then(|(i, _)| st.fields.get(i as usize));
        if matches!(field("SessionName"), Some(Value::Name(n)) if *n == want) {
            return Ok(field("GameSettings").cloned().unwrap_or(Value::Object(None)));
        }
    }
    Ok(Value::Object(None))
}
