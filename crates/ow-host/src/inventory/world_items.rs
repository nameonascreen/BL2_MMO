//! Lane R9-INVENTORY (BL2_MMO fork, AI-assisted, Claude Code). The world's inventory manager holds the loadout's
//! weapons as real `WillowWeapon` objects, made by the game's own script from each weapon's definition data.
//! Decision: [`crate::inventory::RECORD_R9`].
//!
//! **Tools.** bl-sdk live reads and REA are not installed on this machine and there is no Ghidra here: nothing was
//! read from the running game or from native code. The script was read with `research/script_disasm.py` (listings
//! under ignored `local/analysis/r9-inventory/`, none reproduced). **Every rule here is UNVERIFIED in the running
//! game.**
//!
//! **The construction path** (the installed script, `WillowInventoryManager`):
//! - a weapon for a quick slot: `ServerReadyWeaponFromBackpack(DefinitionData, WeaponSlot, Mark)`, the function the
//!   game runs when a backpack weapon is readied: it spawns a `WillowWeapon`, runs its
//!   `InitializeFromDefinitionData(DefinitionData, Instigator)` (balance, parts, attribute bases, the card), sets
//!   the manager's `PendingQuickSlot` to the slot and gives the weapon with `AddInventory(Weapon, true, true)`;
//! - a weapon for the backpack: `AddBackpackWeaponFromDefinitionData(DefinitionData)`, which builds it the same way
//!   and moves it to the backpack (`ClientAddWeaponToBackpack`: spawn, `InitializeFromDefinitionData`,
//!   `AdjustWeaponForBeingInBackpack`, `AddInventoryToBackpack`).
//!
//! **The definition data** is the loadout file's (`crate::loadout`, the save's serials are not decoded): the weapon
//! type, balance, manufacturer and parts by object path, `GameStage` and `ManufacturerGradeIndex` at the weapon's
//! level (the harness inputs `ow-package --equip-run` uses for the same fields; UNVERIFIED that the game sets the
//! grade index to the level), `UniqueId` left at the class default.
//!
//! **When.** Once, on the first world tick where the local player's pawn holds a `WillowInventoryManager` in
//! `InvManager` and the loadout is published (`crate::inventory::model`). Each call's outcome (ran, or the text where
//! the script stopped) is counted in the run's report, and the manager is read back after
//! ([`manager_lines`]): its weapon chain and backpack, each weapon's slot, readied flag and balance.

use std::sync::Mutex;

use ow_core::DetMap;
use ow_object::ids::{ObjRef, PropAddr};
use ow_object::layout::PropKind;
use ow_object::value::Value;
use ow_vm::api::Vm;

use super::model::{Inventory, Item};

/// The manager's function that readies a weapon from its definition data into a quick slot.
/// BL2_MMO fork (decision 2026-12-12-02): `PlayerMark.PM_Standard`, the mark of an item no one marked (the mark the
/// script's own `AddBackpackWeaponFromDefinitionData` gives); the host passed 0, `PM_Trash`.
pub const PM_STANDARD: i32 = 1;

pub const READY_FUNCTION: &str = "WillowGame.WillowInventoryManager.ServerReadyWeaponFromBackpack";
/// The manager's function that builds a backpack weapon from its definition data.
pub const BACKPACK_FUNCTION: &str = "WillowGame.WillowInventoryManager.AddBackpackWeaponFromDefinitionData";
/// The weapon class whose default `DefinitionData` is the struct the definitions are written into.
pub const WEAPON_CLASS: &str = "WillowGame.WillowWeapon";

/// What the world items did (a VM service), for the run's report.
#[derive(Debug, Default)]
pub struct WorldItems {
    pub counts: DetMap<String, u64>,
    /// Whether the loadout was given (once).
    pub given: bool,
    /// The manager's backpack length, stored backpack count and buy-back length last seen (for the change report).
    pub sizes: Option<(usize, i32, usize)>,
}

impl WorldItems {
    pub fn count(&mut self, key: impl Into<String>) {
        *self.counts.entry(key.into()).or_default() += 1;
    }

    pub fn lines(&self) -> Vec<String> {
        self.counts.iter().map(|(k, n)| format!("inventory (R9-INVENTORY) {k} x{n}")).collect()
    }
}

// ------------------------------------------------------------------------------------------------- reads

pub(crate) fn read(vm: &Vm, o: ObjRef, name: &str) -> Option<Value> {
    let class = vm.space.heap.get(o).ok()?.class;
    let p = vm.space.prop(class, name)?;
    vm.space.read(o, PropAddr::scalar(p)).ok().cloned()
}

pub(crate) fn object(vm: &Vm, o: ObjRef, name: &str) -> Option<ObjRef> {
    match read(vm, o, name)? {
        Value::Object(Some(x)) => Some(x),
        _ => None,
    }
}

pub(crate) fn write(vm: &mut Vm, o: ObjRef, name: &str, v: Value) -> Result<(), String> {
    let class = vm.space.heap.get(o).map_err(|e| e.to_string())?.class;
    let p = vm.space.prop(class, name).ok_or_else(|| format!("no {name}"))?;
    vm.space.write(o, PropAddr::scalar(p), v).map(|_| ()).map_err(|e| e.to_string())
}

/// A struct value's field by name.
pub(crate) fn field(vm: &Vm, v: &Value, name: &str) -> Option<Value> {
    let Value::Struct(s) = v else { return None };
    let layout = vm.space.classes.struct_layout(s.ty)?;
    let (i, _) = layout.fields().find(|(_, d)| vm.space.names.text(d.name).eq_ignore_ascii_case(name))?;
    s.fields.get(i as usize).cloned()
}

/// Writes field `name` of the struct value `data`.
pub(crate) fn set_field(vm: &Vm, data: &mut Value, name: &str, v: Value) -> Result<(), String> {
    let Value::Struct(s) = data else { return Err("DefinitionData is not a struct".into()) };
    let layout = vm.space.classes.struct_layout(s.ty).ok_or("the definition data struct has no layout")?;
    let (at, _) = layout
        .fields()
        .find(|(_, d)| vm.space.names.text(d.name).eq_ignore_ascii_case(name))
        .ok_or_else(|| format!("the definition data has no field {name}"))?;
    let fields = &mut std::rc::Rc::make_mut(s).fields;
    *fields.get_mut(at as usize).ok_or("a field past the struct")? = v;
    Ok(())
}

pub(crate) fn path_of(vm: &Vm, o: Option<ObjRef>) -> String {
    o.and_then(|o| ow_vm::path_name::path_name(vm, o).ok()).unwrap_or_else(|| "None".into())
}

pub(crate) fn find(vm: &mut Vm, path: &str) -> Result<ObjRef, String> {
    let p = ow_core::ObjectPath::parse(path).map_err(|e| format!("{path}: {e}"))?;
    let found = vm.defs.find(&mut vm.space, &p);
    vm.log.extend(vm.defs.take_log());
    found.map_err(|e| format!("{path}: {e}"))?.ok_or_else(|| format!("{path}: no package holds it"))
}

/// The weapon file's part slot name (`Body`, `Prefix`, ...) as its `WeaponDefinitionData` field.
pub fn part_field(slot: &str) -> String {
    format!("{slot}PartDefinition")
}

/// `item`'s `WeaponDefinitionData` (module documentation), from `WillowWeapon`'s class default struct.
pub fn definition_data(vm: &mut Vm, item: &Item) -> Result<Value, String> {
    let defaults = vm.defs.class_default(&mut vm.space, WEAPON_CLASS);
    vm.log.extend(vm.defs.take_log());
    let defaults = defaults.map_err(|e| e.to_string())?;
    let mut data = read(vm, defaults, "DefinitionData").ok_or("WillowWeapon has no DefinitionData")?;
    let weapon_type = find(vm, &item.definition)?;
    set_field(vm, &mut data, "WeaponTypeDefinition", Value::Object(Some(weapon_type)))?;
    if let Some(b) = &item.balance {
        let o = find(vm, b)?;
        set_field(vm, &mut data, "BalanceDefinition", Value::Object(Some(o)))?;
    }
    if let Some(m) = &item.manufacturer {
        let o = find(vm, m)?;
        set_field(vm, &mut data, "ManufacturerDefinition", Value::Object(Some(o)))?;
        set_field(vm, &mut data, "ManufacturerGradeIndex", Value::Int(item.level))?;
    }
    set_field(vm, &mut data, "GameStage", Value::Int(item.level))?;
    for (slot, part) in &item.parts {
        let o = find(vm, part)?;
        set_field(vm, &mut data, &part_field(slot), Value::Object(Some(o)))?;
    }
    Ok(data)
}

/// An integer argument shaped for the declared parameter (a byte or an int).
fn int_arg(kind: Option<&PropKind>, n: i32) -> Value {
    match kind {
        Some(PropKind::Byte { .. }) => Value::Byte(u8::try_from(n).unwrap_or(0)),
        _ => Value::Int(n),
    }
}

/// Calls `function` on `on` with `args`, the integers among them shaped by the declaration; the first error line.
pub(crate) fn call(vm: &mut Vm, function: &str, on: ObjRef, args: Vec<Arg>) -> Result<Value, String> {
    let f = vm.find_function(function).map_err(|e| e.to_string())?;
    let params: Vec<Option<PropKind>> = vm.function(f).map(|d| d.params.iter().map(|p| Some(p.kind.clone())).collect()).unwrap_or_default();
    let values = args
        .into_iter()
        .enumerate()
        .map(|(i, a)| match a {
            Arg::V(v) => v,
            Arg::I(n) => int_arg(params.get(i).and_then(Option::as_ref), n),
        })
        .collect();
    // `OW_INVENTORY_TRACE=1`: a stopped call prints the last script calls before the stop on stderr (a debugging aid).
    let tracing = std::env::var_os("OW_INVENTORY_TRACE").is_some();
    let kept = if tracing { vm.trace.replace(Vec::new()) } else { None };
    let r = vm.call(f, Some(on), values);
    let trace = if tracing { std::mem::replace(&mut vm.trace, kept) } else { None };
    match r {
        Ok(r) => Ok(r.ret),
        Err(e) => {
            if let Some(t) = trace {
                let t: Vec<&String> = t.iter().filter(|x| !x.starts_with("Core.Object.")).collect();
                let from = t.len().saturating_sub(60);
                let t: Vec<&str> = t[from..].iter().map(|x| x.as_str()).collect();
                eprintln!("inventory (R9-INVENTORY) {function} stopped: {e}\n  last calls: {}", t.join(" > "));
            }
            Err(e.to_string().lines().next().unwrap_or_default().chars().take(220).collect())
        }
    }
}

/// One argument of [`call`].
pub(crate) enum Arg {
    V(Value),
    /// An integer, a byte when the parameter is one.
    I(i32),
}

/// The local player's pawn and its `WillowInventoryManager`.
pub fn pawn_and_manager(vm: &mut Vm, pc: ObjRef) -> Option<(ObjRef, ObjRef)> {
    let pawn = object(vm, pc, "Pawn")?;
    let manager = object(vm, pawn, "InvManager")?;
    let wanted = vm.find_class("WillowGame.WillowInventoryManager").ok()?;
    let class = vm.space.heap.get(manager).ok()?.class;
    vm.space.classes.is_child_of(class, wanted).then_some((pawn, manager))
}

/// Gives `inv`'s weapons to `manager` through the game's script (module documentation): the slotted ones in slot
/// order, then the backpack's.
pub fn give(vm: &mut Vm, manager: ObjRef, inv: &Inventory, count: &mut dyn FnMut(String)) {
    let mut slotted: Vec<&Item> = inv.items.iter().filter(|i| i.slot.is_some()).collect();
    slotted.sort_by_key(|i| i.slot);
    for item in slotted {
        let slot = item.slot.unwrap_or(0);
        let label = super::model::card(item).title;
        match definition_data(vm, item) {
            Ok(data) => match call(vm, READY_FUNCTION, manager, vec![Arg::V(data), Arg::I(i32::from(slot)), Arg::I(PM_STANDARD)]) {
                Ok(_) => count(format!("ServerReadyWeaponFromBackpack ran (slot {slot}, {label})")),
                Err(e) => count(format!("ServerReadyWeaponFromBackpack stopped (slot {slot}, {label}): {e}")),
            },
            Err(e) => count(format!("definition data of slot {slot} ({label}) not made: {e}")),
        }
    }
    for item in inv.backpack() {
        let label = super::model::card(item).title;
        match definition_data(vm, item) {
            Ok(data) => match call(vm, BACKPACK_FUNCTION, manager, vec![Arg::V(data)]) {
                Ok(_) => count(format!("AddBackpackWeaponFromDefinitionData ran ({label})")),
                Err(e) => count(format!("AddBackpackWeaponFromDefinitionData stopped ({label}): {e}")),
            },
            Err(e) => count(format!("definition data of a backpack weapon ({label}) not made: {e}")),
        }
    }
}

/// Lane R10-INVENTORY: the native that picks a weapon's prefix and title (NATIVE_CACHE_WEAPON_CARD.md section 2,
/// bound in Off by `ow_inventory::equip::name_parts`).
pub const CHOOSE_NAME_PARTS: &str = "WillowGame.WillowWeapon.ChooseRandomNameParts";

/// Lane R10-INVENTORY: names the manager's weapons whose definition data holds no name parts.
///
/// A save's weapon carries its prefix and title in its definition data, and `InitializeFromDefinitionData` keeps them
/// (`bForceSelectNameParts` false, as the manager's ready and backpack paths pass it). The loadout file's weapons are
/// definitions with no name parts unless the file names `part Prefix` / `part Title`, so the script's name
/// (`GenerateHumanReadableNameFromDefinitionParts`: manufacturer, prefix, title, else the type's `Typename`) came out
/// blank. Such a weapon is named the way the game names a weapon whose name parts are chosen at initialisation (the
/// `InitializeInternal` name-part branch): `ChooseRandomNameParts` on the weapon (the type's and parts' `PrefixList` /
/// `TitleList` by level, priority and expressions; no random draw), then its cached name is dropped
/// (`bItemNameGenerated` false) so the script builds it again. The branch's other steps (the name parts' attribute
/// slots and effects, `InitializeAttributeSlotsForNameParts`, `ApplyNamePartWeaponAttributeEffects`) are not run here:
/// the name parts' stat effects are not applied (UNVERIFIED whether a loadout weapon should carry them).
pub fn name_unnamed_weapons(vm: &mut Vm, manager: ObjRef, count: &mut dyn FnMut(String)) {
    if vm.find_function(CHOOSE_NAME_PARTS).is_err() {
        return;
    }
    let Ok(weapon_class) = vm.find_class(WEAPON_CLASS) else { return };
    for (o, _) in manager_weapons(vm, manager) {
        let Ok(class) = vm.space.heap.get(o).map(|x| x.class) else { continue };
        if !vm.space.classes.is_child_of(class, weapon_class) {
            continue;
        }
        let Some(data) = read(vm, o, "DefinitionData") else { continue };
        let named = ["PrefixPartDefinition", "TitlePartDefinition"]
            .iter()
            .any(|f| matches!(field(vm, &data, f), Some(Value::Object(Some(_)))));
        if named {
            continue;
        }
        match call(vm, CHOOSE_NAME_PARTS, o, Vec::new()) {
            Ok(_) => {
                let _ = write(vm, o, "bItemNameGenerated", Value::Bool(false));
                let name = match super::natives::call_method(vm, o, "GetShortHumanReadableName", Vec::new()) {
                    Some(Value::Str(s)) => s.to_string(),
                    _ => String::new(),
                };
                let data = read(vm, o, "DefinitionData");
                let part = |f: &str| match data.as_ref().and_then(|d| field(vm, d, f)) {
                    Some(Value::Object(p)) => path_of(vm, p),
                    _ => "None".into(),
                };
                count(format!("ChooseRandomNameParts ran: prefix {}, title {}, short name {name:?}", part("PrefixPartDefinition"), part("TitlePartDefinition")));
            }
            Err(e) => count(format!("ChooseRandomNameParts stopped: {e}")),
        }
    }
}

/// BL2_MMO fork (decision 2026-12-12-12): [`name_unnamed_weapons`] for items. The loadout's gear files name no
/// `Prefix` / `Title` either, so a shield's or grenade mod's card title came out blank. Each item the manager holds
/// (`ItemChain`, then the backpack's) with neither `PrefixItemNamePartDefinition` nor `TitleItemNamePartDefinition`
/// gets `WillowItem.ChooseRandomNameParts` (the bound item form of the native, UNVERIFIED as the weapons' is) and its
/// cached name dropped. The name parts' attribute effects are not applied, as for the weapons.
pub fn name_unnamed_items(vm: &mut Vm, manager: ObjRef, count: &mut dyn FnMut(String)) {
    const CHOOSE: &str = "WillowGame.WillowItem.ChooseRandomNameParts";
    if vm.find_function(CHOOSE).is_err() {
        return;
    }
    let Ok(item_class) = vm.find_class("WillowGame.WillowItem") else { return };
    let mut things = Vec::new();
    let mut cursor = object(vm, manager, "ItemChain");
    while let Some(o) = cursor {
        if things.contains(&o) || things.len() > 256 {
            break;
        }
        things.push(o);
        cursor = object(vm, o, "Inventory");
    }
    things.extend(manager_weapons(vm, manager).into_iter().map(|(o, _)| o).filter(|o| !things.contains(o)).collect::<Vec<_>>());
    for o in things {
        let Ok(class) = vm.space.heap.get(o).map(|x| x.class) else { continue };
        if !vm.space.classes.is_child_of(class, item_class) {
            continue;
        }
        let Some(data) = read(vm, o, "DefinitionData") else { continue };
        let named = ["PrefixItemNamePartDefinition", "TitleItemNamePartDefinition"]
            .iter()
            .any(|f| matches!(field(vm, &data, f), Some(Value::Object(Some(_)))));
        if named {
            continue;
        }
        match call(vm, CHOOSE, o, Vec::new()) {
            Ok(_) => {
                let _ = write(vm, o, "bItemNameGenerated", Value::Bool(false));
                let name = match super::natives::call_method(vm, o, "GetShortHumanReadableName", Vec::new()) {
                    Some(Value::Str(s)) => s.to_string(),
                    _ => String::new(),
                };
                count(format!("item ChooseRandomNameParts ran: short name {name:?}"));
            }
            Err(e) => count(format!("item ChooseRandomNameParts stopped: {e}")),
        }
    }
}

// ------------------------------------------------------------------------------------------------- read back

/// One weapon the world's manager holds, as plain data (it crosses to the play thread).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeldItem {
    /// The weapon's identity for matching with the loadout ([`key_of_item`]).
    pub key: String,
    /// `QuickSelectSlot` (0 in the backpack).
    pub slot: u8,
    pub readied: bool,
    /// `WillowInventory.GetMark` as stored (`Mark`): `PlayerMark`, 0 `PM_Trash`, 1 `PM_Standard`, 2 `PM_Favorite` (the
    /// enum's names in Engine; BL2_MMO fork, decision 2026-12-12-02).
    pub mark: u8,
    pub in_backpack: bool,
}

/// The world's inventory as the play thread mirrors it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WorldInventory {
    pub items: Vec<HeldItem>,
    /// The key of the pawn's `Weapon` (the held one), when it is one of them.
    pub held: Option<String>,
    /// A counter that grows with every change seen.
    pub generation: u64,
}

static WORLD_INVENTORY: Mutex<Option<WorldInventory>> = Mutex::new(None);

/// The last world inventory read back (`None` before the loadout was given).
pub fn world_inventory() -> Option<WorldInventory> {
    WORLD_INVENTORY.lock().ok().and_then(|g| g.clone())
}

fn publish(mut w: WorldInventory) {
    if let Ok(mut g) = WORLD_INVENTORY.lock() {
        let changed = g.as_ref().is_none_or(|old| old.items != w.items || old.held != w.held);
        let generation = g.as_ref().map_or(0, |o| o.generation);
        w.generation = if changed { generation + 1 } else { generation };
        *g = Some(w);
    }
}

/// The identity of a loadout item: its type, balance and parts by object path, lower case (two weapons of the same
/// definition data are the same weapon to the inventory).
pub fn key_of_item(item: &Item) -> String {
    // Lane R10-INVENTORY: the name parts are not part of the identity (the world may choose them, name_unnamed_weapons).
    let mut parts: Vec<String> = item
        .parts
        .iter()
        .filter(|(s, _)| !s.eq_ignore_ascii_case("Prefix") && !s.eq_ignore_ascii_case("Title"))
        .map(|(s, p)| format!("{}={}", part_field(s), p))
        .collect();
    parts.sort();
    format!("{}|{}|{}", item.definition, item.balance.as_deref().unwrap_or("None"), parts.join("|")).to_ascii_lowercase()
}

/// The same identity read from a world weapon's `DefinitionData`.
pub fn key_of_weapon(vm: &Vm, weapon: ObjRef) -> Option<String> {
    let data = read(vm, weapon, "DefinitionData")?;
    let obj = |n: &str| match field(vm, &data, n) {
        Some(Value::Object(o)) => o,
        _ => None,
    };
    let mut parts: Vec<String> = ow_inventory::equip::WEAPON_PART_FIELDS
        .iter()
        .filter_map(|f| obj(f).map(|o| format!("{f}={}", path_of(vm, Some(o)))))
        .collect();
    parts.sort();
    Some(format!("{}|{}|{}", path_of(vm, obj("WeaponTypeDefinition")), path_of(vm, obj("BalanceDefinition")), parts.join("|")).to_ascii_lowercase())
}

/// BL2_MMO fork: what a gun-only thumbnail is drawn from (`crate::inventory::layer`), in the paths' own case.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct GunSpec {
    pub weapon_type: String,
    pub balance: Option<String>,
    pub manufacturer: Option<String>,
    /// (slot as a weapon file names it, part path).
    pub parts: Vec<(String, String)>,
}

/// [`GunSpec`] read from a world weapon's `DefinitionData` (the same fields as [`key_of_weapon`]).
pub fn spec_of_weapon(vm: &Vm, weapon: ObjRef) -> Option<GunSpec> {
    let data = read(vm, weapon, "DefinitionData")?;
    let obj = |n: &str| match field(vm, &data, n) {
        Some(Value::Object(o)) => o,
        _ => None,
    };
    let weapon_type = path_of(vm, Some(obj("WeaponTypeDefinition")?));
    let parts = ow_inventory::equip::WEAPON_PART_FIELDS
        .iter()
        .filter_map(|f| obj(f).map(|o| (f.trim_end_matches("PartDefinition").to_string(), path_of(vm, Some(o)))))
        .collect();
    Some(GunSpec {
        weapon_type,
        balance: obj("BalanceDefinition").map(|o| path_of(vm, Some(o))),
        manufacturer: obj("ManufacturerDefinition").map(|o| path_of(vm, Some(o))),
        parts,
    })
}

/// BL2_MMO fork (decision 2026-12-12-09): a composite item's description in [`GunSpec`]'s shape, for a thumbnail drawn
/// as a gun's is: the item's `ItemDefinition` stands in the weapon type's place (it names the `GestaltMesh` as a
/// weapon type does), and the parts are the item's part slots. `None` for an item whose definition does not composite
/// its mesh (`bUseMeshCompositing` false) or names no gestalt mesh.
pub fn spec_of_item(vm: &Vm, item: ObjRef) -> Option<GunSpec> {
    let data = read(vm, item, "DefinitionData")?;
    let obj = |n: &str| match field(vm, &data, n) {
        Some(Value::Object(o)) => o,
        _ => None,
    };
    let def = obj("ItemDefinition")?;
    // A composite (`bUseMeshCompositing` with a `GestaltMesh`), or one whole skeletal mesh (`NonCompositeSkeletalMesh`,
    // a class mod; decision 2026-12-12-10).
    let composite = matches!(read(vm, def, "bUseMeshCompositing"), Some(Value::Bool(true)))
        && matches!(read(vm, def, "GestaltMesh"), Some(Value::Object(Some(_))));
    let whole = matches!(read(vm, def, "NonCompositeSkeletalMesh"), Some(Value::Object(Some(_))));
    if !composite && !whole {
        return None;
    }
    let parts = ow_inventory::equip::ITEM_PART_FIELDS
        .iter()
        .filter_map(|f| obj(f).map(|o| (f.trim_end_matches("ItemPartDefinition").to_string(), path_of(vm, Some(o)))))
        .collect();
    Some(GunSpec {
        weapon_type: path_of(vm, Some(def)),
        balance: obj("BalanceDefinition").map(|o| path_of(vm, Some(o))),
        manufacturer: obj("ManufacturerDefinition").map(|o| path_of(vm, Some(o))),
        parts,
    })
}

fn byte(v: Option<Value>) -> u8 {
    match v {
        Some(Value::Byte(b)) => b,
        Some(Value::Int(i)) => u8::try_from(i).unwrap_or(0),
        _ => 0,
    }
}

/// The weapons of `manager`: its `InventoryChain` (each entry's `Inventory` link) then its `Backpack`.
pub fn manager_weapons(vm: &Vm, manager: ObjRef) -> Vec<(ObjRef, bool)> {
    let mut out = Vec::new();
    let mut cursor = object(vm, manager, "InventoryChain");
    while let Some(o) = cursor {
        if out.iter().any(|(x, _)| *x == o) || out.len() > 256 {
            break;
        }
        out.push((o, false));
        cursor = object(vm, o, "Inventory");
    }
    if let Some(Value::Array(a)) = read(vm, manager, "Backpack") {
        for v in a.iter() {
            if let Value::Object(Some(o)) = v {
                out.push((*o, true));
            }
        }
    }
    out
}

/// Reads `manager` back and publishes it for the play thread.
pub fn read_back(vm: &mut Vm, pawn: ObjRef, manager: ObjRef) -> WorldInventory {
    let weapon_class = vm.find_class(WEAPON_CLASS).ok();
    let vm: &Vm = vm;
    let mut items = Vec::new();
    for (o, in_backpack) in manager_weapons(vm, manager) {
        let Ok(class) = vm.space.heap.get(o).map(|x| x.class) else { continue };
        if weapon_class.is_none_or(|w| !vm.space.classes.is_child_of(class, w)) {
            continue;
        }
        if ow_world::actors::is_destroyed(&vm.space, o).unwrap_or(false) {
            continue;
        }
        let Some(key) = key_of_weapon(vm, o) else { continue };
        items.push(HeldItem {
            key,
            slot: byte(read(vm, o, "QuickSelectSlot")),
            readied: matches!(read(vm, o, "bReadied"), Some(Value::Bool(true))),
            mark: byte(read(vm, o, "Mark")),
            in_backpack,
        });
    }
    let held = object(vm, pawn, "Weapon").and_then(|w| key_of_weapon(vm, w));
    let w = WorldInventory { items, held, generation: 0 };
    publish(w.clone());
    w
}

/// The manager's contents as report lines.
pub fn manager_lines(vm: &Vm, manager: ObjRef) -> Vec<String> {
    let mut out = Vec::new();
    for (o, in_backpack) in manager_weapons(vm, manager) {
        let data = read(vm, o, "DefinitionData");
        let balance = match data.as_ref().and_then(|d| field(vm, d, "BalanceDefinition")) {
            Some(Value::Object(b)) => path_of(vm, b),
            _ => "no definition data".into(),
        };
        out.push(format!(
            "manager {}: {} slot {} readied {} mark {} balance {}",
            if in_backpack { "backpack" } else { "chain" },
            ow_attr::eval::class_path(&vm.space, o),
            byte(read(vm, o, "QuickSelectSlot")),
            matches!(read(vm, o, "bReadied"), Some(Value::Bool(true))),
            byte(read(vm, o, "Mark")),
            balance
        ));
    }
    out
}

/// One world tick: gives the loadout once the pawn's manager exists, then reads the manager back.
/// The manager's `Backpack` length, `BackpackInventoryCount` and `BuybackInventory` length.
fn manager_sizes(vm: &Vm, manager: ObjRef) -> (usize, i32, usize) {
    let len = |name: &str| match read(vm, manager, name) {
        Some(Value::Array(a)) => a.len(),
        _ => 0,
    };
    let count = match read(vm, manager, "BackpackInventoryCount") {
        Some(Value::Int(n)) => n,
        _ => -1,
    };
    (len("Backpack"), count, len("BuybackInventory"))
}

pub fn tick(vm: &mut Vm, pc: Option<ObjRef>) {
    if vm.service::<WorldItems>().is_none() && vm.add_service(WorldItems::default()).is_err() {
        return;
    }
    let Some(svc) = vm.service::<WorldItems>() else { return };
    let Some(pc) = pc else { return };
    let Some((pawn, manager)) = pawn_and_manager(vm, pc) else { return };
    if !svc.borrow().given {
        let Some(inv) = super::model::published() else { return };
        svc.borrow_mut().given = true;
        if let Err(e) = super::natives::register(vm) {
            svc.borrow_mut().count(format!("stand-in natives not bound: {e}"));
        }
        let mut notes = Vec::new();
        let level = super::natives::call_method(vm, pawn, "GetExpLevel", Vec::new());
        notes.push(format!("the pawn's GetExpLevel before the loadout: {level:?} (a weapon above it is not readied: CanBeUsedBy)"));
        // Lane R10-INVENTORY: the natives the R10 paths stop at, bound before the weapons are given.
        if let Err(e) = super::natives_r10::register(vm) {
            notes.push(format!("R10 natives not bound: {e}"));
        }
        // Lane R11-INVENTORY: the gear, drop and pick-up natives.
        if let Err(e) = super::natives_r11::register(vm) {
            notes.push(format!("R11 natives not bound: {e}"));
        }
        notes.extend(super::natives_r11::pickup_world_setup(vm)); // Lane R11-INVENTORY: the drop's pickup
        // BL2_MMO fork (decision 2026-12-15-08): with the loadout built from the save, the game's own save load
        // (`ApplyWeaponSaveGameData`) has given the manager the save's weapons by now; giving the loadout's copies
        // too doubled every weapon. The host gives them only when the manager holds no weapon.
        let weapon_class = vm.find_class(WEAPON_CLASS).ok();
        let held = manager_weapons(vm, manager)
            .iter()
            .filter(|(o, _)| {
                let class = vm.space.heap.get(*o).map(|x| x.class).ok();
                matches!((class, weapon_class), (Some(c), Some(w)) if vm.space.classes.is_child_of(c, w))
            })
            .count();
        if crate::loadout::built_from().is_some() && held > 0 {
            notes.push(format!("the save load gave the manager {held} weapon(s); the loadout's copies are not given"));
        } else {
            give(vm, manager, &inv, &mut |n| notes.push(n));
        }
        name_unnamed_weapons(vm, manager, &mut |n| notes.push(n)); // Lane R10-INVENTORY
        // Lane R10-INVENTORY: the loadout file's gear.
        let gear = super::gear::published();
        super::gear::give(vm, manager, &gear, &mut |n| notes.push(n));
        name_unnamed_items(vm, manager, &mut |n| notes.push(n)); // BL2_MMO fork (decision 2026-12-12-12)
        notes.extend(super::gear::item_lines(vm, manager).into_iter().map(|l| format!("after the gear was given: {l}")));
        // BL2_MMO fork (decision 2026-12-11-09): the readying functions above take one off the backpack count for each
        // item, as they do for an item that came from the backpack; these did not. The game's save-load path
        // (`WillowPlayerController.ApplyInventorySaveGameData`) ends with the manager's `UpdateBackpackInventoryCount`,
        // which sets the count to the backpack's length; it runs here for the same reason.
        match call(vm, "WillowGame.WillowInventoryManager.UpdateBackpackInventoryCount", manager, Vec::new()) {
            Ok(_) => notes.push("UpdateBackpackInventoryCount ran (the save-load path's last step)".into()),
            Err(e) => notes.push(format!("UpdateBackpackInventoryCount stopped: {e}")),
        }
        // BL2_MMO fork (decision 2026-12-18-09): the game's item save load (`ApplyItemSaveGameData`, script) ends with
        // the controller's `ServerItemSaveGameDataCompleted`, which recalculates the shield and health pools and sets
        // each to its maximum, so a loaded character starts with both full. The host gives the saved gear here, after
        // the script's own call ran with no shield equipped yet (its maximum 0); it runs again now that the gear is in.
        if crate::loadout::built_from().is_some()
            && let Some(Value::Object(Some(pc))) = read(vm, pawn, "Controller")
        {
            match call(vm, "WillowGame.WillowPlayerController.ServerItemSaveGameDataCompleted", pc, Vec::new()) {
                Ok(_) => notes.push("ServerItemSaveGameDataCompleted ran (the item save load's last step)".into()),
                Err(e) => notes.push(format!("ServerItemSaveGameDataCompleted stopped: {e}")),
            }
        }
        let after = manager_lines(vm, manager);
        let mut s = svc.borrow_mut();
        notes.into_iter().for_each(|n| s.count(n));
        after.into_iter().for_each(|l| s.count(format!("after the loadout was given: {l}")));
    }
    read_back(vm, pawn, manager);
    // BL2_MMO fork: report each change of the backpack's length, its stored count and the buy-back list (selling and
    // buying change them through the game's script).
    let sizes = manager_sizes(vm, manager);
    let last = svc.borrow().sizes;
    if last.is_some_and(|l| l != sizes) {
        svc.borrow_mut().count(format!(
            "manager changed: backpack {} items, BackpackInventoryCount {}, buy-back {} items",
            sizes.0, sizes.1, sizes.2
        ));
    }
    svc.borrow_mut().sizes = Some(sizes);
    // Lane R11-INVENTORY: the world's dropped pickups, for the play drawer.
    for line in super::pickups::tick(vm) {
        println!("inventory (R11-INVENTORY) {line}");
        svc.borrow_mut().count(line);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn item_keys_ignore_part_order_and_case() {
        let mut a = Item {
            slot: Some(1),
            definition: "Invented.WT_Acme".into(),
            balance: Some("Invented.Bal".into()),
            manufacturer: None,
            parts: vec![("Body".into(), "Invented.Body".into()), ("Grip".into(), "Invented.Grip".into())],
            level: 3,
            numbers: None,
            name: None,
        };
        let k1 = key_of_item(&a);
        a.parts.reverse();
        a.slot = None;
        assert_eq!(k1, key_of_item(&a));
        assert_eq!(k1, "invented.wt_acme|invented.bal|bodypartdefinition=invented.body|grippartdefinition=invented.grip");
    }
}
