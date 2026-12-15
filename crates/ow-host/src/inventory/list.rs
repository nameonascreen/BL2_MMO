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
//!   `frozen`, `bEquipped`, `bSoldOut` and `bUnloadable` (the last by being there at all), and the multitype list reads `type`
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
    /// Lane R11-INVENTORY: each list panel `SetList` filled, with its provider (the backpack cells' thumbnails).
    pub panels: Vec<(ObjRef, ObjRef)>,
}

/// Lane R11-INVENTORY: the list panels `SetList` filled and the things each lists, in order.
pub fn listed(vm: &Vm) -> Vec<(ObjRef, Vec<ObjRef>)> {
    let Some(s) = vm.service::<ListThings>() else { return Vec::new() };
    let Ok(s) = s.try_borrow() else { return Vec::new() };
    s.panels.iter().map(|(panel, provider)| (*panel, s.by_provider.get(provider).cloned().unwrap_or_default())).collect()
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
    // Lane R11-INVENTORY: the panel kept, for the backpack cells' thumbnails (crate::inventory::feed).
    if let Some(s) = c.vm.service::<ListThings>()
        && let Ok(mut s) = s.try_borrow_mut()
        && !s.panels.contains(&(panel, provider))
    {
        s.panels.push((panel, provider));
    }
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
        // BL2_MMO fork (decision 2026-12-12-02): the movie's cell takes 0 none, 1 trash, 2 favourite (the earlier
        // reading of its ActionScript, `SetTrashFavoriteMark`); `GetMark` answers `PlayerMark` (`PM_Trash` 0,
        // `PM_Standard` 1, `PM_Favorite` 2, the enum's names in Engine). Passed through unchanged, every standard item
        // drew the trash mark. The conversion is the host's (the game's native that fills the row is not read).
        let mark = match call_method(c.vm, thing, "GetMark", Vec::new()) {
            Some(Value::Byte(0)) => 1.0,
            Some(Value::Byte(2)) => 2.0,
            _ => 0.0,
        };
        set_member(c.vm, owner, &path, "label", Ext::String(label));
        set_member(c.vm, owner, &path, "color", Ext::Number(colour));
        set_member(c.vm, owner, &path, "mark", Ext::Number(mark));
        // BL2_MMO fork (decision 2026-12-15-01): `bUnloadable` is left unset. The renderer's `setData` treats the
        // field being there at all (any value, `false` included) as an unloadable item and shows the "(OFFLINE)"
        // label; with it absent the cell takes the empty-label rule (`SetEmptyCell(label == "")`).
        for flag in ["frozen", "bEquipped", "bSoldOut"] {
            set_member(c.vm, owner, &path, flag, Ext::Bool(false));
        }
        set_member(c.vm, owner, &path, "type", main_type.clone());
        let _ = write(c.vm, element, "Kind", Value::Byte(0));
        elements.push(Value::Object(Some(element)));
        kept.push(thing);
    }
    let n = kept.len();
    // Lane R10-INVENTORY: the movie's list asks its provider for each row synchronously
    // (`_dataProvider.requestItemAt(i, this)`, the multitype list's ActionScript, read under ignored
    // local/analysis/r10-inventory/) and reads the returned object at once. The script's `RequestItemAt` reaches the movie
    // through a relay that runs after the ActionScript returns (crate::world::movies, `SetFunction`), so its answer never
    // arrived and no row drew. So the elements are also put on the movie's provider object by index, and its
    // `requestItemAt` becomes the movie's own `gfx.data.DataProvider.prototype.requestItemAt` (`this[index]`, then the
    // optional callback): the same objects, answered in the movie. UNVERIFIED stand-in for Scaleform's synchronous
    // `SetFunction` call.
    let element_paths: Vec<String> =
        elements.iter().filter_map(|e| if let Value::Object(Some(o)) = e { crate::world::movies::wrapper_target(c.vm, *o).map(|(_, p)| p) } else { None }).collect();
    let provider_target = crate::world::movies::wrapper_target(c.vm, provider);
    let _ = write(c.vm, provider, "CachedObjects", Value::Array(std::rc::Rc::new(elements)));
    set_things(c.vm, provider, kept);
    note(c.vm, &format!("InventoryListPanelGFxObject.SetList (stand-in) listed {n} thing(s)"));
    if let Some((owner, ppath)) = provider_target {
        let set = |vm: &mut Vm, member: String, v: Ext| {
            let _ = crate::world::movies::call_movie(vm, owner, vec![Ext::String(ppath.clone()), Ext::String("set".into()), Ext::String(member), v]);
        };
        for (i, path) in element_paths.iter().enumerate() {
            set(c.vm, i.to_string(), Ext::String(format!("\u{1}{path}")));
        }
        set(c.vm, "requestItemAt".into(), Ext::String("\u{1}_global.gfx.data.DataProvider.prototype.requestItemAt".into()));
    }
    // `Invalidate` is the script's `ActionScriptVoid('invalidate')`, which passes its own parameters; the movie's
    // `invalidate(length)` takes the list's length. Passed when the declaration has the parameter; otherwise the movie's
    // `invalidate` is called with the length after it (R9 called it with none, leaving the length undefined).
    let takes_length = c.vm.find_function("WillowGame.DeferredDataProviderGFxObject.Invalidate").ok().and_then(|f| c.vm.function(f)).is_some_and(|d| !d.params.is_empty());
    let len = i32::try_from(n).unwrap_or(0);
    let _ = call_method(c.vm, provider, "Invalidate", if takes_length { vec![Value::Int(len)] } else { Vec::new() });
    if !takes_length && let Some((owner, ppath)) = crate::world::movies::wrapper_target(c.vm, provider) {
        let _ = crate::world::movies::call_movie(c.vm, owner, vec![Ext::String(ppath), Ext::String("apply".into()), Ext::String("invalidate".into()), Ext::List(vec![Ext::Number(f64::from(len))])]);
    }
    if let Some(list) = object(c.vm, panel, "InventoryList") {
        finish_initial_init(c.vm, list, n);
    }
    Ok(Value::None)
}

/// Lane R10-INVENTORY: the multitype list's initial set-up. The movie's list (`MultitypeScrollingList`, ActionScript)
/// draws nothing until its `bInitialInitComplete`: `invalidateData` returns at once before it, and only its
/// `ContinueInitialInit` (one more row made per call, true once every row is made) sets it. The script calls that
/// through the native `MultitypeScrollingListGFxObject.ContinueInitialInit` (no script caller: the engine runs it,
/// by its name a step at a time; not read) and reads the script-side `bInitialInitComplete` back
/// (`InventoryListPanelGFxObject.extOnSetActive`). Stand-in: right after `SetList`, the movie's `ContinueInitialInit`
/// is run until it answers true (at most one call per row and one more), the script's flag set from its answer, and
/// the list's `invalidateData` run so it draws the rows. UNVERIFIED: when and how often the engine steps it.
fn finish_initial_init(vm: &mut Vm, list: ObjRef, rows: usize) {
    let Some((owner, path)) = crate::world::movies::wrapper_target(vm, list) else { return };
    let mut done = false;
    for _ in 0..=rows + 1 {
        let r = crate::world::movies::call_movie(vm, owner, vec![Ext::String(path.clone()), Ext::String("apply".into()), Ext::String("ContinueInitialInit".into()), Ext::List(Vec::new())]);
        if matches!(r, Ok(Some(Ext::Bool(true)))) {
            done = true;
            break;
        }
    }
    let _ = write(vm, list, "bInitialInitComplete", Value::Bool(done));
    if done {
        let _ = crate::world::movies::call_movie(vm, owner, vec![Ext::String(path), Ext::String("apply".into()), Ext::String("invalidateData".into()), Ext::List(Vec::new())]);
    }
    note(vm, &format!("MultitypeScrollingList initial init (stand-in) complete {done} for {rows} row(s)"));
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
    // Lane R10-INVENTORY: `ContinueInitialInit()` itself, should the script call it: one step of the movie's own.
    bind(vm, "WillowGame.MultitypeScrollingListGFxObject.ContinueInitialInit", |c| {
        let returns = c.vm.function(c.function).is_some_and(|d| d.result.is_some());
        let Some(me) = c.this else { return Ok(if returns { Value::Bool(false) } else { Value::None }) };
        let mut done = false;
        if let Some((owner, path)) = crate::world::movies::wrapper_target(c.vm, me) {
            let r = crate::world::movies::call_movie(c.vm, owner, vec![Ext::String(path), Ext::String("apply".into()), Ext::String("ContinueInitialInit".into()), Ext::List(Vec::new())]);
            done = matches!(r, Ok(Some(Ext::Bool(true))));
            if done {
                let _ = write(c.vm, me, "bInitialInitComplete", Value::Bool(true));
            }
        }
        note(c.vm, "MultitypeScrollingListGFxObject.ContinueInitialInit (stand-in: one step of the movie's own)");
        Ok(if returns { Value::Bool(done) } else { Value::None })
    })?;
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
