//! Owner: lane V2-ANIMSEQ (BL2_MMO fork, visual parity plan). `AnimSequence` and `AnimSet` exports read from the
//! player's own 832/46 packages, so a pawn's clips no longer need UModel's `.psa` export: the sequence's tagged
//! properties, then its compressed byte stream, decoded track by track and resampled to one key per frame in the
//! form [`crate::animation::AnimSet`] already holds (the `.psa` reader's form), so binding and posing are unchanged.
//!
//! AI-assisted (Claude Code). Decision: `docs/decisions/2026-12/2026-12-06-*-animation-clips-read-from-the-packages*`.
//! No listing, no decompiler output and no third-party code was used (UModel was not consulted for the first fit; since
//! 2026-12-08 its public MIT source has been read as a format reference for the polar keys and the key placement,
//! nothing copied or translated: decisions 2026-12-08-13 and lane R2-ANIMORACLE's). The public UE3 notions relied on (compression format names, the one-key full-precision rule,
//! constant-key spacing, 4-byte padding with `0x55`) are named where they are used; everything specific to 832/46 and
//! BL2 was fitted against the installed packages with the structural oracles below. **All of it is UNVERIFIED**
//! against the running game.
//!
//! **Tagged properties** (read with `ow_package::props`): `SequenceName`, `NumFrames`, `RateScale` (1 when absent),
//! `SequenceLength`, `TranslationCompressionFormat`, `RotationCompressionFormat`, `KeyEncodingFormat` (absent in every
//! census pawn sequence; taken as UE3's class default `AKF_ConstantKeyLerp`, which the layout check below fits),
//! `CompressedTrackOffsets` (four integers per track: translation offset, translation key count, rotation offset,
//! rotation key count), `CompressedScaleOffsets` (refused when present with data: scale tracks are not decoded; no
//! census sequence has it) and `bIsAdditive` (kept, not applied).
//!
//! **The untagged tail** (fitted): a 4-byte word that is 0 in every census sequence (anything else is refused), then
//! a byte count and that many bytes, ending exactly at the export's end.
//!
//! **The stream** (fitted, constant-key encoding): per track, in track order, the translation keys, padding to a
//! multiple of 4 with `0x55` bytes, then the rotation keys and the same padding. Checked: every track's translation
//! starts where the previous track's padded rotation ended, its rotation starts where its padded translation ended,
//! the last track ends exactly at the stream's end, every pad byte is `0x55`, and every key count is between 1 and
//! `NumFrames`. Every census pawn sequence meets every check (counts in the decision).
//!
//! **Key formats** (each fitted; the format names are UE3's):
//! - a track with one key stores it in full whatever the format: translation 3 floats; rotation 3 floats `x, y, z`
//!   with `w = sqrt(1 - x² - y² - z²)` (UE3's `Float96NoW`), `x² + y² + z²` at most `1 + FLOAT96_SLACK`;
//! - translation `ACF_None`: 3 floats per key; `ACF_Identity`: no bytes, zero;
//! - translation `ACF_IntervalFixed32NoW`: 6 floats (the minimum of X, Y, Z, then the range of X, Y, Z), then one
//!   32-bit word per key: **X in bits 0-9, Y in bits 10-20, Z in bits 21-31**, each `min + (q - h) / h * range` with
//!   `h` 511 for the 10-bit field and 1023 for the 11-bit ones. The field order was fitted from tracks whose
//!   per-axis range is degenerate (a stored range of 0 or 1 holds its field constant at `h`; a hip bobbing up and
//!   down varies only bits 21-31), the formula from the stored values, which use only `h ..= 2h`;
//! - rotation `ACF_PolarEncoded32` / `ACF_PolarEncoded48` (BL2's own formats, no public spec): 4 or 6 bytes per key,
//!   little-endian. The top three bits are the signs of the rotation axis's X, Y, Z (set: negative). Below them an
//!   index `n` (18 or 29 bits), then the rotation angle `q` (11 or 16 bits) with `angle = q / (2^bits - 1) * pi`.
//!   The index places the axis on a grid of rings over one octant: `i = floor(sqrt(n))`, `j = n - i²` (so ring `i`
//!   holds `2i + 1` points), `theta = i / R * pi / 2` from +Z (`R` 511 or 16383) and `phi = j / (2i) * pi / 2` from
//!   +X toward +Y (0 on ring 0). The key is `(axis * sin(angle / 2), cos(angle / 2))`. Fitted from: the bit-flip
//!   profile between consecutive keys (the three fields' boundaries); a twist bone whose bind axis is the X axis
//!   storing exactly `511²` (32-bit) and `16373²` (48-bit); bones whose bind rotation is about Z storing index 0; the
//!   sign bits matching the signs of the conjugated bind axis; and, over the census, first keys of idles lying near the
//!   bind pose and consecutive keys lying close together;
//! - rotation `ACF_None` (4 floats), `ACF_Float96NoW` (3 floats) and `ACF_Identity` (no bytes) by UE3's public
//!   layouts; no census multi-key track uses them, so they are untested against the packages;
//! - anything else (`ACF_Fixed48NoW`, `ACF_IntervalFixed32NoW` and `ACF_Fixed32NoW` rotations, `ACF_Float32NoW`) is
//!   refused with [`AnimSeqError::NotDecoded`]: no census sequence uses it.
//!
//! **Other key encodings** (lane V2-ANIMPERTRACK, fitted, UNVERIFIED): `AKF_VariableKeyLerp` is this layout with a
//! frame table after every part of more than one key; `AKF_PerTrackCompression` has its own layout, two offsets per
//! track and a header per part. Both are described in [`per_track`].//!
//! **Keys as stored.** The rotations are returned as stored. The stored key of a non-root bone is the conjugate of
//! the convention the package mesh's reference skeleton uses (one-key tracks equal the conjugated bind rotation, and
//! their translations equal the bind translation, to the printed precision), which is the convention of the `.psa`
//! keys too, so [`crate::animation::AnimSet::bind`] (which conjugates every non-root key) binds them unchanged.
//!
//! **Frames** ([`PackageSequence::frame_keys`]). With constant-key encoding a track's `n` keys are spread evenly over
//! the sequence's frames: key `k` at frame `k * NumFrames / n`, the last key held past its frame (lane R2-ANIMORACLE,
//! 2026-12-08: UE3's public looping rule, which UE Viewer's export samples by; the earlier `k * (NumFrames - 1) /
//! (n - 1)` put every pawn clip up to 40 degrees off UE Viewer's export near its end). Each frame takes the keys
//! around it, translation linearly and rotation by a normalised lerp along the shorter arc (UE3's public runtime
//! interpolation; UE Viewer slerps, which differs by up to 1.8 degrees between keys far apart). The rate is
//! `NumFrames / SequenceLength * RateScale`, as the `.psa` export gives it. Whether the game spaces and interpolates
//! keys this way is UNVERIFIED.

use std::fmt;

use ow_package::package::Package;
use ow_package::props::{self, ArrayScope, ArrayTyper, ElementType, PropValue};

use crate::animation::{AnimSequence, AnimSet, BoundClip, RawKey};
use crate::skeletal::SkeletalMesh;

/// How far above 1 a one-key rotation's `x² + y² + z²` may be (float rounding of a stored unit quaternion).
pub const FLOAT96_SLACK: f32 = 1e-3;
/// The byte the stream is padded with.
pub const PAD_BYTE: u8 = 0x55;
/// The most frames a sequence may hold (far above any census value; keeps allocations bounded).
pub const MAX_FRAMES: usize = 1 << 16;

/// Why a sequence or set was refused.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq)]
pub enum AnimSeqError {
    /// The export is of another class.
    WrongClass { expected: &'static str, found: String },
    /// The package or tag reader refused it.
    Read(String),
    /// A tagged property is missing or has another type.
    Tag(&'static str),
    /// A format or encoding the reader does not decode.
    NotDecoded(String),
    /// The untagged tail does not have the fitted layout.
    Tail(String),
    /// The stream does not have the fitted layout: the track and what failed.
    Layout { track: usize, what: String },
    /// A decoded value is not finite, or a one-key rotation is longer than a unit quaternion.
    BadKey { track: usize },
}

impl fmt::Display for AnimSeqError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AnimSeqError::WrongClass { expected, found } => write!(f, "the export is a {found}, not an {expected}"),
            AnimSeqError::Read(e) => write!(f, "{e}"),
            AnimSeqError::Tag(name) => write!(f, "tag {name} is missing or of another type"),
            AnimSeqError::NotDecoded(what) => write!(f, "{what} is not decoded"),
            AnimSeqError::Tail(what) => write!(f, "the tail after the tags: {what}"),
            AnimSeqError::Layout { track, what } => write!(f, "track {track}: {what}"),
            AnimSeqError::BadKey { track } => write!(f, "track {track} holds a non-finite or overlong key"),
        }
    }
}

impl std::error::Error for AnimSeqError {}

fn read_err(e: impl fmt::Display) -> AnimSeqError {
    AnimSeqError::Read(e.to_string())
}

/// The array element types of the two classes' tags this reader uses.
struct Typer;

impl ArrayTyper for Typer {
    fn element(&self, scope: &ArrayScope<'_>, property: &str) -> Option<ElementType> {
        if !scope.path.is_empty() {
            return None;
        }
        match property {
            "CompressedTrackOffsets" => Some(ElementType::Int),
            "TrackBoneNames" | "UseTranslationBoneNames" => Some(ElementType::Name),
            "Sequences" => Some(ElementType::Object),
            _ => None,
        }
    }
}

/// An export's tags and the absolute range of its untagged tail.
fn tagged(
    package: &Package,
    index: i32,
    offset: usize,
    class: &'static str,
) -> Result<(Vec<props::PropEntry>, usize, usize), AnimSeqError> {
    let found = crate::texture::class_name(package, index).map_err(read_err)?;
    if found != class {
        return Err(AnimSeqError::WrongClass { expected: class, found });
    }
    let (_, end) = props::property_range(package, index, offset).map_err(read_err)?;
    let walked = props::read_tagged(package, index, offset, &Typer).map_err(read_err)?;
    let base = package.object(index).map_err(read_err)?.offset as usize;
    Ok((walked.entries, base + walked.end, end))
}

fn find<'a>(tags: &'a [props::PropEntry], name: &str) -> Option<&'a PropValue> {
    tags.iter().find(|t| t.index == 0 && t.name.eq_ignore_ascii_case(name)).map(|t| &t.value)
}

/// A sequence's tags (module notes).
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq)]
pub struct SequenceTags {
    pub name: String,
    pub num_frames: usize,
    pub rate_scale: f32,
    pub sequence_length: f32,
    pub translation_format: String,
    pub rotation_format: String,
    pub key_encoding: String,
    /// Per track: translation offset, translation keys, rotation offset, rotation keys (constant-key and
    /// variable-key encodings).
    pub tracks: Vec<[i32; 4]>,
    /// Lane V2-ANIMPERTRACK. Per track: translation part offset, rotation part offset (per-track encoding; `-1` for
    /// a part with no keys; [`per_track`]).
    pub parts: Vec<[i32; 2]>,
    pub additive: bool,
}

impl SequenceTags {
    /// Tags for a synthetic stream (tests): constant-key encoding, rate scale 1, not additive.
    pub fn new(
        name: impl Into<String>,
        num_frames: usize,
        sequence_length: f32,
        translation_format: impl Into<String>,
        rotation_format: impl Into<String>,
        tracks: Vec<[i32; 4]>,
    ) -> Self {
        SequenceTags {
            name: name.into(),
            num_frames,
            rate_scale: 1.0,
            sequence_length,
            translation_format: translation_format.into(),
            rotation_format: rotation_format.into(),
            key_encoding: "AKF_ConstantKeyLerp".into(),
            tracks,
            parts: Vec::new(),
            additive: false,
        }
    }
}

/// One decoded track: its keys as stored (module notes), at least one of each.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq)]
pub struct DecodedTrack {
    pub translations: Vec<[f32; 3]>,
    pub rotations: Vec<[f32; 4]>,
    /// Lane V2-ANIMPERTRACK: each translation key's frame when the stream has a frame table (variable-key and
    /// per-track encodings); `None`: spread evenly over the frames.
    pub translation_frames: Option<Vec<f32>>,
    /// The same for the rotation keys.
    pub rotation_frames: Option<Vec<f32>>,
    /// Lane V2-ANIMPERTRACK: the track stores no translation (a per-track part of `-1`); the bone keeps its bind
    /// translation ([`per_track`], UNVERIFIED). `translations` then holds one zero placeholder.
    pub translation_from_bind: bool,
}

impl DecodedTrack {
    /// A track with evenly spread keys and stored translations (the constant-key form).
    pub fn new(translations: Vec<[f32; 3]>, rotations: Vec<[f32; 4]>) -> Self {
        DecodedTrack { translations, rotations, translation_frames: None, rotation_frames: None, translation_from_bind: false }
    }
}

/// A sequence read from its package.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq)]
pub struct PackageSequence {
    pub tags: SequenceTags,
    pub tracks: Vec<DecodedTrack>,
}

fn read_tags(tags: &[props::PropEntry]) -> Result<SequenceTags, AnimSeqError> {
    let name = match find(tags, "SequenceName") {
        Some(PropValue::Name(n)) => n.clone(),
        _ => return Err(AnimSeqError::Tag("SequenceName")),
    };
    let num_frames = match find(tags, "NumFrames") {
        Some(PropValue::Int(n)) => usize::try_from(*n).ok().filter(|&n| (1..=MAX_FRAMES).contains(&n)),
        _ => None,
    }
    .ok_or(AnimSeqError::Tag("NumFrames"))?;
    let rate_scale = match find(tags, "RateScale") {
        None => 1.0,
        Some(PropValue::Float(r)) if *r > 0.0 => *r,
        _ => return Err(AnimSeqError::Tag("RateScale")),
    };
    let sequence_length = match find(tags, "SequenceLength") {
        Some(PropValue::Float(l)) if *l > 0.0 => *l,
        _ => return Err(AnimSeqError::Tag("SequenceLength")),
    };
    let format = |tag: &'static str, default: &str| match find(tags, tag) {
        None => Ok(default.to_string()),
        Some(PropValue::Enum(e)) => Ok(e.clone()),
        _ => Err(AnimSeqError::Tag(tag)),
    };
    // UE3's class defaults (UNVERIFIED for BL2): every census pawn sequence tags both formats.
    let translation_format = format("TranslationCompressionFormat", "ACF_None")?;
    let rotation_format = format("RotationCompressionFormat", "ACF_Float96NoW")?;
    let key_encoding = format("KeyEncodingFormat", "AKF_ConstantKeyLerp")?;
    let offsets: Vec<i32> = match find(tags, "CompressedTrackOffsets") {
        Some(PropValue::Array(items)) => items
            .iter()
            .map(|v| match v {
                PropValue::Int(i) => Ok(*i),
                _ => Err(AnimSeqError::Tag("CompressedTrackOffsets")),
            })
            .collect::<Result<_, _>>()?,
        None => Vec::new(),
        _ => return Err(AnimSeqError::Tag("CompressedTrackOffsets")),
    };
    // Four integers per track with constant-key and variable-key encoding, two with per-track compression (lane
    // V2-ANIMPERTRACK); another encoding's layout is not read (it is refused by `decode_stream` with its name).
    let per_track = key_encoding == "AKF_PerTrackCompression";
    let constant = matches!(key_encoding.as_str(), "AKF_ConstantKeyLerp" | "AKF_VariableKeyLerp");
    if (constant && offsets.len() % 4 != 0) || (per_track && offsets.len() % 2 != 0) {
        return Err(AnimSeqError::Tag("CompressedTrackOffsets"));
    }
    match find(tags, "CompressedScaleOffsets") {
        None => {}
        Some(PropValue::Array(a)) if a.is_empty() => {}
        Some(_) => return Err(AnimSeqError::NotDecoded("CompressedScaleOffsets (scale tracks)".into())),
    }
    let additive = matches!(find(tags, "bIsAdditive"), Some(PropValue::Bool(true)));
    Ok(SequenceTags {
        name,
        num_frames,
        rate_scale,
        sequence_length,
        translation_format,
        rotation_format,
        key_encoding,
        tracks: if constant { offsets.chunks_exact(4).map(|c| [c[0], c[1], c[2], c[3]]).collect() } else { Vec::new() },
        parts: if per_track { offsets.chunks_exact(2).map(|c| [c[0], c[1]]).collect() } else { Vec::new() },
        additive,
    })
}

/// Reads `AnimSequence` export `index` (its tags from `property_offset`) and decodes every track (module notes).
pub fn read_sequence(package: &Package, index: i32, property_offset: usize) -> Result<PackageSequence, AnimSeqError> {
    let (entries, tail_at, end) = tagged(package, index, property_offset, "AnimSequence")?;
    let tags = read_tags(&entries)?;
    let data = package.reader().bytes();
    let tail = data.get(tail_at..end).ok_or_else(|| AnimSeqError::Tail("outside the package".into()))?;
    let tracks = decode_tail(&tags, tail)?;
    Ok(PackageSequence { tags, tracks })
}

/// Checks the untagged tail's fitted layout and decodes its stream (module notes); public for the synthetic tests.
pub fn decode_tail(tags: &SequenceTags, tail: &[u8]) -> Result<Vec<DecodedTrack>, AnimSeqError> {
    if tail.len() < 8 {
        return Err(AnimSeqError::Tail(format!("{} bytes, fewer than 8", tail.len())));
    }
    let word = u32_at(tail, 0);
    if word != 0 {
        return Err(AnimSeqError::Tail(format!("leading word {word:#x}, not 0")));
    }
    let count = u32_at(tail, 4) as usize;
    if count != tail.len() - 8 {
        return Err(AnimSeqError::Tail(format!("count {count} against {} bytes", tail.len() - 8)));
    }
    decode_stream(tags, &tail[8..])
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

fn f32_at(b: &[u8], at: usize) -> f32 {
    f32::from_bits(u32_at(b, at))
}

fn pad4(at: usize) -> usize {
    at.div_ceil(4) * 4
}

fn vec3_at(b: &[u8], at: usize) -> [f32; 3] {
    [f32_at(b, at), f32_at(b, at + 4), f32_at(b, at + 8)]
}

/// Decodes the stream for the tags' formats (module notes).
pub fn decode_stream(tags: &SequenceTags, stream: &[u8]) -> Result<Vec<DecodedTrack>, AnimSeqError> {
    // Lane V2-ANIMPERTRACK: the per-track stream has its own layout; the variable-key one is this layout plus a
    // frame table after each multi-key part (module notes of `per_track`).
    let variable = match tags.key_encoding.as_str() {
        "AKF_ConstantKeyLerp" => false,
        "AKF_VariableKeyLerp" => true,
        "AKF_PerTrackCompression" => return per_track::decode(tags, stream),
        other => return Err(AnimSeqError::NotDecoded(format!("key encoding {other}"))),
    };
    let trans_size = match tags.translation_format.as_str() {
        "ACF_None" => 12,
        "ACF_IntervalFixed32NoW" => 4,
        "ACF_Identity" => 0,
        other => return Err(AnimSeqError::NotDecoded(format!("translation format {other}"))),
    };
    let rot_size = match tags.rotation_format.as_str() {
        "ACF_None" => 16,
        "ACF_Float96NoW" => 12,
        "ACF_PolarEncoded32" => 4,
        "ACF_PolarEncoded48" => 6,
        "ACF_Identity" => 0,
        other => return Err(AnimSeqError::NotDecoded(format!("rotation format {other}"))),
    };
    let layout = |track: usize, what: String| AnimSeqError::Layout { track, what };
    let past = |track: usize, part: &str| AnimSeqError::Layout { track, what: format!("{part} past the stream") };
    let mut tracks = Vec::with_capacity(tags.tracks.len());
    let mut expected_start = 0usize;
    for (t, &[to, tn, ro, rn]) in tags.tracks.iter().enumerate() {
        let count = |n: i32| usize::try_from(n).ok().filter(|&n| (1..=tags.num_frames).contains(&n));
        let (Some(tn), Some(rn)) = (count(tn), count(rn)) else {
            return Err(layout(t, format!("key counts {tn} and {rn} outside 1..={}", tags.num_frames)));
        };
        let (Ok(to), Ok(ro)) = (usize::try_from(to), usize::try_from(ro)) else {
            return Err(layout(t, "a negative offset".into()));
        };
        if to != expected_start {
            return Err(layout(t, format!("translation at {to}, the previous track ended at {expected_start}")));
        }
        // Translation.
        let (translations, t_end): (Vec<[f32; 3]>, usize) = if tn == 1 {
            let k = take(stream, to, 12).ok_or_else(|| past(t, "translation"))?;
            (vec![vec3_at(k, 0)], to + 12)
        } else {
            match trans_size {
                0 => (vec![[0.0; 3]; tn], to),
                12 => {
                    let k = take(stream, to, 12 * tn).ok_or_else(|| past(t, "translation"))?;
                    ((0..tn).map(|i| vec3_at(k, 12 * i)).collect(), to + 12 * tn)
                }
                _ => {
                    let k = take(stream, to, 24 + 4 * tn).ok_or_else(|| past(t, "translation"))?;
                    let (mins, ranges) = (vec3_at(k, 0), vec3_at(k, 12));
                    ((0..tn).map(|i| interval_fixed32(u32_at(k, 24 + 4 * i), mins, ranges)).collect(), to + 24 + 4 * tn)
                }
            }
        };
        let (translation_frames, t_end) = variable_frames(stream, variable, tn, t_end, tags.num_frames).map_err(|w| layout(t, w))?;
        check_pad(stream, t_end, ro).map_err(|w| layout(t, w))?;
        // Rotation.
        let (rotations, r_end) = if rn == 1 {
            let k = take(stream, ro, 12).ok_or_else(|| past(t, "rotation"))?;
            (vec![float96(k).ok_or(AnimSeqError::BadKey { track: t })?], ro + 12)
        } else {
            let k = take(stream, ro, rot_size * rn).ok_or_else(|| past(t, "rotation"))?;
            let keys: Option<Vec<[f32; 4]>> = (0..rn)
                .map(|i| {
                    let b = &k[rot_size * i..rot_size * (i + 1)];
                    match rot_size {
                        0 => Some([0.0, 0.0, 0.0, 1.0]),
                        16 => Some([f32_at(b, 0), f32_at(b, 4), f32_at(b, 8), f32_at(b, 12)]),
                        12 => float96(b),
                        4 => Some(polar(u64::from(u32_at(b, 0)), PolarForm::Bits32)),
                        _ => {
                            let mut w = [0u8; 8];
                            w[..6].copy_from_slice(b);
                            Some(polar(u64::from_le_bytes(w), PolarForm::Bits48))
                        }
                    }
                })
                .collect();
            (keys.ok_or(AnimSeqError::BadKey { track: t })?, ro + rot_size * rn)
        };
        let (rotation_frames, r_end) = variable_frames(stream, variable, rn, r_end, tags.num_frames).map_err(|w| layout(t, w))?;
        let next = pad4(r_end);
        check_pad(stream, r_end, next).map_err(|w| layout(t, w))?;
        expected_start = next;
        let finite = translations.iter().flatten().chain(rotations.iter().flatten()).all(|v| v.is_finite());
        if !finite {
            return Err(AnimSeqError::BadKey { track: t });
        }
        tracks.push(DecodedTrack { translations, rotations, translation_frames, rotation_frames, translation_from_bind: false });
    }
    if expected_start != stream.len() {
        return Err(layout(tags.tracks.len(), format!("the tracks end at {expected_start} of {} bytes", stream.len())));
    }
    Ok(tracks)
}

/// Lane V2-ANIMPERTRACK: the variable-key form's frame table after a part of `n > 1` keys ending at `end` (fitted,
/// UNVERIFIED: every census variable-key part with several keys has one, aligned to 4 and checked as the per-track
/// tables are). Returns the frames and the table's end; nothing for the constant-key form or one key.
fn variable_frames(stream: &[u8], variable: bool, n: usize, end: usize, frames: usize) -> Result<(Option<Vec<f32>>, usize), String> {
    if !variable || n == 1 {
        return Ok((None, end));
    }
    let (f, e) = per_track::frame_table(stream, end, n, frames)?;
    Ok((Some(f), e))
}

fn take(stream: &[u8], at: usize, len: usize) -> Option<&[u8]> {
    stream.get(at..at.checked_add(len)?)
}

/// The bytes from `from` to `to` must be the 4-byte padding: `to` is `from` rounded up, every byte [`PAD_BYTE`].
fn check_pad(stream: &[u8], from: usize, to: usize) -> Result<(), String> {
    if to != pad4(from) {
        return Err(format!("data ends at {from}, the next part starts at {to}"));
    }
    match stream.get(from..to) {
        Some(p) if p.iter().all(|&b| b == PAD_BYTE) => Ok(()),
        Some(_) => Err(format!("padding at {from} is not 0x55")),
        None => Err("padding past the stream".into()),
    }
}

/// A one-key rotation: `x, y, z` and the non-negative `w` that makes a unit quaternion (module notes).
fn float96(b: &[u8]) -> Option<[f32; 4]> {
    let [x, y, z] = vec3_at(b, 0);
    let sq = x * x + y * y + z * z;
    if !sq.is_finite() || sq > 1.0 + FLOAT96_SLACK {
        return None;
    }
    Some([x, y, z, (1.0 - sq).max(0.0).sqrt()])
}

/// One `ACF_IntervalFixed32NoW` translation key (module notes: X bits 0-9, Y 10-20, Z 21-31).
pub fn interval_fixed32(word: u32, mins: [f32; 3], ranges: [f32; 3]) -> [f32; 3] {
    let x = (word & 0x3ff) as f32;
    let y = ((word >> 10) & 0x7ff) as f32;
    let z = (word >> 21) as f32;
    [
        (x - 511.0) / 511.0 * ranges[0] + mins[0],
        (y - 1023.0) / 1023.0 * ranges[1] + mins[1],
        (z - 1023.0) / 1023.0 * ranges[2] + mins[2],
    ]
}

/// The two polar forms (module notes).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PolarForm {
    Bits32,
    Bits48,
}

impl PolarForm {
    /// (total bits, index bits, angle bits, last ring).
    fn widths(self) -> (u32, u32, u32, u64) {
        match self {
            PolarForm::Bits32 => (32, 18, 11, 511),
            PolarForm::Bits48 => (48, 29, 16, 16383),
        }
    }
}

/// One polar-encoded rotation key, `(x, y, z, w)` with `w >= 0` (module notes). Always a unit quaternion (within
/// float rounding).
///
/// BL2_MMO fork, 2026-12-08: the low field `d` (its value over its maximum) gives `w = 1 - d * d` directly, and the
/// vector part has length `sqrt(1 - w * w)`; the earlier reading took `d` as a rotation angle over pi (`w =
/// cos(d * pi / 2)`), which put every key up to about 7.6 degrees off. The ring and step angles scale by
/// [`POLAR_ANGLE_SCALE`], slightly more than pi / 2. Both were learned by reading UE Viewer's decoder (MIT,
/// THIRD_PARTY.md) as a format reference, not copied, and checked by the comparison oracle: our decode of the
/// first-person pistol set against UModel's `.psa` export of the same set (decision 2026-12-08-13).
pub fn polar(word: u64, form: PolarForm) -> [f32; 4] {
    let (bits, index_bits, angle_bits, rings) = form.widths();
    let field_max = (1u64 << angle_bits) - 1;
    // u64 to f64 is exact below 2^53; these fields have at most 29 bits.
    let d = (word & field_max) as f64 / field_max as f64;
    let w = 1.0 - d * d;
    let n = (word >> angle_bits) & ((1u64 << index_bits) - 1);
    let i = n.isqrt();
    let j = n - i * i;
    let scale = f64::from(POLAR_ANGLE_SCALE);
    // The 32-bit index cannot pass ring 511. The 48-bit one could pass ring 16383 (its top bit is clear in every census
    // key); such a ring is held at the equator rather than read past the octant.
    let theta = i.min(rings) as f64 / rings as f64 * scale;
    let phi = if i == 0 { 0.0 } else { j as f64 / (2 * i) as f64 * scale };
    let dir = [theta.sin() * phi.cos(), theta.sin() * phi.sin(), theta.cos()];
    let len = dir.iter().map(|c| c * c).sum::<f64>().sqrt();
    let s = if len > 0.0 { (1.0 - w * w).max(0.0).sqrt() / len } else { 0.0 };
    let mut v = dir.map(|c| c * s);
    let signs = word >> (bits - 3);
    for (k, c) in v.iter_mut().enumerate() {
        if signs & (4 >> k) != 0 {
            *c = -*c;
        }
    }
    [v[0] as f32, v[1] as f32, v[2] as f32, w as f32]
}

/// The polar keys' angle scale (radians per full ring or step range): UE Viewer's reading, a little over pi / 2
/// (see [`polar`]).
pub const POLAR_ANGLE_SCALE: f32 = 1.571_796_3;

impl PackageSequence {
    /// Frames per second, `NumFrames / SequenceLength * RateScale` (the `.psa` export's rate).
    pub fn frame_rate(&self) -> f32 {
        self.tags.num_frames as f32 / self.tags.sequence_length * self.tags.rate_scale
    }

    /// The keys resampled to one per frame per track, frame-major (module notes, "Frames").
    pub fn frame_keys(&self) -> Vec<RawKey> {
        let n = self.tags.num_frames;
        let mut out = Vec::with_capacity(n * self.tracks.len());
        for f in 0..n {
            for track in &self.tracks {
                let lerp3 = |a: [f32; 3], b: [f32; 3], t: f32| [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t);
                let translation = match &track.translation_frames {
                    Some(at) => sample_at(&track.translations, at, f, lerp3),
                    None => sample(&track.translations, f, n, lerp3),
                };
                let rotation = match &track.rotation_frames {
                    Some(at) => sample_at(&track.rotations, at, f, nlerp),
                    None => sample(&track.rotations, f, n, nlerp),
                };
                out.push(RawKey { translation, rotation });
            }
        }
        out
    }

    /// The sequence in the `.psa` reader's form.
    pub fn to_anim_sequence(&self) -> AnimSequence {
        AnimSequence {
            name: self.tags.name.clone(),
            group: String::new(),
            frame_rate: self.frame_rate(),
            frame_count: self.tags.num_frames,
            track_time: self.tags.num_frames as f32,
            keys: self.frame_keys(),
        }
    }
}

/// The value of `keys` (spread evenly over `frames` frames) at frame `f`.
fn sample<T: Copy>(keys: &[T], f: usize, frames: usize, lerp: impl Fn(T, T, f32) -> T) -> T {
    let n = keys.len();
    if n == 1 || frames <= 1 {
        return keys[0];
    }
    // Lane R2-ANIMORACLE: key `k` sits at frame `k * frames / n` (UE3's public looping rule, as UE Viewer samples;
    // the earlier `k * (frames - 1) / (n - 1)` stretched the keys over the last frame). Past the last key's frame
    // the last key holds. usize to f64 is exact for these bounded counts (MAX_FRAMES); the floor is in 0..n.
    let pos = f as f64 * n as f64 / frames as f64;
    let k = (pos.floor() as usize).min(n - 1);
    if k + 1 >= n {
        return keys[n - 1];
    }
    lerp(keys[k], keys[k + 1], (pos - k as f64) as f32)
}

/// Lane V2-ANIMPERTRACK: the value of `keys`, key `k` at frame `frames[k]` (increasing), at frame `f`: the keys
/// around it interpolated, held before the first key and after the last (UNVERIFIED for the game).
fn sample_at<T: Copy>(keys: &[T], frames: &[f32], f: usize, lerp: impl Fn(T, T, f32) -> T) -> T {
    // usize to f32 is exact for these bounded counts (MAX_FRAMES).
    let x = f as f32;
    let after = frames.partition_point(|&k| k <= x);
    if after == 0 {
        return keys[0];
    }
    if after >= keys.len() {
        return keys[keys.len() - 1];
    }
    let (a, b) = (frames[after - 1], frames[after]);
    lerp(keys[after - 1], keys[after], (x - a) / (b - a))
}

fn nlerp(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    let dot: f32 = (0..4).map(|i| a[i] * b[i]).sum();
    let s = if dot < 0.0 { -1.0 } else { 1.0 };
    let q = [0, 1, 2, 3].map(|i| a[i] * (1.0 - t) + b[i] * s * t);
    let len = q.iter().map(|v| v * v).sum::<f32>().sqrt();
    if len > 0.0 { q.map(|v| v / len) } else { a }
}

/// An `AnimSet`'s tags.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq)]
pub struct PackageAnimSet {
    pub track_bones: Vec<String>,
    /// `bAnimRotationOnly` (false when absent, UE3's default).
    pub rotation_only: bool,
    pub translation_bones: Vec<String>,
    /// The sequences' object references in the set's package.
    pub sequences: Vec<i32>,
}

/// Reads `AnimSet` export `index`'s tags.
pub fn read_anim_set(package: &Package, index: i32, property_offset: usize) -> Result<PackageAnimSet, AnimSeqError> {
    let (entries, _, _) = tagged(package, index, property_offset, "AnimSet")?;
    let names = |tag: &'static str| -> Result<Vec<String>, AnimSeqError> {
        match find(&entries, tag) {
            None => Ok(Vec::new()),
            Some(PropValue::Array(items)) => items
                .iter()
                .map(|v| match v {
                    PropValue::Name(n) => Ok(n.clone()),
                    _ => Err(AnimSeqError::Tag(tag)),
                })
                .collect(),
            _ => Err(AnimSeqError::Tag(tag)),
        }
    };
    let sequences = match find(&entries, "Sequences") {
        Some(PropValue::Array(items)) => items
            .iter()
            .map(|v| match v {
                PropValue::Object(o) => Ok(*o),
                _ => Err(AnimSeqError::Tag("Sequences")),
            })
            .collect::<Result<_, _>>()?,
        None => Vec::new(),
        _ => return Err(AnimSeqError::Tag("Sequences")),
    };
    Ok(PackageAnimSet {
        track_bones: names("TrackBoneNames")?,
        rotation_only: matches!(find(&entries, "bAnimRotationOnly"), Some(PropValue::Bool(true))),
        translation_bones: names("UseTranslationBoneNames")?,
        sequences,
    })
}

/// A set read from its package: the clips that decoded, and each refused sequence with the reason.
#[non_exhaustive]
#[derive(Debug, Clone)]
pub struct ReadSet {
    pub set: AnimSet,
    pub tags: PackageAnimSet,
    /// Each decoded sequence's tags, in the order of `set.sequences`.
    pub decoded: Vec<SequenceTags>,
    /// Lane V2-ANIMPERTRACK: per decoded sequence (the order of `decoded`), the track bones whose translation is the
    /// bind translation ([`apply_bind_translations`]).
    pub bind_translation_bones: Vec<Vec<String>>,
    pub refused: Vec<(String, AnimSeqError)>,
}

/// Reads `AnimSet` export `index` and every sequence it names that is an export of the same package (module notes).
/// A sequence that does not decode, or whose track count is not the set's, is listed in [`ReadSet::refused`].
pub fn read_set(package: &Package, index: i32, property_offset: usize) -> Result<ReadSet, AnimSeqError> {
    let tags = read_anim_set(package, index, property_offset)?;
    let mut sequences = Vec::new();
    let mut decoded = Vec::new();
    let mut bind_bones = Vec::new();
    let mut refused = Vec::new();
    for &r in &tags.sequences {
        let label = package.path_of(r).unwrap_or_else(|_| format!("object {r}"));
        if r <= 0 {
            refused.push((label, AnimSeqError::NotDecoded("a sequence outside the set's package".into())));
            continue;
        }
        match read_sequence(package, r, property_offset) {
            Ok(s) if s.tracks.len() == tags.track_bones.len() => {
                let from_bind = s.tracks.iter().zip(&tags.track_bones).filter(|(t, _)| t.translation_from_bind);
                bind_bones.push(from_bind.map(|(_, b)| b.clone()).collect());
                sequences.push(s.to_anim_sequence());
                decoded.push(s.tags);
            }
            Ok(s) => {
                let what = format!("{} tracks against the set's {} track bones", s.tracks.len(), tags.track_bones.len());
                refused.push((label, AnimSeqError::Layout { track: s.tracks.len(), what }));
            }
            Err(e) => refused.push((label, e)),
        }
    }
    let set = AnimSet { version: 0, track_bones: tags.track_bones.clone(), sequences, ignored_chunks: Vec::new() };
    Ok(ReadSet { set, tags, decoded, bind_translation_bones: bind_bones, refused })
}

/// Lane V2-ANIMPERTRACK: a bound clip's tracks for `bones` (by name) take the mesh's bind translation at every frame
/// (a per-track translation part of `-1`; [`per_track`], UNVERIFIED). Bones the mesh lacks are skipped.
pub fn apply_bind_translations(clip: &mut BoundClip, mesh: &SkeletalMesh, bones: &[String]) {
    for name in bones {
        let Some(i) = mesh.bone_index(name) else {
            continue;
        };
        if let Some(keys) = clip.tracks.get_mut(i).and_then(|t| t.as_mut()) {
            for k in keys.iter_mut() {
                k.translation = mesh.bones[i].bind.translation;
            }
        }
    }
}

/// UE3's `bAnimRotationOnly` (public engine behaviour; UNVERIFIED for BL2): a bound clip of such a set takes each
/// bone's translation from the mesh's bind pose, except the bones in `UseTranslationBoneNames`. No census set sets
/// it; kept so that a set that does is not posed with its stored translations.
pub fn apply_rotation_only(clip: &mut BoundClip, mesh: &SkeletalMesh, tags: &PackageAnimSet) {
    if !tags.rotation_only {
        return;
    }
    for (track, bone) in clip.tracks.iter_mut().zip(&mesh.bones) {
        let Some(keys) = track.as_mut() else {
            continue;
        };
        if tags.translation_bones.iter().any(|n| n.eq_ignore_ascii_case(&bone.name)) {
            continue;
        }
        for k in keys.iter_mut() {
            k.translation = bone.bind.translation;
        }
    }
}

/// Leaves out of `set` every track whose bone `mesh` does not have, with its keys, and returns how many. UE3 maps
/// each mesh bone to a track by name and leaves a track no bone names unused (public engine behaviour; UNVERIFIED for
/// BL2). The census has such sets: Claptrap's sets carry track bones his Sanctuary mesh lacks.
pub fn drop_unknown_tracks(set: &mut AnimSet, mesh: &SkeletalMesh) -> usize {
    let keep: Vec<bool> = set.track_bones.iter().map(|n| mesh.bones.iter().any(|b| &b.name == n)).collect();
    let dropped = keep.iter().filter(|k| !**k).count();
    if dropped == 0 {
        return 0;
    }
    let tracks = keep.len();
    for seq in &mut set.sequences {
        let mut i = 0usize;
        seq.keys.retain(|_| {
            let k = keep[i % tracks];
            i += 1;
            k
        });
    }
    let mut names = std::mem::take(&mut set.track_bones).into_iter();
    set.track_bones = keep.iter().filter_map(|&k| names.next().filter(|_| k)).collect();
    dropped
}

pub mod per_track;

#[cfg(test)]
mod tests;
