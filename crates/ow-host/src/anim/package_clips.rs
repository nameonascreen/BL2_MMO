//! Owner: lane V2-ANIMSEQ (BL2_MMO fork, visual parity plan). A pawn's clip library read from the packages: each
//! `AnimSet` its archetype names is located through the definition store and read with
//! `ow_assets::anim_sequence::read_set` (the fitted, UNVERIFIED `AnimSequence` decoder), then bound to the mesh as the
//! `.psa` clips are (`ow_assets::animation::AnimSet::bind`). A UModel `.psa` export of the same set under the export
//! roots still wins (an override, so a user with exports keeps the path H6 checked against them).
//!
//! AI-assisted (Claude Code). Decision: `docs/decisions/2026-12/2026-12-06-*-animation-clips-read-from-the-packages*`.
//!
//! A set whose tracks do not bind to the mesh (a track bone the mesh lacks, or a first track that is not the mesh's
//! root) is left out and counted, as is every sequence the decoder refuses; the tree then finds only the clips that
//! did load (H7's missing-clip rule). `RateScale` and the notifies come from the sequences' tags through the store, as
//! for the `.psa` path.

use std::fmt::Write as _;
use std::path::PathBuf;

use ow_assets::anim_sequence::{apply_bind_translations, apply_rotation_only, drop_unknown_tracks, read_set};
use ow_assets::skeletal::SkeletalMesh;
use ow_core::{DetMap, ObjectPath};
use ow_defs::DefStore;
use ow_object::heap::{ObjectSpace, Origin};

use super::pawns::mesh::EXPORT_PROPERTY_OFFSET;
use super::tree::report::{library, locate, set_tags};
use super::tree::{ClipInfo, ClipLibrary};

/// What one library read: sets from the packages and from `.psa` exports, sets left out, sequences decoded and
/// refused (by reason), decoded sequences by rotation format.
#[non_exhaustive]
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ClipCensus {
    pub package_sets: usize,
    pub psa_sets: usize,
    pub sets_left_out: Vec<String>,
    /// Track bones the mesh does not have, left out of the binding (summed over sets).
    pub tracks_ignored: usize,
    pub decoded: usize,
    pub by_format: DetMap<String, usize>,
    pub refused: DetMap<String, usize>,
}

impl ClipCensus {
    pub fn add(&mut self, other: &ClipCensus) {
        self.package_sets += other.package_sets;
        self.psa_sets += other.psa_sets;
        self.sets_left_out.extend(other.sets_left_out.iter().cloned());
        self.tracks_ignored += other.tracks_ignored;
        self.decoded += other.decoded;
        for (k, n) in &other.by_format {
            *self.by_format.entry(k.clone()).or_insert(0) += n;
        }
        for (k, n) in &other.refused {
            *self.refused.entry(k.clone()).or_insert(0) += n;
        }
    }

    /// One line: `N sets from the packages, M from .psa; K sequences decoded (by format), R refused (by reason)`.
    pub fn line(&self) -> String {
        let join = |m: &DetMap<String, usize>| m.iter().map(|(k, n)| format!("{n} {k}")).collect::<Vec<_>>().join(", ");
        let mut s = format!(
            "{} sets from the packages, {} from .psa exports; {} sequences decoded [{}], {} refused",
            self.package_sets,
            self.psa_sets,
            self.decoded,
            join(&self.by_format),
            self.refused.values().sum::<usize>()
        );
        if !self.refused.is_empty() {
            let _ = write!(s, " [{}]", join(&self.refused));
        }
        if self.tracks_ignored > 0 {
            let _ = write!(s, "; {} track bones the mesh lacks ignored", self.tracks_ignored);
        }
        if !self.sets_left_out.is_empty() {
            let _ = write!(s, "; sets left out: {}", self.sets_left_out.join("; "));
        }
        s
    }
}

/// The library of `sets` (object paths) for `mesh`: each set's `.psa` export under `roots` when there is one, else
/// the set read from its package (module notes). Fails only when no set gives a clip.
pub fn package_library(
    defs: &mut DefStore,
    space: &mut ObjectSpace,
    mesh: &SkeletalMesh,
    sets: &[&str],
    roots: &[PathBuf],
) -> Result<(ClipLibrary, ClipCensus), String> {
    let mut lib = ClipLibrary::new();
    let mut census = ClipCensus::default();
    for path in sets {
        let short = path.rsplit('.').next().unwrap_or(path);
        if !roots.is_empty() && locate(roots, &format!("AnimSet/{short}.psa")).is_ok() {
            let one = library(defs, space, mesh, &[path], roots).map_err(|e| e.to_string())?;
            if std::env::var_os("OW_DIAG_CLIPCMP").is_some() {
                let mut scratch = ClipCensus::default();
                if let Ok((ours, formats)) = package_set(defs, space, mesh, path, &mut scratch) {
                    diag_compare(mesh, &one, &ours);
                    // Lane R2-ANIMORACLE hook: the per-set summary too.
                    let psa: Vec<&ClipInfo> = ours.iter().filter_map(|c| one.find(&c.clip.name).map(|(_, p)| p)).collect();
                    eprintln!("{}", oracle::summary(path, "", &formats, &ours, &psa));
                }
            }
            lib.append(one);
            census.psa_sets += 1;
            continue;
        }
        match package_set(defs, space, mesh, path, &mut census) {
            Ok((clips, formats)) => {
                oracle::compare_set(defs, space, mesh, path, &formats, &clips); // Lane R2-ANIMORACLE hook
                lib.add_set(short, clips);
                census.package_sets += 1;
            }
            Err(e) => census.sets_left_out.push(format!("{path}: {e}")),
        }
    }
    oracle::compare_extra(defs, space, mesh, sets); // Lane R2-ANIMORACLE hook
    if census.package_sets + census.psa_sets == 0 {
        return Err(format!("no AnimSet gave a clip ({})", census.line()));
    }
    Ok((lib, census))
}

/// One set from its package, bound to `mesh`, with each clip's key format (the census's key, lane R2-ANIMORACLE).
fn package_set(
    defs: &mut DefStore,
    space: &mut ObjectSpace,
    mesh: &SkeletalMesh,
    path: &str,
    census: &mut ClipCensus,
) -> Result<(Vec<ClipInfo>, Vec<String>), String> {
    let p = ObjectPath::parse(path).map_err(|_| format!("{path} is not an object path"))?;
    let handle = defs.find(space, &p).map_err(|e| e.to_string())?.ok_or("no package holds it")?;
    let (package, index) = match space.heap.get(handle).map_err(|e| e.to_string())?.origin {
        Origin::Export { package, index } | Origin::Resource { package, index } if index > 0 => (package, index),
        other => return Err(format!("not a package export ({other:?})")),
    };
    let mut read = read_set(defs.packages().get(package), index, EXPORT_PROPERTY_OFFSET).map_err(|e| e.to_string())?;
    for (_, why) in &read.refused {
        *census.refused.entry(reason(why)).or_insert(0) += 1;
    }
    census.tracks_ignored += drop_unknown_tracks(&mut read.set, mesh);
    // Bind first: a set that does not fit the mesh is left out before it is counted as decoded.
    let mut bound = Vec::with_capacity(read.set.sequences.len());
    for i in 0..read.set.sequences.len() {
        let mut clip = read.set.bind(i, mesh).map_err(|e| format!("its tracks do not bind to the mesh ({e})"))?;
        // Lane V2-ANIMPERTRACK hook: per-track tracks that store no translation keep the bone's bind translation.
        // BL2_MMO fork: not in an additive sequence (`bIsAdditive`): there a track's value is a change from the pose
        // below, and no stored translation is no change (zero), not the bind translation, which threw the arms off
        // the screen under the pistol set's `ADD_Fire_Recoil` (UE3's public additive rule; UNVERIFIED for BL2).
        let additive = read.decoded.get(i).is_some_and(|d| d.additive);
        if !additive && let Some(bones) = read.bind_translation_bones.get(i) {
            apply_bind_translations(&mut clip, mesh, bones);
        }
        apply_rotation_only(&mut clip, mesh, &read.tags);
        bound.push(clip);
    }
    let tags = set_tags(defs, space, path).map_err(|e| e.to_string())?;
    let mut clips = Vec::with_capacity(bound.len());
    let mut formats = Vec::with_capacity(bound.len());
    for (clip, seq) in bound.into_iter().zip(&read.decoded) {
        census.decoded += 1;
        // Lane V2-ANIMPERTRACK hook: per-track sequences name their formats per part, so they count by encoding.
        let key = if seq.key_encoding == "AKF_PerTrackCompression" {
            "per-track".to_string()
        } else if seq.key_encoding == "AKF_VariableKeyLerp" {
            format!("variable-key {}/{}", seq.translation_format, seq.rotation_format)
        } else {
            format!("{}/{}", seq.translation_format, seq.rotation_format)
        };
        *census.by_format.entry(key.clone()).or_insert(0) += 1;
        formats.push(if seq.additive { format!("{key} additive") } else { key });
        let notifies = tags.notifies.get(&clip.name).cloned().unwrap_or_default();
        // BL2_MMO fork (coordinator): the sequence's `bIsAdditive`, for special moves played over the tree.
        clips.push(ClipInfo::new(clip, seq.rate_scale, notifies).with_additive(seq.additive));
    }
    Ok((clips, formats))
}

/// Lane R2-ANIMORACLE: the UModel comparison for every library (`OW_DIAG_CLIPCMP_ROOT`; see [`oracle`]).
mod oracle;

/// A refusal's reason without its numbers, so like refusals count together.
fn reason(e: &ow_assets::anim_sequence::AnimSeqError) -> String {
    use ow_assets::anim_sequence::AnimSeqError as E;
    match e {
        E::NotDecoded(what) => format!("{what} not decoded"),
        E::WrongClass { found, .. } => format!("a {found}, not a sequence"),
        E::Read(_) => "unreadable".into(),
        E::Tag(t) => format!("tag {t}"),
        E::Tail(_) => "tail layout".into(),
        E::Layout { .. } => "stream layout".into(),
        E::BadKey { .. } => "bad key".into(),
        _ => "other".into(),
    }
}

/// BL2_MMO fork (diagnosis, `OW_DIAG_CLIPCMP`): per clip and bone, the largest rotation angle (degrees) and
/// translation distance (uu) between the UModel `.psa` decode and ours, over the frames both hold.
fn diag_compare(mesh: &SkeletalMesh, psa: &ClipLibrary, ours: &[ClipInfo]) {
    for info in ours {
        let Some((_, theirs)) = psa.find(&info.clip.name) else { continue };
        let (a, b) = (&theirs.clip, &info.clip);
        let mut worst: Vec<(f32, f32, String)> = Vec::new();
        for (bone, (ta, tb)) in a.tracks.iter().zip(&b.tracks).enumerate() {
            let (Some(ta), Some(tb)) = (ta, tb) else { continue };
            let (mut r, mut t) = (0.0f32, 0.0f32);
            for (x, y) in ta.iter().zip(tb) {
                let d: f32 = (0..4).map(|k| x.rotation[k] * y.rotation[k]).sum::<f32>().abs().min(1.0);
                r = r.max(2.0 * d.acos().to_degrees());
                t = t.max((0..3).map(|k| (x.translation[k] - y.translation[k]).powi(2)).sum::<f32>().sqrt());
            }
            worst.push((r, t, mesh.bones[bone].name.clone()));
        }
        worst.sort_by(|x, y| y.0.total_cmp(&x.0));
        let line: Vec<String> = worst.iter().take(12).map(|(r, t, n)| format!("{n} {r:.1}deg {t:.2}uu")).collect();
        eprintln!("diag clipcmp {} (frames {} vs {}): {}", b.name, a.frame_count, b.frame_count, line.join(", "));
    }
}
