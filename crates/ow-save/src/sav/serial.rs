//! BL2_MMO fork (decision 2026-12-14-07): inventory serial numbers, the packed weapons and items of a save (fields 54
//! and 53 of the message, `ow_save::model`), decoded to asset-library indices. In our words, from the executable's
//! `WillowWeapon.UnpackSerialNumber` / `WillowItem.UnpackSerialNumber` natives (read locally with Ghidra; the
//! listings stay under ignored `local/`):
//!
//! 1. **The buffer.** A serial is at most 40 bytes, held in a 40-byte buffer; the bytes past its length read as `0xFF`
//!    (fitted: with that fill the checksum below holds for 23 of 23 serials of the maintainer's save, and for 3 of 23
//!    with zeros, the three that are 40 bytes long).
//! 2. **Unscrambling.** Byte 0 is kept. Bytes 1-4 are a key, read big-endian first (then little-endian if the check
//!    fails). The bytes from 5 to the serial's length are XORed with a stream: the state starts at the key shifted
//!    right by 5 (sign kept), and before each byte becomes `state x 0x10a860c1 mod 0xfffffffb`; the byte is XORed with
//!    the state's low byte. Then those bytes are rotated right by `(key & 31) mod their count`.
//! 3. **The check.** Bytes 5-6 (in the key's byte order) hold a checksum: the CRC-32 (the common reflected one) of
//!    all 40 bytes with bytes 5-6 set to `0xFF`, its high and low 16 bits XORed. A serial that fails both orders is
//!    refused.
//! 4. **The fields**, read from bit 0 of the buffer, least significant bit first: 7 bits version (only 7 is read),
//!    1 bit kind (1 a weapon, 0 an item), 32 bits unique id (version > 2), 16 bits the checksum, 8 bits the set id
//!    (version > 1), then library indices and small numbers ([`Weapon`]). Each library index is `sublibrary bits +
//!    asset bits` wide for its library type (package data: `AssetLibraryManager.LibraryConfigs`); all ones is None.
//!    The sublibrary's top bit set means the serial's set, clear the main set (0).
//!
//! **Items** (decision 2026-12-14-12, from `WillowItem.UnpackSerialNumber`): the same reads in the same order as a
//! weapon's, with the item libraries: the type from the item types, balance and manufacturer as for weapons, grade and
//! stage, then eleven indices from the item parts: Alpha to Theta, Material, then the prefix and title name parts
//! (`ItemDefinitionData` order, [`ITEM_PART_SLOTS`]).

/// The six library types, in `AssetLibraryManager.LibraryConfigs` order.
pub const WEAPON_TYPES: usize = 0;
pub const WEAPON_PARTS: usize = 1;
pub const ITEM_TYPES: usize = 2;
pub const ITEM_PARTS: usize = 3;
pub const MANUFACTURERS: usize = 4;
pub const BALANCES: usize = 5;

/// `(sublibrary bits, asset bits)` per library type.
pub type Widths = [(u32, u32); 6];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SerialError {
    TooLong(usize),
    TooShort(usize),
    Checksum,
    Version(u32),
    Truncated,
}

impl std::fmt::Display for SerialError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooLong(n) => write!(f, "serial of {n} bytes, more than 40"),
            Self::TooShort(n) => write!(f, "serial of {n} bytes, shorter than its 7-byte header"),
            Self::Checksum => write!(f, "serial checksum does not match"),
            Self::Version(v) => write!(f, "serial version {v}, only 7 is read"),
            Self::Truncated => write!(f, "serial ends inside a field"),
        }
    }
}

/// One library index: the set it reads from (0 the main game's), its sublibrary and asset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LibIndex {
    pub set: u8,
    pub sublibrary: u32,
    pub asset: u32,
}

/// A weapon serial's fields, in `WeaponDefinitionData` order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Weapon {
    pub unique_id: u32,
    pub set: u8,
    pub weapon_type: Option<LibIndex>,
    pub balance: Option<LibIndex>,
    pub manufacturer: Option<LibIndex>,
    pub grade: u32,
    pub game_stage: u32,
    /// Body, Grip, Barrel, Sight, Stock, Elemental, Accessory1, Accessory2, Material ([`PART_SLOTS`]).
    pub parts: [Option<LibIndex>; 9],
    pub prefix: Option<LibIndex>,
    pub title: Option<LibIndex>,
}

/// The weapon part slots, as `WeaponDefinitionData` names them (`<slot>PartDefinition`).
pub const PART_SLOTS: [&str; 9] = ["Body", "Grip", "Barrel", "Sight", "Stock", "Elemental", "Accessory1", "Accessory2", "Material"];

/// The item part slots, as `ItemDefinitionData` names them (`<slot>ItemPartDefinition`).
pub const ITEM_PART_SLOTS: [&str; 9] = ["Alpha", "Beta", "Gamma", "Delta", "Epsilon", "Zeta", "Eta", "Theta", "Material"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decoded {
    Weapon(Box<Weapon>),
    /// An item, in the same shape: `weapon_type` is the item type, `parts` are [`ITEM_PART_SLOTS`] (module notes).
    Item(Box<Weapon>),
}

const LEN: usize = 40;
const HEADER: usize = 5;

fn crc32(data: &[u8]) -> u32 {
    let mut c = 0xffff_ffffu32;
    for &b in data {
        c ^= u32::from(b);
        for _ in 0..8 {
            c = if c & 1 != 0 { (c >> 1) ^ 0xedb8_8320 } else { c >> 1 };
        }
    }
    !c
}

fn key_of(b: &[u8; LEN], big: bool) -> u32 {
    if big { u32::from_be_bytes([b[1], b[2], b[3], b[4]]) } else { u32::from_le_bytes([b[1], b[2], b[3], b[4]]) }
}

/// The XOR stream over `data`, from `key` (step 2).
fn xor_stream(data: &mut [u8], key: u32) {
    let mut state = ((key as i32) >> 5) as u32;
    for byte in data.iter_mut() {
        state = ((u64::from(state) * 0x10a8_60c1) % 0xffff_fffb) as u32;
        *byte ^= state as u8;
    }
}

/// Steps 1-3: the 40-byte buffer of `serial`, unscrambled and checked.
pub fn unscramble(serial: &[u8]) -> Result<[u8; LEN], SerialError> {
    if serial.len() > LEN {
        return Err(SerialError::TooLong(serial.len()));
    }
    if serial.len() < HEADER + 2 {
        return Err(SerialError::TooShort(serial.len()));
    }
    let mut raw = [0xffu8; LEN];
    raw[..serial.len()].copy_from_slice(serial);
    for big in [true, false] {
        let mut b = raw;
        let key = key_of(&b, big);
        let data = &mut b[HEADER..serial.len()];
        xor_stream(data, key);
        let n = data.len();
        data.rotate_right((key & 31) as usize % n);
        let stored = if big { u16::from_be_bytes([b[5], b[6]]) } else { u16::from_le_bytes([b[5], b[6]]) };
        let mut c = b;
        c[5] = 0xff;
        c[6] = 0xff;
        let crc = crc32(&c);
        if stored == ((crc >> 16) ^ (crc & 0xffff)) as u16 {
            return Ok(b);
        }
    }
    Err(SerialError::Checksum)
}

/// Least-significant-bit-first reader over the 320-bit buffer.
struct Bits<'a> {
    b: &'a [u8; LEN],
    at: usize,
}

impl Bits<'_> {
    fn read(&mut self, n: u32) -> Result<u32, SerialError> {
        if self.at + n as usize > LEN * 8 {
            return Err(SerialError::Truncated);
        }
        let mut v = 0u32;
        for i in 0..n {
            let bit = (self.b[self.at >> 3] >> (self.at & 7)) & 1;
            v |= u32::from(bit) << i;
            self.at += 1;
        }
        Ok(v)
    }
    fn index(&mut self, widths: &Widths, ty: usize, set: u8) -> Result<Option<LibIndex>, SerialError> {
        let (sub_bits, asset_bits) = widths[ty];
        let total = sub_bits + asset_bits;
        let v = self.read(total)?;
        if total < 32 && v == (1u32 << total) - 1 {
            return Ok(None);
        }
        let asset = v & ((1u32 << asset_bits) - 1);
        let mut sublibrary = v >> asset_bits;
        let top = 1u32 << (sub_bits - 1);
        let from_set = sublibrary & top != 0;
        sublibrary &= !top;
        Ok(Some(LibIndex { set: if from_set { set } else { 0 }, sublibrary, asset }))
    }
}

/// Decodes `serial` (step 4) with the library widths `widths`.
pub fn decode(serial: &[u8], widths: &Widths) -> Result<Decoded, SerialError> {
    let buf = unscramble(serial)?;
    let mut r = Bits { b: &buf, at: 0 };
    let version = r.read(7)?;
    if version != 7 {
        return Err(SerialError::Version(version));
    }
    let weapon = r.read(1)? == 1;
    let unique_id = r.read(32)?;
    let _checksum = r.read(16)?;
    let set = r.read(8)? as u8;
    let (types, parts_lib) = if weapon { (WEAPON_TYPES, WEAPON_PARTS) } else { (ITEM_TYPES, ITEM_PARTS) };
    let weapon_type = r.index(widths, types, set)?;
    let balance = r.index(widths, BALANCES, set)?;
    let manufacturer = r.index(widths, MANUFACTURERS, set)?;
    let grade = r.read(7)?;
    let game_stage = r.read(7)?;
    let mut parts = [None; 9];
    for p in &mut parts {
        *p = r.index(widths, parts_lib, set)?;
    }
    let prefix = r.index(widths, parts_lib, set)?;
    let title = r.index(widths, parts_lib, set)?;
    let fields = Box::new(Weapon { unique_id, set, weapon_type, balance, manufacturer, grade, game_stage, parts, prefix, title });
    Ok(if weapon { Decoded::Weapon(fields) } else { Decoded::Item(fields) })
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: Widths = [(3, 4), (3, 5), (3, 4), (3, 4), (2, 3), (4, 4)];

    struct Out {
        b: [u8; LEN],
        at: usize,
    }
    impl Out {
        fn put(&mut self, v: u32, n: u32) {
            for i in 0..n {
                if (v >> i) & 1 == 1 {
                    self.b[self.at >> 3] |= 1 << (self.at & 7);
                }
                self.at += 1;
            }
        }
    }

    /// The inverse of [`unscramble`] (big-endian key): an invented serial of `len` bytes from `fields`.
    fn scramble(fields: &[(u32, u32)], len: usize) -> Vec<u8> {
        let mut o = Out { b: [0; LEN], at: 0 };
        for &(v, n) in fields {
            o.put(v, n);
        }
        let mut b = o.b;
        for x in &mut b[len..] {
            *x = 0xff;
        }
        let key = key_of(&b, true);
        let mut c = b;
        c[5] = 0xff;
        c[6] = 0xff;
        let crc = crc32(&c);
        let sum = ((crc >> 16) ^ (crc & 0xffff)) as u16;
        b[5..7].copy_from_slice(&sum.to_be_bytes());
        let data = &mut b[HEADER..len];
        let n = data.len();
        data.rotate_left((key & 31) as usize % n);
        xor_stream(data, key);
        b[..len].to_vec()
    }

    #[test]
    fn crc32_is_the_common_one() {
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
    }

    #[test]
    fn an_invented_weapon_serial_round_trips() {
        // version 7, weapon, id (big-endian key bytes 1-4 are the id's bits), checksum placeholder, set 3, then
        // type (sub 1, asset 2), balance from the set (top bit), manufacturer None, grade 5, stage 6, nine parts.
        let mut f = vec![(7, 7), (1, 1), (0x1234_5678, 32), (0, 16), (3, 8)];
        f.push(((1 << 4) | 2, 7)); // type: sublibrary 1, asset 2
        f.push((((8 | 2) << 4) | 9, 8)); // balance: top bit (8 of 4 bits) set, sublibrary 2, asset 9
        f.push((0x1f, 5)); // manufacturer: all ones, None
        f.push((5, 7));
        f.push((6, 7));
        for k in 0..11 {
            f.push(((1 << 5) | k, 8)); // parts and the two name parts: sublibrary 1, asset k
        }
        let s = scramble(&f, 30);
        let Decoded::Weapon(w) = decode(&s, &W).unwrap() else { panic!("not a weapon") };
        assert_eq!(w.set, 3);
        assert_eq!(w.weapon_type, Some(LibIndex { set: 0, sublibrary: 1, asset: 2 }));
        assert_eq!(w.balance, Some(LibIndex { set: 3, sublibrary: 2, asset: 9 }));
        assert_eq!(w.manufacturer, None);
        assert_eq!((w.grade, w.game_stage), (5, 6));
        assert_eq!(w.parts[8], Some(LibIndex { set: 0, sublibrary: 1, asset: 8 }));
        assert_eq!(w.title, Some(LibIndex { set: 0, sublibrary: 1, asset: 10 }));
    }

    #[test]
    fn a_changed_byte_fails_the_check_and_an_item_reads_the_item_libraries() {
        // Invented item: type (item types: 3 sublibrary + 4 asset bits) sublibrary 0, asset 2.
        let f = [(7, 7), (0, 1), (99, 32), (0, 16), (0, 8), (2, 7)];
        let mut s = scramble(&f, 20);
        match decode(&s, &W) {
            Ok(Decoded::Item(i)) => assert_eq!(i.weapon_type, Some(LibIndex { set: 0, sublibrary: 0, asset: 2 })),
            other => panic!("{other:?}"),
        }
        s[12] ^= 1;
        assert_eq!(decode(&s, &W), Err(SerialError::Checksum));
        assert_eq!(decode(&[0u8; 41], &W), Err(SerialError::TooLong(41)));
        let v6 = scramble(&[(6, 7)], 12);
        assert_eq!(decode(&v6, &W), Err(SerialError::Version(6)));
    }
}
