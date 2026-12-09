//! Owner: lane V2-ANIMSEQ. Synthetic tests (invented values, AGENTS.md rule 9) of the fitted layouts.

use super::*;
use crate::skeletal::{Bone, BoneTransform};

fn close(a: &[f32], b: &[f32], eps: f32) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() <= eps)
}

/// A 32-bit polar word from its fields.
fn polar32(signs: u32, index: u32, angle: u32) -> u64 {
    u64::from((signs << 29) | (index << 11) | angle)
}

#[test]
fn polar_index_zero_is_the_z_axis_and_the_angle_spans_zero_to_pi() {
    let q = polar(polar32(0, 0, 0), PolarForm::Bits32);
    assert!(close(&q, &[0.0, 0.0, 0.0, 1.0], 1e-6), "{q:?}");
    // The full angle field is pi: a half turn about +Z.
    let q = polar(polar32(0, 0, 2047), PolarForm::Bits32);
    assert!(close(&q, &[0.0, 0.0, 1.0, 0.0], 1e-6), "{q:?}");
    // The Z sign bit (the lowest of the three) turns the axis to -Z.
    let q = polar(polar32(0b001, 0, 2047), PolarForm::Bits32);
    assert!(close(&q, &[0.0, 0.0, -1.0, 0.0], 1e-6), "{q:?}");
}

#[test]
fn polar_rings_place_x_and_y_on_the_last_ring() {
    // The ring and step angles scale by POLAR_ANGLE_SCALE, a little over pi / 2, so the last ring sits 0.001 past
    // the equator (hence the tolerance). Ring 511 starts at index 511² (phi 0: the X axis) and ends at 511² + 1022 (phi 90 degrees: the Y axis).
    let x = polar(polar32(0, 511 * 511, 2047), PolarForm::Bits32);
    assert!(close(&x, &[1.0, 0.0, 0.0, 0.0], 2e-3), "{x:?}");
    let y = polar(polar32(0, 511 * 511 + 1022, 2047), PolarForm::Bits32);
    assert!(close(&y, &[0.0, 1.0, 0.0, 0.0], 2e-3), "{y:?}");
    let neg_x = polar(polar32(0b100, 511 * 511, 2047), PolarForm::Bits32);
    assert!(close(&neg_x, &[-1.0, 0.0, 0.0, 0.0], 2e-3), "{neg_x:?}");
    // The 48-bit form: ring 16383, angle field 16 bits.
    let w48 = (0b010u64 << 45) | ((16383u64 * 16383 + 2 * 16383) << 16) | 0xffff;
    let y48 = polar(w48, PolarForm::Bits48);
    assert!(close(&y48, &[0.0, -1.0, 0.0, 0.0], 2e-3), "{y48:?}");
}

#[test]
fn polar_keys_are_unit_quaternions_with_non_negative_w() {
    let mut word = 0x1234_5678u64;
    for _ in 0..2000 {
        word = word.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        for (w, form) in [(word & 0xffff_ffff, PolarForm::Bits32), (word & 0xffff_ffff_ffff, PolarForm::Bits48)] {
            let q = polar(w, form);
            let len: f32 = q.iter().map(|v| v * v).sum::<f32>().sqrt();
            assert!((len - 1.0).abs() < 1e-5 && q[3] >= 0.0, "{w:#x}: {q:?}");
        }
    }
}

#[test]
fn interval_fixed32_reads_x_low_then_y_then_z_high() {
    let mins = [10.0, 20.0, 30.0];
    let ranges = [1.0, 2.0, 4.0];
    // The low ends of each field's used half (h) give the minimum, the high ends (2h) the minimum plus the range.
    assert_eq!(interval_fixed32(511 | (1023 << 10) | (1023 << 21), mins, ranges), mins);
    assert_eq!(interval_fixed32(1022 | (1023 << 10) | (1023 << 21), mins, ranges), [11.0, 20.0, 30.0]);
    assert_eq!(interval_fixed32(511 | (2046 << 10) | (1023 << 21), mins, ranges), [10.0, 22.0, 30.0]);
    assert_eq!(interval_fixed32(511 | (1023 << 10) | (2046 << 21), mins, ranges), [10.0, 20.0, 34.0]);
}

fn f32s(out: &mut Vec<u8>, values: &[f32]) {
    for v in values {
        out.extend_from_slice(&v.to_le_bytes());
    }
}

fn pad(out: &mut Vec<u8>) {
    while out.len() % 4 != 0 {
        out.push(PAD_BYTE);
    }
}

/// Two tracks over 5 frames: track 0 with one key of each kind; track 1 with 3 interval translation keys and 3
/// 48-bit polar rotation keys (18 bytes, so 2 pad bytes follow).
fn two_tracks() -> (SequenceTags, Vec<u8>) {
    let mut s = Vec::new();
    f32s(&mut s, &[1.0, 2.0, 3.0]); // track 0 translation at 0
    f32s(&mut s, &[0.0, 0.0, 0.6]); // track 0 rotation at 12
    let t1 = s.len(); // 24
    f32s(&mut s, &[0.0, 0.0, 0.0, 2.0, 2.0, 2.0]);
    for q in [0u32, 1, 2] {
        let x = 511 + 511 * q / 2;
        s.extend_from_slice(&(x | (1023 << 10) | (1023 << 21)).to_le_bytes());
    }
    let r1 = s.len();
    // w = 1 - d²: d 0 is identity, d 35467/65535 is 90 degrees (w = cos 45), d 1 is 180 degrees.
    for angle in [0u64, 35467, 0xffff] {
        s.extend_from_slice(&angle.to_le_bytes()[..6]); // index 0: about +Z
    }
    pad(&mut s);
    let tracks = vec![[0, 1, 12, 1], [t1 as i32, 3, r1 as i32, 3]];
    (SequenceTags::new("Synthetic", 5, 1.0, "ACF_IntervalFixed32NoW", "ACF_PolarEncoded48", tracks), s)
}

#[test]
fn a_synthetic_stream_decodes_track_by_track() {
    let (tags, stream) = two_tracks();
    let tracks = decode_stream(&tags, &stream).unwrap();
    assert_eq!(tracks.len(), 2);
    assert_eq!(tracks[0].translations, vec![[1.0, 2.0, 3.0]]);
    assert!(close(&tracks[0].rotations[0], &[0.0, 0.0, 0.6, 0.8], 1e-6));
    assert!(close(&tracks[1].translations[2], &[2.0, 0.0, 0.0], 1e-6), "{:?}", tracks[1].translations);
    assert!(close(&tracks[1].rotations[2], &[0.0, 0.0, 1.0, 0.0], 1e-6));
}

#[test]
fn layout_breaks_are_refused() {
    let (tags, stream) = two_tracks();
    let mut bad_pad = stream.clone();
    let last = bad_pad.len() - 1;
    bad_pad[last] = 0;
    assert!(matches!(decode_stream(&tags, &bad_pad), Err(AnimSeqError::Layout { track: 1, .. })));
    let mut longer = stream.clone();
    longer.extend_from_slice(&[PAD_BYTE; 4]);
    assert!(matches!(decode_stream(&tags, &longer), Err(AnimSeqError::Layout { track: 2, .. })));
    let mut moved = tags.clone();
    moved.tracks[1][2] += 4;
    assert!(decode_stream(&moved, &stream).is_err());
    let mut too_many = tags.clone();
    too_many.tracks[1][1] = 6;
    assert!(decode_stream(&too_many, &stream).is_err());
    let mut fixed = tags.clone();
    fixed.rotation_format = "ACF_Fixed48NoW".into();
    assert!(matches!(decode_stream(&fixed, &stream), Err(AnimSeqError::NotDecoded(_))));
    // Lane V2-ANIMPERTRACK: the variable-key form is decoded now, and this stream lacks its frame tables.
    let mut variable = tags;
    variable.key_encoding = "AKF_VariableKeyLerp".into();
    assert!(matches!(decode_stream(&variable, &stream), Err(AnimSeqError::Layout { track: 1, .. })));
}

#[test]
fn an_overlong_one_key_rotation_is_refused() {
    let (tags, mut stream) = two_tracks();
    stream[12..24].copy_from_slice(&[0.9f32.to_le_bytes(), 0.9f32.to_le_bytes(), 0.0f32.to_le_bytes()].concat());
    assert_eq!(decode_stream(&tags, &stream), Err(AnimSeqError::BadKey { track: 0 }));
}

#[test]
fn the_tail_is_a_zero_word_then_the_counted_stream() {
    let (tags, stream) = two_tracks();
    let mut tail = vec![0, 0, 0, 0];
    tail.extend_from_slice(&(stream.len() as u32).to_le_bytes());
    tail.extend_from_slice(&stream);
    assert!(decode_tail(&tags, &tail).is_ok());
    let mut word = tail.clone();
    word[0] = 1;
    assert!(matches!(decode_tail(&tags, &word), Err(AnimSeqError::Tail(_))));
    let mut short = tail;
    short.pop();
    assert!(matches!(decode_tail(&tags, &short), Err(AnimSeqError::Tail(_))));
}

#[test]
fn keys_are_spread_evenly_over_the_frames() {
    let (tags, stream) = two_tracks();
    let tracks = decode_stream(&tags, &stream).unwrap();
    let seq = PackageSequence { tags, tracks };
    let keys = seq.frame_keys();
    assert_eq!(keys.len(), 5 * 2);
    // Lane R2-ANIMORACLE: track 1's 3 keys land on frames 0, 5/3 and 10/3 (key k at k * frames / keys); frame 4,
    // past the last key, holds it.
    let x: Vec<f32> = (0..5).map(|f| keys[f * 2 + 1].translation[0]).collect();
    assert!(close(&x, &[0.0, 0.6, 1.2, 1.8, 2.0], 5e-3), "{x:?}");
    assert_eq!(keys[4].translation, [1.0, 2.0, 3.0]);
    assert_eq!(seq.frame_rate(), 5.0);
    let a = seq.to_anim_sequence();
    assert_eq!((a.frame_count, a.keys.len()), (5, 10));
}

#[test]
fn rotation_only_sets_take_bind_translations() {
    let mesh = SkeletalMesh::new(
        vec![
            Bone::new("Root", None, BoneTransform::new([0.0, 0.0, 0.0, 1.0], [0.0, 0.0, 0.0])),
            Bone::new("Arm", Some(0), BoneTransform::new([0.0, 0.0, 0.0, 1.0], [5.0, 0.0, 0.0])),
        ],
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
    );
    let key = BoneTransform::new([0.0, 0.0, 0.0, 1.0], [9.0, 9.0, 9.0]);
    let mut clip = BoundClip::new("c", 30.0, 1, vec![Some(vec![key]), Some(vec![key])]);
    let mut tags = PackageAnimSet {
        track_bones: vec!["Root".into(), "Arm".into()],
        rotation_only: false,
        translation_bones: vec!["root".into()],
        sequences: Vec::new(),
    };
    apply_rotation_only(&mut clip, &mesh, &tags);
    assert_eq!(clip.tracks[1].as_ref().unwrap()[0].translation, [9.0, 9.0, 9.0]);
    tags.rotation_only = true;
    apply_rotation_only(&mut clip, &mesh, &tags);
    assert_eq!(clip.tracks[0].as_ref().unwrap()[0].translation, [9.0, 9.0, 9.0]);
    assert_eq!(clip.tracks[1].as_ref().unwrap()[0].translation, [5.0, 0.0, 0.0]);
}

#[test]
fn tracks_the_mesh_lacks_are_left_out_with_their_keys() {
    let ident = [0.0, 0.0, 0.0, 1.0];
    let mesh = SkeletalMesh::new(
        vec![
            Bone::new("Root", None, BoneTransform::new(ident, [0.0; 3])),
            Bone::new("Arm", Some(0), BoneTransform::new(ident, [5.0, 0.0, 0.0])),
        ],
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
    );
    let key = |x: f32| RawKey { translation: [x, 0.0, 0.0], rotation: ident };
    // Two frames of three tracks; "Cord" is not a bone of the mesh.
    let seq = AnimSequence {
        name: "Idle".into(),
        group: String::new(),
        frame_rate: 30.0,
        frame_count: 2,
        track_time: 2.0,
        keys: vec![key(0.0), key(1.0), key(2.0), key(10.0), key(11.0), key(12.0)],
    };
    let mut set = AnimSet {
        version: 0,
        track_bones: vec!["Root".into(), "Cord".into(), "Arm".into()],
        sequences: vec![seq],
        ignored_chunks: Vec::new(),
    };
    assert_eq!(drop_unknown_tracks(&mut set, &mesh), 1);
    assert_eq!(set.track_bones, vec!["Root".to_string(), "Arm".to_string()]);
    let xs: Vec<f32> = set.sequences[0].keys.iter().map(|k| k.translation[0]).collect();
    assert_eq!(xs, vec![0.0, 2.0, 10.0, 12.0]);
    let clip = set.bind(0, &mesh).unwrap();
    assert_eq!(clip.tracks[1].as_ref().unwrap()[1].translation, [12.0, 0.0, 0.0]);
    assert_eq!(drop_unknown_tracks(&mut set, &mesh), 0);
}

// ------------------------------------------------------------------------------------- lane V2-ANIMPERTRACK

use per_track::PartHeader;

fn header(out: &mut Vec<u8>, format: u32, mask: u32, frame_table: bool, keys: usize) {
    out.extend_from_slice(&PartHeader { format, mask, frame_table, keys }.word().to_le_bytes());
}

fn per_track_tags(frames: usize, parts: Vec<[i32; 2]>) -> SequenceTags {
    let mut tags = SequenceTags::new("Synthetic", frames, 1.0, "ACF_Identity", "ACF_Identity", Vec::new());
    tags.key_encoding = "AKF_PerTrackCompression".into();
    tags.parts = parts;
    tags
}

/// Three tracks over 6 frames: track 0 a masked one-key Float96 translation (X and Z) and a one-key 32-bit polar
/// rotation; track 1 no translation (`-1`) and three 48-bit polar keys with a frame table (2 pad bytes before the
/// table, 1 after); track 2 a masked interval translation (Y and Z, min and range interleaved) with two keys and a
/// Float96 rotation.
fn per_track_stream() -> (SequenceTags, Vec<u8>) {
    let mut s = Vec::new();
    header(&mut s, per_track::FORMAT_FLOAT96, 0b101, false, 1);
    f32s(&mut s, &[4.0, 5.0]);
    let r0 = s.len();
    header(&mut s, per_track::FORMAT_POLAR32, 7, false, 1);
    s.extend_from_slice(&(polar32(0, 0, 2047) as u32).to_le_bytes()); // 180 degrees about +Z
    let r1 = s.len();
    header(&mut s, per_track::FORMAT_POLAR48, 7, true, 3);
    for angle in [0u64, 35467, 0xffff] {
        s.extend_from_slice(&angle.to_le_bytes()[..6]);
    }
    pad(&mut s);
    s.extend_from_slice(&[0, 2, 5]);
    pad(&mut s);
    let t2 = s.len();
    header(&mut s, per_track::FORMAT_INTERVAL32, 0b110, false, 2);
    f32s(&mut s, &[10.0, 2.0, -1.0, 4.0]); // Y min, Y range, Z min, Z range
    for (y, z) in [(1023u32, 2046u32), (2046, 1023)] {
        s.extend_from_slice(&(511 | (y << 10) | (z << 21)).to_le_bytes());
    }
    let r2 = s.len();
    header(&mut s, per_track::FORMAT_FLOAT96, 7, false, 1);
    f32s(&mut s, &[0.0, 0.6, 0.0]);
    let tags = per_track_tags(6, vec![[0, r0 as i32], [-1, r1 as i32], [t2 as i32, r2 as i32]]);
    (tags, s)
}

#[test]
fn per_track_headers_round_trip() {
    let h = PartHeader { format: 10, mask: 7, frame_table: true, keys: 300 };
    assert_eq!(h.word(), 0xaf00_012c);
    assert_eq!(PartHeader::parse(h.word()), h);
}

#[test]
fn a_synthetic_per_track_stream_decodes_part_by_part() {
    let (tags, stream) = per_track_stream();
    let tracks = decode_stream(&tags, &stream).unwrap();
    assert_eq!(tracks.len(), 3);
    assert_eq!(tracks[0].translations, vec![[4.0, 0.0, 5.0]]);
    assert!(close(&tracks[0].rotations[0], &[0.0, 0.0, 1.0, 0.0], 1e-6));
    assert!(!tracks[0].translation_from_bind && tracks[0].translation_frames.is_none());
    assert!(tracks[1].translation_from_bind);
    assert_eq!(tracks[1].rotation_frames, Some(vec![0.0, 2.0, 5.0]));
    assert!(close(&tracks[1].rotations[2], &[0.0, 0.0, 1.0, 0.0], 1e-6));
    assert_eq!(tracks[2].translations, vec![[0.0, 10.0, 3.0], [0.0, 12.0, -1.0]]);
    assert!(close(&tracks[2].rotations[0], &[0.0, 0.6, 0.0, 0.8], 1e-6));
}

#[test]
fn per_track_layout_breaks_are_refused() {
    let (tags, stream) = per_track_stream();
    let mut longer = stream.clone();
    longer.extend_from_slice(&[PAD_BYTE; 4]);
    assert!(matches!(decode_stream(&tags, &longer), Err(AnimSeqError::Layout { track: 3, .. })));
    let mut moved = tags.clone();
    moved.parts[2][0] += 4;
    assert!(matches!(decode_stream(&moved, &stream), Err(AnimSeqError::Layout { track: 2, .. })));
    // The frame table's 2 pad bytes before it sit after track 1's 18 key bytes.
    let pad_at = moved.parts[1][1] as usize + 4 + 18;
    let mut bad_pad = stream.clone();
    bad_pad[pad_at] = 0;
    assert!(matches!(decode_stream(&tags, &bad_pad), Err(AnimSeqError::Layout { track: 1, .. })));
    // A frame table that does not increase.
    let mut unordered = stream.clone();
    unordered[pad_at + 2 + 1] = 0;
    assert!(matches!(decode_stream(&tags, &unordered), Err(AnimSeqError::Layout { track: 1, .. })));
    // A rotation part of -1, and a format the codec does not decode.
    let mut no_rotation = tags.clone();
    no_rotation.parts = vec![[-1, -1]];
    assert!(matches!(decode_stream(&no_rotation, &[]), Err(AnimSeqError::NotDecoded(_))));
    let mut fixed48 = stream.clone();
    fixed48[..4].copy_from_slice(&PartHeader { format: 2, mask: 5, frame_table: false, keys: 1 }.word().to_le_bytes());
    assert!(matches!(decode_stream(&tags, &fixed48), Err(AnimSeqError::NotDecoded(_))));
}

#[test]
fn frame_tables_are_sixteen_bits_from_256_frames() {
    let mut s = Vec::new();
    header(&mut s, per_track::FORMAT_POLAR32, 7, true, 2);
    s.extend_from_slice(&[0; 8]);
    s.extend_from_slice(&0u16.to_le_bytes());
    s.extend_from_slice(&299u16.to_le_bytes());
    let tags = per_track_tags(300, vec![[-1, 0]]);
    let tracks = decode_stream(&tags, &s).unwrap();
    assert_eq!(tracks[0].rotation_frames, Some(vec![0.0, 299.0]));
    // The same bytes read as a byte table for 255 frames leave the stream unfinished.
    assert!(decode_stream(&per_track_tags(255, vec![[-1, 0]]), &s).is_err());
}

#[test]
fn variable_key_parts_carry_frame_tables() {
    // One track over 8 frames: one translation key (no table), two 32-bit polar keys at frames 0 and 7.
    let mut s = Vec::new();
    f32s(&mut s, &[1.0, 2.0, 3.0]);
    let r = s.len();
    s.extend_from_slice(&(polar32(0, 0, 0) as u32).to_le_bytes());
    s.extend_from_slice(&(polar32(0, 0, 2047) as u32).to_le_bytes());
    s.extend_from_slice(&[0, 7]);
    pad(&mut s);
    let mut tags = SequenceTags::new("V", 8, 1.0, "ACF_IntervalFixed32NoW", "ACF_PolarEncoded32", vec![[0, 1, r as i32, 2]]);
    tags.key_encoding = "AKF_VariableKeyLerp".into();
    let tracks = decode_stream(&tags, &s).unwrap();
    assert_eq!(tracks[0].rotation_frames, Some(vec![0.0, 7.0]));
    assert_eq!(tracks[0].translation_frames, None);
}

#[test]
fn keys_with_frames_are_sampled_at_their_frames() {
    let (tags, stream) = per_track_stream();
    let seq = PackageSequence { tracks: decode_stream(&tags, &stream).unwrap(), tags };
    let keys = seq.frame_keys();
    let at = |f: usize| keys[f * 3 + 1].rotation;
    // Track 1's keys: identity at frame 0, 90 degrees about Z at 2, 180 at 5; held after the last.
    assert!(close(&at(0), &[0.0, 0.0, 0.0, 1.0], 1e-6));
    let h = std::f32::consts::FRAC_1_SQRT_2;
    assert!(close(&at(2), &[0.0, 0.0, h, h], 2e-5), "{:?}", at(2));
    assert!(close(&at(5), &[0.0, 0.0, 1.0, 0.0], 1e-6));
    // Frame 1 lies halfway between the first two keys (a normalised lerp).
    let mid = at(1);
    assert!(mid[2] > 0.3 && mid[2] < 0.4 && ((mid[2] * mid[2] + mid[3] * mid[3]) - 1.0).abs() < 1e-5);
}

#[test]
fn bind_translations_replace_parts_of_minus_one() {
    let bone = |name: &str, parent: Option<usize>, t: [f32; 3]| Bone::new(name, parent, BoneTransform::new([0.0, 0.0, 0.0, 1.0], t));
    let mesh = SkeletalMesh::new(vec![bone("Root", None, [0.0; 3]), bone("Spine", Some(0), [0.0, 0.0, 120.0])], Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let key = BoneTransform::new([0.0, 0.0, 0.0, 1.0], [0.0; 3]);
    let mut clip = BoundClip::new("C", 30.0, 2, vec![Some(vec![key; 2]), Some(vec![key; 2])]);
    apply_bind_translations(&mut clip, &mesh, &["Spine".to_string(), "Missing".to_string()]);
    assert_eq!(clip.tracks[1].as_ref().unwrap()[1].translation, [0.0, 0.0, 120.0]);
    assert_eq!(clip.tracks[0].as_ref().unwrap()[0].translation, [0.0; 3]);
}

/// The installed-package census (needs the game; `#[ignore]`d): `OW_ANIMSEQ_PACKAGE` names one cooked package, or
/// several separated by `:`. Every `AnimSequence` export is read; the counts by key encoding and format, the
/// refusals by reason, the worst unit-length error of a decoded rotation key, and (lane V2-ANIMPERTRACK) the median
/// and 99th-percentile angle between consecutive frames of decoded clips, by key encoding, are printed.
#[test]
#[ignore]
fn installed_package_census() {
    use std::collections::BTreeMap;
    let list = std::env::var("OW_ANIMSEQ_PACKAGE").expect("set OW_ANIMSEQ_PACKAGE");
    let (mut decoded, mut refused) = (BTreeMap::<String, usize>::new(), BTreeMap::<String, usize>::new());
    let (mut keys, mut worst_len) = (0usize, 0f32);
    let mut steps = BTreeMap::<String, Vec<f32>>::new();
    for path in list.split(':') {
        let pkg = Package::load(std::path::Path::new(path)).unwrap();
        for i in 1..=i32::try_from(pkg.exports.len()).unwrap() {
            if crate::texture::class_name(&pkg, i).ok().as_deref() != Some("AnimSequence") {
                continue;
            }
            match read_sequence(&pkg, i, 4) {
                Ok(s) => {
                    let enc = s.tags.key_encoding.trim_start_matches("AKF_").to_string();
                    *decoded.entry(format!("{enc} {}/{}", s.tags.translation_format, s.tags.rotation_format)).or_insert(0) += 1;
                    for q in s.tracks.iter().flat_map(|t| t.rotations.iter()) {
                        keys += 1;
                        worst_len = worst_len.max((q.iter().map(|v| v * v).sum::<f32>().sqrt() - 1.0).abs());
                    }
                    let frames = s.frame_keys();
                    let n = s.tracks.len();
                    let st = steps.entry(enc).or_default();
                    for f in 1..s.tags.num_frames {
                        for t in 0..n {
                            let (a, b) = (frames[(f - 1) * n + t].rotation, frames[f * n + t].rotation);
                            let d: f32 = (0..4).map(|k| a[k] * b[k]).sum();
                            st.push(2.0 * d.abs().min(1.0).acos().to_degrees());
                        }
                    }
                }
                Err(e) => {
                    let why = match e {
                        AnimSeqError::NotDecoded(w) => w,
                        AnimSeqError::Tag(t) => format!("tag {t}"),
                        other => format!("{other}"),
                    };
                    *refused.entry(why).or_insert(0) += 1;
                }
            }
        }
    }
    println!("decoded {decoded:?}; refused {refused:?}; rotation keys {keys}, worst unit-length error {worst_len:e}");
    for (enc, mut v) in steps {
        v.sort_by(f32::total_cmp);
        if let (Some(m), Some(p)) = (v.get(v.len() / 2), v.get(v.len() * 99 / 100)) {
            println!("{enc}: frame-to-frame rotation step median {m:.3} deg, p99 {p:.3} deg over {} steps", v.len());
        }
    }
}

/// Lane R2-ANIMORACLE: the UModel comparison without the host (needs the game and UModel exports; `#[ignore]`d).
/// `OW_ANIMCMP` lists `<cooked package file>=<AnimSet name>=<.psa file>` entries separated by `;`. Each set is read
/// from its package with [`read_set`] and its raw keys (as stored, one per frame) compared with the export's, track by
/// track name and frame by frame: per set, clips compared, clips over 0.5 degrees or 0.05 uu, and the worst rotation
/// and translation differences; `OW_ANIMCMP_VERBOSE` adds one line per clip over the bar.
#[test]
#[ignore]
fn installed_sets_against_umodel_exports() {
    let list = std::env::var("OW_ANIMCMP").expect("set OW_ANIMCMP");
    let verbose = std::env::var_os("OW_ANIMCMP_VERBOSE").is_some();
    for entry in list.split(';').filter(|e| !e.trim().is_empty()) {
        let parts: Vec<&str> = entry.trim().split('=').collect();
        let [pkg_path, set_name, psa_path] = parts[..] else { panic!("bad entry {entry}") };
        let pkg = Package::load(std::path::Path::new(pkg_path)).unwrap();
        let theirs = crate::animation::read_psa_file(std::path::Path::new(psa_path)).unwrap();
        // Several sets of one name can share a package and UModel writes them all to one file, the last winning: the
        // candidate whose clips match the export's by name and frame count is the one compared.
        let candidates: Vec<i32> = (1..=i32::try_from(pkg.exports.len()).unwrap())
            .filter(|&i| {
                crate::texture::class_name(&pkg, i).ok().as_deref() == Some("AnimSet")
                    && pkg.path_of(i).is_ok_and(|p| p.rsplit('.').next() == Some(set_name))
            })
            .collect();
        let score = |r: &ReadSet| {
            r.set.sequences.iter().filter(|s| theirs.sequences.iter().any(|t| t.name == s.name && t.frame_count == s.frame_count)).count()
        };
        let (index, ours) = candidates
            .iter()
            .map(|&i| (i, read_set(&pkg, i, 4).unwrap()))
            .max_by_key(|(_, r)| score(r))
            .unwrap_or_else(|| panic!("{set_name} not in {pkg_path}"));
        let set_name = format!("{} (1 of {} of the name)", pkg.path_of(index).unwrap(), candidates.len());
        let map: Vec<Option<usize>> = ours.set.track_bones.iter().map(|b| theirs.track_bones.iter().position(|t| t == b)).collect();
        let (mut compared, mut off, mut worst_r, mut worst_t) = (0, 0, (0f32, String::new()), (0f32, String::new()));
        let mut formats = std::collections::BTreeMap::<String, usize>::new();
        for (s, tags) in ours.set.sequences.iter().zip(&ours.decoded) {
            let enc = tags.key_encoding.trim_start_matches("AKF_");
            let key = format!("{enc} {}/{}{}", tags.translation_format, tags.rotation_format, if tags.additive { " additive" } else { "" });
            *formats.entry(key.clone()).or_insert(0) += 1;
            let Some(t) = theirs.sequences.iter().find(|t| t.name == s.name) else { continue };
            compared += 1;
            let (no, nt) = (ours.set.track_bones.len(), theirs.track_bones.len());
            let mut clip_r = (0f32, 0usize, 0usize);
            let mut clip_t = (0f32, 0usize, 0usize);
            for f in 0..s.frame_count.min(t.frame_count) {
                for (b, m) in map.iter().enumerate() {
                    let Some(m) = *m else { continue };
                    let (x, y) = (&s.keys[f * no + b], &t.keys[f * nt + m]);
                    let d: f32 = (0..4).map(|k| x.rotation[k] * y.rotation[k]).sum::<f32>().abs().min(1.0);
                    let r = 2.0 * d.acos().to_degrees();
                    let tr = (0..3).map(|k| (x.translation[k] - y.translation[k]).powi(2)).sum::<f32>().sqrt();
                    if r > clip_r.0 {
                        clip_r = (r, b, f);
                    }
                    if tr > clip_t.0 {
                        clip_t = (tr, b, f);
                    }
                }
            }
            let over = clip_r.0 > 0.5 || clip_t.0 > 0.05;
            off += usize::from(over);
            if verbose && over {
                println!(
                    "  {} [{key}; frames {} vs {}, rate {:.3} vs {:.3}]: rot {:.3}deg {} f{}, trans {:.4}uu {} f{}",
                    s.name, s.frame_count, t.frame_count, s.frame_rate, t.frame_rate, clip_r.0,
                    ours.set.track_bones[clip_r.1], clip_r.2, clip_t.0, ours.set.track_bones[clip_t.1], clip_t.2
                );
            }
            if clip_r.0 > worst_r.0 {
                worst_r = (clip_r.0, format!("{} {}", s.name, ours.set.track_bones[clip_r.1]));
            }
            if clip_t.0 > worst_t.0 {
                worst_t = (clip_t.0, format!("{} {}", s.name, ours.set.track_bones[clip_t.1]));
            }
        }
        println!(
            "SET {set_name} [{}]: {compared} of {} clips compared ({} refused), {off} over 0.5deg/0.05uu; worst rotation {:.3}deg ({}), worst translation {:.4}uu ({}); formats {formats:?}",
            pkg_path.rsplit('/').next().unwrap_or(pkg_path),
            ours.set.sequences.len(),
            ours.refused.len(),
            worst_r.0, worst_r.1, worst_t.0, worst_t.1
        );
    }
}
