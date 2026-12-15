//! BL2_MMO fork (decision 2026-12-14-09): the small Steamworks natives, each as read from the executable (Ghidra,
//! listings under ignored `local/`). AI-assisted (Claude Code). The exec wrapper of each calls one virtual of the
//! subsystem; what that virtual does is written beside its binding, in our words.
//!
//! Three things the original has that the host does not, which decide several answers here:
//! - **A voice engine** (the subsystem's voice interface): absent, so nothing has a headset, nobody talks and nothing
//!   is muted, as the original answers when its voice engine is missing.
//! - **SHiFT** (Gearbox's account service, which the 2019+ builds added): its overlay pages, cross-play, friend sync
//!   and blocking go through it. Absent, so the overlay calls do nothing and return true (as the original's do once
//!   they hand the page to SHiFT), and its flags are false.
//! - **Speech recognition**: needs the voice engine; fails.

use std::rc::Rc;

use ow_object::value::Value;
use ow_vm::api::{NativeCall, Vm};
use ow_vm::error::VmError;

/// The Steam id in a `UniqueNetId` argument (`Uid.A` low, `Uid.B` high).
pub fn uid_arg(c: &NativeCall<'_>, i: usize) -> Option<u64> {
    let v = c.arg(i).ok()?.clone();
    let Value::Struct(s) = v else { return None };
    let layout = c.vm.space.classes.struct_layout(s.ty)?;
    let (at, _) = layout.field(c.vm.space.names.find("Uid")?)?;
    let Value::Struct(q) = s.fields.get(at as usize)? else { return None };
    let ql = c.vm.space.classes.struct_layout(q.ty)?;
    let a = ql.field(c.vm.space.names.find("A")?)?.0;
    let b = ql.field(c.vm.space.names.find("B")?)?.0;
    let (Some(Value::Int(a)), Some(Value::Int(b))) = (q.fields.get(a as usize), q.fields.get(b as usize)) else { return None };
    Some(u64::from(*a as u32) | (u64::from(*b as u32) << 32))
}

fn reg(vm: &mut Vm, key: &str, v: Value) -> Result<(), VmError> {
    vm.register_native(key, Rc::new(move |_c: &mut NativeCall<'_>| Ok(v.clone())))
}

/// A `UniqueNetId` value's 64-bit id (`Uid.A` low, `Uid.B` high).
fn uid_of(vm: &Vm, v: &Value) -> Option<u64> {
    let Value::Struct(s) = v else { return None };
    let layout = vm.space.classes.struct_layout(s.ty)?;
    let (at, _) = layout.field(vm.space.names.find("Uid")?)?;
    let Value::Struct(q) = s.fields.get(at as usize)? else { return None };
    let ql = vm.space.classes.struct_layout(q.ty)?;
    let a = ql.field(vm.space.names.find("A")?)?.0;
    let b = ql.field(vm.space.names.find("B")?)?.0;
    let (Some(Value::Int(a)), Some(Value::Int(b))) = (q.fields.get(a as usize), q.fields.get(b as usize)) else { return None };
    Some(u64::from(*a as u32) | (u64::from(*b as u32) << 32))
}

/// `v` (a `UniqueNetId`) with its id set to `id`.
fn with_uid(vm: &Vm, v: &Value, id: u64) -> Option<Value> {
    let Value::Struct(s) = v else { return None };
    let layout = vm.space.classes.struct_layout(s.ty)?;
    let (at, _) = layout.field(vm.space.names.find("Uid")?)?;
    let Value::Struct(q) = s.fields.get(at as usize)? else { return None };
    let ql = vm.space.classes.struct_layout(q.ty)?;
    let a = ql.field(vm.space.names.find("A")?)?.0;
    let b = ql.field(vm.space.names.find("B")?)?.0;
    let mut q = q.clone();
    let qf = &mut Rc::make_mut(&mut q).fields;
    *qf.get_mut(a as usize)? = Value::Int(id as u32 as i32);
    *qf.get_mut(b as usize)? = Value::Int((id >> 32) as u32 as i32);
    let mut s = s.clone();
    *Rc::make_mut(&mut s).fields.get_mut(at as usize)? = Value::Struct(q);
    Some(Value::Struct(s))
}

/// Whether `LocalUserNum` (argument `i`) is the subsystem's signed-in player.
fn is_signed_in_user(c: &NativeCall<'_>, i: usize) -> bool {
    let user = match c.arg(i) {
        Ok(Value::Byte(b)) => i32::from(*b),
        Ok(Value::Int(n)) => *n,
        _ => return false,
    };
    let Some(this) = c.this else { return false };
    let status = matches!(crate::inventory::world_items::read(c.vm, this, "LoggedInStatus"), Some(Value::Byte(2)));
    let num = matches!(crate::inventory::world_items::read(c.vm, this, "LoggedInPlayerNum"), Some(Value::Int(n)) if n == user);
    status && num
}

/// `IsFriend(LocalUserNum, PlayerId)` (decision 2026-12-14-19), in our words from the executable: false unless Steam
/// is up, `LocalUserNum` is the signed-in player and the player is logged in. An id with the top bit of its high
/// half set is not a Steam id: the executable asks its SHiFT friend list, which the host does not have (false,
/// UNVERIFIED stand-in). Otherwise Steam's friend relationship is "friend" (3).
fn is_friend(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let Some(client) = crate::steam::client() else { return Ok(Value::Bool(false)) };
    if !is_signed_in_user(c, 0) || !client.logged_on() {
        return Ok(Value::Bool(false));
    }
    let Some(id) = uid_arg(c, 1) else { return Ok(Value::Bool(false)) };
    Ok(Value::Bool(id & (1 << 63) == 0 && client.is_friend(id)))
}

/// `AreAnyFriends(LocalUserNum, out Query)` (decision 2026-12-14-19): each `FriendsQuery` entry whose `UniqueId` is
/// a friend (as [`is_friend`]) gets `bIsFriend` set; others are left as they are. The return value is not set by the
/// executable for a non-empty query (UNVERIFIED): true when the query had entries, false for an empty one.
fn are_any_friends(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let Value::Array(list) = c.arg(1)?.clone() else { return Ok(Value::Bool(false)) };
    if list.is_empty() {
        return Ok(Value::Bool(false));
    }
    let client = crate::steam::client();
    let ok = client.is_some_and(|cl| cl.logged_on()) && is_signed_in_user(c, 0);
    let mut out = Vec::with_capacity(list.len());
    for entry in list.iter() {
        let mut e = entry.clone();
        let id = crate::inventory::world_items::field(c.vm, entry, "UniqueId").and_then(|u| uid_of(c.vm, &u));
        if ok && let (Some(cl), Some(id)) = (client, id) && id & (1 << 63) == 0 && cl.is_friend(id) {
            let _ = crate::inventory::world_items::set_field(c.vm, &mut e, "bIsFriend", Value::Bool(true));
        }
        out.push(e);
    }
    c.set_out(1, Value::Array(Rc::new(out)))?;
    Ok(Value::Bool(true))
}

/// `UniqueNetIdToPlayerName(PlayerId)` (decision 2026-12-14-19): Steam's persona name for the id when Steam is up,
/// else "".
fn unique_net_id_to_player_name(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let name = match (crate::steam::client(), uid_arg(c, 0)) {
        (Some(cl), Some(id)) => cl.persona_name_of(id),
        _ => String::new(),
    };
    Ok(Value::Str(name.as_str().into()))
}

/// `Int64ToUniqueNetId(UniqueNetIdString, out NetId)` (decision 2026-12-14-19): an empty string is false; otherwise
/// the string read as a signed decimal 64-bit number (as the C library's `_wtoi64`: leading spaces and sign, then
/// digits up to the first other character; 0 when there are none) is the id, and true.
fn int64_to_unique_net_id(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let text = match c.arg(0)? {
        Value::Str(s) => s.to_string(),
        _ => String::new(),
    };
    if text.is_empty() {
        return Ok(Value::Bool(false));
    }
    let id = wtoi64(&text) as u64;
    let current = c.arg(1)?.clone();
    if let Some(v) = with_uid(c.vm, &current, id) {
        c.set_out(1, v)?;
    }
    Ok(Value::Bool(true))
}

/// The C library's `_wtoi64`: leading white space, an optional sign, then decimal digits up to the first other
/// character (wrapping on overflow, as the 64-bit arithmetic does).
fn wtoi64(s: &str) -> i64 {
    let t = s.trim_start();
    let (neg, digits) = match t.as_bytes().first() {
        Some(b'-') => (true, &t[1..]),
        Some(b'+') => (false, &t[1..]),
        _ => (false, t),
    };
    let mut v: i64 = 0;
    for b in digits.bytes().take_while(u8::is_ascii_digit) {
        v = v.wrapping_mul(10).wrapping_add(i64::from(b - b'0'));
    }
    if neg { v.wrapping_neg() } else { v }
}

/// `ShowProfileUI(LocalUserNum, SubURL, PlayerId)` (decision 2026-12-14-19), in our words from the executable: when
/// Steam is up and `LocalUserNum` is the signed-in player, opens the overlay's web browser at
/// `http://steamcommunity.com/profiles/<id>/` (the player's own id when `PlayerId` is zero), with `SubURL` added when
/// every character of it is a letter (A-Z, a-z, or 0xC0-0xFF and three more Latin-1 letters), a digit, or one of
/// `_ ? = : \ /`. The return value is not set by the executable (UNVERIFIED): true when the page was opened.
fn show_profile_ui(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let Some(client) = crate::steam::client() else { return Ok(Value::Bool(false)) };
    if !is_signed_in_user(c, 0) {
        return Ok(Value::Bool(false));
    }
    let id = uid_arg(c, 2).filter(|i| *i != 0).unwrap_or_else(|| client.steam_id());
    let sub = match c.arg(1)? {
        Value::Str(s) => s.to_string(),
        _ => String::new(),
    };
    let mut url = format!("http://steamcommunity.com/profiles/{}/", id as i64);
    if !sub.is_empty() && sub.chars().all(profile_url_char) {
        url.push_str(&sub);
    }
    client.open_overlay_web_page(&url);
    Ok(Value::Bool(true))
}

/// The characters `ShowProfileUI` lets through in its sub-URL (module notes).
fn profile_url_char(ch: char) -> bool {
    let u = ch as u32;
    (0x41..=0x5a).contains(&u)
        || (0x61..=0x7a).contains(&u)
        || (0xc0..=0xff).contains(&u)
        || [0x9f, 0x8c, 0x9c].contains(&u)
        || ch.is_ascii_digit()
        || "_?=:\\/".contains(ch)
}

/// `GetCountryString()` (decision 2026-12-14-19): Steam's IP country code when Steam is up, else "".
fn get_country_string(_c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let s = crate::steam::client().map(|cl| cl.ip_country()).unwrap_or_default();
    Ok(Value::Str(s.as_str().into()))
}

/// `OnlineEnumerationReadState` values kept in `DLCListCache.ReadState`.
const READ_IN_PROGRESS: u8 = 1;
const READ_FAILED: u8 = 3;

/// `ReadDownloadableContentList(LocalUserNum, TitleId)` (decision 2026-12-14-23), in our words from the executable:
/// for the signed-in player, a read already in progress returns false and does nothing. Otherwise the native starts an
/// online request for the store's offers (Gearbox's marketplace service, keyed by app and language); when that
/// starts, the read is in progress and it returns true, and the completion delegates run when it ends. When it cannot
/// start, or for another player, it marks the read failed, calls `DLCListCache.ReadCompleteDelegates` with false and
/// returns false. The host has no marketplace service, so it always takes the failure path (UNVERIFIED stand-in:
/// the request itself is not modelled).
fn read_downloadable_content_list(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let Some(this) = c.this else { return Ok(Value::Bool(false)) };
    let Some(Value::Struct(cache)) = crate::inventory::world_items::read(c.vm, this, "DLCListCache") else {
        return Ok(Value::Bool(false));
    };
    let mut cache = Value::Struct(cache);
    let state = match crate::inventory::world_items::field(c.vm, &cache, "ReadState") {
        Some(Value::Byte(b)) => b,
        _ => 0,
    };
    if is_signed_in_user(c, 0) && state == READ_IN_PROGRESS {
        return Ok(Value::Bool(false));
    }
    if is_signed_in_user(c, 0) {
        let _ = crate::inventory::world_items::set_field(c.vm, &mut cache, "ReadState", Value::Byte(READ_FAILED));
        let class = c.vm.space.heap.get(this)?.class;
        if let Some(p) = c.vm.space.prop(class, "DLCListCache") {
            c.vm.space.write(this, ow_object::ids::PropAddr::scalar(p), cache.clone())?;
        }
    }
    let delegates = match crate::inventory::world_items::field(c.vm, &cache, "ReadCompleteDelegates") {
        Some(Value::Array(a)) => a.iter().cloned().collect::<Vec<_>>(),
        _ => Vec::new(),
    };
    crate::world::steam_sessions::fire_list(c.vm, this, &delegates, vec![Value::Bool(false)])?;
    Ok(Value::Bool(false))
}

/// `GetDownloadableContentList(LocalUserNum, out Content)` (decision 2026-12-14-23): the executable fills the list
/// only for the signed-in player once the read is done; the host's read never completes (above), so the list stays
/// as it is and the answer is the return type's zero (UNVERIFIED).
fn get_downloadable_content_list(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let kind = c.vm.function(c.function).and_then(|d| d.result.as_ref()).map(|r| r.kind.clone());
    Ok(kind.map(|k| c.vm.space.classes.zero_value(&k)).unwrap_or(Value::None))
}

/// The per-controller counts `SetNumCrossTitleSaveGames` / `GetNumCrossTitleSaveGames` keep (the executable keeps
/// one process-wide int per controller).
#[derive(Default)]
pub struct CrossTitleCounts(pub std::collections::BTreeMap<i32, i32>);

fn cross_title_counts(vm: &mut Vm) -> Result<std::rc::Rc<std::cell::RefCell<CrossTitleCounts>>, VmError> {
    if let Some(c) = vm.service::<CrossTitleCounts>() {
        return Ok(c);
    }
    vm.add_service(CrossTitleCounts::default())
}

fn int_of(c: &NativeCall<'_>, i: usize) -> i32 {
    match c.arg(i) {
        Ok(Value::Int(n)) => *n,
        Ok(Value::Byte(b)) => i32::from(*b),
        _ => 0,
    }
}

/// `WillowSaveGameManager.BeginCountNumCrossTitleSaveGames(ControllerId, ...)` (decision 2026-12-14-24), in our words
/// from the executable: it lists the controller's saves of the other title (the first Borderlands, for the Player
/// Loyalty Rewards), stores their number as the controller's count and marks the count done; the manager then calls
/// its `OnCountNumCrossTitleSaveGamesComplete` delegate on a following frame. How the listing finds those saves (a
/// further virtual) was not traced, so the host counts 0 (UNVERIFIED stand-in) and calls the delegate on the next
/// frame ([`crate::world::deferred`]).
fn begin_count_cross_title(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let Some(me) = c.this else { return Ok(Value::None) };
    let controller = int_of(c, 0);
    cross_title_counts(c.vm)?.borrow_mut().0.insert(controller, 0);
    crate::world::deferred::later(c.vm, move |vm| {
        let Some(Value::Delegate(Some(d))) = crate::inventory::world_items::read(vm, me, "__OnCountNumCrossTitleSaveGamesComplete__Delegate") else {
            return Ok(());
        };
        crate::world::steam_sessions::fire_list(vm, me, &[Value::Delegate(Some(d))], Vec::new()).map(|_| ())
    })?;
    Ok(Value::None)
}

pub fn register(vm: &mut Vm) -> Result<(), VmError> {
    const S: &str = "OnlineSubsystemSteamworks.";
    vm.register_native("WillowSaveGameManager.BeginCountNumCrossTitleSaveGames(byte,int)", Rc::new(begin_count_cross_title))?;
    vm.register_native(
        "WillowSaveGameManager.GetNumCrossTitleSaveGames(byte)",
        Rc::new(|c: &mut NativeCall<'_>| {
            let k = int_of(c, 0);
            Ok(Value::Int(cross_title_counts(c.vm)?.borrow().0.get(&k).copied().unwrap_or(0)))
        }),
    )?;
    vm.register_native(
        "WillowSaveGameManager.SetNumCrossTitleSaveGames(byte,int)",
        Rc::new(|c: &mut NativeCall<'_>| {
            let (k, n) = (int_of(c, 0), int_of(c, 1));
            cross_title_counts(c.vm)?.borrow_mut().0.insert(k, n);
            Ok(Value::None)
        }),
    )?;
    vm.register_native(&format!("{S}ReadDownloadableContentList(byte,int)"), Rc::new(read_downloadable_content_list))?;
    vm.register_native(&format!("{S}GetDownloadableContentList(byte,array)"), Rc::new(get_downloadable_content_list))?;
    vm.register_native(&format!("{S}IsFriend(byte,uniquenetid)"), Rc::new(is_friend))?;
    vm.register_native(&format!("{S}AreAnyFriends(byte,array)"), Rc::new(are_any_friends))?;
    vm.register_native(&format!("{S}UniqueNetIdToPlayerName(uniquenetid)"), Rc::new(unique_net_id_to_player_name))?;
    vm.register_native(&format!("{S}Int64ToUniqueNetId(string,uniquenetid)"), Rc::new(int64_to_unique_net_id))?;
    vm.register_native(&format!("{S}ShowProfileUI(byte,string,uniquenetid)"), Rc::new(show_profile_ui))?;
    vm.register_native(&format!("{S}GetCountryString()"), Rc::new(get_country_string))?;
    let t = Value::Bool(true);
    let f = Value::Bool(false);
    // Voice (no voice engine): no headset, nobody talking, nobody muted; starting or stopping networked voice and
    // (un)registering a remote talker or muting changes nothing the script reads.
    for k in [
        "IsHeadsetPresent(byte)",
        "IsLocalPlayerTalking(byte)",
        "IsRemotePlayerTalking(uniquenetid)",
        "IsMuted(byte,uniquenetid)",
        "RegisterRemoteTalker(uniquenetid)",
        "UnregisterRemoteTalker(uniquenetid)",
        "MuteRemoteTalker(byte,uniquenetid,bool)",
        "UnmuteRemoteTalker(byte,uniquenetid,bool)",
        "SetRemoteTalkerPriority(byte,uniquenetid,int)",
        "StartSpeechRecognition(byte)",
        "StopSpeechRecognition(byte)",
        "GetRecognitionResults(byte,array)",
        "SelectVocabulary(byte,int)",
        "SetSpeechRecognitionObject(byte,object)",
    ] {
        reg(vm, &format!("{S}{k}"), f.clone())?;
    }
    for k in ["StartNetworkedVoice(byte)", "StopNetworkedVoice(byte)", "SetVoiceVolume(byte,float)", "NotifyVOIPPlaybackFinished(object)", "DumpSteamworksSessionState()", "FreeStats(object)"] {
        reg(vm, &format!("{S}{k}"), Value::None)?;
    }
    // `RegisterLocalTalker` / `UnregisterLocalTalker`: register with the voice engine (none here), then with Steam set
    // the rich presence `bHasVoice`: "FALSE" on register (as read; the voice engine's own state is not reported there),
    // and on unregister "TRUE"/"FALSE" by whether the talker was registered. Without a voice engine: "FALSE", and the
    // register call reports failure.
    vm.register_native(
        &format!("{S}RegisterLocalTalker(byte)"),
        Rc::new(|_c: &mut NativeCall<'_>| {
            if let Some(cl) = crate::steam::client() {
                cl.set_rich_presence("bHasVoice", "FALSE");
            }
            Ok(Value::Bool(false))
        }),
    )?;
    vm.register_native(
        &format!("{S}UnregisterLocalTalker(byte)"),
        Rc::new(|_c: &mut NativeCall<'_>| {
            if let Some(cl) = crate::steam::client() {
                cl.set_rich_presence("bHasVoice", "FALSE");
            }
            Ok(Value::Bool(false))
        }),
    )?;
    // Steam overlay pages (`ISteamFriends::ActivateGameOverlay*`), for the signed-in player.
    vm.register_native(
        &format!("{S}ShowFriendsUI(byte)"),
        Rc::new(|_c: &mut NativeCall<'_>| {
            crate::steam::client().map(|cl| cl.open_overlay("Friends"));
            Ok(Value::Bool(crate::steam::client().is_some()))
        }),
    )?;
    vm.register_native(
        &format!("{S}ShowPlayersUI(byte)"),
        Rc::new(|_c: &mut NativeCall<'_>| {
            crate::steam::client().map(|cl| cl.open_overlay("Players"));
            Ok(Value::Bool(crate::steam::client().is_some()))
        }),
    )?;
    // `ShowFriendsInviteUI` / `ShowFeedbackUI(LocalUserNum, Id)`: the overlay at the user's Steam profile.
    for k in ["ShowFriendsInviteUI(byte,uniquenetid)", "ShowFeedbackUI(byte,uniquenetid)"] {
        vm.register_native(
            &format!("{S}{k}"),
            Rc::new(|c: &mut NativeCall<'_>| {
                let (Some(cl), Some(id)) = (crate::steam::client(), uid_arg(c, 1)) else { return Ok(Value::Bool(false)) };
                cl.open_overlay_to_user("steamid", id);
                Ok(Value::Bool(true))
            }),
        )?;
    }
    // `ShowMessagesUI`: the overlay at a user the subsystem keeps (its source was not traced): not opened, UNVERIFIED.
    reg(vm, &format!("{S}ShowMessagesUI(byte)"), f.clone())?;
    // `ShowContentMarketplaceUI(LocalUserNum, Category, OfferId)`: the overlay's store page of `OfferId`, or of an app
    // the subsystem keeps when 0 (not traced: the game's own page here, UNVERIFIED).
    vm.register_native(
        &format!("{S}ShowContentMarketplaceUI(byte,int,int)"),
        Rc::new(|c: &mut NativeCall<'_>| {
            let Some(cl) = crate::steam::client() else { return Ok(Value::Bool(false)) };
            let offer = match c.arg(2)? {
                Value::Int(i) if *i != 0 => *i as u32,
                _ => 49520,
            };
            cl.open_overlay_to_store(offer);
            Ok(Value::Bool(true))
        }),
    )?;
    // SHiFT overlay pages and SHiFT-backed answers (module notes).
    for k in [
        "ShowOverlayAchievements()",
        "ShowOverlayBlocked()",
        "ShowOverlayFriends()",
        "ShowOverlayIdentity()",
        "ShowOverlayInvitations()",
        "ShowOverlayNameEntry()",
        "ShowOverlayPlayerSearch()",
        "ShowOverlayRecentlyMet()",
        "ShowOverlayWelcome()",
        "ShowCrossplayToggle()",
        "ShowFriendSyncToggle()",
        "CloseOverlay()",
        "ShowInviteUI(byte,string)",
        "ShowGamerCardUI(byte,uniquenetid)",
        "SetBifrostSelfAvailability(bool)",
        "BlockUser(uniquenetid)",
        "RegisterHostStatGuid(string)",
        "RegisterStatGuid(uniquenetid,string)",
    ] {
        reg(vm, &format!("{S}{k}"), t.clone())?;
    }
    for k in [
        "HasCrossplayEnabled()",
        "HasFriendSyncEnabled()",
        "NetIdIsBlockedForLocalUser(uniquenetid)",
        "HasPendingShiftFriendInviteFromUser(uniquenetid)",
        // Read as returning false with nothing done:
        "Logout(byte)",
        "ShowLoginUI(bool,int,bool)",
        "CreateOnlineAccount(string,string,string,string)",
        "AddFriendByName(byte,string,string)",
        "AcceptFriendInvite(byte,uniquenetid)",
        "DenyFriendInvite(byte,uniquenetid)",
        "UnlockGamerPicture(byte,int)",
        "IsDeviceValid(int,int)",
        "ShowDeviceSelectionUI(byte,int,bool,bool)",
        "ShowMembershipMarketplaceUI(byte)",
    ] {
        reg(vm, &format!("{S}{k}"), f.clone())?;
    }
    // `GetClientStatGuid()`: an empty string.
    reg(vm, &format!("{S}GetClientStatGuid()"), Value::Str("".into()))?;
    // `UniqueNetIdToInt64(Id)`: the 64-bit id as unsigned decimal text.
    vm.register_native(
        &format!("{S}UniqueNetIdToInt64(uniquenetid)"),
        Rc::new(|c: &mut NativeCall<'_>| Ok(Value::Str(uid_arg(c, 0).unwrap_or(0).to_string().into()))),
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    /// Invented strings: `_wtoi64`'s reading (leading spaces, sign, digits up to the first other character).
    #[test]
    fn wtoi64_reads_as_the_c_library_does() {
        assert_eq!(super::wtoi64("12345"), 12345);
        assert_eq!(super::wtoi64("  -42abc"), -42);
        assert_eq!(super::wtoi64("+7"), 7);
        assert_eq!(super::wtoi64("x1"), 0);
        assert_eq!(super::wtoi64("1234567890123456789"), 1_234_567_890_123_456_789);
    }

    /// Invented characters: the sub-URL filter of `ShowProfileUI`.
    #[test]
    fn profile_sub_urls_keep_only_the_listed_characters() {
        assert!("games/?tab=all".chars().all(super::profile_url_char));
        assert!(!"a b".chars().all(super::profile_url_char));
        assert!(!"x&y".chars().all(super::profile_url_char));
    }
}
