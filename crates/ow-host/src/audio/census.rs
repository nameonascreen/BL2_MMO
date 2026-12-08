//! Owner: lane R2-UPSTREAM (BL2_MMO fork). `ow-host --audio-census [--game DIR] [MAP]`: what the ported Wwise reader
//! and cue catalog (upstream A1, A2, F3) find in the player's install, without an audio device.
//!
//! AI-assisted (Claude Code, BL2_MMO fork). Decision: lane R2-UPSTREAM's decision file.
//!
//! Two independent counts:
//! - **Packages.** Every event name the catalog can ask for ([`crate::audio::cues::cue_candidates`] and the per-weapon
//!   lists), looked up among the `AkEvent` exports of the packages upstream scanned them from (export table only; no
//!   object is decoded). This needs no Wwise archive.
//! - **Archives.** With the base-game `.pck` archives present, each cue's winning event, the first source of its
//!   resolution decoded to PCM (frames, rate, channels, length), and one weapon's fire event the same way. Without
//!   them, the reason the store did not open.
//!
//! Names and counts only are printed (AGENTS.md rule 1); nothing is written.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use ow_assets::wwise::{SWITCH_FIRST_PERSON, WwiseAudioStore};
use ow_core::fmt::fmt_f;

use super::cues::{
    PlayAudioBridge, PlayAudioCue, WeaponFamily, WeaponManufacturerAudio, cue_candidates, cue_switches,
    weapon_equip_candidates, weapon_fire_candidates, weapon_reload_candidates,
};

/// The packages upstream's catalog names were scanned from (upstream `audio/cues.rs`, its verification note); the
/// map's own package is added.
pub const CATALOG_PACKAGES: [&str; 5] =
    ["Startup.upk", "WillowGame.upk", "Sanctuary_Dynamic.upk", "Sanctuary_Audio.upk", "GD_Siren_Streaming_SF.upk"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CensusArgs {
    pub game: PathBuf,
    pub map: String,
}

pub fn parse_args(args: &[std::ffi::OsString]) -> Result<CensusArgs, String> {
    let (mut game, mut map) = (None, None);
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let text = arg.to_str().ok_or_else(|| format!("unknown argument {}", arg.to_string_lossy()))?;
        match text {
            "--game" => {
                let v = it.next().and_then(|v| v.to_str()).ok_or("--game needs a folder")?;
                if game.replace(PathBuf::from(v)).is_some() {
                    return Err("--game given twice".into());
                }
            }
            "--audio-census" => {}
            flag if flag.starts_with("--") => return Err(format!("--audio-census takes --game and a map, not {flag}")),
            m => {
                if map.replace(m.to_string()).is_some() {
                    return Err("--audio-census takes one map".into());
                }
            }
        }
    }
    Ok(CensusArgs { game: game.ok_or("--game is required")?, map: map.unwrap_or_else(|| "Sanctuary_P".into()) })
}

/// Every event name the catalog can ask for, deduplicated.
pub fn catalog_events() -> BTreeSet<&'static str> {
    let mut out = BTreeSet::new();
    for &cue in PlayAudioCue::ALL {
        out.extend(cue_candidates(cue).iter().copied());
    }
    for family in FAMILIES {
        out.extend(weapon_equip_candidates(family).iter().copied());
        for m in MANUFACTURERS {
            out.extend(weapon_reload_candidates(family, m).iter().copied());
            for etech in [false, true] {
                out.extend(weapon_fire_candidates(family, m, etech).iter().copied());
            }
        }
    }
    out
}

const FAMILIES: [WeaponFamily; 6] = [
    WeaponFamily::Pistol,
    WeaponFamily::Smg,
    WeaponFamily::AssaultRifle,
    WeaponFamily::Shotgun,
    WeaponFamily::SniperRifle,
    WeaponFamily::Launcher,
];
const MANUFACTURERS: [WeaponManufacturerAudio; 9] = [
    WeaponManufacturerAudio::Maliwan,
    WeaponManufacturerAudio::Vladof,
    WeaponManufacturerAudio::Jakobs,
    WeaponManufacturerAudio::Hyperion,
    WeaponManufacturerAudio::Dahl,
    WeaponManufacturerAudio::Torgue,
    WeaponManufacturerAudio::Bandit,
    WeaponManufacturerAudio::Tediore,
    WeaponManufacturerAudio::Unknown,
];

/// The `AkEvent` export names of the package at `path` (by the export's class import name).
pub fn ak_event_exports(path: &Path) -> Result<BTreeSet<String>, String> {
    let package = ow_package::package::Package::load(path).map_err(|e| e.to_string())?;
    let mut out = BTreeSet::new();
    for e in &package.exports {
        if e.class != 0 && package.object(e.class).is_ok_and(|c| c.name == "AkEvent") {
            out.insert(e.name.clone());
        }
    }
    Ok(out)
}

pub fn lines(cooked: &Path, map: &str) -> Vec<String> {
    let mut out = Vec::new();
    let events = catalog_events();
    // Packages.
    let mut found: BTreeSet<String> = BTreeSet::new();
    let map_package = format!("{map}.upk");
    for name in CATALOG_PACKAGES.iter().copied().chain([map_package.as_str()]) {
        let path = ow_core::install::resolve(cooked, name).ok().flatten();
        match path.map(|p| ak_event_exports(&p)) {
            Some(Ok(set)) => {
                let hits = events.iter().filter(|e| set.contains(**e)).count();
                out.push(format!("audio census package {name}: {} AkEvent exports, {hits} catalog events", set.len()));
                found.extend(set);
            }
            Some(Err(e)) => out.push(format!("audio census package {name}: not read: {e}")),
            None => out.push(format!("audio census package {name}: not in the install")),
        }
    }
    let present = events.iter().filter(|e| found.contains(**e)).count();
    out.push(format!(
        "audio census catalog: {present} of {} event names found as AkEvent exports of those packages",
        events.len()
    ));
    let cues_named = PlayAudioCue::ALL
        .iter()
        .filter(|c| cue_candidates(**c).iter().any(|e| found.contains(*e)))
        .count();
    out.push(format!("audio census cues: {cues_named} of {} cues have a candidate event in the packages", PlayAudioCue::ALL.len()));
    // Archives.
    match WwiseAudioStore::open(cooked) {
        Err(e) => out.push(format!("audio census archives: not opened: {e} (no event resolved or decoded)")),
        Ok(store) => {
            drop(store);
            let mut bridge = PlayAudioBridge::new_headless(Some(cooked), 48_000, map);
            let mut decoded = 0usize;
            for &cue in PlayAudioCue::ALL {
                let text = decode_cue(&mut bridge, cue);
                if text.contains(" decodes to ") {
                    decoded += 1;
                }
                out.push(text);
            }
            out.push(format!("audio census archives: {decoded} of {} cues resolve and decode", PlayAudioCue::ALL.len()));
            out.push(decode_event(&bridge, "weapon fire (Vladof pistol)", weapon_fire_candidates(WeaponFamily::Pistol, WeaponManufacturerAudio::Vladof, false)));
        }
    }
    out
}

fn decode_cue(bridge: &mut PlayAudioBridge, cue: PlayAudioCue) -> String {
    if !bridge.trigger(cue) {
        return format!("audio census cue {}: unresolved", cue.label());
    }
    let Some(event) = bridge.resolved_event_name(cue) else {
        return format!("audio census cue {}: no winning event", cue.label());
    };
    decode_with(bridge, &format!("cue {}", cue.label()), event, cue_switches(cue))
}

fn decode_event(bridge: &PlayAudioBridge, what: &str, candidates: &[&'static str]) -> String {
    for &event in candidates {
        let line = decode_with(bridge, what, event, &[SWITCH_FIRST_PERSON]);
        if line.contains(" decodes to ") {
            return line;
        }
    }
    format!("audio census {what}: none of {} candidates decodes", candidates.len())
}

fn decode_with(bridge: &PlayAudioBridge, what: &str, event: &str, switches: &[u32]) -> String {
    let Some(store) = bridge.engine().store() else { return format!("audio census {what}: no store") };
    let Some(trace) = store.resolve_event_trace_with_switches(event, switches) else {
        return format!("audio census {what}: {event} resolves no source");
    };
    let Some(first) = trace.sources.first() else { return format!("audio census {what}: {event} resolves no source") };
    match store.read_wem(first).map_err(|e| e.to_string()).and_then(|w| crate::audio::decode_wem_to_pcm(&w).map_err(|e| e.to_string())) {
        Ok(clip) => format!(
            "audio census {what}: {event} ({} sources) decodes to {} frames at {} Hz, {} channels, {} s",
            trace.sources.len(),
            clip.frame_count(),
            clip.sample_rate,
            clip.channels,
            fmt_f(clip.duration_seconds(), 3)
        ),
        Err(e) => format!("audio census {what}: {event}: not decoded: {e}"),
    }
}

pub fn run(args: &CensusArgs) -> ExitCode {
    let Ok(install) = crate::find_install(&args.game) else { return ExitCode::from(1) };
    for line in lines(&install.cooked, &args.map) {
        println!("{line}");
    }
    ExitCode::SUCCESS
}
