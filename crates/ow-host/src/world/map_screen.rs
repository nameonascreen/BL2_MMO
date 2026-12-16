//! BL2_MMO fork (decision 2026-12-16-03; AI-assisted, Claude Code). The Status menu's map page
//! (`StatusMenuMapGFxObject`): `InitMapFrameVars`, `SetMapHeader` and `GetUnrealMapScale`.
//!
//! **Read in the executable** (`Borderlands2.exe`, own words; the listings stay under ignored `local/analysis/`). Each
//! exec calls a direct function; the fields it touches were matched to the class's declaration order (`ViewSize`
//! 0x1c0, `ViewOffset` 0x1c8, `DesiredCenter` 0x1d0, the flags at 0x1d8, `CurrScaleVal` 0x1e0,
//! `UnrealUnitsPerPixel` 0x1f4, `MapPlaceholderClip` 0x1f8, `MaskClip` 0x1fc, `InfoBoxClip` 0x200).
//!
//! - **InitMapFrameVars()**: `MaskClip` is the page's `mask` child; with one, `ViewSize` is its `_width` and
//!   `_height` and `ViewOffset` its `_x` and `_y`. `MapPlaceholderClip` is the `mapPlaceholder` child; with one,
//!   `ClipSize` is its `_width` and `_height`, both of `CoordScale` are 0.25 / `UnrealUnitsPerPixel`, and when both
//!   of `DesiredCenter` are below 0.0001 in size, `bDesiredCenterDirty` is set. `InfoBoxClip` is the `infoPanel`
//!   child; with one, it is made visible.
//! - **SetMapHeader()**: the current map's name (the world's map package name) looked up in the globals' level
//!   dependency list by `PersistentMap`: its `LevelName`, or `[FIXME: LevelName not specified]` when that is empty;
//!   `[ERROR: Level not in level list]` when no entry matches. It goes to the page's `header.mapName` text (the
//!   executable also strips a play-in-editor prefix, which the host never has).
//! - **GetUnrealMapScale()**: `CurrScaleVal` times 0.01.
//!
//! All UNVERIFIED in the running game.

use ow_combat::hit::bind_fn;
use ow_object::ids::ObjRef;
use ow_object::value::Value;
use ow_vm::api::Vm;
use ow_vm::error::VmError;

use super::saves::{build_struct, prop_kind, read, write};
use super::skill_tree_ui::{call, child};

const C: &str = "WillowGame.StatusMenuMapGFxObject.";

fn float(vm: &mut Vm, on: ObjRef, member: &str) -> Result<f32, VmError> {
    Ok(match call(vm, on, "GetFloat", vec![Value::string(member)])? {
        Value::Float(f) => f,
        _ => 0.0,
    })
}

fn set_vec2(vm: &mut Vm, o: ObjRef, name: &str, x: f32, y: f32) -> Result<(), VmError> {
    let Some(kind) = prop_kind(vm, o, name) else { return Ok(()) };
    if let Some(v) = build_struct(vm, &kind, &[("X", Value::Float(x)), ("Y", Value::Float(y))]) {
        write(vm, o, name, v)?;
    }
    Ok(())
}

fn vec2(vm: &Vm, o: ObjRef, name: &str) -> (f32, f32) {
    let Some(v) = read(vm, o, name) else { return (0.0, 0.0) };
    let f = |n: &str| match super::saves::struct_get(vm, &v, n) {
        Some(Value::Float(f)) => f,
        _ => 0.0,
    };
    (f("X"), f("Y"))
}

fn init_map_frame_vars(vm: &mut Vm, me: ObjRef) -> Result<(), VmError> {
    let mask = child(vm, me, "mask")?;
    write(vm, me, "MaskClip", Value::Object(mask))?;
    if let Some(m) = mask {
        let (w, h) = (float(vm, m, "_width")?, float(vm, m, "_height")?);
        set_vec2(vm, me, "ViewSize", w, h)?;
        let (x, y) = (float(vm, m, "_x")?, float(vm, m, "_y")?);
        set_vec2(vm, me, "ViewOffset", x, y)?;
    }
    let place = child(vm, me, "mapPlaceholder")?;
    write(vm, me, "MapPlaceholderClip", Value::Object(place))?;
    if let Some(p) = place {
        let (w, h) = (float(vm, p, "_width")?, float(vm, p, "_height")?);
        set_vec2(vm, me, "ClipSize", w, h)?;
        let upp = match read(vm, me, "UnrealUnitsPerPixel") {
            Some(Value::Float(f)) => f,
            _ => 0.0,
        };
        let s = 0.25 / upp;
        set_vec2(vm, me, "CoordScale", s, s)?;
        let (cx, cy) = vec2(vm, me, "DesiredCenter");
        if cx.abs() < 0.0001 && cy.abs() < 0.0001 {
            write(vm, me, "bDesiredCenterDirty", Value::Bool(true))?;
        }
    }
    let info = child(vm, me, "infoPanel")?;
    write(vm, me, "InfoBoxClip", Value::Object(info))?;
    if let Some(i) = info {
        call(vm, i, "SetVisible", vec![Value::Bool(true)])?;
    }
    Ok(())
}

fn set_map_header(vm: &mut Vm, me: ObjRef) -> Result<(), VmError> {
    let map = vm.service::<super::travel::LoadedMap>().map(|m| m.borrow().0.clone()).unwrap_or_default();
    let mut name = "[ERROR: Level not in level list]".to_string();
    for (persistent, level) in super::text_list::level_names(vm) {
        if persistent.eq_ignore_ascii_case(&map) {
            name = if level.is_empty() { "[FIXME: LevelName not specified]".to_string() } else { level };
            break;
        }
    }
    let Some(header) = child(vm, me, "header")? else { return Ok(()) };
    let Some(text) = child(vm, header, "mapName")? else { return Ok(()) };
    call(vm, text, "SetString", vec![Value::string("text"), Value::string(&name)])?;
    Ok(())
}

pub fn register(vm: &mut Vm) -> Result<(), VmError> {
    bind_fn(vm, &format!("{C}InitMapFrameVars"), |c| {
        if let Some(me) = c.this {
            init_map_frame_vars(c.vm, me)?;
        }
        Ok(Value::None)
    })?;
    bind_fn(vm, &format!("{C}SetMapHeader"), |c| {
        if let Some(me) = c.this {
            set_map_header(c.vm, me)?;
        }
        Ok(Value::None)
    })?;
    bind_fn(vm, &format!("{C}GetUnrealMapScale"), |c| {
        let Some(me) = c.this else { return Ok(Value::Float(0.0)) };
        let s = match read(c.vm, me, "CurrScaleVal") {
            Some(Value::Float(f)) => f,
            _ => 0.0,
        };
        Ok(Value::Float(s * 0.01))
    })?;
    Ok(())
}
