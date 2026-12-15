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
    // Decision 2026-12-14-09: read from the executable, `CanPlayOnline` and `CanCommunicate` (the only two privilege
    // queries the Steamworks class declares native) both return `FPL_Enabled` whatever the argument.
    let _ = privilege;
    for f in ["CanPlayOnline", "CanCommunicate"] {
        vm.register_native(&format!("OnlineSubsystemSteamworks.{f}(byte)"), Rc::new(|_c: &mut NativeCall<'_>| Ok(Value::Byte(FPL_ENABLED))))?;
    }
    crate::world::steam_misc::register(vm)?;
    // Decision 2026-12-14-09, each in our words from the executable (the exec wrapper calls one virtual of the class):
    // - `HasLinkConnection()`: asks the engine's network layer whether a network device exists; with Steam signed in
    //   there is one, so true (the layer itself is not modelled).
    // - `IsControllerConnected(ControllerId)`: always true.
    // - `GetNATType()`: `NAT_Open` (1), or `NAT_Moderate` (2) when the user interface the subsystem holds answers
    //   true at the slot where `ISteamUser::BIsBehindNAT` sits; `NAT_Unknown` (0) without it. The interface's identity
    //   is fitted from that slot, UNVERIFIED.
    // - `AutoLogin()`: does nothing and returns false.
    vm.register_native("OnlineSubsystemSteamworks.HasLinkConnection()", Rc::new(|_c: &mut NativeCall<'_>| Ok(Value::Bool(true))))?;
    vm.register_native("OnlineSubsystemSteamworks.IsControllerConnected(int)", Rc::new(|_c: &mut NativeCall<'_>| Ok(Value::Bool(true))))?;
    vm.register_native(
        "OnlineSubsystemSteamworks.GetNATType()",
        Rc::new(|_c: &mut NativeCall<'_>| {
            Ok(Value::Byte(match crate::steam::client() {
                Some(c) if c.behind_nat() => 2,
                Some(_) => 1,
                None => 0,
            }))
        }),
    )?;
    vm.register_native("OnlineSubsystemSteamworks.AutoLogin()", Rc::new(|_c: &mut NativeCall<'_>| Ok(Value::Bool(false))))?;
    vm.register_native("OnlineSubsystemSteamworks.UnlockAchievement(byte,int)", Rc::new(unlock_achievement))?;
    vm.register_native("OnlineSubsystemSteamworks.ReadAchievements(byte,int,bool,bool)", Rc::new(read_achievements))?;
    vm.register_native("OnlineSubsystemSteamworks.GetAchievements(byte,array,int)", Rc::new(get_achievements))?;
    vm.register_native("OnlineSubsystemSteamworks.ShowAchievementsUI(byte)", Rc::new(show_achievements_ui))?;
    vm.register_native("OnlineSubsystemSteamworks.DisplayAchievementProgress(int,int,int)", Rc::new(display_achievement_progress))?;
    // The Borderlands 3 ("Oak") upsell (decision 2026-12-14-09), in our words from the executable:
    // - `CheckOakUpsellProductsStatus(LocalUserNum, Delegate)`: without the SHiFT service object it returns false and
    //   calls nothing. With it, it reads a product app id the service holds; when there is one, Steam's
    //   `BIsSubscribedApp` gives ownership and the check counts as successful. The command line
    //   `-OakForceOwnership=true` also makes it successful and owned. It then calls the delegate with
    //   (bWasSuccessful, bOwns, bReleased = true) and returns true. The host has no SHiFT service, so there is no
    //   product id: (false, false, true), unless the command line forces ownership. UNVERIFIED which app id SHiFT gives.
    // - `OwnsOakUpsell()`: a global flag the check does not write; false here (its writer was not found, UNVERIFIED).
    // - `GetOakProductStatus()`: always 1.
    vm.register_native("OnlineSubsystemSteamworks.CheckOakUpsellProductsStatus(byte,delegate)", Rc::new(oak_check))?;
    vm.register_native("OnlineSubsystemSteamworks.OwnsOakUpsell()", Rc::new(|_c: &mut NativeCall<'_>| Ok(Value::Bool(false))))?;
    vm.register_native("OnlineSubsystemSteamworks.GetOakProductStatus()", Rc::new(|_c: &mut NativeCall<'_>| Ok(Value::Byte(1))))?;
    vm.register_native("OnlineSubsystemSteamworks.SetOnlineStatus(byte,int,array,array)", Rc::new(set_online_status))?;
    vm.register_native("OnlineSubsystemSteamworks.ReadFriendsList(byte,int,int)", Rc::new(read_friends_list))?;
    // `GetHostStatGuid()`: an empty string (the virtual it calls returns one; Steam has no stats GUID).
    vm.register_native("OnlineSubsystemSteamworks.GetHostStatGuid()", Rc::new(|_c: &mut NativeCall<'_>| Ok(Value::Str("".into()))))?;
    vm.register_native("OnlineSubsystemSteamworks.GetFriendsList(byte,array,int,int)", Rc::new(get_friends_list))?;
    // `HasPendingInvitations()`: whether a count of pending invites (which Steam's invite callbacks fill) is above
    // zero. The host takes no invites yet (decision 2026-12-14-09), so false.
    vm.register_native("OnlineSubsystemSteamworks.HasPendingInvitations()", Rc::new(|_c: &mut NativeCall<'_>| Ok(Value::Bool(false))))?;
    // A diagnostic: `OW_LIST_UNBOUND=<path prefix>[,...]` prints the declared natives under those prefixes that have no
    // implementation.
    if let Ok(list) = std::env::var("OW_LIST_UNBOUND") {
        for prefix in list.split(',') {
            for k in vm.unbound_native_keys(prefix.trim()) {
                eprintln!("unbound native declared: {k}");
            }
        }
    }
    Ok(())
}

/// `CheckOakUpsellProductsStatus` (notes in [`register`]).
fn oak_check(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let forced = std::env::args().any(|a| a.eq_ignore_ascii_case("-OakForceOwnership=true"));
    let delegate = c.arg(1)?.clone();
    let Value::Delegate(Some(d)) = delegate else { return Ok(Value::Bool(true)) };
    let Some(target) = d.object.or(c.this) else { return Ok(Value::Bool(true)) };
    let fname = c.vm.space.names.text(d.function).to_string();
    let (class, state) = {
        let o = c.vm.space.heap.get(target)?;
        (o.class, o.state)
    };
    if let Some(f) = c.vm.find_method(class, &fname, state)? {
        c.vm.call(f, Some(target), vec![Value::Bool(forced), Value::Bool(forced), Value::Bool(true)])?;
    }
    Ok(Value::Bool(true))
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

/// A struct field by name.
fn sfield(vm: &Vm, v: &Value, name: &str) -> Option<Value> {
    let Value::Struct(st) = v else { return None };
    let layout = vm.space.classes.struct_layout(st.ty)?;
    let id = vm.space.names.find(name)?;
    let (i, _) = layout.field(id)?;
    st.fields.get(i as usize).cloned()
}

fn int_of(v: Option<Value>) -> Option<i32> {
    match v? {
        Value::Int(i) => Some(i),
        Value::Byte(b) => Some(i32::from(b)),
        _ => None,
    }
}

fn str_of(v: Option<Value>) -> Option<String> {
    match v? {
        Value::Str(s) => Some(s.to_string()),
        Value::Name(_) => None,
        _ => None,
    }
}

/// A `[Presence]`-style template from the install's localization, raw (decision 2026-12-14-10): the presence templates
/// hold `\n`, which the shared `Object.Localize` refuses. Empty when it is missing.
fn localize(vm: &mut Vm, section: &str, key: &str, package: &str) -> String {
    vm.service::<ow_world::world::localize::Localization>()
        .and_then(|l| l.borrow().raw(section, key, package))
        .unwrap_or_default()
}

/// A `SettingsData` value as text (`ESettingsDataType`: 1 int, 2 int64, 3 double, 4 string, 5 float, 8 byte). The
/// host's settings data carries no string or 64-bit payload (`Value2` is a native pointer), so those are empty:
/// UNVERIFIED.
fn settings_text(vm: &Vm, data: &Value) -> String {
    let ty = int_of(sfield(vm, data, "Type")).unwrap_or(0);
    let v1 = int_of(sfield(vm, data, "Value1")).unwrap_or(0);
    match ty {
        1 | 8 => v1.to_string(),
        5 => format!("{}", f32::from_bits(v1 as u32)),
        _ => String::new(),
    }
}

/// The status text a `presence` string stands for (the original runs this for its own status and for each friend's),
/// in our words from the executable. `sid=` picks the `StatusMappings` entry whose `StatusString` names a key of the
/// `[Presence]` section of `Presence.int` (`DefaultStatus` when none). Each `%KEY%` in it becomes `p<EncodeId>=`'s text
/// for a `StatusPropertyMappings` entry, or the localized `<KEY>_<c<ContextId>= value>` (else `<KEY>_UNKNOWN`) for a
/// `StatusContextMappings` entry.
pub fn status_text(vm: &mut Vm, sub: ObjRef, presence: &str) -> String {
    let options: Vec<(String, String)> = presence
        .split(['?', ' '])
        .filter_map(|o| o.split_once('=').map(|(k, v)| (k.to_ascii_lowercase(), v.to_string())))
        .collect();
    let get = |k: &str| options.iter().find(|(x, _)| x == k).map(|(_, v)| v.clone());
    let list = |vm: &Vm, n: &str| -> Vec<Value> {
        match read_prop(vm, sub, n) {
            Some(Value::Array(a)) => a.as_ref().clone(),
            _ => Vec::new(),
        }
    };
    let (status_map, prop_map, ctx_map) = (list(vm, "StatusMappings"), list(vm, "StatusPropertyMappings"), list(vm, "StatusContextMappings"));
    let sid = get("sid").and_then(|v| v.parse::<i32>().ok());
    let template_key = sid.and_then(|sid| {
        status_map.iter().find(|m| int_of(sfield(vm, m, "StatusId")) == Some(sid)).and_then(|m| str_of(sfield(vm, m, "StatusString")))
    });
    let mut status = match template_key {
        Some(k) => localize(vm, "Presence", &k, "Presence"),
        None => String::new(),
    };
    if status.is_empty() || status.starts_with('?') {
        status = str_of(read_prop(vm, sub, "DefaultStatus")).unwrap_or_default();
    }
    for m in &prop_map {
        let key = str_of(sfield(vm, m, "KeyString")).unwrap_or_default();
        let encode = int_of(sfield(vm, m, "EncodeId")).unwrap_or(0);
        if let Some(v) = get(&format!("p{encode}")) {
            status = status.replace(&format!("%{key}%"), &v);
        }
    }
    for m in &ctx_map {
        let key = str_of(sfield(vm, m, "KeyString")).unwrap_or_default();
        let id = int_of(sfield(vm, m, "ContextId")).unwrap_or(0);
        if let Some(v) = get(&format!("c{id}")) {
            let mut text = localize(vm, "Presence", &format!("{key}_{v}"), "Presence");
            if text.is_empty() || text.starts_with('?') {
                text = localize(vm, "Presence", &format!("{key}_UNKNOWN"), "Presence");
            }
            status = status.replace(&format!("%{key}%"), &text);
        }
    }
    status.replace("\\n", "\n")
}

/// `OnlineSubsystemSteamworks.SetOnlineStatus(LocalUserNum, StatusId, LocalizedStringSettings, Properties)`
/// (decision 2026-12-14-09), in our words from the executable, for the signed-in player:
/// - **`presence`**: URL options: `sid=<StatusId>`, then `c<ContextId>=<ValueIndex>` for each context setting whose id
///   a `StatusContextMappings` entry names, then `p<EncodeId>=<value as text>` for each property whose id a
///   `StatusPropertyMappings` entry names. Another Borderlands 2 reads it to show the player's status in its own
///   language. Here the options are `?`-joined with no map part; the engine's URL text was not read: UNVERIFIED.
/// - **`status`**: what Steam's friends list shows: [`status_text`] of that string.
/// - Both through `ISteamFriends::SetRichPresence`. The `MyShiftId` key (SHiFT) is not set: the host has no SHiFT
///   account.
fn set_online_status(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let user = user_arg(c);
    if !signed_in(c, user)? {
        return Ok(Value::None);
    }
    let Some(this) = c.this else { return Ok(Value::None) };
    let status_id = int_of(Some(c.arg(1)?.clone())).unwrap_or(0);
    let contexts = match c.arg(2)? {
        Value::Array(a) => a.as_ref().clone(),
        _ => Vec::new(),
    };
    let props = match c.arg(3)? {
        Value::Array(a) => a.as_ref().clone(),
        _ => Vec::new(),
    };
    let list = |vm: &Vm, n: &str| -> Vec<Value> {
        match read_prop(vm, this, n) {
            Some(Value::Array(a)) => a.as_ref().clone(),
            _ => Vec::new(),
        }
    };
    let (prop_map, ctx_map) = (list(c.vm, "StatusPropertyMappings"), list(c.vm, "StatusContextMappings"));
    let mut presence = format!("?sid={status_id}");
    for ctx in &contexts {
        let id = int_of(sfield(c.vm, ctx, "Id")).unwrap_or(-1);
        let value = int_of(sfield(c.vm, ctx, "ValueIndex")).unwrap_or(0);
        if ctx_map.iter().any(|m| int_of(sfield(c.vm, m, "ContextId")) == Some(id)) {
            presence.push_str(&format!("?c{id}={value}"));
        }
    }
    for p in &props {
        let id = int_of(sfield(c.vm, p, "PropertyId")).unwrap_or(-1);
        if let Some(m) = prop_map.iter().find(|m| int_of(sfield(c.vm, m, "PropertyId")) == Some(id)) {
            let encode = int_of(sfield(c.vm, m, "EncodeId")).unwrap_or(0);
            let text = sfield(c.vm, p, "Data").map(|d| settings_text(c.vm, &d)).unwrap_or_default();
            presence.push_str(&format!("?p{encode}={text}"));
        }
    }
    let status = status_text(c.vm, this, &presence);
    if let Some(client) = crate::steam::client() {
        client.set_rich_presence("presence", &presence);
        client.set_rich_presence("status", &status);
    }
    eprintln!("steam rich presence: status \"{}\", presence \"{presence}\"", status.replace('\n', " / "));
    Ok(Value::None)
}

/// `ReadFriendsList(LocalUserNum, Count, StartingAt)`, in our words from the executable: successful when Steam is up
/// and `LocalUserNum` is the signed-in player's; calls `ReadFriendsDelegates(bWasSuccessful)` either way and returns
/// whether it succeeded (Steam keeps the list itself, so there is nothing to wait for).
fn read_friends_list(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let user = user_arg(c);
    let ok = signed_in(c, user)?;
    if let Some(this) = c.this {
        crate::world::steam_sessions::fire_all(c.vm, this, "ReadFriendsDelegates", vec![Value::Bool(ok)])?;
    }
    Ok(Value::Bool(ok))
}

/// `EPersonaState.k_EPersonaStateAway`.
const PERSONA_AWAY: i32 = 3;

/// `GetFriendsList(LocalUserNum, out Friends, Count, StartingAt)` (decision 2026-12-14-09), in our words from the
/// executable: the player's regular friends from Steam, from `StartingAt`, at most `Count` (0: all). Each
/// `OnlineFriend` gets:
/// - `UniqueId`: the Steam id; `NickName` and `FirstPartyName`: the persona name;
/// - `bIsOnline`: online and not away; `bIsPlaying`: online;
/// - `bIsPlayingThisGame`: their current game is this app; then `bShowInGame`, `SessionId` from their `SessionId`
///   rich presence, `bIsJoinable` from their `bAllowJoinViaPresence` (UNVERIFIED: the native also checks a session
///   it finds; read as "true"), and `bHasVoiceSupport` from their `bHasVoice`;
/// - `PresenceInfo`: [`status_text`] of their `presence` rich presence, when they have one.
///
/// `FriendPlatform` 0 (Steam) and `ShiftName` empty: the cross-play keys (`PlatformString`, `MyShiftId`) are SHiFT's,
/// which the host does not model. Returns true when signed in.
fn get_friends_list(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let user = user_arg(c);
    if !signed_in(c, user)? {
        return Ok(Value::Bool(false));
    }
    let Some(this) = c.this else { return Ok(Value::Bool(false)) };
    let count = int_of(Some(c.arg(2)?.clone())).unwrap_or(0).max(0) as usize;
    let start = int_of(Some(c.arg(3)?.clone())).unwrap_or(0).max(0) as usize;
    let Some(client) = crate::steam::client() else { return Ok(Value::Bool(false)) };
    let app = 49520u32;
    let mut friends: Vec<ow_steam::Friend> = client.friends().into_iter().skip(start).collect();
    if count > 0 {
        friends.truncate(count);
    }
    // The element type of the out array: `OnlineSubsystem.OnlineFriend`.
    let ty = c.vm.space.classes.struct_by_path("Engine.OnlineSubsystem.OnlineFriend").ok_or_else(|| bad("OnlineFriend is not loaded".into()))?;
    let id_class = vm_struct(c.vm, "Engine.OnlineSubsystem.UniqueNetId")?;
    let mut out = Vec::with_capacity(friends.len());
    for f in &friends {
        let online = f.state != 0;
        let this_game = f.playing == Some(app);
        let rp = |k: &str| if this_game { client.friend_rich_presence(f.id, k) } else { String::new() };
        let presence = rp("presence");
        let info = if presence.is_empty() { String::new() } else { status_text(c.vm, this, &presence).replace('\n', " ") };
        let Value::Struct(idz) = c.vm.space.classes.zero_value(&ow_object::layout::PropKind::Struct(id_class)) else { continue };
        let uid = with_uid(c.vm, Value::Struct(idz), f.id)?;
        let set: Vec<(&str, Value)> = vec![
            ("UniqueId", uid),
            ("NickName", Value::Str(f.name.clone().into())),
            ("FirstPartyName", Value::Str(f.name.clone().into())),
            ("PresenceInfo", Value::Str(info.into())),
            ("SessionId", Value::Str(rp("SessionId").into())),
            ("bIsOnline", Value::Bool(online && f.state != PERSONA_AWAY)),
            ("bIsPlaying", Value::Bool(online)),
            ("bIsPlayingThisGame", Value::Bool(this_game)),
            ("bShowInGame", Value::Bool(this_game)),
            ("bIsJoinable", Value::Bool(this_game && rp("bAllowJoinViaPresence").eq_ignore_ascii_case("true"))),
            ("bHasVoiceSupport", Value::Bool(this_game && rp("bHasVoice").eq_ignore_ascii_case("true"))),
        ];
        let Value::Struct(zero) = c.vm.space.classes.zero_value(&ow_object::layout::PropKind::Struct(ty)) else { continue };
        let layout = c.vm.space.classes.struct_layout(ty).ok_or_else(|| bad("no OnlineFriend layout".into()))?;
        let mut fields = zero.fields.clone();
        for (n, v) in set {
            let Some(id) = c.vm.space.names.find(n) else { continue };
            if let Some((i, _)) = layout.field(id) {
                fields[i as usize] = v;
            }
        }
        out.push(Value::structure(ty, fields));
    }
    c.set_out(1, Value::array(out))?;
    Ok(Value::Bool(true))
}

fn vm_struct(vm: &Vm, path: &str) -> Result<ow_object::ids::StructId, VmError> {
    vm.space.classes.struct_by_path(path).ok_or_else(|| bad(format!("{path} is not loaded")))
}

/// `UnlockAchievement(LocalUserNum, AchievementId)` (decision 2026-12-14-17), in our words from the executable:
/// - Nothing happens unless Steam is up and `LocalUserNum` is the signed-in player.
/// - The Steam name is the `AchievementName` of the `AchievementMappings` entry whose `Id` is the id; with no
///   mappings at all (the installed configuration declares none) it is `Achievement_<id>`. With mappings but none
///   for the id, nothing happens.
/// - Already unlocked on Steam: nothing more.
/// - Otherwise Steam's `SetAchievement`, then `StoreStats`. A failed set or store calls the
///   `AchievementDelegates` with false at once. A started store leaves them to Steam's "stats stored" callback,
///   which the host does not receive yet: they are called with true at once instead (UNVERIFIED timing).
///
/// The host writes to the player's Steam account only when `steam.achievements = true` in its settings file
/// (`crate::settings::steam_achievements`); otherwise the unlock is reported and not sent. The return value is
/// true when the unlock was sent (UNVERIFIED: the executable's wrapper passes on what the call leaves in a register).
fn unlock_achievement(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let Some(this) = c.this else { return Ok(Value::Bool(false)) };
    let user = user_arg(c);
    let id = match c.arg(1)? {
        Value::Int(i) => *i,
        Value::Byte(b) => i32::from(*b),
        _ => return Ok(Value::Bool(false)),
    };
    let Some(client) = crate::steam::client() else { return Ok(Value::Bool(false)) };
    if !signed_in(c, user)? {
        return Ok(Value::Bool(false));
    }
    let name = achievement_name(c.vm, this, id);
    let Some(name) = name.filter(|n| !n.is_empty()) else {
        println!("steam achievement {id}: no mapping names it; nothing sent");
        return Ok(Value::Bool(false));
    };
    match client.achievement(&name) {
        Some(true) => {
            println!("steam achievement {id} ({name}): already unlocked");
            return Ok(Value::Bool(false));
        }
        Some(false) => {}
        None => {
            let names = client.achievement_names();
            println!(
                "steam achievement {id} ({name}): Steam does not know it ({} achievements known{}); nothing sent",
                names.len(),
                names.first().map(|n| format!(", the first {n}")).unwrap_or_default()
            );
            return Ok(Value::Bool(false));
        }
    }
    if !crate::settings::steam_achievements() {
        println!("steam achievement {id} ({name}): reached, not sent (steam.achievements is off in the host settings)");
        return Ok(Value::Bool(false));
    }
    let (set, stored) = client.unlock_achievement(&name);
    println!("steam achievement {id} ({name}): unlock sent (set {set}, store {stored})");
    crate::world::steam_sessions::fire_all(c.vm, this, "AchievementDelegates", vec![Value::Bool(set && stored)])?;
    Ok(Value::Bool(set && stored))
}

/// The class's `AchievementMappings` entries (empty: the installed configuration declares none).
fn achievement_mappings(vm: &Vm, this: ObjRef) -> Vec<Value> {
    match crate::inventory::world_items::read(vm, this, "AchievementMappings") {
        Some(Value::Array(a)) => a.iter().cloned().collect(),
        _ => Vec::new(),
    }
}

/// A mapping entry's `AchievementName`.
fn mapping_name(vm: &Vm, m: &Value) -> String {
    match crate::inventory::world_items::field(vm, m, "AchievementName") {
        Some(Value::Name(n)) => vm.space.names.text(n).to_string(),
        Some(Value::Str(s)) => s.to_string(),
        _ => String::new(),
    }
}

/// Achievement `id`'s Steam name ([`unlock_achievement`]): the mapping's, or `Achievement_<id>` with no mappings;
/// `None` with mappings but none for `id`.
fn achievement_name(vm: &Vm, this: ObjRef, id: i32) -> Option<String> {
    let mappings = achievement_mappings(vm, this);
    if mappings.is_empty() {
        return Some(format!("Achievement_{}", id as u32));
    }
    mappings
        .iter()
        .find(|m| matches!(crate::inventory::world_items::field(vm, m, "Id"), Some(Value::Int(x)) if x == id))
        .map(|m| mapping_name(vm, m))
}

/// `OnlineEnumerationReadState` values the subsystem keeps in `UserStatsReceivedState`.
const READ_DONE: u8 = 2;

fn int_arg(c: &NativeCall<'_>, i: usize) -> i32 {
    match c.arg(i) {
        Ok(Value::Int(v)) => *v,
        Ok(Value::Byte(b)) => i32::from(*b),
        _ => 0,
    }
}

/// `ReadAchievements(LocalUserNum, TitleId, bShouldReadText, bShouldReadImages)` (decision 2026-12-14-18), in our
/// words from the executable: false unless Steam is up and `LocalUserNum` is the signed-in player. When the player's
/// stats were never asked for, it marks `UserStatsReceivedState` in progress, asks Steam for them and returns true;
/// Steam's "stats received" callback then marks them read and calls the `AchievementReadDelegates` with the title id.
/// When they were asked for already, it calls those delegates at once and returns true. The Steam library the host
/// ships fetches the stats by itself at start-up, so the host marks them read and calls the delegates at once
/// (UNVERIFIED timing for the first call).
fn read_achievements(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let Some(this) = c.this else { return Ok(Value::Bool(false)) };
    let user = user_arg(c);
    let title = int_arg(c, 1);
    if crate::steam::client().is_none() || !signed_in(c, user)? {
        return Ok(Value::Bool(false));
    }
    let class = c.vm.space.heap.get(this)?.class;
    if let Some(p) = c.vm.space.prop(class, "UserStatsReceivedState") {
        c.vm.space.write(this, PropAddr::scalar(p), Value::Byte(READ_DONE))?;
    }
    crate::world::steam_sessions::fire_all(c.vm, this, "AchievementReadDelegates", vec![Value::Int(title)])?;
    Ok(Value::Bool(true))
}

/// `GetAchievements(LocalUserNum, out Achievements, TitleId)` (decision 2026-12-14-18), in our words from the
/// executable: the list is emptied; unless Steam is up and `LocalUserNum` is the signed-in player it returns 0
/// (not started). Otherwise it returns `UserStatsReceivedState`, and when that is 2 (done) fills the list first.
/// With no mappings it walks `Achievement_1`, `Achievement_2`, ... and stops at the first one Steam gives no display
/// name for; each entry's `Id` is that number. With mappings it walks them in order (`Id` is the entry's index).
/// Each entry: `AchievementName` and `Description` from Steam's display attributes `name` and `desc`, and both
/// `bWasAchievedOnline` and `bWasAchievedOffline` when Steam has it unlocked. The executable also makes the icon
/// texture (`Image`); the host leaves it None (UNVERIFIED stand-in). `HowTo`, `MonetaryValue` and `bIsSecret` are
/// not written.
fn get_achievements(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let Some(this) = c.this else { return Ok(Value::Byte(0)) };
    let user = user_arg(c);
    c.set_out(1, Value::Array(Rc::new(Vec::new())))?;
    let Some(client) = crate::steam::client() else { return Ok(Value::Byte(0)) };
    if !signed_in(c, user)? {
        return Ok(Value::Byte(0));
    }
    let state = match crate::inventory::world_items::read(c.vm, this, "UserStatsReceivedState") {
        Some(Value::Byte(b)) => b,
        _ => 0,
    };
    if state != READ_DONE {
        return Ok(Value::Byte(state));
    }
    let Some(ty) = c.vm.space.classes.struct_by_path("Engine.OnlineSubsystem.AchievementDetails") else {
        return Err(VmError::Script { function: "OnlineSubsystemSteamworks.GetAchievements".into(), message: "no AchievementDetails struct".into() });
    };
    let template = c.vm.space.classes.struct_defaults(ty).map_err(|e| VmError::Script {
        function: "OnlineSubsystemSteamworks.GetAchievements".into(),
        message: e.to_string(),
    })?;
    let mappings = achievement_mappings(c.vm, this);
    let names: Vec<(i32, String)> = if mappings.is_empty() {
        (1..=1000).map(|i| (i, format!("Achievement_{i}"))).collect()
    } else {
        mappings.iter().enumerate().map(|(i, m)| (i as i32, mapping_name(c.vm, m))).collect()
    };
    let mut out = Vec::new();
    for (id, name) in names {
        let shown = client.achievement_display(&name, "name");
        if shown.is_empty() {
            break;
        }
        let achieved = client.achievement(&name) == Some(true);
        let mut entry = template.clone();
        let set = |vm: &Vm, e: &mut Value, f: &str, v: Value| {
            let _ = crate::inventory::world_items::set_field(vm, e, f, v);
        };
        set(c.vm, &mut entry, "Id", Value::Int(id));
        set(c.vm, &mut entry, "AchievementName", Value::Str(shown.as_str().into()));
        set(c.vm, &mut entry, "Description", Value::Str(client.achievement_display(&name, "desc").as_str().into()));
        if achieved {
            set(c.vm, &mut entry, "bWasAchievedOnline", Value::Bool(true));
            set(c.vm, &mut entry, "bWasAchievedOffline", Value::Bool(true));
        }
        out.push(entry);
    }
    c.set_out(1, Value::Array(Rc::new(out)))?;
    Ok(Value::Byte(state))
}

/// `ShowAchievementsUI(LocalUserNum)` (decision 2026-12-14-18), in our words from the executable: when Steam is up
/// and `LocalUserNum` is the signed-in player, opens the Steam overlay's "achievements" page for the player's own
/// Steam id and returns true; otherwise false.
fn show_achievements_ui(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let user = user_arg(c);
    let Some(client) = crate::steam::client() else { return Ok(Value::Bool(false)) };
    if !signed_in(c, user)? {
        return Ok(Value::Bool(false));
    }
    client.open_own_overlay("achievements");
    Ok(Value::Bool(true))
}

/// `DisplayAchievementProgress(AchievementId, ProgressCount, MaxProgress)` (decision 2026-12-14-18), in our words
/// from the executable: when Steam is up, the achievement's Steam name (as [`unlock_achievement`] finds it) and
/// Steam's `IndicateAchievementProgress` with the two counts. It shows Steam's pop-up and writes nothing to the
/// account. The return value is UNVERIFIED (the wrapper passes on what the call leaves in a register): true when
/// Steam took it.
fn display_achievement_progress(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let Some(this) = c.this else { return Ok(Value::Bool(false)) };
    let (id, current, max) = (int_arg(c, 0), int_arg(c, 1), int_arg(c, 2));
    let Some(client) = crate::steam::client() else { return Ok(Value::Bool(false)) };
    let Some(name) = achievement_name(c.vm, this, id).filter(|n| !n.is_empty()) else { return Ok(Value::Bool(false)) };
    let ok = client.indicate_achievement_progress(&name, current.max(0) as u32, max.max(0) as u32);
    println!("steam achievement {id} ({name}): progress {current} of {max} shown ({ok})");
    Ok(Value::Bool(ok))
}
