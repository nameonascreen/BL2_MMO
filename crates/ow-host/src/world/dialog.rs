//! BL2_MMO fork (decision 2026-12-12-15): dialog lines played through the host's Wwise audio, and the Kismet dialog
//! action. AI-assisted (Claude Code).
//!
//! The dialog port (`ow_mission::dialog`, NATIVE_DIALOG.md) decides which line plays and when it ends: a line lasts
//! as long as its audio (plus the act's `OutputDelay`). Here the host supplies the audio. The world thread asks for a
//! line's AkEvent ([`take_requests`]); the play mode's audio bridge plays it and reports the clip's length
//! ([`report_length`]); the world ends the line when that much dialog time has passed. With no live audio (a scripted
//! or headless run) no line player is active, so a line does not start and its behavior or action finishes at
//! once: the port's rule for a Talk without an audio device.
//!
//! The Kismet action `GearboxSeqAct_TriggerDialog` (and `..Name`) follows NATIVE_DIALOG.md's note on it: it triggers
//! its event (in `Group` when set, else in the first target's own dialog groups), stays active while the event data is
//! live, then fires its output. UNVERIFIED in the running game. Subtitles are not shown (`DisplaySubtitle` is not
//! read).

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use ow_mission::dialog::{DialogSystem, Handle};
use ow_object::ids::{ObjRef, PropAddr};
use ow_object::value::Value;
use ow_vm::api::Vm;
use ow_vm::error::VmError;

static AUDIO: AtomicBool = AtomicBool::new(false);
/// (line id or -1, event name, where it plays and its attenuation radius: `None` for a 2D sound).
static REQUESTS: Mutex<Vec<(i32, String, Option<([f32; 3], f32)>)>> = Mutex::new(Vec::new());
static LENGTHS: Mutex<Vec<(i32, f64)>> = Mutex::new(Vec::new());

/// The play mode has a live audio bridge that drains [`take_requests`]: lines start from now on.
pub fn enable_audio() {
    AUDIO.store(true, Ordering::Relaxed);
}

/// A one-shot event to play now, with no line behind it (a Matinee AkEvent key, decision 2026-12-13-04): queued
/// with id -1, whose reported length is not used. Dropped when no audio bridge plays requests.
pub fn play_event(event: &str) {
    play_event_at(event, None);
}

/// [`play_event`] at a world location with its attenuation radius (decision 2026-12-13-07): the bridge pans it and
/// scales it by distance; `None` plays it 2D.
pub fn play_event_at(event: &str, at: Option<([f32; 3], f32)>) {
    if !AUDIO.load(Ordering::Relaxed) {
        return;
    }
    if let Ok(mut r) = REQUESTS.lock() {
        r.push((-1, event.to_string(), at));
    }
}

/// First id of the one-shot events whose end the world waits for (decision 2026-12-13-10): far above the dialog
/// system's line ids, which count up from 0.
pub const TRACKED_EVENT_BASE: i32 = 1 << 30;
static NEXT_TRACKED: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(TRACKED_EVENT_BASE);
static EVENT_LENGTHS: Mutex<Vec<(i32, f64)>> = Mutex::new(Vec::new());

/// [`play_event_at`] for an event whose end the caller waits for: its id, whose length [`take_event_length`] gives
/// once the audio bridge reports it; `None` when no audio bridge plays requests (nothing to wait for).
pub fn play_event_tracked(event: &str, at: Option<([f32; 3], f32)>) -> Option<i32> {
    if !AUDIO.load(Ordering::Relaxed) {
        return None;
    }
    let id = NEXT_TRACKED.fetch_add(1, Ordering::Relaxed).max(TRACKED_EVENT_BASE);
    REQUESTS.lock().ok()?.push((id, event.to_string(), at));
    Some(id)
}

/// The reported length of tracked event `id`, once (seconds; 0 when its event did not resolve).
pub fn take_event_length(id: i32) -> Option<f64> {
    let mut l = EVENT_LENGTHS.lock().ok()?;
    let i = l.iter().position(|(e, _)| *e == id)?;
    Some(l.swap_remove(i).1)
}

/// The lines and events asked for since the last call: (line id or -1, AkEvent name, location and radius). For the
/// audio bridge.
pub fn take_requests() -> Vec<(i32, String, Option<([f32; 3], f32)>)> {
    REQUESTS.lock().map(|mut r| std::mem::take(&mut *r)).unwrap_or_default()
}

/// The audio bridge played line `id` for `seconds` (0 when its event did not resolve: the line ends now).
pub fn report_length(id: i32, seconds: f64) {
    if id >= TRACKED_EVENT_BASE {
        if let Ok(mut l) = EVENT_LENGTHS.lock() {
            l.push((id, seconds));
        }
        return;
    }
    if let Ok(mut l) = LENGTHS.lock() {
        l.push((id, seconds));
    }
}

/// The world's dialog system and the lines waiting for their audio to end.
pub struct HostDialog {
    pub system: Rc<RefCell<DialogSystem>>,
    /// (line id, dialog time its audio ends; `None` until the bridge reports the length).
    pending: Vec<(i32, Option<f64>)>,
}

/// The AkEvent's name from its object path (`Package.Group.Ak_Play_X` -> `Ak_Play_X`).
fn event_name(path: &str) -> &str {
    path.rsplit('.').next().unwrap_or(path)
}

/// Keeps `system` as the world's dialog (a VM service) and gives it the host's line player.
pub fn install(vm: &mut Vm, system: Rc<RefCell<DialogSystem>>) -> Result<(), VmError> {
    if vm.service::<HostDialog>().is_some() {
        return Ok(());
    }
    if let Ok(mut d) = system.try_borrow_mut() {
        // The dialog globals (priorities, the NPC and episode groups every talker searches), found by path: the
        // port otherwise looks them up through a mission's package, and the world's dialog has none.
        match crate::loadout::find(vm, ow_mission::dialog::GLOBALS_PATH) {
            Ok(g) => {
                if let Err(e) = d.use_globals(vm, g) {
                    eprintln!("dialog: the dialog globals: {e:?}");
                }
            }
            Err(e) => eprintln!("dialog: the dialog globals: {e}"),
        }
        if std::env::var_os("OW_DIALOG_TRACE").is_some() {
            d.on_line = Some(Box::new(|line, outcome| eprintln!("dialog: line {} {} by {}: {outcome}", line.id, line.ak_event, line.talker)));
        }
        d.set_line_player(|line| {
            if !AUDIO.load(Ordering::Relaxed) || line.ak_event.is_empty() {
                return false;
            }
            if std::env::var_os("OW_DIALOG_TRACE").is_some() {
                eprintln!("dialog: line {} {} by {} ({})", line.id, line.ak_event, line.talker, line.talk_act);
            }
            match REQUESTS.lock() {
                Ok(mut r) => {
                    r.push((line.id, event_name(&line.ak_event).to_string(), None));
                    true
                }
                Err(_) => false,
            }
        });
    }
    vm.add_service(HostDialog { system, pending: Vec::new() })?;
    Ok(())
}

/// Per world step: the dialog clock moves on by `dt`, and lines whose audio has ended are told so.
pub fn tick(vm: &Vm, dt: f32) {
    let Some(host) = vm.service::<HostDialog>() else { return };
    let Ok(mut host) = host.try_borrow_mut() else { return };
    let host = &mut *host;
    let Ok(mut system) = host.system.try_borrow_mut() else { return };
    let now = system.now();
    for (id, seconds) in LENGTHS.lock().map(|mut l| std::mem::take(&mut *l)).unwrap_or_default() {
        if id < 0 {
            continue; // a Matinee event, not a line
        }
        match host.pending.iter_mut().find(|(p, _)| *p == id) {
            Some(entry) => entry.1 = Some(now + seconds.max(0.0)),
            None => host.pending.push((id, Some(now + seconds.max(0.0)))),
        }
    }
    system.tick(f64::from(dt.max(0.0)));
    let now = system.now();
    host.pending.retain(|&(id, end)| match end {
        Some(end) if now >= end => {
            system.line_ended(id);
            false
        }
        _ => true,
    });
}

/// The Kismet dialog action on activation: triggers its event and returns the event data to poll, or `None` when
/// nothing is live (the action finishes now).
pub fn kismet_trigger(vm: &mut Vm, op: ObjRef, target: Option<ObjRef>) -> Option<Handle> {
    let host = vm.service::<HostDialog>()?;
    let system = host.try_borrow().ok()?.system.clone();
    let read = |vm: &Vm, o: ObjRef, name: &str| -> Value {
        let class = vm.space.heap.get(o).map(|h| h.class).ok();
        class
            .and_then(|c| vm.space.prop(c, name))
            .and_then(|p| vm.space.read(o, PropAddr::scalar(p)).ok().cloned())
            .unwrap_or(Value::None)
    };
    let tag = read(vm, op, "EventTag");
    let group = read(vm, op, "Group");
    let name_tag_obj = read(vm, op, "NameTag");
    let mut system = system.try_borrow_mut().ok()?;
    let name_tag = DialogSystem::object_path(vm, &name_tag_obj).unwrap_or_default();
    let speaker = match target {
        Some(pawn) => {
            let body = read(vm, pawn, "BodyClass");
            match system.pawn_dialog(vm, &body) {
                Ok(d) => Some((pawn, d.name_tag.clone(), d.groups)),
                Err(e) => {
                    eprintln!("dialog: {}: the speaker's dialog groups: {e:?}", DialogSystem::object_path(vm, &Value::Object(Some(op))).unwrap_or_default());
                    None
                }
            }
        }
        None => None,
    };
    let result = system.trigger_for_kismet(
        vm,
        speaker.as_ref().map(|(p, t, g)| (*p, t.as_str(), g.as_slice())),
        &name_tag,
        &group,
        &tag,
    );
    if std::env::var_os("OW_DIALOG_TRACE").is_some() {
        eprintln!(
            "dialog: kismet {} tag {:?} group {:?} name {name_tag:?} speaker {:?} -> {result:?}, search {:?}",
            DialogSystem::object_path(vm, &Value::Object(Some(op))).unwrap_or_default(),
            DialogSystem::object_path(vm, &tag).ok(),
            DialogSystem::object_path(vm, &group).ok(),
            speaker.as_ref().map(|(_, t, g)| (t.clone(), g.len())),
            system.last_search(),
        );
    }
    match result {
        Ok(h) if system.is_active(h) => Some(h),
        Ok(_) => None,
        Err(e) => {
            eprintln!("dialog: {}: {e:?}", DialogSystem::object_path(vm, &Value::Object(Some(op))).unwrap_or_default());
            None
        }
    }
}

/// Whether the event data of a Kismet dialog action is still live.
pub fn is_active(vm: &Vm, h: Handle) -> bool {
    vm.service::<HostDialog>()
        .and_then(|host| host.try_borrow().ok().and_then(|host| host.system.try_borrow().ok().map(|s| s.is_active(h))))
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    /// Decision 2026-12-13-10: a tracked event's length goes to its own queue, taken once; a line's does not.
    #[test]
    fn tracked_event_lengths_are_kept_apart_from_lines() {
        let id = super::TRACKED_EVENT_BASE + 777_001;
        super::report_length(id, 2.5);
        assert_eq!(super::take_event_length(id), Some(2.5));
        assert_eq!(super::take_event_length(id), None);
        super::report_length(5, 1.0);
        assert_eq!(super::take_event_length(5), None);
    }

    #[test]
    fn event_names_drop_the_package_path() {
        assert_eq!(super::event_name("Pkg.Group.Ak_Play_X"), "Ak_Play_X");
        assert_eq!(super::event_name("Ak_Play_Y"), "Ak_Play_Y");
    }
}
