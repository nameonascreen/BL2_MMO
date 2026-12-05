//! Owner: BL2_MMO fork (AI-assisted, Claude Code). The save's message: protobuf's wire format (Google's public
//! encoding description), kept field by field in file order so that writing it back gives the same bytes. What each
//! field number means is read from the message itself, not assumed here ([`crate::model`] names the ones checked).
//!
//! A field is a key (`number << 3 | wire type`) as a varint, then a varint (type 0), eight bytes (1), a length and
//! that many bytes (2), or four bytes (5). Groups (3 and 4) are refused. A length-delimited value may be a string, a
//! nested message or a packed array: the caller says which when it reads it.

use std::fmt;

/// Why a message was refused: the byte offset and what was wrong.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProtoError {
    pub at: usize,
    pub reason: String,
}

impl fmt::Display for ProtoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "save message at byte {}: {}", self.at, self.reason)
    }
}

impl std::error::Error for ProtoError {}

/// One field's value, by wire type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wire {
    Varint(u64),
    Fixed64(u64),
    Bytes(Vec<u8>),
    Fixed32(u32),
}

/// A field: its number and value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    pub number: u32,
    pub value: Wire,
}

/// A message: its fields in file order (a number may repeat).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Message(pub Vec<Field>);

fn bad(at: usize, reason: impl Into<String>) -> ProtoError {
    ProtoError { at, reason: reason.into() }
}

/// Reads a varint at `*at`, moving past it.
pub fn read_varint(b: &[u8], at: &mut usize) -> Result<u64, ProtoError> {
    let start = *at;
    let mut v = 0u64;
    for shift in (0..70).step_by(7) {
        let byte = *b.get(*at).ok_or_else(|| bad(start, "a varint runs past the end"))?;
        *at += 1;
        if shift == 63 && byte > 1 {
            return Err(bad(start, "a varint longer than 64 bits"));
        }
        v |= u64::from(byte & 0x7F) << shift;
        if byte & 0x80 == 0 {
            return Ok(v);
        }
    }
    Err(bad(start, "a varint longer than ten bytes"))
}

/// Appends `v` as a varint (the shortest form).
pub fn write_varint(out: &mut Vec<u8>, mut v: u64) {
    loop {
        let byte = (v & 0x7F) as u8;
        v >>= 7;
        if v == 0 {
            out.push(byte);
            return;
        }
        out.push(byte | 0x80);
    }
}

impl Message {
    /// Parses a whole buffer as one message.
    pub fn parse(b: &[u8]) -> Result<Message, ProtoError> {
        let mut at = 0;
        let mut fields = Vec::new();
        while at < b.len() {
            let key_at = at;
            let key = read_varint(b, &mut at)?;
            let number = u32::try_from(key >> 3).map_err(|_| bad(key_at, "a field number past 32 bits"))?;
            if number == 0 {
                return Err(bad(key_at, "field number 0"));
            }
            let value = match key & 7 {
                0 => Wire::Varint(read_varint(b, &mut at)?),
                1 => {
                    let x = b.get(at..at + 8).ok_or_else(|| bad(at, "eight bytes run past the end"))?;
                    at += 8;
                    Wire::Fixed64(u64::from_le_bytes(x.try_into().expect("eight bytes")))
                }
                2 => {
                    let len = usize::try_from(read_varint(b, &mut at)?).map_err(|_| bad(at, "a length past usize"))?;
                    let end = at.checked_add(len).filter(|e| *e <= b.len()).ok_or_else(|| bad(at, "a length past the end"))?;
                    let v = b[at..end].to_vec();
                    at = end;
                    Wire::Bytes(v)
                }
                5 => {
                    let x = b.get(at..at + 4).ok_or_else(|| bad(at, "four bytes run past the end"))?;
                    at += 4;
                    Wire::Fixed32(u32::from_le_bytes(x.try_into().expect("four bytes")))
                }
                t => return Err(bad(key_at, format!("wire type {t} (groups and unknown types are not read)"))),
            };
            fields.push(Field { number, value });
        }
        Ok(Message(fields))
    }

    /// The message's bytes.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        for f in &self.0 {
            let t = match f.value {
                Wire::Varint(_) => 0,
                Wire::Fixed64(_) => 1,
                Wire::Bytes(_) => 2,
                Wire::Fixed32(_) => 5,
            };
            write_varint(&mut out, (u64::from(f.number) << 3) | t);
            match &f.value {
                Wire::Varint(v) => write_varint(&mut out, *v),
                Wire::Fixed64(v) => out.extend_from_slice(&v.to_le_bytes()),
                Wire::Bytes(v) => {
                    write_varint(&mut out, v.len() as u64);
                    out.extend_from_slice(v);
                }
                Wire::Fixed32(v) => out.extend_from_slice(&v.to_le_bytes()),
            }
        }
        out
    }

    /// The first field numbered `n`.
    pub fn get(&self, n: u32) -> Option<&Wire> {
        self.0.iter().find(|f| f.number == n).map(|f| &f.value)
    }

    /// Every field numbered `n`, in order.
    pub fn all(&self, n: u32) -> impl Iterator<Item = &Wire> {
        self.0.iter().filter(move |f| f.number == n).map(|f| &f.value)
    }

    /// Field `n` as a varint.
    pub fn varint(&self, n: u32) -> Option<u64> {
        match self.get(n)? {
            Wire::Varint(v) => Some(*v),
            _ => None,
        }
    }

    /// Field `n` as UTF-8 text.
    pub fn text(&self, n: u32) -> Option<String> {
        match self.get(n)? {
            Wire::Bytes(b) => String::from_utf8(b.clone()).ok(),
            _ => None,
        }
    }

    /// Field `n` parsed as a nested message.
    pub fn message(&self, n: u32) -> Option<Message> {
        match self.get(n)? {
            Wire::Bytes(b) => Message::parse(b).ok(),
            _ => None,
        }
    }

    /// Every field numbered `n` that is UTF-8 text, in order.
    pub fn texts(&self, n: u32) -> Vec<String> {
        self.all(n)
            .filter_map(|w| match w {
                Wire::Bytes(b) => String::from_utf8(b.clone()).ok(),
                _ => None,
            })
            .collect()
    }

    /// Replaces every field numbered `n` with `values`, in order, where the first of them was (appended when there
    /// was none); the other fields keep their places.
    pub fn set_all(&mut self, n: u32, values: Vec<Wire>) {
        let at = self.0.iter().position(|f| f.number == n).unwrap_or(self.0.len());
        let before = self.0[..at].iter().filter(|f| f.number != n).count();
        self.0.retain(|f| f.number != n);
        let new = values.into_iter().map(|value| Field { number: n, value });
        self.0.splice(before..before, new);
    }

    /// Sets the first field numbered `n` to `value` (appended when there is none).
    pub fn set(&mut self, n: u32, value: Wire) {
        match self.0.iter_mut().find(|f| f.number == n) {
            Some(f) => f.value = value,
            None => self.0.push(Field { number: n, value }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_all_replaces_a_repeated_field_in_place() {
        let b = |s: &str| Wire::Bytes(s.as_bytes().to_vec());
        let mut m = Message(vec![
            Field { number: 1, value: Wire::Varint(7) },
            Field { number: 16, value: b("a") },
            Field { number: 16, value: b("b") },
            Field { number: 17, value: b("b") },
        ]);
        assert_eq!(m.texts(16), ["a", "b"]);
        m.set_all(16, vec![b("a"), b("b"), b("c")]);
        assert_eq!(m.texts(16), ["a", "b", "c"]);
        assert_eq!(m.0.first().map(|f| f.number), Some(1));
        assert_eq!(m.0.last().map(|f| f.number), Some(17));
        m.set_all(18, vec![b("x")]);
        assert_eq!(m.0.last().map(|f| f.number), Some(18));
    }

    #[test]
    fn varints_read_and_write_in_the_shortest_form() {
        for v in [0u64, 1, 127, 128, 300, 0xFFFF_FFFF, u64::MAX] {
            let mut out = Vec::new();
            write_varint(&mut out, v);
            let mut at = 0;
            assert_eq!(read_varint(&out, &mut at).unwrap(), v);
            assert_eq!(at, out.len());
        }
        let mut at = 0;
        assert!(read_varint(&[0x80; 11], &mut at).is_err());
    }

    #[test]
    fn a_message_round_trips_field_by_field() {
        let mut m = Message::default();
        m.set(1, Wire::Bytes(b"Invented.Class".to_vec()));
        m.set(2, Wire::Varint(19));
        m.0.push(Field { number: 7, value: Wire::Fixed32(5) });
        m.0.push(Field { number: 7, value: Wire::Fixed64(9) });
        let bytes = m.encode();
        let back = Message::parse(&bytes).unwrap();
        assert_eq!(back, m);
        assert_eq!(back.encode(), bytes);
        assert_eq!(back.text(1).as_deref(), Some("Invented.Class"));
        assert_eq!(back.varint(2), Some(19));
        assert_eq!(back.all(7).count(), 2);
        assert!(Message::parse(&[0x0B]).is_err());
    }
}
