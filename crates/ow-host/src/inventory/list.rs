//! Lane R9-INVENTORY (BL2_MMO fork, AI-assisted, Claude Code). The StatusMenu's backpack list: the natives of
//! `InventoryListPanelGFxObject` and `InventoryDataProviderGFxObject` the game's script calls to fill the list panel
//! (`StatusMenuInventoryPanelGFxObject.SetBackpackList` -> `InventoryListPanelGFxObject.SetList`), and the entry
//! queries it asks back (`GetInventoryAtIndex`, `FindIndexOfThing`, `GetEntryKindAtIndex`). Decision:
//! [`crate::inventory::RECORD_R9`].
//!
//! **None of these natives was read** (no Ghidra, REA or bl-sdk on this machine). What is known, and what this module
//! is built from:
//! - the script: the list panel keeps a `DataProvider` (an `InventoryDataProviderGFxObject`, a
//!   `DeferredDataProviderGFxObject` whose `CachedObjects` the movie asks for through the script's own
//!   `requestItemAt` / `requestItemRange`, and whose `Invalidate` calls the movie's `invalidate`); each cached object
//!   is an `InventoryDataProviderElement` with a `Kind` (the script treats kinds below 3 as selectable cells);
//! - the movie's list renderer (`InventoryCellListItemRenderer.setData`, its ActionScript constant pool read under
//!   ignored `local/analysis/r9-inventory/as/`, nothing reproduced) reads the data fields `label`, `color`, `mark`,
//!   `frozen`, `bEquipped`, `bSoldOut` and `bUnloadable`, and the multitype list reads `type`
//!   (`MultitypeListType.MAIN` or `SECONDARY`).
//!
//! **The stand-in** ([`set_list`]): `SetList(Things, Config)` empties the provider, then makes one element per thing
//! that is not None, in the order given (no sort and no filter: the game's sort is native and not read, and the
//! script already ordered `BackpackThings`), each a movie object of the element class with those data fields: `label`
//! the item's own `GetShortHumanReadableName()` (script), `color` its rarity colour (`GlobalsDefinition.
//! GetRarityColorForLevel` of its `RarityLevel`, as the item card's script takes it), `mark` its `GetMark()`, the
//! flags false, `type` the movie's `MultitypeListType.MAIN`; `Kind` 0. Then the provider's own `Invalidate`. The
//! things are kept per provider for the queries. Category headers (the secondary rows) are not made. All
//! **UNVERIFIED**.

use std::collections::BTreeMap;

use ow_object::ids::ObjRef;
use ow_object::value::Value;
use ow_vm::api::{NativeCall, Vm};
use ow_vm::error::VmError;
use ruffle_core::external::Value as Ext;

use super::natives::{call_method, note};
use super::world_items::{object, read, write};

/// The things each provider lists, by the provider object (a VM service).
#[derive(Debug, Default)]
pub struct ListThings {
    pub by_provider: BTreeMap<ObjRef, Vec<ObjRef>>,
    /// Elements made, for the report.
    pub made: u64,
}

fn things(vm: &Vm, provider: ObjRef) -> Vec<ObjRef> {
    vm.service::<ListThings>()
        .and_then(|s| s.try_borrow().ok().and_then(|s| s.by_provider.get(&provider).cloned()))
        .unwrap_or_default()
}

fn set_things(vm: &Vm, provider: ObjRef, list: Vec<ObjRef>) {
    if let Some(s) = vm.service::<ListThings>()
        && let Ok(mut s) = s.try_borrow_mut()
    {
        s.made += list.len() as u64;
        s.by_provider.insert(provider, list);
    }
}

fn int_arg(c: &NativeCall<'_>, i: usize) -> i32 {
    match c.arg(i) {
        Ok(Value::Int(n)) => *n,
        Ok(Value::Byte(b)) => i32::from(*b),
        _ => -1,
    }
}

/// Empties `provider`'s `CachedObjects` and the things kept for it.
fn empty(vm: &mut Vm, provider: ObjRef) {
    let _ = write(vm, provider, "CachedObjects", Value::Array(std::rc::Rc::new(Vec::new())));
    set_things(vm, provider, Vec::new());
}

/// A rarity colour (`Color` struct) as the movie's 0xRRGGBB number.
fn colour_number(vm: &Vm, v: &Value) -> f64 {
    use super::world_items::field;
    let b = |n: &str| match field(vm, v, n) {
        Some(Value::Byte(x)) => f64::from(x),
        _ => 0.0,
    };
    b("R") * 65536.0 + b("G") * 256.0 + b("B")
}

/// The item's rarity colour, through the globals definition's `GetRarityColorForLevel` (as `ItemCardGFxObject`'s
/// script does), 0xFFFFFF when it does not answer.
fn rarity_colour(vm: &mut Vm, thing: ObjRef) -> f64 {
    let level = match call_method(vm, thing, "GetRarityLevel", Vec::new()) {
        Some(Value::Int(n)) => n,
        _ => match read(vm, thing, "RarityLevel") {
            Some(Value::Int(n)) => n,
            _ => 0,
        },
    };
    let Ok(f) = vm.find_function("WillowGame.WillowGlobals.GetWillowGlobals") else { return 16_777_215.0 };
    let Ok(globals) = vm.call(f, None, Vec::new()).map(|r| r.ret) else { return 16_777_215.0 };
    let Value::Object(Some(globals)) = globals else { return 16_777_215.0 };
    let Some(Value::Object(Some(def))) = call_method(vm, globals, "GetGlobalsDefinition", Vec::new()) else { return 16_777_215.0 };
    match call_method(vm, def, "GetRarityColorForLevel", vec![Value::Int(level)]) {
        Some(c @ Value::Struct(_)) => colour_number(vm, &c),
        _ => 16_777_215.0,
    }
}

fn set_member(vm: &mut Vm, owner: ObjRef, path: &str, member: &str, v: Ext) {
    let _ = crate::world::movies::call_movie(vm, owner, vec![Ext::String(path.into()), Ext::String("set".into()), Ext::String(member.into()), v]);
}

/// `InventoryListPanelGFxObject.SetList(Things, Config, ...)` (module documentation).
fn set_list(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let Some(panel) = c.this else { return Ok(Value::None) };
    let Some(provider) = object(c.vm, panel, "DataProvider") else {
        note(c.vm, "InventoryListPanelGFxObject.SetList: the panel has no DataProvider (nothing listed)");
        return Ok(Value::None);
    };
    let list: Vec<ObjRef> = match c.arg(0)? {
        Value::Array(a) => a.iter().filter_map(|v| if let Value::Object(Some(o)) = v { Some(*o) } else { None }).collect(),
        _ => Vec::new(),
    };
    empty(c.vm, provider);
    let movie = object(c.vm, provider, "BaseOwningMovie").or_else(|| object(c.vm, panel, "OwningMovie"));
    let Some(movie) = movie else {
        note(c.vm, "InventoryListPanelGFxObject.SetList: no owning movie (nothing listed)");
        return Ok(Value::None);
    };
    let element_class = c.vm.find_class("WillowGame.InventoryDataProviderElement").ok();
    let main_type = crate::world::movies::call_movie(c.vm, movie, vec![Ext::String("_global.MultitypeListType".into()), Ext::String("get".into()), Ext::String("MAIN".into())])
        .ok()
        .flatten()
        .unwrap_or(Ext::Number(0.0));
    let create = c.vm.find_function("GFxUI.GFxMoviePlayer.CreateObject")?;
    let mut elements = Vec::new();
    let mut kept = Vec::new();
    for thing in list {
        let made = c.vm.call(create, Some(movie), vec![Value::string("Object"), Value::Class(element_class)])?.ret;
        let Value::Object(Some(element)) = made else { continue };
        let Some((owner, path)) = crate::world::movies::wrapper_target(c.vm, element) else { continue };
        let label = match call_method(c.vm, thing, "GetShortHumanReadableName", Vec::new()) {
            Some(Value::Str(s)) => s.to_string(),
            _ => String::new(),
        };
        let colour = rarity_colour(c.vm, thing);
        let mark = match call_method(c.vm, thing, "GetMark", Vec::new()) {
            Some(Value::Byte(b)) => f64::from(b),
            _ => 1.0,
        };
        set_member(c.vm, owner, &path, "label", Ext::String(label));
        set_member(c.vm, owner, &path, "color", Ext::Number(colour));
        set_member(c.vm, owner, &path, "mark", Ext::Number(mark));
        for flag in ["frozen", "bEquipped", "bSoldOut", "bUnloadable"] {
            set_member(c.vm, owner, &path, flag, Ext::Bool(false));
        }
        set_member(c.vm, owner, &path, "type", main_type.clone());
        let _ = write(c.vm, element, "Kind", Value::Byte(0));
        elements.push(Value::Object(Some(element)));
        kept.push(thing);
    }
    let n = kept.len();
    let _ = write(c.vm, provider, "CachedObjects", Value::Array(std::rc::Rc::new(elements)));
    set_things(c.vm, provider, kept);
    note(c.vm, &format!("InventoryListPanelGFxObject.SetList (stand-in) listed {n} thing(s)"));
    let _ = call_method(c.vm, provider, "Invalidate", Vec::new());
    Ok(Value::None)
}

/// Binds the list natives (module documentation).
pub fn register(vm: &mut Vm) -> Result<(), VmError> {
    if vm.service::<ListThings>().is_none() {
        vm.add_service(ListThings::default())?;
    }
    let bind = |vm: &mut Vm, path: &str, f: fn(&mut NativeCall<'_>) -> Result<Value, VmError>| -> Result<(), VmError> {
        if vm.find_function(path).is_err() {
            return Ok(());
        }
        ow_combat::hit::bind_fn(vm, path, f)
    };
    bind(vm, "WillowGame.InventoryListPanelGFxObject.SetList", set_list)?;
    // `EmptyData()`: the provider's cached objects emptied (by the name).
    for path in ["WillowGame.InventoryDataProviderGFxObject.EmptyData", "WillowGame.DeferredDataProviderGFxObject.EmptyData"] {
        bind(vm, path, |c| {
            if let Some(p) = c.this {
                empty(c.vm, p);
            }
            Ok(Value::None)
        })?;
    }
    // `GetInventoryAtIndex(Index)`: the thing listed at the index, None outside the list.
    bind(vm, "WillowGame.InventoryDataProviderGFxObject.GetInventoryAtIndex", |c| {
        let Some(p) = c.this else { return Ok(Value::Object(None)) };
        let i = int_arg(c, 0);
        Ok(Value::Object(usize::try_from(i).ok().and_then(|i| things(c.vm, p).get(i).copied())))
    })?;
    // `FindIndexOfThing(Thing)`: its index in the list, -1 when not listed.
    bind(vm, "WillowGame.InventoryDataProviderGFxObject.FindIndexOfThing", |c| {
        let Some(p) = c.this else { return Ok(Value::Int(-1)) };
        let thing = ow_combat::hit::arg_object(c, 0)?;
        let at = thing.and_then(|t| things(c.vm, p).iter().position(|x| *x == t));
        Ok(Value::Int(at.map_or(-1, |i| i32::try_from(i).unwrap_or(-1))))
    })?;
    // `GetEntryKindAtIndex(Index)`: 0 (an item cell) for a listed index; 3 outside (not selectable, by the script's
    // `Kind < 3` test). UNVERIFIED.
    bind(vm, "WillowGame.InventoryDataProviderGFxObject.GetEntryKindAtIndex", |c| {
        let Some(p) = c.this else { return Ok(Value::Byte(3)) };
        let i = int_arg(c, 0);
        let n = things(c.vm, p).len();
        Ok(Value::Byte(if usize::try_from(i).is_ok_and(|i| i < n) { 0 } else { 3 }))
    })?;
    // `FixupSelectedIndex()`: the panel's `CurrentSelectedIndex` kept inside the list (0 for an empty one).
    bind(vm, "WillowGame.InventoryListPanelGFxObject.FixupSelectedIndex", |c| {
        let Some(panel) = c.this else { return Ok(Value::None) };
        let n = object(c.vm, panel, "DataProvider").map_or(0, |p| things(c.vm, p).len());
        let cur = match read(c.vm, panel, "CurrentSelectedIndex") {
            Some(Value::Int(i)) => i,
            _ => 0,
        };
        let fixed = if n == 0 { 0 } else { cur.clamp(0, i32::try_from(n - 1).unwrap_or(0)) };
        let _ = write(c.vm, panel, "CurrentSelectedIndex", Value::Int(fixed));
        Ok(Value::None)
    })?;
    Ok(())
}

/// Counted no-ops of the list panel whose effects are the sort and the panel's labels (module documentation):
/// `ApplySortConfiguration`, `InitializePlayerClasses`, `extOnChangeSort`, `SetSortLabel` and the provider's
/// `OnTrashFavChanged`, each bound only when void.
pub const NOOPS: [&str; 5] = [
    "WillowGame.InventoryListPanelGFxObject.ApplySortConfiguration",
    "WillowGame.InventoryListPanelGFxObject.InitializePlayerClasses",
    "WillowGame.InventoryListPanelGFxObject.extOnChangeSort",
    "WillowGame.InventoryListPanelGFxObject.SetSortLabel",
    "WillowGame.InventoryDataProviderGFxObject.OnTrashFavChanged",
];
