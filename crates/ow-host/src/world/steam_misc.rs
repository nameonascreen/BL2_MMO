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

pub fn register(vm: &mut Vm) -> Result<(), VmError> {
    const S: &str = "OnlineSubsystemSteamworks.";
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
