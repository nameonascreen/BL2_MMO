//! BL2_MMO fork (AI-assisted, Claude Code). The wrapper SWF that lets the host drive a UI movie: the Rust port of
//! `tools/hud_harness_swf.py` (the project's own code, assembled as ActionScript 2 bytecode from Adobe's public SWF
//! specification; it contains no game data).
//!
//! The wrapper loads the movie into `_level1` (`loadMovieNum`) and registers one `ExternalInterface` callback,
//! `ow(target, op, a, b)`, with `target` a dot path resolved with `eval` (e.g. `_level1.legal.gearbox`):
//! - `"set"`: `target[a] = b`, returns true; `"get"`: returns `target[a]`;
//! - `"apply"`: returns `target[a].apply(target, b)`, `b` an array of arguments;
//! - `"keys"`: `target`'s enumerable member names joined by `,`; `"unhide"`: `ASSetPropFlags(target, null, 0, 1)`;
//! - `"forward"`: `target[a]` becomes a function that calls `ExternalInterface.call(b, ...arguments)` (the stand-in
//!   for Scaleform's `SetFunction`);
//! - anything else: returns `target[op](a, b)`.
//!
//! Unlike the Python tool's, this wrapper sets no background colour: the host draws it over the 3D scene.

struct Asm {
    code: Vec<u8>,
    fixups: Vec<(usize, &'static str)>,
    labels: Vec<(&'static str, usize)>,
}

/// A value an action pushes.
enum P<'a> {
    Null,
    Bool(bool),
    Int(i32),
    Reg(u8),
    Str(&'a str),
}

const GET_VAR: u8 = 0x1C;
const GET_MEMBER: u8 = 0x4E;
const SET_MEMBER: u8 = 0x4F;
const CALL_METHOD: u8 = 0x52;
const EQUALS2: u8 = 0x49;
const NOT: u8 = 0x12;
const POP: u8 = 0x17;
const RETURN: u8 = 0x3E;
const STORE_REG: u8 = 0x87;
const IF: u8 = 0x9D;
const JUMP: u8 = 0x99;
const DEFINE_FUNCTION: u8 = 0x9B;
const GET_URL2: u8 = 0x9A;
const STOP: u8 = 0x07;
const ENUMERATE2: u8 = 0x55;
const ADD2: u8 = 0x47;
const CALL_FUNCTION: u8 = 0x3D;
const INIT_ARRAY: u8 = 0x42;

impl Asm {
    fn new() -> Asm {
        Asm { code: Vec::new(), fixups: Vec::new(), labels: Vec::new() }
    }

    fn op(&mut self, code: u8, payload: &[u8]) {
        self.code.push(code);
        if code >= 0x80 {
            self.code.extend_from_slice(&(payload.len() as u16).to_le_bytes());
            self.code.extend_from_slice(payload);
        }
    }

    fn o(&mut self, code: u8) {
        self.op(code, &[]);
    }

    fn push(&mut self, values: &[P<'_>]) {
        let mut payload = Vec::new();
        for v in values {
            match v {
                P::Null => payload.push(2),
                P::Bool(b) => payload.extend_from_slice(&[5, u8::from(*b)]),
                P::Int(i) => {
                    payload.push(7);
                    payload.extend_from_slice(&i.to_le_bytes());
                }
                P::Reg(r) => payload.extend_from_slice(&[4, *r]),
                P::Str(s) => {
                    payload.push(0);
                    payload.extend(s.bytes());
                    payload.push(0);
                }
            }
        }
        self.op(0x96, &payload);
    }

    fn s(&mut self, s: &str) {
        self.push(&[P::Str(s)]);
    }

    fn branch(&mut self, code: u8, label: &'static str) {
        self.code.push(code);
        self.code.extend_from_slice(&2u16.to_le_bytes());
        self.fixups.push((self.code.len(), label));
        self.code.extend_from_slice(&[0, 0]);
    }

    fn label(&mut self, name: &'static str) {
        self.labels.push((name, self.code.len()));
    }

    fn bytes(mut self) -> Vec<u8> {
        for (end, label) in &self.fixups {
            let at = self.labels.iter().find(|(n, _)| n == label).map_or(0, |(_, p)| *p);
            let d = (at as i64 - (*end as i64 + 2)) as i16;
            self.code[*end..*end + 2].copy_from_slice(&d.to_le_bytes());
        }
        self.code
    }

    /// `if (op != name) goto label`
    fn unless_op(&mut self, name: &str, label: &'static str) {
        self.s("op");
        self.o(GET_VAR);
        self.s(name);
        self.o(EQUALS2);
        self.o(NOT);
        self.branch(IF, label);
    }

    fn ext_interface(&mut self) {
        self.s("flash");
        self.o(GET_VAR);
        self.s("external");
        self.o(GET_MEMBER);
        self.s("ExternalInterface");
        self.o(GET_MEMBER);
    }
}

fn forward_body() -> Vec<u8> {
    let mut a = Asm::new();
    a.s("arguments");
    a.o(GET_VAR);
    a.push(&[P::Int(1)]);
    a.s("b");
    a.o(GET_VAR);
    a.push(&[P::Int(1)]);
    a.o(INIT_ARRAY);
    a.s("concat");
    a.o(CALL_METHOD);
    a.push(&[P::Null, P::Int(2)]);
    a.ext_interface();
    a.s("call");
    a.o(GET_MEMBER);
    a.s("apply");
    a.o(CALL_METHOD);
    a.o(RETURN);
    a.bytes()
}

fn callback_body() -> Vec<u8> {
    let mut a = Asm::new();
    a.s("target");
    a.o(GET_VAR);
    a.o(GET_VAR);
    a.op(STORE_REG, &[1]);
    a.o(POP);
    a.unless_op("set", "not_set");
    a.push(&[P::Reg(1)]);
    a.s("a");
    a.o(GET_VAR);
    a.s("b");
    a.o(GET_VAR);
    a.o(SET_MEMBER);
    a.push(&[P::Bool(true)]);
    a.o(RETURN);
    a.label("not_set");
    a.unless_op("get", "not_get");
    a.push(&[P::Reg(1)]);
    a.s("a");
    a.o(GET_VAR);
    a.o(GET_MEMBER);
    a.o(RETURN);
    a.label("not_get");
    a.unless_op("apply", "not_apply");
    a.s("b");
    a.o(GET_VAR);
    a.push(&[P::Reg(1)]);
    a.push(&[P::Int(2)]);
    a.push(&[P::Reg(1)]);
    a.s("a");
    a.o(GET_VAR);
    a.o(GET_MEMBER);
    a.s("apply");
    a.o(CALL_METHOD);
    a.o(RETURN);
    a.label("not_apply");
    a.unless_op("keys", "not_keys");
    a.s("");
    a.op(STORE_REG, &[2]);
    a.o(POP);
    a.push(&[P::Reg(1)]);
    a.o(ENUMERATE2);
    a.label("next_key");
    a.op(STORE_REG, &[3]);
    a.push(&[P::Null]);
    a.o(EQUALS2);
    a.branch(IF, "keys_done");
    a.push(&[P::Reg(2)]);
    a.push(&[P::Reg(3)]);
    a.o(ADD2);
    a.s(",");
    a.o(ADD2);
    a.op(STORE_REG, &[2]);
    a.o(POP);
    a.branch(JUMP, "next_key");
    a.label("keys_done");
    a.push(&[P::Reg(2)]);
    a.o(RETURN);
    a.label("not_keys");
    a.unless_op("unhide", "not_unhide");
    a.push(&[P::Int(1), P::Int(0), P::Null, P::Reg(1), P::Int(4), P::Str("ASSetPropFlags")]);
    a.o(CALL_FUNCTION);
    a.o(POP);
    a.push(&[P::Bool(true)]);
    a.o(RETURN);
    a.label("not_unhide");
    a.unless_op("forward", "call");
    let relay = forward_body();
    a.push(&[P::Reg(1)]);
    a.s("a");
    a.o(GET_VAR);
    let mut def = vec![0u8];
    def.extend_from_slice(&0u16.to_le_bytes());
    def.extend_from_slice(&(relay.len() as u16).to_le_bytes());
    a.op(DEFINE_FUNCTION, &def);
    a.code.extend_from_slice(&relay);
    a.o(SET_MEMBER);
    a.push(&[P::Bool(true)]);
    a.o(RETURN);
    a.label("call");
    a.s("b");
    a.o(GET_VAR);
    a.s("a");
    a.o(GET_VAR);
    a.push(&[P::Int(2)]);
    a.push(&[P::Reg(1)]);
    a.s("op");
    a.o(GET_VAR);
    a.o(CALL_METHOD);
    a.o(RETURN);
    a.bytes()
}

fn frame_script(movie: &str) -> Vec<u8> {
    let mut a = Asm::new();
    a.push(&[P::Str(movie), P::Str("_level1")]);
    a.op(GET_URL2, &[0]);
    let body = callback_body();
    let mut def = vec![0u8];
    def.extend_from_slice(&4u16.to_le_bytes());
    for p in ["target", "op", "a", "b"] {
        def.extend(p.bytes());
        def.push(0);
    }
    def.extend_from_slice(&(body.len() as u16).to_le_bytes());
    a.op(DEFINE_FUNCTION, &def);
    a.code.extend_from_slice(&body);
    a.push(&[P::Null, P::Str("ow"), P::Int(3)]);
    a.ext_interface();
    a.s("addCallback");
    a.o(CALL_METHOD);
    a.o(POP);
    a.o(STOP);
    let mut out = a.bytes();
    out.push(0);
    out
}

fn tag(out: &mut Vec<u8>, code: u16, body: &[u8]) {
    out.extend_from_slice(&((code << 6) | 0x3F).to_le_bytes());
    out.extend_from_slice(&(body.len() as u32).to_le_bytes());
    out.extend_from_slice(body);
}

/// The wrapper SWF (version 9, 1280x720, 24 fps) that loads `movie` (a URL relative to it) into `_level1`.
pub fn wrapper(movie: &str) -> Vec<u8> {
    // The frame rect: nbits 16, xmin 0, xmax 25600, ymin 0, ymax 14400 twips (1280 x 720).
    let mut bits: Vec<u8> = Vec::new();
    let mut put = |v: u32, n: u32| {
        for i in (0..n).rev() {
            bits.push(((v >> i) & 1) as u8);
        }
    };
    put(16, 5);
    for v in [0, 25600, 0, 14400] {
        put(v, 16);
    }
    while bits.len() % 8 != 0 {
        bits.push(0);
    }
    let mut body: Vec<u8> = bits.chunks(8).map(|c| c.iter().fold(0u8, |acc, b| (acc << 1) | b)).collect();
    body.extend_from_slice(&[0, 24, 1, 0]);
    tag(&mut body, 69, &0u32.to_le_bytes());
    tag(&mut body, 12, &frame_script(movie));
    tag(&mut body, 1, &[]);
    tag(&mut body, 0, &[]);
    let mut out = b"FWS\x09".to_vec();
    out.extend_from_slice(&((8 + body.len()) as u32).to_le_bytes());
    out.extend(body);
    out
}

#[cfg(test)]
mod tests {
    use super::wrapper;

    #[test]
    fn the_wrapper_has_a_header_a_script_and_the_movie_url() {
        let w = wrapper("Movie.swf");
        assert_eq!(&w[..4], b"FWS\x09");
        assert_eq!(u32::from_le_bytes([w[4], w[5], w[6], w[7]]) as usize, w.len());
        // the rect of 1280 x 720
        assert_eq!(&w[8..17], &[0x80, 0x00, 0x03, 0x20, 0x00, 0x00, 0x01, 0xC2, 0x00]);
        let at = w.windows(9).position(|x| x == b"Movie.swf").unwrap();
        assert!(at > 20);
        assert!(w.windows(11).any(|x| x == b"addCallback"));
        // no SetBackgroundColor tag (code 9, long form 0x027F)
        assert!(!w.windows(2).any(|x| x == [0x7F, 0x02]));
    }
}
