//! Owner: BL2_MMO fork (AI-assisted, Claude Code). The PC `.sav` file: the player's own save files, read and written
//! as the game keeps them (maintainer decision 2026-12-05-01, which settles D9 for the fork).
//!
//! **The layers, outside in** (each checked on the maintainer's own saves, which never leave `local/`):
//! 1. 20 bytes: the SHA-1 of everything after them.
//! 2. A big-endian `u32`: the length the next layer decompresses to; then an LZO1X stream.
//! 3. The decompressed block: a big-endian `u32` (the length of what follows it), the magic `WSG`, then three
//!    little-endian `u32`s on PC: the version (2), the CRC-32 (IEEE, as zlib's) of the protobuf message, and the
//!    message's length; then the Huffman-coded message.
//! 4. The Huffman layer: the tree first, depth first, most significant bit first (1 and eight bits: a leaf and its
//!    byte; 0: a node, its left then its right subtree), then the codes of the message's bytes, the bits of each byte
//!    taken from the top. The decoder stops after the message's length.
//! 5. The message: a protobuf message ([`crate::proto`]).
//!
//! **Writing** builds every layer again from the message: a Huffman tree from the message's byte counts, the CRC,
//! the header, an LZO1X stream of literal runs only (a valid stream any LZO1X decoder reads; it does not compress),
//! and the SHA-1. The bytes differ from the game's own file (its tree and its LZO matches), not the message: reading
//! a written file gives the message back exactly (tested).
//!
//! A console save (big-endian header fields) is refused: only the PC layout was checked.

/// BL2_MMO fork (decision 2026-12-14-07): inventory serial numbers.
pub mod serial;

use std::fmt;

/// Why a `.sav` file was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavError(pub String);

impl fmt::Display for SavError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "save file: {}", self.0)
    }
}

impl std::error::Error for SavError {}

fn err(m: impl Into<String>) -> SavError {
    SavError(m.into())
}

/// The largest message length accepted (the saves checked are about 30 KB; a bound keeps a corrupt length from asking
/// for gigabytes).
pub const MAX_MESSAGE: usize = 64 << 20;

/// The format version the PC saves carry.
pub const VERSION: u32 = 2;

/// The protobuf message of a `.sav` file, every layer checked (module notes).
pub fn read(file: &[u8]) -> Result<Vec<u8>, SavError> {
    if file.len() < 24 {
        return Err(err("shorter than its hash and length"));
    }
    if sha1(&file[20..]) != file[..20] {
        return Err(err("the SHA-1 at its start does not match the rest"));
    }
    let n = be32(file, 20)? as usize;
    if n > MAX_MESSAGE + 64 {
        return Err(err(format!("an LZO length of {n} bytes")));
    }
    let block = ow_container::lzo::decompress(&file[24..], n).map_err(|e| err(e.to_string()))?;
    if block.len() < 19 {
        return Err(err("the decompressed block is shorter than its header"));
    }
    if be32(&block, 0)? as usize != block.len() - 4 {
        return Err(err("the decompressed block's own length does not match"));
    }
    if &block[4..7] != b"WSG" {
        return Err(err("no WSG magic"));
    }
    let version = le32(&block, 7)?;
    if version != VERSION {
        return Err(err(format!("version {version} (only the PC layout, version 2 little-endian, is read)")));
    }
    let crc = le32(&block, 11)?;
    let len = le32(&block, 15)? as usize;
    if len > MAX_MESSAGE {
        return Err(err(format!("a message length of {len} bytes")));
    }
    let message = huffman_decode(&block[19..], len)?;
    if crc32(&message) != crc {
        return Err(err("the CRC-32 of the message does not match the header"));
    }
    Ok(message)
}

/// A `.sav` file for `message` (module notes, "Writing").
pub fn write(message: &[u8]) -> Result<Vec<u8>, SavError> {
    if message.len() > MAX_MESSAGE {
        return Err(err(format!("a message of {} bytes", message.len())));
    }
    let coded = huffman_encode(message);
    let mut block = Vec::with_capacity(coded.len() + 19);
    block.extend_from_slice(&((15 + coded.len()) as u32).to_be_bytes());
    block.extend_from_slice(b"WSG");
    block.extend_from_slice(&VERSION.to_le_bytes());
    block.extend_from_slice(&crc32(message).to_le_bytes());
    block.extend_from_slice(&(message.len() as u32).to_le_bytes());
    block.extend_from_slice(&coded);
    let mut body = (block.len() as u32).to_be_bytes().to_vec();
    body.extend(lzo_literals(&block));
    let mut out = sha1(&body).to_vec();
    out.extend(body);
    Ok(out)
}

fn be32(b: &[u8], at: usize) -> Result<u32, SavError> {
    b.get(at..at + 4).map(|x| u32::from_be_bytes([x[0], x[1], x[2], x[3]])).ok_or_else(|| err("cut short"))
}

fn le32(b: &[u8], at: usize) -> Result<u32, SavError> {
    b.get(at..at + 4).map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]])).ok_or_else(|| err("cut short"))
}

// ------------------------------------------------------------------------------------------------- Huffman

enum Node {
    Leaf(u8),
    Branch(Box<Node>, Box<Node>),
}

struct Bits<'a> {
    data: &'a [u8],
    at: usize,
}

impl Bits<'_> {
    fn bit(&mut self) -> Result<bool, SavError> {
        let byte = *self.data.get(self.at >> 3).ok_or_else(|| err("the Huffman data ends early"))?;
        let v = (byte >> (7 - (self.at & 7))) & 1 == 1;
        self.at += 1;
        Ok(v)
    }

    fn byte(&mut self) -> Result<u8, SavError> {
        let mut v = 0u8;
        for _ in 0..8 {
            v = (v << 1) | u8::from(self.bit()?);
        }
        Ok(v)
    }
}

fn read_tree(b: &mut Bits<'_>, depth: u32) -> Result<Node, SavError> {
    if depth > 256 {
        return Err(err("a Huffman tree deeper than 256"));
    }
    if b.bit()? {
        Ok(Node::Leaf(b.byte()?))
    } else {
        let l = read_tree(b, depth + 1)?;
        let r = read_tree(b, depth + 1)?;
        Ok(Node::Branch(Box::new(l), Box::new(r)))
    }
}

fn huffman_decode(data: &[u8], len: usize) -> Result<Vec<u8>, SavError> {
    let mut b = Bits { data, at: 0 };
    let tree = read_tree(&mut b, 0)?;
    if let Node::Leaf(_) = tree {
        return Err(err("a Huffman tree of one leaf (codes of no bits)"));
    }
    let mut out = Vec::with_capacity(len);
    while out.len() < len {
        let mut n = &tree;
        loop {
            match n {
                Node::Leaf(v) => {
                    out.push(*v);
                    break;
                }
                Node::Branch(l, r) => n = if b.bit()? { r } else { l },
            }
        }
    }
    Ok(out)
}

#[derive(Default)]
struct BitWriter {
    out: Vec<u8>,
    used: u8,
}

impl BitWriter {
    fn bit(&mut self, v: bool) {
        if self.used == 0 {
            self.out.push(0);
        }
        if v {
            let last = self.out.len() - 1;
            self.out[last] |= 0x80 >> self.used;
        }
        self.used = (self.used + 1) % 8;
    }

    fn byte(&mut self, v: u8) {
        for i in (0..8).rev() {
            self.bit((v >> i) & 1 == 1);
        }
    }
}

fn write_tree(n: &Node, w: &mut BitWriter, path: &mut Vec<bool>, codes: &mut [Vec<bool>; 256]) {
    match n {
        Node::Leaf(v) => {
            w.bit(true);
            w.byte(*v);
            codes[usize::from(*v)] = path.clone();
        }
        Node::Branch(l, r) => {
            w.bit(false);
            path.push(false);
            write_tree(l, w, path, codes);
            path.pop();
            path.push(true);
            write_tree(r, w, path, codes);
            path.pop();
        }
    }
}

/// The tree from the byte counts (the two lightest joined first, ties by order made), then the codes. A message of
/// fewer than two distinct bytes gets a second leaf so every code has at least one bit.
fn huffman_encode(message: &[u8]) -> Vec<u8> {
    let mut counts = [0u64; 256];
    for &b in message {
        counts[usize::from(b)] += 1;
    }
    let mut nodes: Vec<(u64, usize, Node)> = Vec::new();
    for (v, &c) in counts.iter().enumerate() {
        if c > 0 {
            nodes.push((c, nodes.len(), Node::Leaf(v as u8)));
        }
    }
    while nodes.len() < 2 {
        let spare = (0..=255u8).find(|v| counts[usize::from(*v)] == 0 && !nodes.iter().any(|n| matches!(n.2, Node::Leaf(x) if x == *v)));
        nodes.push((0, nodes.len(), Node::Leaf(spare.unwrap_or(0))));
    }
    let mut order = nodes.len();
    while nodes.len() > 1 {
        nodes.sort_by(|a, b| (b.0, b.1).cmp(&(a.0, a.1)));
        let (ca, _, a) = nodes.pop().expect("two nodes");
        let (cb, _, b) = nodes.pop().expect("two nodes");
        nodes.push((ca + cb, order, Node::Branch(Box::new(a), Box::new(b))));
        order += 1;
    }
    let tree = nodes.pop().expect("the root").2;
    let mut w = BitWriter::default();
    let mut codes: [Vec<bool>; 256] = std::array::from_fn(|_| Vec::new());
    write_tree(&tree, &mut w, &mut Vec::new(), &mut codes);
    for &b in message {
        for &bit in &codes[usize::from(b)] {
            w.bit(bit);
        }
    }
    w.out
}

// ------------------------------------------------------------------------------------------------- LZO1X

/// An LZO1X stream of literal runs only: one first-instruction run, then the end-of-stream marker (`0x11 0 0`). The
/// run's length `n` is written as the instruction format gives it: `n + 17` in one byte up to 238, else 0,
/// a zero byte per 255, and the rest less 18.
fn lzo_literals(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + 16);
    let n = data.len();
    if n == 0 {
        out.extend_from_slice(&[0x11, 0, 0]);
        return out;
    }
    if n <= 238 {
        out.push((n + 17) as u8);
    } else {
        out.push(0);
        let mut rest = n - 18;
        while rest > 255 {
            out.push(0);
            rest -= 255;
        }
        out.push(rest as u8);
    }
    out.extend_from_slice(data);
    out.extend_from_slice(&[0x11, 0, 0]);
    out
}

// ------------------------------------------------------------------------------------------------- CRC-32, SHA-1

/// CRC-32 (IEEE 802.3, reflected, as zlib's `crc32`).
pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if crc & 1 == 1 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

/// SHA-1 (FIPS 180-4).
pub fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [0x6745_2301, 0xEFCD_AB89, 0x98BA_DCFE, 0x1032_5476, 0xC3D2_E1F0];
    let mut msg = data.to_vec();
    let bits = (data.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bits.to_be_bytes());
    for chunk in msg.chunks(64) {
        let mut w = [0u32; 80];
        for (i, word) in chunk.chunks(4).enumerate() {
            w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | (!b & d), 0x5A82_7999),
                20..=39 => (b ^ c ^ d, 0x6ED9_EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDC),
                _ => (b ^ c ^ d, 0xCA62_C1D6),
            };
            let t = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = t;
        }
        for (x, y) in h.iter_mut().zip([a, b, c, d, e]) {
            *x = x.wrapping_add(y);
        }
    }
    let mut out = [0u8; 20];
    for (i, x) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&x.to_be_bytes());
    }
    out
}

// ---------------------------------------------------------------------------------------------- the profile

/// BL2_MMO fork (decision 2026-12-14-03): one setting of the player's `profile.bin`.
#[derive(Debug, Clone, PartialEq)]
pub struct ProfileSetting {
    /// The owner byte (the file has 1 and 2).
    pub owner: u8,
    /// The profile setting id (`WillowProfileSettings` ids; 116 is the last saved game's id).
    pub id: i32,
    pub value: ProfileData,
}

/// A profile setting's value, by UE3's settings data types (`ESettingsDataType`).
#[derive(Debug, Clone, PartialEq)]
pub enum ProfileData {
    Empty,
    Int(i32),
    Int64(i64),
    Double(f64),
    Text(Vec<u8>),
    Float(f32),
    Blob(Vec<u8>),
    DateTime(u64),
    Byte(u8),
}

/// The settings of the player's `profile.bin` (BL2_MMO fork, decision 2026-12-14-03; read only, never written).
///
/// **The layers, as read from the maintainer's own profile** (checked on that one file, which stays in `local/`):
/// the SHA-1 of the rest, a big-endian `u32` length, and an LZO1X stream, as a `.sav`. The decompressed block is a
/// big-endian `u32` count, then that many records: an owner byte, a big-endian `i32` setting id, a type byte, the
/// value, and one trailing byte (0 in every record seen). Values are big-endian: types 1 (int) and 5 (float) four
/// bytes, 2, 3 and 7 eight, 8 (byte) one, 4 (string) and 6 (blob) a big-endian `i32` length and that many bytes, 0
/// none. The structural check: the records use the block exactly (68 records, 2307 bytes on that file). Types 2, 3, 5
/// and 7 did not occur there; their sizes are UE3's and UNVERIFIED here.
pub fn read_profile(file: &[u8]) -> Result<Vec<ProfileSetting>, SavError> {
    if file.len() < 24 {
        return Err(err("shorter than its hash and length"));
    }
    if sha1(&file[20..]) != file[..20] {
        return Err(err("the SHA-1 at its start does not match the rest"));
    }
    let n = be32(file, 20)? as usize;
    if n > MAX_MESSAGE {
        return Err(err(format!("an LZO length of {n} bytes")));
    }
    let block = ow_container::lzo::decompress(&file[24..], n).map_err(|e| err(e.to_string()))?;
    let count = be32(&block, 0)? as usize;
    let mut at = 4usize;
    let take = |at: &mut usize, len: usize| -> Result<&[u8], SavError> {
        let end = at.checked_add(len).filter(|e| *e <= block.len()).ok_or_else(|| err("a record runs past the block"))?;
        let s = &block[*at..end];
        *at = end;
        Ok(s)
    };
    let mut out = Vec::with_capacity(count.min(4096));
    for _ in 0..count {
        let owner = take(&mut at, 1)?[0];
        let id = i32::from_be_bytes(take(&mut at, 4)?.try_into().map_err(|_| err("id"))?);
        let kind = take(&mut at, 1)?[0];
        let four = |at: &mut usize| -> Result<[u8; 4], SavError> { take(at, 4)?.try_into().map_err(|_| err("value")) };
        let eight = |at: &mut usize| -> Result<[u8; 8], SavError> { take(at, 8)?.try_into().map_err(|_| err("value")) };
        let value = match kind {
            0 => ProfileData::Empty,
            1 => ProfileData::Int(i32::from_be_bytes(four(&mut at)?)),
            2 => ProfileData::Int64(i64::from_be_bytes(eight(&mut at)?)),
            3 => ProfileData::Double(f64::from_be_bytes(eight(&mut at)?)),
            5 => ProfileData::Float(f32::from_be_bytes(four(&mut at)?)),
            7 => ProfileData::DateTime(u64::from_be_bytes(eight(&mut at)?)),
            8 => ProfileData::Byte(take(&mut at, 1)?[0]),
            4 | 6 => {
                let len = i32::from_be_bytes(four(&mut at)?);
                let len = usize::try_from(len).map_err(|_| err(format!("a negative length {len}")))?;
                let bytes = take(&mut at, len)?.to_vec();
                if kind == 4 { ProfileData::Text(bytes) } else { ProfileData::Blob(bytes) }
            }
            k => return Err(err(format!("setting {id}: unknown data type {k}"))),
        };
        take(&mut at, 1)?;
        out.push(ProfileSetting { owner, id, value });
    }
    if at != block.len() {
        return Err(err(format!("the records end at {at} of {} bytes", block.len())));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha1_and_crc32_match_their_published_check_values() {
        // FIPS 180 example "abc", and the CRC-32 check value of "123456789".
        let h = sha1(b"abc");
        assert_eq!(h[..4], [0xA9, 0x99, 0x3E, 0x36]);
        assert_eq!(h[16..], [0x9C, 0xD0, 0xD8, 0x9D]);
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn literal_lzo_streams_decode_with_the_project_decoder() {
        for n in [1usize, 3, 4, 200, 238, 239, 256, 273, 274, 529, 5000] {
            let data: Vec<u8> = (0..n).map(|i| (i * 7 + 3) as u8).collect();
            let back = ow_container::lzo::decompress(&lzo_literals(&data), n).unwrap();
            assert_eq!(back, data, "length {n}");
        }
    }

    #[test]
    fn huffman_round_trips_including_one_distinct_byte() {
        for msg in [b"invented message, invented bytes".to_vec(), vec![7u8; 40], (0..=255u8).collect()] {
            let coded = huffman_encode(&msg);
            assert_eq!(huffman_decode(&coded, msg.len()).unwrap(), msg);
        }
    }

    #[test]
    fn a_written_save_reads_back_and_a_flipped_byte_is_refused() {
        let msg = b"\x0a\x07Invented\x10\x05".to_vec();
        let file = write(&msg).unwrap();
        assert_eq!(read(&file).unwrap(), msg);
        let mut bad = file.clone();
        let last = bad.len() - 5;
        bad[last] ^= 1;
        assert!(read(&bad).is_err());
    }

    /// BL2_MMO fork (decision 2026-12-14-03), invented settings: a profile built in the layout reads back, and a
    /// count that does not use the block exactly is refused.
    #[test]
    fn an_invented_profile_reads_and_a_short_count_is_refused() {
        let build = |count: u32| {
            let mut b = count.to_be_bytes().to_vec();
            b.extend([2, 0, 0, 0, 116, 1, 0, 0, 0, 9, 0]); // int 9
            b.extend([2, 0, 0, 0, 7, 8, 3, 0]); // byte 3
            b.extend([1, 0, 0, 0, 40, 4, 0, 0, 0, 2, b'h', b'i', 0]); // string "hi"
            let mut body = (b.len() as u32).to_be_bytes().to_vec();
            body.extend(lzo_literals(&b));
            let mut file = sha1(&body).to_vec();
            file.extend(body);
            file
        };
        let p = read_profile(&build(3)).unwrap();
        assert_eq!(p[0], ProfileSetting { owner: 2, id: 116, value: ProfileData::Int(9) });
        assert_eq!(p[1].value, ProfileData::Byte(3));
        assert_eq!(p[2].value, ProfileData::Text(b"hi".to_vec()));
        assert!(read_profile(&build(2)).is_err());
    }
}

/// On the player's own saves (`OW_SAVE_DIR`, a folder of `.sav` files; never in the repository): every file reads,
/// its message parses and encodes back to the same bytes, and a file written from it reads back to it.
#[cfg(test)]
mod real_saves {
    #[test]
    #[ignore = "needs the player's own saves (OW_SAVE_DIR)"]
    fn the_players_saves_read_parse_and_write_back() {
        let dir = std::env::var("OW_SAVE_DIR").expect("OW_SAVE_DIR");
        let mut n = 0;
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.extension().is_none_or(|x| x != "sav") {
                continue;
            }
            let file = std::fs::read(&p).unwrap();
            let msg = super::read(&file).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
            let parsed = crate::proto::Message::parse(&msg).unwrap();
            assert_eq!(parsed.encode(), msg, "{}: the message re-encodes differently", p.display());
            let again = super::write(&msg).unwrap();
            assert_eq!(super::read(&again).unwrap(), msg);
            eprintln!("{}: {} file bytes, {} message bytes, {} top-level fields, written back as {} bytes", p.display(), file.len(), msg.len(), parsed.0.len(), again.len());
            n += 1;
        }
        assert!(n > 0, "no .sav file in OW_SAVE_DIR");
    }
}

/// BL2_MMO fork (decision 2026-12-14-03): the player's own `profile.bin` (beside the saves in `OW_SAVE_DIR`; never in
/// the repository) reads, every record using the block exactly.
#[cfg(test)]
mod real_profile {
    #[test]
    #[ignore = "needs the player's own profile (OW_SAVE_DIR)"]
    fn the_players_profile_reads() {
        let dir = std::env::var("OW_SAVE_DIR").expect("OW_SAVE_DIR");
        let file = std::fs::read(std::path::Path::new(&dir).join("profile.bin")).unwrap();
        let p = super::read_profile(&file).unwrap();
        let last = p.iter().find(|s| s.id == 116).map(|s| s.value.clone());
        eprintln!("{} settings; setting 116: {last:?}", p.len());
        assert!(!p.is_empty());
    }
}

/// BL2_MMO fork (decision 2026-12-14-07): every packed weapon and item of the player's own saves (`OW_SAVE_DIR`)
/// passes the serial check, and reads as the kind its field says (54 weapons, 53 items). The widths are invented
/// (only the header and kind bit are checked, which do not depend on them).
#[cfg(test)]
mod real_serials {
    #[test]
    #[ignore = "needs the player's own saves (OW_SAVE_DIR)"]
    fn the_players_serials_check_and_read_as_their_kind() {
        let dir = std::env::var("OW_SAVE_DIR").expect("OW_SAVE_DIR");
        let widths = [(7, 6), (6, 11), (9, 8), (6, 10), (4, 7), (10, 10)];
        let (mut weapons, mut items) = (0, 0);
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.extension().is_none_or(|x| x != "sav") {
                continue;
            }
            let msg = super::read(&std::fs::read(&p).unwrap()).unwrap();
            let m = crate::proto::Message::parse(&msg).unwrap();
            for (field, weapon) in [(crate::model::PACKED_WEAPONS, true), (crate::model::PACKED_ITEMS, false)] {
                for packed in crate::model::packed(&m, field) {
                    let d = super::serial::decode(&packed.serial, &widths).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
                    assert_eq!(matches!(d, super::serial::Decoded::Weapon(_)), weapon, "{}: field {field}", p.display());
                    if weapon { weapons += 1 } else { items += 1 }
                }
            }
        }
        eprintln!("{weapons} weapons and {items} items checked");
        assert!(weapons + items > 0);
    }
}
