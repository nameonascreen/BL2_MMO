//! BL2_MMO fork (AI-assisted, Claude Code). The wrapper SWF that lets the host drive a UI movie: the Rust port of
//! `tools/hud_harness_swf.py` (the project's own code, assembled as ActionScript 2 bytecode from Adobe's public SWF
//! specification; it contains no game data).
//!
//! The wrapper loads the movie into `_level1` (`loadMovieNum`) and registers one `ExternalInterface` callback,
//! `ow(target, op, a, b)`, with `target` a dot path resolved with `eval` (e.g. `_level1.legal.gearbox`):
//! - `"set"`: `target[a] = b`, returns true; `"get"`: returns `target[a]`;
//! - `"apply"`: returns `target[a].apply(target, b)`, `b` an array of arguments;
//! - `"keys"`: `target`'s enumerable member names joined by `,`; `"unhide"`: `ASSetPropFlags(target, null, 0, 1)`;
//! - `"forward"`: `target[a]` becomes a function that pushes its `arguments` onto `_level0.__owargs` and calls the
//!   original `ExternalInterface.call(b, i)`, `i` their index there (the stand-in for Scaleform's `SetFunction`: the
//!   host reads the arguments it needs by path, so no movie clip is converted whole);
//! - `"new"`: `target[a] = new (eval(b))()`, returns true (the stand-in for `CreateObject`);
//! - `"typeof"`: returns `typeof target[a]`;
//! - `"keep"` (lane R10-INVENTORY): as `"apply"`, and the result is pushed onto `_level0.__owkept` (an array made
//!   with `__owargs`); returns its index there, so the host can hold an object a method returned by its path;
//! - anything else: returns `target[op](a, b)`.
//!
//! **The movie's own external calls** (BL2_MMO fork): before the movie loads, the wrapper keeps the original
//! `ExternalInterface.call` as `_level0.__owcall` and replaces it with a function that pushes its `arguments` (the name
//! first) onto `_level0.__owargs` and calls the original as `owext(i)`; `_level0.__owargs` (an array) and `_level0.__ow`
//! (an object) are made then too. So an object the movie passes reaches the host as a path, never converted whole.
//!
//! **References.** A string argument that starts with the character U+0001 stands for the object at the path after
//! it: `b` such a string is replaced by `eval(path)` before the op runs, and so is each such element of `b` for
//! `"apply"` (how the host passes a `GFxObject` it holds by path; BL2_MMO fork).
//!
//! Unlike the Python tool's, this wrapper sets no background colour: the host draws it over the 3D scene.
//!
//! **Scaleform's controller extensions, one controller** (BL2_MMO fork; UNVERIFIED stand-ins from their documented
//! meaning, not from Scaleform code): before the movie loads, `System.capabilities.numControllers` and
//! `Selection.numFocusGroups` are 1,
//! `Selection.getControllerFocusGroup(c)` answers 0, `Selection.getControllerMaskByFocusGroup(g)` 1 and
//! `Selection.setControllerFocusGroup(c, g)` true. The game's CLIK focus handler sets focus only through them, so
//! without them no list ever takes focus or keys.
//!
//! **Focus on hidden objects** (BL2_MMO fork; UNVERIFIED stand-in): Ruffle, like Flash Player, drops the focus when
//! the focused object is hidden (`_visible = false`) and tells `Selection`'s listeners that focus moved to nothing.
//! The game's lists hide every row and show them again on each refresh (the Load Character list does it on every
//! selection change), and with that drop its CLIK focus handler clears the row's `focused` flag each time, so the
//! row is focused again, the movie calls `FocusOn`, the script refreshes, and the loop never ends (seen headless on
//! the Load Character screen, 2026-12-05). The real game does not loop there, which suggests Scaleform keeps the
//! focus. So `Selection.addListener` is wrapped: a listener's `onSetFocus(old, null)` is not passed on while `old`
//! is hidden. Ruffle's own focus is still dropped; the CLIK handler's record of it is not.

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
const SET_VARIABLE: u8 = 0x1D;
const TYPEOF: u8 = 0x44;
const LESS2: u8 = 0x48;
const INCREMENT: u8 = 0x50;
const SUBTRACT: u8 = 0x0B;
const NEW_METHOD: u8 = 0x53;
const DEFINE_LOCAL: u8 = 0x3C;
const NEW_OBJECT: u8 = 0x40;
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

    /// (A `DefineFunction` body has the movie's four global registers only, so this uses 2 and 3, as `"keys"` does.)
    /// `if (typeof reg[r] != "string" || reg[r].charCodeAt(0) != 1) goto skip`
    fn unless_reference(&mut self, r: u8, skip: &'static str) {
        self.push(&[P::Reg(r)]);
        self.o(TYPEOF);
        self.s("string");
        self.o(EQUALS2);
        self.o(NOT);
        self.branch(IF, skip);
        self.push(&[P::Int(0), P::Int(1), P::Reg(r), P::Str("charCodeAt")]);
        self.o(CALL_METHOD);
        self.push(&[P::Int(1)]);
        self.o(EQUALS2);
        self.o(NOT);
        self.branch(IF, skip);
    }

    /// Pushes `eval(reg[r].substr(1))`.
    fn dereference(&mut self, r: u8) {
        self.push(&[P::Int(1), P::Int(1), P::Reg(r), P::Str("substr")]);
        self.o(CALL_METHOD);
        self.o(GET_VAR);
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

/// `var i = _level0.__owargs.push(arguments) - 1;`
fn store_arguments(a: &mut Asm) {
    a.s("i");
    a.s("arguments");
    a.o(GET_VAR);
    a.push(&[P::Int(1)]);
    a.s("_level0");
    a.o(GET_VAR);
    a.s("__owargs");
    a.o(GET_MEMBER);
    a.s("push");
    a.o(CALL_METHOD);
    a.push(&[P::Int(1)]);
    a.o(SUBTRACT);
    a.o(DEFINE_LOCAL);
}

/// `return _level0.__owcall.apply(ExternalInterface, [<name>, i]);`, `name` pushed by `push_name` (an array
/// initializer takes its first element from the top of the stack, so `i` goes first).
fn call_original_with_index(a: &mut Asm, push_name: impl FnOnce(&mut Asm)) {
    a.s("i");
    a.o(GET_VAR);
    push_name(a);
    a.push(&[P::Int(2)]);
    a.o(INIT_ARRAY);
    a.ext_interface();
    a.push(&[P::Int(2)]);
    a.s("_level0");
    a.o(GET_VAR);
    a.s("__owcall");
    a.o(GET_MEMBER);
    a.s("apply");
    a.o(CALL_METHOD);
    a.o(RETURN);
}

fn forward_body() -> Vec<u8> {
    let mut a = Asm::new();
    store_arguments(&mut a);
    call_original_with_index(&mut a, |a| {
        a.s("b");
        a.o(GET_VAR);
    });
    a.bytes()
}

/// The stand-in for the movie's own `ExternalInterface.call(name, ...)`: its arguments stored, the original called as
/// `owext(i)`.
fn external_call_body() -> Vec<u8> {
    let mut a = Asm::new();
    store_arguments(&mut a);
    call_original_with_index(&mut a, |a| a.s("owext"));
    a.bytes()
}

fn callback_body() -> Vec<u8> {
    let mut a = Asm::new();
    a.s("target");
    a.o(GET_VAR);
    a.o(GET_VAR);
    a.op(STORE_REG, &[1]);
    a.o(POP);
    // b = eval(b.substr(1)) when b is a reference
    a.s("b");
    a.o(GET_VAR);
    a.op(STORE_REG, &[3]);
    a.o(POP);
    a.unless_reference(3, "b_plain");
    a.s("b");
    a.dereference(3);
    a.o(SET_VARIABLE);
    a.label("b_plain");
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
    // Lane R10-INVENTORY: "keep" is "apply" whose result is pushed onto `_level0.__owkept`; it returns the index.
    a.unless_op("keep", "not_keep");
    a.s("k");
    a.push(&[P::Bool(true)]);
    a.o(DEFINE_LOCAL);
    a.branch(JUMP, "apply_body");
    a.label("not_keep");
    a.unless_op("apply", "not_apply");
    a.s("k");
    a.push(&[P::Bool(false)]);
    a.o(DEFINE_LOCAL);
    a.label("apply_body");
    // for (i = 0; i < b.length; i++) if (b[i] is a reference) b[i] = eval(b[i].substr(1));
    a.push(&[P::Int(0)]);
    a.op(STORE_REG, &[2]);
    a.o(POP);
    a.label("refs_next");
    a.push(&[P::Reg(2)]);
    a.s("b");
    a.o(GET_VAR);
    a.s("length");
    a.o(GET_MEMBER);
    a.o(LESS2);
    a.o(NOT);
    a.branch(IF, "refs_done");
    a.s("b");
    a.o(GET_VAR);
    a.push(&[P::Reg(2)]);
    a.o(GET_MEMBER);
    a.op(STORE_REG, &[3]);
    a.o(POP);
    a.unless_reference(3, "refs_plain");
    a.s("b");
    a.o(GET_VAR);
    a.push(&[P::Reg(2)]);
    a.dereference(3);
    a.o(SET_MEMBER);
    a.label("refs_plain");
    a.push(&[P::Reg(2)]);
    a.o(INCREMENT);
    a.op(STORE_REG, &[2]);
    a.o(POP);
    a.branch(JUMP, "refs_next");
    a.label("refs_done");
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
    // Lane R10-INVENTORY: for "keep", `return _level0.__owkept.push(result) - 1;`
    a.op(STORE_REG, &[3]);
    a.o(POP);
    a.s("k");
    a.o(GET_VAR);
    a.o(NOT);
    a.branch(IF, "apply_return");
    a.push(&[P::Reg(3), P::Int(1)]);
    a.s("_level0");
    a.o(GET_VAR);
    a.s("__owkept");
    a.o(GET_MEMBER);
    a.s("push");
    a.o(CALL_METHOD);
    a.push(&[P::Int(1)]);
    a.o(SUBTRACT);
    a.o(RETURN);
    a.label("apply_return");
    a.push(&[P::Reg(3)]);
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
    a.unless_op("new", "not_new");
    a.push(&[P::Reg(1)]);
    a.s("a");
    a.o(GET_VAR);
    a.push(&[P::Int(0)]);
    a.s("b");
    a.o(GET_VAR);
    a.o(GET_VAR);
    a.s("");
    a.o(NEW_METHOD);
    a.o(SET_MEMBER);
    a.push(&[P::Bool(true)]);
    a.o(RETURN);
    a.label("not_new");
    a.unless_op("typeof", "not_typeof");
    a.push(&[P::Reg(1)]);
    a.s("a");
    a.o(GET_VAR);
    a.o(GET_MEMBER);
    a.o(TYPEOF);
    a.o(RETURN);
    a.label("not_typeof");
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

/// `object.member = function () { return value; }` with `object` reached by `path` (a variable, then members).
fn constant_function(a: &mut Asm, path: &[&str], member: &str, value: P<'_>) {
    a.s(path[0]);
    a.o(GET_VAR);
    for m in &path[1..] {
        a.s(m);
        a.o(GET_MEMBER);
    }
    a.s(member);
    let mut body = Asm::new();
    body.push(&[value]);
    body.o(RETURN);
    let body = body.bytes();
    let mut def = vec![0u8];
    def.extend_from_slice(&0u16.to_le_bytes());
    def.extend_from_slice(&(body.len() as u16).to_le_bytes());
    a.op(DEFINE_FUNCTION, &def);
    a.code.extend_from_slice(&body);
    a.o(SET_MEMBER);
}

/// `_level0[name] = new Class()`.
fn level0_new(a: &mut Asm, name: &str, class: &str) {
    a.s("_level0");
    a.o(GET_VAR);
    a.s(name);
    a.push(&[P::Int(0), P::Str(class)]);
    a.o(NEW_OBJECT);
    a.o(SET_MEMBER);
}

/// `function (params...) { body }` pushed as a value (`DefineFunction` with an empty name).
fn define_function(a: &mut Asm, params: &[&str], body: &[u8]) {
    let mut def = vec![0u8];
    def.extend_from_slice(&(params.len() as u16).to_le_bytes());
    for p in params {
        def.extend(p.bytes());
        def.push(0);
    }
    def.extend_from_slice(&(body.len() as u16).to_le_bytes());
    a.op(DEFINE_FUNCTION, &def);
    a.code.extend_from_slice(body);
}

/// Pushes `this[name].apply(this, arguments)` with `this` the variable `owner` (`"this"` in a method).
fn apply_with_arguments(a: &mut Asm, owner: &str, name: &str) {
    a.s("arguments");
    a.o(GET_VAR);
    a.s(owner);
    a.o(GET_VAR);
    a.push(&[P::Int(2)]);
    a.s(owner);
    a.o(GET_VAR);
    a.s(name);
    a.o(GET_MEMBER);
    a.s("apply");
    a.o(CALL_METHOD);
}

/// The body of a listener's wrapped `onSetFocus(o, n, c)`: focus lost to nothing because `o` was just hidden is not
/// passed on (module notes, "Focus on hidden objects"); anything else goes to the listener's own `__owOnSetFocus`.
fn kept_focus_body() -> Vec<u8> {
    let mut a = Asm::new();
    a.s("n");
    a.o(GET_VAR);
    a.push(&[P::Null]);
    a.o(EQUALS2);
    a.o(NOT);
    a.branch(IF, "pass");
    a.s("o");
    a.o(GET_VAR);
    a.s("_visible");
    a.o(GET_MEMBER);
    a.push(&[P::Bool(false)]);
    a.o(EQUALS2);
    a.o(NOT);
    a.branch(IF, "pass");
    a.push(&[P::Null]);
    a.o(RETURN);
    a.label("pass");
    apply_with_arguments(&mut a, "this", "__owOnSetFocus");
    a.o(RETURN);
    a.bytes()
}

/// The stand-in `Selection.addListener(l)`: `l.onSetFocus` wrapped once (`kept_focus_body`), then the original
/// (`Selection.__owAdd`) called.
fn add_listener_body() -> Vec<u8> {
    let mut a = Asm::new();
    // if (typeof l.onSetFocus != "function" || l.__owOnSetFocus != undefined) goto add
    a.s("l");
    a.o(GET_VAR);
    a.s("onSetFocus");
    a.o(GET_MEMBER);
    a.o(TYPEOF);
    a.s("function");
    a.o(EQUALS2);
    a.o(NOT);
    a.branch(IF, "add");
    a.s("l");
    a.o(GET_VAR);
    a.s("__owOnSetFocus");
    a.o(GET_MEMBER);
    a.push(&[P::Null]);
    a.o(EQUALS2);
    a.o(NOT);
    a.branch(IF, "add");
    // l.__owOnSetFocus = l.onSetFocus; l.onSetFocus = function (o, n, c) { ... };
    a.s("l");
    a.o(GET_VAR);
    a.s("__owOnSetFocus");
    a.s("l");
    a.o(GET_VAR);
    a.s("onSetFocus");
    a.o(GET_MEMBER);
    a.o(SET_MEMBER);
    a.s("l");
    a.o(GET_VAR);
    a.s("onSetFocus");
    define_function(&mut a, &["o", "n", "c"], &kept_focus_body());
    a.o(SET_MEMBER);
    a.label("add");
    apply_with_arguments(&mut a, "Selection", "__owAdd");
    a.o(RETURN);
    a.bytes()
}

fn frame_script(movie: &str) -> Vec<u8> {
    let mut a = Asm::new();
    // The bridge's own storage, and the movie's external calls routed through it (module notes).
    level0_new(&mut a, "__owargs", "Array");
    level0_new(&mut a, "__ow", "Object");
    level0_new(&mut a, "__owkept", "Array"); // Lane R10-INVENTORY: "keep" results
    // ASSetPropFlags(ExternalInterface, "call", 0, 4): `call` is read-only in Ruffle (as in Flash Player), so without
    // clearing that the assignment below did nothing and the movie's calls reached the host unrouted.
    a.push(&[P::Int(4), P::Int(0), P::Str("call")]);
    a.ext_interface();
    a.push(&[P::Int(4), P::Str("ASSetPropFlags")]);
    a.o(CALL_FUNCTION);
    a.o(POP);
    a.s("_level0");
    a.o(GET_VAR);
    a.s("__owcall");
    a.ext_interface();
    a.s("call");
    a.o(GET_MEMBER);
    a.o(SET_MEMBER);
    a.ext_interface();
    a.s("call");
    let body = external_call_body();
    let mut def = vec![0u8];
    def.extend_from_slice(&0u16.to_le_bytes());
    def.extend_from_slice(&(body.len() as u16).to_le_bytes());
    a.op(DEFINE_FUNCTION, &def);
    a.code.extend_from_slice(&body);
    a.o(SET_MEMBER);
    // Scaleform's controller extensions for one controller (module notes).
    a.s("System");
    a.o(GET_VAR);
    a.s("capabilities");
    a.o(GET_MEMBER);
    a.push(&[P::Str("numControllers"), P::Int(1)]);
    a.o(SET_MEMBER);
    a.s("Selection");
    a.o(GET_VAR);
    a.push(&[P::Str("numFocusGroups"), P::Int(1)]);
    a.o(SET_MEMBER);
    constant_function(&mut a, &["Selection"], "getControllerFocusGroup", P::Int(0));
    constant_function(&mut a, &["Selection"], "getControllerMaskByFocusGroup", P::Int(1));
    constant_function(&mut a, &["Selection"], "setControllerFocusGroup", P::Bool(true));
    // Focus kept by a hidden object (module notes): Selection.__owAdd = Selection.addListener;
    // Selection.addListener = function (l) { ... };
    a.s("Selection");
    a.o(GET_VAR);
    a.s("__owAdd");
    a.s("Selection");
    a.o(GET_VAR);
    a.s("addListener");
    a.o(GET_MEMBER);
    a.o(SET_MEMBER);
    a.s("Selection");
    a.o(GET_VAR);
    a.s("addListener");
    define_function(&mut a, &["l"], &add_listener_body());
    a.o(SET_MEMBER);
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
