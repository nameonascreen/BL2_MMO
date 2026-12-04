//! Owner: BL2_MMO fork. `WillowPauseTicker`'s timers in `ParityMode::Off`. AI-assisted (Claude Code, BL2_MMO fork).
//!
//! **What the data shows** (the installed classes, read through the VM): `WillowPauseTicker` is a plain object (script
//! makes one with `New`, as `WillowPlayerController.PostBeginPlay`'s `PauseTicker`) that is engine-tickable, with a
//! script-visible `Timers` array of `PauseTimerData { FuncName, bLoop, Rate, Count, TimerObj }`, and three natives in
//! the shape of `Actor`'s: `SetTimer(Rate, bLoop, TimerFunc, TimerObj)`, `ClearTimer(inTimerFunc, inObj)` and
//! `IsTimerActive(inTimerFunc, inObj)`. Script reads the array directly (`FrontendGFxMovie.DelayedResetMOTD` finds an
//! entry by `FuncName` and reads `Rate`), so the timers live in it, not in a service.
//!
//! **The rules** mirror upstream's recorded `Actor` timer rules (`ow_world::timers`, NATIVE_ENGINE_CORE.md "Actor
//! timers"), which is a reading by analogy: **UNVERIFIED** for the ticker (its natives were not read).
//! - An entry is keyed by (function name, object). A None object is `NotYet { NotRead }` (whether it means the
//!   ticker, its outer or nothing is not read; every script caller passes one).
//! - `SetTimer` replaces the first match in place (rate 0: only `Rate`; otherwise `bLoop` and `Rate`, `Count` 0), or
//!   appends one with `Count` 0. `ClearTimer` sets the first match's `Rate` to 0. `IsTimerActive`: the first match has
//!   a positive rate.
//! - [`tick`], once per host frame for every ticker that ever had a timer set ([`Tickers`]): each `Count` grows by the
//!   frame's real (undilated) delta, since the ticker exists to run while the game is paused; then by index, an entry
//!   with rate 0 or a gone object leaves, one with `Count > Rate` is due: a loop fires `floor(Count / Rate)` times with
//!   `Count` reduced first, a non-loop fires once and leaves. The callback is found by name on the object (state,
//!   then class chain; missing: the entry leaves) and called with zeroed parameters. A negative rate is
//!   `NotYet { NotRead }`.

use std::cell::RefCell;
use std::rc::Rc;

use ow_core::NotYet;
use ow_core::num::trunc_i32;
use ow_object::ids::{ObjRef, PropAddr};
use ow_object::value::Value;
use ow_vm::api::{NativeCall, Vm};
use ow_vm::error::VmError;

const RECORD: &str = "docs/fork/FORK_NOTES.md (WillowPauseTicker timers)";

/// The tickers that have had a timer set, in first-set order.
#[derive(Debug, Default)]
pub struct Tickers(pub Vec<ObjRef>);

#[derive(Debug, Clone, PartialEq)]
struct Entry {
    func: String,
    looping: bool,
    rate: f32,
    count: f32,
    object: Option<ObjRef>,
}

fn script(m: impl Into<String>) -> VmError {
    VmError::Script { function: "WillowPauseTicker timers".into(), message: m.into() }
}

fn timers_prop(vm: &Vm, ticker: ObjRef) -> Result<ow_object::ids::PropId, VmError> {
    let class = vm.space.heap.get(ticker)?.class;
    vm.space.prop(class, "Timers").ok_or_else(|| script("the ticker declares no Timers"))
}

/// The entry index of struct field `name` in the struct value `v`.
fn slot(vm: &Vm, v: &Value, name: &str) -> Option<usize> {
    let Value::Struct(s) = v else { return None };
    let id = vm.space.names.find(name)?;
    let (at, _) = vm.space.classes.struct_layout(s.ty)?.field(id)?;
    usize::try_from(at).ok()
}

fn struct_field<'a>(vm: &Vm, v: &'a Value, name: &str) -> Option<&'a Value> {
    let at = slot(vm, v, name)?;
    match v {
        Value::Struct(s) => s.fields.get(at),
        _ => None,
    }
}

fn set_struct_field(vm: &Vm, v: &mut Value, name: &str, x: Value) -> Result<(), VmError> {
    let at = slot(vm, v, name).ok_or_else(|| script(format!("PauseTimerData has no {name}")))?;
    let Value::Struct(s) = v else { return Err(script("not a struct")) };
    let f = Rc::make_mut(s).fields.get_mut(at).ok_or_else(|| script(format!("{name} is past the struct")))?;
    *f = x;
    Ok(())
}

fn read(vm: &Vm, ticker: ObjRef) -> Result<Vec<Entry>, VmError> {
    let p = timers_prop(vm, ticker)?;
    let Value::Array(items) = vm.space.read(ticker, PropAddr::scalar(p))?.clone() else {
        return Err(script("Timers is not an array"));
    };
    let mut out = Vec::with_capacity(items.len());
    for v in items.iter() {
        let get = |n: &str| struct_field(vm, v, n).cloned().ok_or_else(|| script(format!("PauseTimerData has no {n}")));
        let func = match get("FuncName")? {
            Value::Name(n) => vm.space.names.text(n).to_string(),
            other => return Err(script(format!("FuncName holds {}", other.kind_name()))),
        };
        let (Value::Bool(looping), Value::Float(rate), Value::Float(count), Value::Object(object)) =
            (get("bLoop")?, get("Rate")?, get("Count")?, get("TimerObj")?)
        else {
            return Err(script("a PauseTimerData field of another kind"));
        };
        out.push(Entry { func, looping, rate, count, object });
    }
    Ok(out)
}

fn write(vm: &mut Vm, ticker: ObjRef, entries: &[Entry]) -> Result<(), VmError> {
    let p = timers_prop(vm, ticker)?;
    let Value::Array(old) = vm.space.read(ticker, PropAddr::scalar(p))?.clone() else {
        return Err(script("Timers is not an array"));
    };
    let decl = vm.space.classes.decl(p).cloned().ok_or_else(|| script("Timers has no declaration"))?;
    let ow_object::layout::PropKind::Array(inner) = &decl.kind else { return Err(script("Timers is not an array")) };
    let zero = vm.space.classes.zero_value(inner);
    let mut items = Vec::with_capacity(entries.len());
    for e in entries {
        let mut v = zero.clone();
        let name = vm.space.names.intern(&e.func);
        set_struct_field(vm, &mut v, "FuncName", Value::Name(name))?;
        set_struct_field(vm, &mut v, "bLoop", Value::Bool(e.looping))?;
        set_struct_field(vm, &mut v, "Rate", Value::Float(e.rate))?;
        set_struct_field(vm, &mut v, "Count", Value::Float(e.count))?;
        set_struct_field(vm, &mut v, "TimerObj", Value::Object(e.object))?;
        items.push(v);
    }
    if items.as_slice() != old.as_slice() {
        vm.space.write(ticker, PropAddr::scalar(p), Value::Array(Rc::new(items)))?;
    }
    Ok(())
}

fn key(c: &NativeCall<'_>, name_at: usize, obj_at: usize, what: &str) -> Result<(String, ObjRef), VmError> {
    let func = match c.arg(name_at)? {
        Value::Name(n) => c.vm.space.names.text(*n).to_string(),
        other => return Err(script(format!("{what}: the function name holds {}", other.kind_name()))),
    };
    match ow_combat::hit::arg_object(c, obj_at)? {
        Some(o) => Ok((func, o)),
        None => Err(NotYet::not_read(format!("WillowPauseTicker.{what} with a None object"), RECORD).into()),
    }
}

fn matches(e: &Entry, func: &str, object: ObjRef) -> bool {
    e.func.eq_ignore_ascii_case(func) && e.object == Some(object)
}

fn set_timer(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let me = c.this.ok_or_else(|| script("SetTimer called without an object"))?;
    let rate = ow_combat::hit::arg_number(c, 0)? as f32;
    let looping = ow_combat::hit::arg_truth(c, 1)?;
    let (func, object) = key(c, 2, 3, "SetTimer")?;
    let mut entries = read(c.vm, me)?;
    match entries.iter_mut().find(|e| matches(e, &func, object)) {
        Some(e) if rate == 0.0 => e.rate = 0.0,
        Some(e) => {
            e.looping = looping;
            e.rate = rate;
            e.count = 0.0;
        }
        None => entries.push(Entry { func, looping, rate, count: 0.0, object: Some(object) }),
    }
    write(c.vm, me, &entries)?;
    let tickers = c.vm.service::<Tickers>();
    if let Some(t) = tickers {
        let mut t = t.try_borrow_mut().map_err(|_| VmError::ServiceBorrowed("Tickers"))?;
        if !t.0.contains(&me) {
            t.0.push(me);
        }
    }
    Ok(Value::None)
}

fn clear_timer(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let me = c.this.ok_or_else(|| script("ClearTimer called without an object"))?;
    let (func, object) = key(c, 0, 1, "ClearTimer")?;
    let mut entries = read(c.vm, me)?;
    if let Some(e) = entries.iter_mut().find(|e| matches(e, &func, object)) {
        e.rate = 0.0;
    }
    write(c.vm, me, &entries)?;
    Ok(Value::None)
}

fn is_timer_active(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let me = c.this.ok_or_else(|| script("IsTimerActive called without an object"))?;
    let (func, object) = key(c, 0, 1, "IsTimerActive")?;
    let entries = read(c.vm, me)?;
    Ok(Value::Bool(entries.iter().find(|e| matches(e, &func, object)).is_some_and(|e| e.rate > 0.0)))
}

fn gone(vm: &Vm, o: Option<ObjRef>) -> Result<bool, VmError> {
    match o {
        None => Ok(true),
        Some(o) => match vm.space.heap.get(o) {
            Err(_) => Ok(true),
            Ok(x) => {
                let class = x.class;
                match vm.space.prop(class, "bDeleteMe") {
                    Some(p) => Ok(matches!(vm.space.read(o, PropAddr::scalar(p))?, Value::Bool(true))),
                    None => Ok(false),
                }
            }
        },
    }
}

/// One host frame for every ticker (module notes), with the frame's real delta.
pub fn tick(vm: &mut Vm, delta: f32) -> Result<(), VmError> {
    let Some(tickers) = vm.service::<Tickers>() else { return Ok(()) };
    let list = tickers.try_borrow().map_err(|_| VmError::ServiceBorrowed("Tickers"))?.0.clone();
    for ticker in list {
        if vm.space.heap.get(ticker).is_err() {
            continue;
        }
        tick_one(vm, ticker, delta)?;
    }
    Ok(())
}

fn tick_one(vm: &mut Vm, ticker: ObjRef, delta: f32) -> Result<(), VmError> {
    let mut entries = read(vm, ticker)?;
    if entries.iter().any(|e| e.rate < 0.0) {
        return Err(NotYet::not_read("a WillowPauseTicker timer with a negative rate", RECORD).into());
    }
    for e in &mut entries {
        e.count += delta;
    }
    write(vm, ticker, &entries)?;
    let mut i = 0usize;
    loop {
        let entries = read(vm, ticker)?;
        let Some(e) = entries.get(i).cloned() else { return Ok(()) };
        if e.rate == 0.0 || gone(vm, e.object)? {
            let mut rest = entries;
            rest.remove(i);
            write(vm, ticker, &rest)?;
            continue;
        }
        if !(e.count > e.rate) {
            i += 1;
            continue;
        }
        let firings = if e.looping {
            let n = trunc_i32(e.count / e.rate);
            if n < 1 {
                return Err(NotYet::not_read("a WillowPauseTicker loop due more than i32::MAX times", RECORD).into());
            }
            n
        } else {
            1
        };
        let object = e.object.ok_or_else(|| script("a due entry with no object"))?;
        let (class, state) = {
            let x = vm.space.heap.get(object)?;
            (x.class, x.state)
        };
        let Some(f) = vm.find_method(class, &e.func, state)? else {
            let mut rest = entries;
            rest.remove(i);
            write(vm, ticker, &rest)?;
            continue;
        };
        {
            let mut now = entries;
            if e.looping {
                now[i].count -= firings as f32 * e.rate;
            } else {
                now.remove(i);
            }
            write(vm, ticker, &now)?;
        }
        for _ in 0..firings {
            let kinds: Vec<_> = vm.function(f).map(|d| d.params.iter().map(|p| p.kind.clone()).collect()).unwrap_or_default();
            let args: Vec<Value> = kinds.iter().map(|k| vm.space.classes.zero_value(k)).collect();
            vm.call(f, Some(object), args)?;
        }
        if e.looping {
            i += 1;
        }
    }
}

/// Binds the three natives and installs the ticker list.
pub fn register(vm: &mut Vm) -> Result<(), VmError> {
    use ow_combat::hit::bind_fn;
    if vm.service::<Tickers>().is_none() {
        let _: Rc<RefCell<Tickers>> = vm.add_service(Tickers::default())?;
    }
    bind_fn(vm, "WillowGame.WillowPauseTicker.SetTimer", set_timer)?;
    bind_fn(vm, "WillowGame.WillowPauseTicker.ClearTimer", clear_timer)?;
    bind_fn(vm, "WillowGame.WillowPauseTicker.IsTimerActive", is_timer_active)
}
