//! Owner: lane V2-ANIMPERTRACK (BL2_MMO fork, visual parity plan). The `AKF_PerTrackCompression` stream of an
//! `AnimSequence`, and the frame tables of `AKF_VariableKeyLerp`, fitted against the installed packages.
//!
//! AI-assisted (Claude Code). Decision: `docs/decisions/2026-12/*-per-track-compressed-animation-clips*`. No listing,
//! no decompiler output and no third-party code was used. The shape (a header word per part packing the format, a
//! component mask, a time-key flag and the key count; an optional frame table; `INDEX_NONE` for a part with no keys)
//! is UE3's public per-track codec; every detail below was fitted against the installed packages with the structural
//! oracles named, and **all of it is UNVERIFIED** against the running game.
//!
//! **Offsets** (`CompressedTrackOffsets`): two integers per track, the byte offsets in the stream of the track's
//! translation part and rotation part; `-1` for a part that holds nothing. Every present part starts where the
//! previous present part ended (track order, translation before rotation), the last ends at the stream's end.
//!
//! **A part**: a 32-bit header, format in bits 28-31 (the package's `AnimationCompressionFormat` enumerators: 1
//! `ACF_Float96NoW`, 3 `ACF_IntervalFixed32NoW`, 8 `ACF_Identity`, 9 `ACF_PolarEncoded32`, 10 `ACF_PolarEncoded48`),
//! flags in bits 24-27 (bits 0-2 the X, Y, Z component mask, bit 3 a frame table follows), key count in bits 0-23.
//! Then the format's fixed data and keys, then, with the flag, padding to 4 with `0x55` and one frame index per key
//! (a byte when `NumFrames` is below 256, else 16 bits), then padding to 4 with `0x55`.
//! - translation `ACF_Float96NoW`: per key one float per component in the mask (absent components 0);
//! - translation `ACF_IntervalFixed32NoW`: per present component its minimum and range (interleaved, unlike the
//!   constant-key form's three minimums then three ranges), then one 32-bit word per key packed as the constant-key
//!   form packs it (X bits 0-9, Y 10-20, Z 21-31, `min + (q - h) / h * range`); an absent component's field holds
//!   `h` and decodes to 0;
//! - rotation `ACF_Float96NoW` (mask 7 only): `x, y, z` per key, `w` the non-negative completion;
//! - rotation `ACF_PolarEncoded32` / `ACF_PolarEncoded48`: the constant-key form's polar keys (mask 7 only);
//! - `ACF_Identity`: no bytes; translation 0, rotation identity (UE3's meaning; no census part uses it).
//!
//! Unlike the constant-key form, a one-key part is stored in its format (a 4-byte polar key, a masked Float96).
//!
//! **A translation part of `-1`** is taken as the bone's bind (reference-pose) translation ([`DecodedTrack::
//! translation_from_bind`]): the census's `-1` translations sit on bones whose bind translations are far from zero
//! (a spine bone 123 uu above its parent), and the one-key translations stored elsewhere equal the bind translation
//! (median difference 1e-5 uu on the first-person arms). A rotation part of `-1` occurs in no census sequence and is
//! refused.
//!
//! **Frames**: with a frame table a key sits at its frame; without one, the part's keys are spread evenly over the
//! sequence as in the constant-key form. Checked: the frame indices increase strictly and stay below `NumFrames`.

use super::{
    AnimSeqError, DecodedTrack, FLOAT96_SLACK, PAD_BYTE, PolarForm, SequenceTags, f32_at, interval_fixed32, pad4, polar,
    u32_at,
};

/// The format enumerators of the package's `AnimationCompressionFormat` (read from `Engine.upk`).
pub const FORMAT_FLOAT96: u32 = 1;
pub const FORMAT_INTERVAL32: u32 = 3;
pub const FORMAT_IDENTITY: u32 = 8;
pub const FORMAT_POLAR32: u32 = 9;
pub const FORMAT_POLAR48: u32 = 10;
/// Header flag bit 3: a frame table follows the keys.
pub const FLAG_FRAME_TABLE: u32 = 8;

/// A part's header fields (module notes).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PartHeader {
    pub format: u32,
    pub mask: u32,
    pub frame_table: bool,
    pub keys: usize,
}

impl PartHeader {
    pub fn parse(word: u32) -> PartHeader {
        PartHeader {
            format: word >> 28,
            mask: (word >> 24) & 7,
            frame_table: (word >> 24) & FLAG_FRAME_TABLE != 0,
            keys: (word & 0x00ff_ffff) as usize,
        }
    }

    /// The header word for these fields (the synthetic tests build streams with it).
    pub fn word(&self) -> u32 {
        (self.format << 28) | (self.mask << 24) | if self.frame_table { FLAG_FRAME_TABLE << 24 } else { 0 } | self.keys as u32
    }
}

/// The name of a header's format, for refusals.
fn format_name(format: u32) -> String {
    const NAMES: [&str; 11] = [
        "ACF_None",
        "ACF_Float96NoW",
        "ACF_Fixed48NoW",
        "ACF_IntervalFixed32NoW",
        "ACF_Fixed32NoW",
        "ACF_Float32NoW",
        "ACF_Delta40NoW",
        "ACF_Delta48NoW",
        "ACF_Identity",
        "ACF_PolarEncoded32",
        "ACF_PolarEncoded48",
    ];
    NAMES.get(format as usize).map_or_else(|| format!("format {format}"), |n| (*n).to_string())
}

/// One decoded part: its keys and, with a frame table, each key's frame.
struct Part<T> {
    keys: Vec<T>,
    frames: Option<Vec<f32>>,
    end: usize,
}

/// Reads a frame table of `n` entries at `at` (aligned to 4 first, the gap padded) and checks it (module notes).
/// Returns the frames and the table's end. Shared with the variable-key form.
pub(super) fn frame_table(stream: &[u8], at: usize, n: usize, num_frames: usize) -> Result<(Vec<f32>, usize), String> {
    let start = pad4(at);
    let gap = stream.get(at..start).ok_or("the frame table is past the stream")?;
    if gap.iter().any(|&b| b != PAD_BYTE) {
        return Err(format!("padding at {at} before the frame table is not 0x55"));
    }
    let wide = num_frames >= 256;
    let size = if wide { 2 * n } else { n };
    let table = start.checked_add(size).and_then(|e| stream.get(start..e)).ok_or("the frame table is past the stream")?;
    let frames: Vec<usize> = if wide {
        table.chunks_exact(2).map(|c| usize::from(u16::from_le_bytes([c[0], c[1]]))).collect()
    } else {
        table.iter().map(|&b| usize::from(b)).collect()
    };
    if frames.windows(2).any(|w| w[0] >= w[1]) || frames.iter().any(|&f| f >= num_frames) {
        return Err(format!("frame table {frames:?} is not increasing within 0..{num_frames}"));
    }
    // usize to f32 is exact below 2^24; frames are below 2^16.
    Ok((frames.into_iter().map(|f| f as f32).collect(), start + size))
}

/// The header and the checks every part shares: key count in `1..=NumFrames`, a frame table only with several keys.
fn header(stream: &[u8], at: usize, num_frames: usize) -> Result<PartHeader, String> {
    let word = stream.get(at..at + 4).ok_or("the header is past the stream")?;
    let h = PartHeader::parse(u32::from_le_bytes([word[0], word[1], word[2], word[3]]));
    if !(1..=num_frames).contains(&h.keys) {
        return Err(format!("{} keys outside 1..={num_frames}", h.keys));
    }
    Ok(h)
}

/// The keys' bytes, then the frame table if flagged; returns the frames and where the part's data ends.
fn tail(stream: &[u8], h: &PartHeader, keys_end: usize, num_frames: usize) -> Result<(Option<Vec<f32>>, usize), String> {
    if !h.frame_table {
        return Ok((None, keys_end));
    }
    let (frames, end) = frame_table(stream, keys_end, h.keys, num_frames)?;
    Ok((Some(frames), end))
}

fn bytes(stream: &[u8], at: usize, len: usize) -> Result<&[u8], String> {
    at.checked_add(len).and_then(|e| stream.get(at..e)).ok_or_else(|| "keys past the stream".to_string())
}

fn translation_part(stream: &[u8], at: usize, num_frames: usize) -> Result<Part<[f32; 3]>, String> {
    let h = header(stream, at, num_frames)?;
    let present: Vec<usize> = (0..3).filter(|c| h.mask & (1 << c) != 0).collect();
    let body = at + 4;
    let (keys, keys_end) = match h.format {
        FORMAT_FLOAT96 => {
            if present.is_empty() {
                return Err("a Float96 translation with an empty component mask".into());
            }
            let stride = 4 * present.len();
            let b = bytes(stream, body, stride * h.keys)?;
            let keys = (0..h.keys)
                .map(|k| {
                    let mut v = [0.0f32; 3];
                    for (j, &c) in present.iter().enumerate() {
                        v[c] = f32_at(b, k * stride + 4 * j);
                    }
                    v
                })
                .collect();
            (keys, body + stride * h.keys)
        }
        FORMAT_INTERVAL32 => {
            if present.is_empty() {
                return Err("an interval translation with an empty component mask".into());
            }
            let fixed = 8 * present.len();
            let b = bytes(stream, body, fixed + 4 * h.keys)?;
            let (mut mins, mut ranges) = ([0.0f32; 3], [0.0f32; 3]);
            for (j, &c) in present.iter().enumerate() {
                mins[c] = f32_at(b, 8 * j);
                ranges[c] = f32_at(b, 8 * j + 4);
            }
            let keys = (0..h.keys).map(|k| interval_fixed32(u32_at(b, fixed + 4 * k), mins, ranges)).collect();
            (keys, body + fixed + 4 * h.keys)
        }
        FORMAT_IDENTITY => (vec![[0.0; 3]; h.keys], body),
        other => return Err(format!("translation {} not decoded", format_name(other))),
    };
    let (frames, end) = tail(stream, &h, keys_end, num_frames)?;
    Ok(Part { keys, frames, end })
}

fn rotation_part(stream: &[u8], at: usize, num_frames: usize) -> Result<Part<[f32; 4]>, String> {
    let h = header(stream, at, num_frames)?;
    let body = at + 4;
    let size = match h.format {
        FORMAT_FLOAT96 => 12,
        FORMAT_POLAR32 => 4,
        FORMAT_POLAR48 => 6,
        FORMAT_IDENTITY => 0,
        other => return Err(format!("rotation {} not decoded", format_name(other))),
    };
    if size > 0 && h.mask != 7 {
        return Err(format!("rotation {} with component mask {}", format_name(h.format), h.mask));
    }
    let b = bytes(stream, body, size * h.keys)?;
    let mut keys = Vec::with_capacity(h.keys);
    for k in 0..h.keys {
        let key = &b[size * k..size * (k + 1)];
        keys.push(match h.format {
            FORMAT_FLOAT96 => {
                let [x, y, z] = [f32_at(key, 0), f32_at(key, 4), f32_at(key, 8)];
                let sq = x * x + y * y + z * z;
                if !sq.is_finite() || sq > 1.0 + FLOAT96_SLACK {
                    return Err("an overlong Float96 rotation".into());
                }
                [x, y, z, (1.0 - sq).max(0.0).sqrt()]
            }
            FORMAT_POLAR32 => polar(u64::from(u32_at(key, 0)), PolarForm::Bits32),
            FORMAT_POLAR48 => {
                let mut w = [0u8; 8];
                w[..6].copy_from_slice(key);
                polar(u64::from_le_bytes(w), PolarForm::Bits48)
            }
            _ => [0.0, 0.0, 0.0, 1.0],
        });
    }
    let (frames, end) = tail(stream, &h, body + size * h.keys, num_frames)?;
    Ok(Part { keys, frames, end })
}

/// Checks the padding from `from` to the next 4-byte boundary and returns that boundary.
fn padded(stream: &[u8], from: usize) -> Result<usize, String> {
    let to = pad4(from);
    match stream.get(from..to) {
        Some(p) if p.iter().all(|&b| b == PAD_BYTE) => Ok(to),
        Some(_) => Err(format!("padding at {from} is not 0x55")),
        None => Err("padding past the stream".into()),
    }
}

/// Decodes a per-track stream: `tags.parts` holds the offsets (module notes).
pub fn decode(tags: &SequenceTags, stream: &[u8]) -> Result<Vec<DecodedTrack>, AnimSeqError> {
    let layout = |track: usize, what: String| AnimSeqError::Layout { track, what };
    let mut next = 0usize;
    let mut tracks = Vec::with_capacity(tags.parts.len());
    for (t, &[to, ro]) in tags.parts.iter().enumerate() {
        let start = |o: i32, next: usize| -> Result<Option<usize>, AnimSeqError> {
            match o {
                -1 => Ok(None),
                o => match usize::try_from(o) {
                    Ok(o) if o == next => Ok(Some(o)),
                    _ => Err(layout(t, format!("part at {o}, the previous part ended at {next}"))),
                },
            }
        };
        let not_decoded = |w: String| {
            if w.ends_with("not decoded") { AnimSeqError::NotDecoded(w.trim_end_matches(" not decoded").to_string()) } else { layout(t, w) }
        };
        let (translations, translation_frames, from_bind) = match start(to, next)? {
            None => (vec![[0.0; 3]], None, true),
            Some(at) => {
                let p = translation_part(stream, at, tags.num_frames).map_err(not_decoded)?;
                next = padded(stream, p.end).map_err(|w| layout(t, w))?;
                (p.keys, p.frames, false)
            }
        };
        let Some(at) = start(ro, next)? else {
            return Err(AnimSeqError::NotDecoded("a per-track rotation part of -1".into()));
        };
        let p = rotation_part(stream, at, tags.num_frames).map_err(not_decoded)?;
        next = padded(stream, p.end).map_err(|w| layout(t, w))?;
        let finite = translations.iter().flatten().chain(p.keys.iter().flatten()).all(|v| v.is_finite());
        if !finite {
            return Err(AnimSeqError::BadKey { track: t });
        }
        tracks.push(DecodedTrack {
            translations,
            rotations: p.keys,
            translation_frames,
            rotation_frames: p.frames,
            translation_from_bind: from_bind,
        });
    }
    if next != stream.len() {
        return Err(layout(tags.parts.len(), format!("the parts end at {next} of {} bytes", stream.len())));
    }
    Ok(tracks)
}
