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
    // Ring 511 starts at index 511² (phi 0: the X axis) and ends at 511² + 1022 (phi 90 degrees: the Y axis).
    let x = polar(polar32(0, 511 * 511, 2047), PolarForm::Bits32);
    assert!(close(&x, &[1.0, 0.0, 0.0, 0.0], 1e-6), "{x:?}");
    let y = polar(polar32(0, 511 * 511 + 1022, 2047), PolarForm::Bits32);
    assert!(close(&y, &[0.0, 1.0, 0.0, 0.0], 1e-6), "{y:?}");
    let neg_x = polar(polar32(0b100, 511 * 511, 2047), PolarForm::Bits32);
    assert!(close(&neg_x, &[-1.0, 0.0, 0.0, 0.0], 1e-6), "{neg_x:?}");
    // The 48-bit form: ring 16383, angle field 16 bits.
    let w48 = (0b010u64 << 45) | ((16383u64 * 16383 + 2 * 16383) << 16) | 0xffff;
    let y48 = polar(w48, PolarForm::Bits48);
    assert!(close(&y48, &[0.0, -1.0, 0.0, 0.0], 1e-6), "{y48:?}");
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
    for angle in [0u64, 0x8000, 0xffff] {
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
    let mut variable = tags;
    variable.key_encoding = "AKF_VariableKeyLerp".into();
    assert!(matches!(decode_stream(&variable, &stream), Err(AnimSeqError::NotDecoded(_))));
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
    // Track 1's 3 keys land on frames 0, 2, 4; frames 1 and 3 lie halfway.
    let x: Vec<f32> = (0..5).map(|f| keys[f * 2 + 1].translation[0]).collect();
    assert!(close(&x, &[0.0, 0.5, 1.0, 1.5, 2.0], 5e-3), "{x:?}");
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

/// The installed-package census (needs the game; `#[ignore]`d): `OW_ANIMSEQ_PACKAGE` names one cooked package. Every
/// `AnimSequence` export of it is read; prints the sequences decoded by format pair and refused by reason. Prints
/// counts only (no game data).
#[test]
#[ignore]
fn installed_package_census() {
    use std::collections::BTreeMap;
    let path = std::env::var("OW_ANIMSEQ_PACKAGE").expect("set OW_ANIMSEQ_PACKAGE");
    let pkg = Package::load(std::path::Path::new(&path)).unwrap();
    let (mut decoded, mut refused) = (BTreeMap::<String, usize>::new(), BTreeMap::<String, usize>::new());
    let (mut keys, mut worst_len) = (0usize, 0f32);
    for i in 1..=i32::try_from(pkg.exports.len()).unwrap() {
        if crate::texture::class_name(&pkg, i).ok().as_deref() != Some("AnimSequence") {
            continue;
        }
        match read_sequence(&pkg, i, 4) {
            Ok(s) => {
                *decoded.entry(format!("{}/{}", s.tags.translation_format, s.tags.rotation_format)).or_insert(0) += 1;
                for q in s.tracks.iter().flat_map(|t| t.rotations.iter()) {
                    keys += 1;
                    worst_len = worst_len.max((q.iter().map(|v| v * v).sum::<f32>().sqrt() - 1.0).abs());
                }
            }
            Err(e) => {
                let why = match e {
                    AnimSeqError::NotDecoded(w) => w,
                    AnimSeqError::Tag(t) => format!("tag {t}"),
                    other => format!("{other:?}").split([' ', '(', '{']).next().unwrap_or("").to_string(),
                };
                *refused.entry(why).or_insert(0) += 1;
            }
        }
    }
    println!("decoded {:?}; refused {:?}; rotation keys {keys}, worst unit-length error {worst_len:e}", decoded, refused);
}
