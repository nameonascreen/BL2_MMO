//! Owner: lane R2-ANIMORACLE (BL2_MMO fork, visual parity round 2). A diagnosis, off unless asked for: our package
//! decode of every `AnimSet` a library reads, compared clip by clip with UE Viewer's (UModel's) `.psa` export of the
//! same set. UE Viewer is a run-only oracle outside the repository (`THIRD_PARTY.md`); its exports go under ignored
//! `local/` or `/tmp`, never into the tree.
//!
//! AI-assisted (Claude Code). Decision: `docs/decisions/2026-12/*-animation-decode-agrees-with-umodel*`.
//!
//! - `OW_DIAG_CLIPCMP_ROOT=<dir>`: a UModel `-out` folder. For each set decoded from the packages, the export
//!   `<dir>/<any package folder>/AnimSet/<set>.psa` is read, its tracks the mesh lacks dropped and bound to the same
//!   mesh, and one `diag clipcmp-set` line printed: clips compared, clips over the thresholds, the worst rotation
//!   (degrees) and translation (uu) differences with their clip and bone, frame-count and rate mismatches, and the key
//!   formats. A set with no export prints the UModel command that would make one. Each (set, mesh) is compared once.
//! - `OW_DIAG_CLIPCMP_EXTRA=<set>,<set>`: sets compared as well although the library does not use them (the other
//!   first-person arms sets, through the view model's library); a set that does not bind to the mesh is skipped.
//! - With `OW_DIAG_CLIPCMP` also set, one `diag clipcmp` line per clip (the worst bones).
//!
//! The library itself is unchanged: the comparison reads the export beside it and adds nothing to the pose.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use ow_assets::anim_sequence::drop_unknown_tracks;
use ow_assets::animation::{BoundClip, read_psa_file};
use ow_assets::skeletal::SkeletalMesh;
use ow_core::{DetMap, ObjectPath};
use ow_defs::DefStore;
use ow_object::heap::{ObjectSpace, Origin};

use super::super::tree::ClipInfo;
use super::{ClipCensus, package_set};

/// A clip counts as off above either threshold (the lane's bar for a systematic difference).
pub const ROT_THRESHOLD_DEG: f32 = 0.5;
pub const TRANS_THRESHOLD_UU: f32 = 0.05;

static DONE: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

fn root() -> Option<PathBuf> {
    std::env::var_os("OW_DIAG_CLIPCMP_ROOT").map(PathBuf::from)
}

fn key(set: &str, mesh: &SkeletalMesh) -> String {
    format!("{set}|{}|{}", mesh.bones.len(), mesh.bones.first().map_or("", |b| b.name.as_str()))
}

/// True the first time (set, mesh) is seen.
fn first_time(set: &str, mesh: &SkeletalMesh) -> bool {
    DONE.lock().map(|mut d| d.insert(key(set, mesh))).unwrap_or(false)
}

fn seen(set: &str, mesh: &SkeletalMesh) -> bool {
    DONE.lock().map(|d| d.contains(&key(set, mesh))).unwrap_or(true)
}

/// For the set's package file and group (sets of one name live in several packages, and in several groups of one):
/// `<root>/<file>/<group>/<short>.psa` (umodel's `-groups` layout), `<root>/<file>/AnimSet/<short>.psa` or
/// `<root>/<file>/<file>/AnimSet/<short>.psa`, else the first folder (sorted) with `AnimSet/<short>.psa`.
fn find_psa(root: &Path, file: &str, set: &str) -> Option<PathBuf> {
    let short = set.rsplit('.').next().unwrap_or(set);
    let group = set.rsplit_once('.').map_or("", |(g, _)| g.rsplit('.').next().unwrap_or(g));
    let rel = Path::new("AnimSet").join(format!("{short}.psa"));
    let grouped = root.join(file).join(group).join(format!("{short}.psa"));
    for p in [grouped, root.join(file).join(&rel), root.join(file).join(file).join(&rel)] {
        if p.is_file() {
            return Some(p);
        }
    }
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(root).ok()?.filter_map(|e| e.ok().map(|e| e.path())).collect();
    dirs.sort();
    dirs.into_iter().map(|d| d.join("AnimSet").join(format!("{short}.psa"))).find(|p| p.is_file())
}

/// The package file that holds `path` (for the UModel command).
fn package_file(defs: &mut DefStore, space: &mut ObjectSpace, path: &str) -> String {
    let found = ObjectPath::parse(path).ok().and_then(|p| defs.find(space, &p).ok().flatten());
    let origin = found.and_then(|h| space.heap.get(h).ok().map(|o| o.origin.clone()));
    match origin {
        Some(Origin::Export { package, .. } | Origin::Resource { package, .. }) => defs.packages().get(package).name.clone(),
        _ => "?".into(),
    }
}

/// The export's clips bound to `mesh` (tracks the mesh lacks dropped, as ours are).
fn psa_clips(file: &Path, mesh: &SkeletalMesh) -> Result<Vec<BoundClip>, String> {
    let mut set = read_psa_file(file).map_err(|e| e.to_string())?;
    drop_unknown_tracks(&mut set, mesh);
    (0..set.sequences.len()).map(|i| set.bind(i, mesh).map_err(|e| e.to_string())).collect()
}

/// Per bone of two clips: the largest rotation angle (degrees) and translation distance (uu) over the frames both
/// hold, with the bone index.
pub fn bone_differences(a: &BoundClip, b: &BoundClip) -> Vec<(f32, f32, usize)> {
    let mut out = Vec::new();
    for (bone, (ta, tb)) in a.tracks.iter().zip(&b.tracks).enumerate() {
        let (Some(ta), Some(tb)) = (ta, tb) else { continue };
        let (mut r, mut t) = (0.0f32, 0.0f32);
        for (x, y) in ta.iter().zip(tb) {
            let d: f32 = (0..4).map(|k| x.rotation[k] * y.rotation[k]).sum::<f32>().abs().min(1.0);
            r = r.max(2.0 * d.acos().to_degrees());
            t = t.max((0..3).map(|k| (x.translation[k] - y.translation[k]).powi(2)).sum::<f32>().sqrt());
        }
        out.push((r, t, bone));
    }
    out
}

/// The `diag clipcmp-set` line for `ours` against the export's clips of the same names (`psa` in any order).
pub fn summary(set: &str, file: &str, formats: &[String], ours: &[ClipInfo], psa: &[&ClipInfo]) -> String {
    let clips: Vec<&BoundClip> = psa.iter().map(|c| &c.clip).collect();
    summary_bound(set, file, formats, ours, &clips, None)
}

fn summary_bound(
    set: &str,
    file: &str,
    formats: &[String],
    ours: &[ClipInfo],
    psa: &[&BoundClip],
    mesh: Option<&SkeletalMesh>,
) -> String {
    let verbose = std::env::var_os("OW_DIAG_CLIPCMP").is_some();
    let (mut compared, mut missing, mut off, mut frames_differ, mut rate_differ) = (0, 0, 0, 0, 0);
    let (mut worst_r, mut worst_t) = ((0.0f32, String::new()), (0.0f32, String::new()));
    let bone_name = |i: usize| mesh.and_then(|m| m.bones.get(i)).map_or_else(|| format!("bone {i}"), |b| b.name.clone());
    for info in ours {
        let b = &info.clip;
        let Some(a) = psa.iter().find(|c| c.name == b.name) else {
            missing += 1;
            continue;
        };
        compared += 1;
        if a.frame_count != b.frame_count {
            frames_differ += 1;
        }
        if (a.frame_rate - b.frame_rate).abs() > 1e-3 * a.frame_rate.abs().max(1.0) {
            rate_differ += 1;
        }
        let mut d = bone_differences(a, b);
        d.sort_by(|x, y| y.0.total_cmp(&x.0));
        let (r, t) = d.iter().fold((0.0f32, 0.0f32), |(r, t), x| (r.max(x.0), t.max(x.1)));
        if r > ROT_THRESHOLD_DEG || t > TRANS_THRESHOLD_UU {
            off += 1;
        }
        if let Some(x) = d.first().filter(|x| x.0 > worst_r.0) {
            worst_r = (x.0, format!("{} {}", b.name, bone_name(x.2)));
        }
        if let Some(x) = d.iter().max_by(|x, y| x.1.total_cmp(&y.1)).filter(|x| x.1 > worst_t.0) {
            worst_t = (x.1, format!("{} {}", b.name, bone_name(x.2)));
        }
        if verbose {
            let line: Vec<String> = d.iter().take(6).map(|(r, t, n)| format!("{} {r:.2}deg {t:.3}uu", bone_name(*n))).collect();
            eprintln!(
                "diag clipcmp {set} {} (frames {} vs {}, rate {:.3} vs {:.3}): {}",
                b.name,
                a.frame_count,
                b.frame_count,
                a.frame_rate,
                b.frame_rate,
                line.join(", ")
            );
        }
    }
    let mut by_format: DetMap<&str, usize> = DetMap::default();
    for f in formats {
        *by_format.entry(f.as_str()).or_insert(0) += 1;
    }
    let formats: Vec<String> = by_format.iter().map(|(k, n)| format!("{n} {k}")).collect();
    format!(
        "diag clipcmp-set {set} [{file}]: {compared} clips compared, {missing} not in the export, {off} over \
         {ROT_THRESHOLD_DEG}deg/{TRANS_THRESHOLD_UU}uu; worst rotation {:.3}deg ({}), worst translation {:.4}uu ({}); \
         {frames_differ} frame counts and {rate_differ} rates differ; formats [{}]",
        worst_r.0,
        worst_r.1,
        worst_t.0,
        worst_t.1,
        formats.join(", ")
    )
}

/// Compares one set read from the packages with its export under `OW_DIAG_CLIPCMP_ROOT` (module notes).
pub fn compare_set(
    defs: &mut DefStore,
    space: &mut ObjectSpace,
    mesh: &SkeletalMesh,
    set: &str,
    formats: &[String],
    ours: &[ClipInfo],
) {
    let Some(root) = root() else { return };
    if !first_time(set, mesh) {
        return;
    }
    let file = package_file(defs, space, set);
    let short = set.rsplit('.').next().unwrap_or(set);
    let Some(psa) = find_psa(&root, &file, set) else {
        eprintln!("diag clipcmp-set {set} [{file}]: no export; make one with -export {file} {short}");
        return;
    };
    match psa_clips(&psa, mesh) {
        Ok(clips) => {
            let refs: Vec<&BoundClip> = clips.iter().collect();
            eprintln!("{}", summary_bound(set, &file, formats, ours, &refs, Some(mesh)));
        }
        Err(e) => eprintln!("diag clipcmp-set {set} [{file}]: the export {} did not bind ({e})", psa.display()),
    }
}

/// Compares the sets of `OW_DIAG_CLIPCMP_EXTRA` that `sets` does not hold, read and bound to `mesh` (module notes).
pub fn compare_extra(defs: &mut DefStore, space: &mut ObjectSpace, mesh: &SkeletalMesh, sets: &[&str]) {
    if root().is_none() {
        return;
    }
    let Some(extra) = std::env::var_os("OW_DIAG_CLIPCMP_EXTRA") else { return };
    let extra = extra.to_string_lossy().into_owned();
    for set in extra.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        // Only beside a set of the same package name (the arms' sets beside the view model's), and once per mesh.
        let outer = |p: &str| p.split('.').next().unwrap_or("").to_ascii_lowercase();
        let beside = sets.iter().any(|s| outer(s) == outer(set));
        if !beside || sets.iter().any(|s| s.eq_ignore_ascii_case(set)) || seen(set, mesh) {
            continue;
        }
        let mut scratch = ClipCensus::default();
        // A set of another skeleton does not bind: skipped quietly (this runs for every library).
        match package_set(defs, space, mesh, set, &mut scratch) {
            Ok((clips, formats)) => compare_set(defs, space, mesh, set, &formats, &clips),
            Err(_) => {
                first_time(set, mesh);
            }
        }
    }
}
