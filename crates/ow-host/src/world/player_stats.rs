//! BL2_MMO fork (AI-assisted, Claude Code). The player stats object's named counters (`WillowBaseStats`:
//! `Get/Set/IncrementIntStat`, `Get/Set/IncrementFloatStat`), which loading a save and the challenge code read.
//!
//! The game keeps its stats in a serialized blob (`PlayerSaveGame.StatsData`, NATIVE_SAVE_LOAD.md: Unreal archive
//! format), which this host neither reads nor writes yet. **Port answer, UNVERIFIED:** each stats object's counters
//! are kept here by name, starting at 0 (a fresh record); `Set` stores, `Increment` adds; the bool argument (its
//! meaning not read) is ignored. Nothing is saved.

use std::collections::BTreeMap;

use ow_object::ids::ObjRef;
use ow_object::value::Value;
use ow_vm::api::{NativeCall, Vm};
use ow_vm::error::VmError;

/// The counters, by stats object and folded name.
#[derive(Default)]
pub struct PlayerStats {
    values: BTreeMap<(ObjRef, String), f64>,
}

fn key(c: &NativeCall<'_>) -> Result<Option<(ObjRef, String)>, VmError> {
    let Some(me) = c.this else { return Ok(None) };
    let name = match c.arg(0)? {
        Value::Name(n) => c.vm.space.names.text(*n).to_ascii_lowercase(),
        Value::Str(s) => s.to_ascii_lowercase(),
        _ => return Ok(None),
    };
    Ok(Some((me, name)))
}

fn number(v: &Value) -> f64 {
    match v {
        Value::Int(i) => f64::from(*i),
        Value::Float(f) => f64::from(*f),
        Value::Byte(b) => f64::from(*b),
        _ => 0.0,
    }
}

fn service(vm: &mut Vm) -> Result<std::rc::Rc<std::cell::RefCell<PlayerStats>>, VmError> {
    match vm.service::<PlayerStats>() {
        Some(s) => Ok(s),
        None => vm.add_service(PlayerStats::default()),
    }
}

fn get(c: &mut NativeCall<'_>) -> Result<f64, VmError> {
    let Some(k) = key(c)? else { return Ok(0.0) };
    Ok(service(c.vm)?.borrow().values.get(&k).copied().unwrap_or(0.0))
}

fn change(c: &mut NativeCall<'_>, add: bool) -> Result<Value, VmError> {
    let Some(k) = key(c)? else { return Ok(Value::None) };
    let v = number(c.arg(1)?);
    let svc = service(c.vm)?;
    let mut s = svc.borrow_mut();
    let slot = s.values.entry(k).or_insert(0.0);
    *slot = if add { *slot + v } else { v };
    Ok(Value::None)
}

/// Binds the six counter natives (module notes).
pub fn register(vm: &mut Vm) -> Result<(), VmError> {
    use ow_combat::hit::bind_fn;
    const S: &str = "WillowGame.WillowBaseStats.";
    service(vm)?;
    bind_fn(vm, &format!("{S}GetIntStat"), |c| Ok(Value::Int(get(c)? as i32)))?;
    bind_fn(vm, &format!("{S}GetFloatStat"), |c| Ok(Value::Float(get(c)? as f32)))?;
    bind_fn(vm, &format!("{S}SetIntStat"), |c| change(c, false))?;
    bind_fn(vm, &format!("{S}SetFloatStat"), |c| change(c, false))?;
    bind_fn(vm, &format!("{S}IncrementIntStat"), |c| change(c, true))?;
    bind_fn(vm, &format!("{S}IncrementFloatStat"), |c| change(c, true))?;
    Ok(())
}
