//! Lane R10-INVENTORY (BL2_MMO fork, AI-assisted, Claude Code). Gear in the loadout file: shields, grenade mods,
//! class mods and relics, given to the world's `WillowInventoryManager` through its own script, as the weapons are
//! (`crate::inventory::world_items`). Decision: [`crate::inventory::RECORD_R10`].
//!
//! **Tools.** bl-sdk live reads and REA are not installed on this machine and there is no Ghidra here: nothing was
//! read from the running game or from native code. The script was read with `research/script_disasm.py` (listings
//! under ignored `local/analysis/r10-inventory/`, none reproduced). **Every rule here is UNVERIFIED in the running
//! game.**
//!
//! **The loadout file.** A line `gear FILE` names an item file whose item is equipped; `gear backpack FILE` one that
//! goes to the backpack (`crate::loadout::parse_loadout` skips both). An item file holds, one per line (`#` comments):
//! `definition <path>` (the `WillowInventoryDefinition`, required), `balance <path>`, `manufacturer <path>`,
//! `part <slot> <path>` with the slot one of `Alpha`, `Beta`, `Gamma`, `Delta`, `Epsilon`, `Zeta`, `Eta`, `Theta`,
//! `Material` (the item part slots), or `Prefix` and `Title` (the name parts), and `level <1..80>`. The paths are
//! object paths of the player's installed packages; the files stay under ignored `local/`.
//!
//! **The definition data** ([`definition_data`]) is `WillowItem`'s class default `DefinitionData`
//! (`ItemDefinitionData`) with `ItemDefinition`, `BalanceDefinition`, `ManufacturerDefinition`, each part slot's
//! `<Slot>ItemPartDefinition` (`<Slot>ItemNamePartDefinition` for the name parts), and `GameStage` and
//! `ManufacturerGradeIndex` at the item's level (the weapons' reading of the same two fields, UNVERIFIED).
//!
//! **The construction path** (the installed script, `WillowInventoryManager`):
//! - an equipped item: `ServerReadyItemFromBackpack(DefinitionData, Mark)`: it spawns the definition's
//!   `InventoryClass`, sets `ItemLocation`, runs `InitializeFromDefinitionData`, sets `Quantity` 1 and gives the item
//!   with `AddInventory(Item, true)` (the manager's own equip by the item's equipment location);
//! - a backpack item: `AddBackpackItemFromDefinitionData(DefinitionData)`: spawn and init as above, then
//!   `ClientAddItemToBackpack` (spawn again, init, `AddInventoryToBackpack`, the mark).

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use ow_object::value::Value;
use ow_vm::api::Vm;

use super::world_items::{Arg, call, field, object, path_of, read};

/// The manager's function that readies an item from its definition data.
pub const READY_ITEM_FUNCTION: &str = "WillowGame.WillowInventoryManager.ServerReadyItemFromBackpack";
/// The manager's function that builds a backpack item from its definition data.
pub const BACKPACK_ITEM_FUNCTION: &str = "WillowGame.WillowInventoryManager.AddBackpackItemFromDefinitionData";
/// The item class whose default `DefinitionData` the item definitions are written into.
pub const ITEM_CLASS: &str = "WillowGame.WillowItem";

/// The item part slots of `ItemDefinitionData`, in the struct's order of names.
pub const ITEM_PART_SLOTS: [&str; 9] = ["Alpha", "Beta", "Gamma", "Delta", "Epsilon", "Zeta", "Eta", "Theta", "Material"];
/// The name part slots.
pub const NAME_PART_SLOTS: [&str; 2] = ["Prefix", "Title"];

/// One item of the loadout file.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GearItem {
    pub definition: String,
    pub balance: Option<String>,
    pub manufacturer: Option<String>,
    /// `(slot, path)`: an item part slot or a name part slot.
    pub parts: Vec<(String, String)>,
    pub level: i32,
    /// Equipped (`gear FILE`) or in the backpack (`gear backpack FILE`).
    pub equipped: bool,
    /// The file it came from, for the report.
    pub file: String,
}

/// `slot`'s field in `ItemDefinitionData`.
pub fn slot_field(slot: &str) -> Option<String> {
    if ITEM_PART_SLOTS.iter().any(|s| s.eq_ignore_ascii_case(slot)) {
        let s = ITEM_PART_SLOTS.iter().find(|s| s.eq_ignore_ascii_case(slot))?;
        return Some(format!("{s}ItemPartDefinition"));
    }
    let s = NAME_PART_SLOTS.iter().find(|s| s.eq_ignore_ascii_case(slot))?;
    Some(format!("{s}ItemNamePartDefinition"))
}

/// Reads an item file (module documentation).
pub fn parse_item_file(text: &str) -> Result<GearItem, String> {
    let mut out = GearItem { level: 1, ..GearItem::default() };
    for (n, raw) in text.lines().enumerate() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let mut w = line.split_whitespace();
        let bad = |what: &str| format!("item line {}: {what}: {line:?}", n + 1);
        match w.next().unwrap_or_default() {
            "definition" => out.definition = w.next().ok_or_else(|| bad("no value"))?.to_string(),
            "balance" => out.balance = Some(w.next().ok_or_else(|| bad("no value"))?.to_string()),
            "manufacturer" => out.manufacturer = Some(w.next().ok_or_else(|| bad("no value"))?.to_string()),
            "level" => out.level = w.next().and_then(|v| v.parse().ok()).filter(|l| (1..=80).contains(l)).ok_or_else(|| bad("a level 1 to 80"))?,
            "part" => {
                let (s, p) = (w.next().ok_or_else(|| bad("no slot"))?, w.next().ok_or_else(|| bad("no part"))?);
                if slot_field(s).is_none() {
                    return Err(bad("not an item part slot (Alpha..Theta, Material, Prefix, Title)"));
                }
                out.parts.push((s.to_string(), p.to_string()));
            }
            _ => return Err(bad("unknown key")),
        }
    }
    if out.definition.is_empty() {
        return Err("the item file names no definition".into());
    }
    Ok(out)
}

/// The `gear` lines of a loadout file: `(equipped, file)` in order; every other line is the weapons'.
pub fn gear_lines(text: &str, base: &Path) -> Result<Vec<(bool, PathBuf)>, String> {
    let mut out = Vec::new();
    for (n, raw) in text.lines().enumerate() {
        let line = raw.split('#').next().unwrap_or("").trim();
        let mut w = line.split_whitespace();
        if w.next() != Some("gear") {
            continue;
        }
        let (equipped, file) = match (w.next(), w.next()) {
            (Some("backpack"), Some(f)) => (false, f),
            (Some(f), None) => (true, f),
            _ => return Err(format!("line {}: `gear FILE` or `gear backpack FILE`", n + 1)),
        };
        let p = PathBuf::from(file);
        out.push((equipped, if p.is_absolute() { p } else { base.join(p) }));
    }
    Ok(out)
}

/// Whether a loadout line is a `gear` line (the weapons' parser skips it).
pub fn is_gear_line(line: &str) -> bool {
    line.split_whitespace().next() == Some("gear")
}

/// Reads the loadout file's gear: each item file parsed, or the line's error.
/// BL2_MMO fork (decision 2026-12-14-12): the save's gear, for a play start with no loadout file: each packed item
/// (field 53) of the save Continue loads ([`crate::loadout::choose_save_file`]) with a quantity of 1 or more, decoded
/// and resolved from the item libraries (`crate::world::serials::Libraries::item`), equipped as the save marks it. Its
/// level is its game stage (1 to 80). An item whose type or balance does not resolve is left out and reported (the
/// maintainer's saves hold two from a DLC set the resolver does not find yet).
pub fn save_gear(cooked: &Path) -> (Vec<GearItem>, Vec<String>) {
    let mut lines = Vec::new();
    let Some(file) = crate::loadout::choose_save_file() else { return (Vec::new(), lines) };
    let items = std::fs::read(&file)
        .ok()
        .and_then(|b| ow_save::sav::read(&b).ok())
        .and_then(|raw| ow_save::proto::Message::parse(&raw).ok())
        .map(|m| ow_save::model::packed_items(&m))
        .unwrap_or_default();
    if items.is_empty() {
        return (Vec::new(), lines);
    }
    // With the DLC folders: a serial's set may name a DLC's asset libraries.
    let Ok(store) = ow_assets::movement::sanctuary::installed_store(cooked) else { return (Vec::new(), lines) };
    let mut defs = ow_defs::store::DefStore::new(store, ow_defs::identity::IdentityPolicy::FirstInScanOrder, ow_core::ParityMode::Off);
    let mut space = ow_object::heap::ObjectSpace::new();
    let mut libs = match crate::world::serials::Libraries::open(&mut defs, &mut space) {
        Ok(l) => l,
        Err(e) => {
            lines.push(format!("gear: the asset libraries did not open: {e}"));
            return (Vec::new(), lines);
        }
    };
    let mut out = Vec::new();
    let mut skipped = 0;
    for (n, p) in items.iter().enumerate() {
        if p.quantity < 1 {
            skipped += 1;
            continue;
        }
        let i = match libs.item(&mut defs, &mut space, &p.serial) {
            Ok(i) => i,
            Err(e) => {
                lines.push(format!("gear: save item {n} not decoded: {e}"));
                continue;
            }
        };
        let (Some(definition), Some(balance)) = (i.weapon_type.clone(), i.balance.clone()) else {
            lines.push(format!("gear: save item {n} left out: {}", i.missing.join("; ")));
            continue;
        };
        out.push(GearItem {
            definition,
            balance: Some(balance),
            manufacturer: i.manufacturer.clone(),
            parts: i.parts.clone(),
            level: i.game_stage.clamp(1, 80) as i32,
            equipped: p.equipped,
            file: format!("{} item {n}", file.display()),
        });
    }
    lines.push(format!(
        "gear: {} of {} items from the save {} ({} equipped; {skipped} entries with no quantity left out)",
        out.len(),
        items.len(),
        file.display(),
        out.iter().filter(|g| g.equipped).count()
    ));
    (out, lines)
}

pub fn read_gear(loadout: &Path) -> Result<Vec<GearItem>, String> {
    let text = std::fs::read_to_string(loadout).map_err(|e| format!("the loadout file {}: {e}", loadout.display()))?;
    let base = loadout.parent().unwrap_or(Path::new("."));
    let mut out = Vec::new();
    for (equipped, file) in gear_lines(&text, base)? {
        let text = std::fs::read_to_string(&file).map_err(|e| format!("the item file {}: {e}", file.display()))?;
        let mut item = parse_item_file(&text).map_err(|e| format!("{}: {e}", file.display()))?;
        item.equipped = equipped;
        item.file = file.display().to_string();
        out.push(item);
    }
    Ok(out)
}

static GEAR: Mutex<Option<Vec<GearItem>>> = Mutex::new(None);

/// Publishes the run's gear (set by `main` before the world starts).
pub fn publish(items: Vec<GearItem>) {
    if let Ok(mut g) = GEAR.lock() {
        *g = Some(items);
    }
}

/// The run's gear (empty when none was given).
pub fn published() -> Vec<GearItem> {
    GEAR.lock().ok().and_then(|g| g.clone()).unwrap_or_default()
}

/// The object name (last dot-separated part) of a path, for the report.
fn short(path: &str) -> &str {
    path.rsplit('.').next().unwrap_or(path)
}

/// `item`'s `ItemDefinitionData` (module documentation), from `WillowItem`'s class default struct.
pub fn definition_data(vm: &mut Vm, item: &GearItem) -> Result<Value, String> {
    let defaults = vm.defs.class_default(&mut vm.space, ITEM_CLASS);
    vm.log.extend(vm.defs.take_log());
    let defaults = defaults.map_err(|e| e.to_string())?;
    let mut data = read(vm, defaults, "DefinitionData").ok_or("WillowItem has no DefinitionData")?;
    let definition = super::world_items::find(vm, &item.definition)?;
    super::world_items::set_field(vm, &mut data, "ItemDefinition", Value::Object(Some(definition)))?;
    if let Some(b) = &item.balance {
        let o = super::world_items::find(vm, b)?;
        super::world_items::set_field(vm, &mut data, "BalanceDefinition", Value::Object(Some(o)))?;
    }
    if let Some(m) = &item.manufacturer {
        let o = super::world_items::find(vm, m)?;
        super::world_items::set_field(vm, &mut data, "ManufacturerDefinition", Value::Object(Some(o)))?;
        super::world_items::set_field(vm, &mut data, "ManufacturerGradeIndex", Value::Int(item.level))?;
    }
    super::world_items::set_field(vm, &mut data, "GameStage", Value::Int(item.level))?;
    for (slot, part) in &item.parts {
        let f = slot_field(slot).ok_or_else(|| format!("{slot} is not an item slot"))?;
        let o = super::world_items::find(vm, part)?;
        super::world_items::set_field(vm, &mut data, &f, Value::Object(Some(o)))?;
    }
    Ok(data)
}

/// The definition objects a value names, nested structs and arrays included.
fn named_objects(v: &Value, out: &mut Vec<ObjRef>) {
    match v {
        Value::Object(Some(o)) => out.push(*o),
        Value::Struct(s) => s.fields.iter().for_each(|f| named_objects(f, out)),
        Value::Array(a) => a.iter().for_each(|f| named_objects(f, out)),
        _ => {}
    }
}

/// How deep [`preload`] follows references from the definition data, and how many objects it loads at most. Host
/// limits, not game values.
const PRELOAD_DEPTH: usize = 4;
const PRELOAD_MAX: usize = 4000;

/// Loads the definitions `data` names and what they name in turn, [`PRELOAD_DEPTH`] references deep (the store's
/// `ensure_loaded`, as any lazy read would): the item paths run natives in load-free scopes (a load is a write there,
/// `ow_attr::eval::load_free`), which refuse a handle the store has not loaded yet, such as a part's attribute
/// initialisation definition. This changes no value, only when the store reads them. Run-time objects are skipped
/// (only unloaded handles are loaded). Returns how many were loaded.
pub fn preload(vm: &mut Vm, data: &Value) -> usize {
    let mut frontier = Vec::new();
    named_objects(data, &mut frontier);
    let mut seen: std::collections::BTreeSet<ObjRef> = std::collections::BTreeSet::new();
    let mut loaded = 0;
    for _ in 0..PRELOAD_DEPTH {
        let mut next = Vec::new();
        for o in frontier.drain(..) {
            if seen.len() >= PRELOAD_MAX || !seen.insert(o) || !vm.space.heap.contains(o) {
                continue;
            }
            if vm.defs.is_unloaded(&vm.space, o) {
                if vm.defs.ensure_loaded(&mut vm.space, o).is_ok() {
                    loaded += 1;
                }
                vm.log.extend(vm.defs.take_log());
            }
            if let Ok(x) = vm.space.heap.get(o) {
                // Only definitions (objects from packages) are followed, not the world's run-time objects.
                if matches!(x.origin, ow_object::heap::Origin::Export { .. }) {
                    x.slots.iter().for_each(|v| named_objects(v, &mut next));
                }
            }
        }
        frontier = next;
    }
    loaded
}

/// Gives the gear to `manager` through the game's script (module documentation): the equipped items first, then
/// the backpack's, each counted with its outcome.
pub fn give(vm: &mut Vm, manager: ObjRef, gear: &[GearItem], count: &mut dyn FnMut(String)) {
    let order = gear.iter().filter(|g| g.equipped).chain(gear.iter().filter(|g| !g.equipped));
    for item in order {
        let label = short(&item.definition).to_string();
        let data = match definition_data(vm, item) {
            Ok(d) => d,
            Err(e) => {
                count(format!("item definition data of {label} not made: {e}"));
                continue;
            }
        };
        let n = preload(vm, &data);
        count(format!("{label}: {n} definition(s) loaded before the script (preload)"));
        let (function, args) = if item.equipped {
            (READY_ITEM_FUNCTION, vec![Arg::V(data), Arg::I(super::world_items::PM_STANDARD)])
        } else {
            (BACKPACK_ITEM_FUNCTION, vec![Arg::V(data)])
        };
        let name = short(function);
        match call(vm, function, manager, args) {
            Ok(_) => count(format!("{name} ran ({label})")),
            Err(e) => count(format!("{name} stopped ({label}): {e}")),
        }
    }
}

use ow_object::ids::ObjRef;

/// The items the manager holds (its chain and backpack, every `WillowItem`), as report lines: class, equipped flag,
/// equipment location, definition and balance.
pub fn item_lines(vm: &mut Vm, manager: ObjRef) -> Vec<String> {
    let Ok(item_class) = vm.find_class(ITEM_CLASS) else { return Vec::new() };
    let mut out = Vec::new();
    // The equipped items are on the manager's `ItemChain` (each entry's `Inventory` link), not its `InventoryChain`.
    let mut held = Vec::new();
    let mut cursor = object(vm, manager, "ItemChain");
    while let Some(o) = cursor {
        if held.iter().any(|(x, _)| *x == o) || held.len() > 256 {
            break;
        }
        held.push((o, false));
        cursor = object(vm, o, "Inventory");
    }
    let rest: Vec<_> = super::world_items::manager_weapons(vm, manager).into_iter().filter(|(o, _)| !held.iter().any(|(x, _)| x == o)).collect();
    held.extend(rest);
    for (o, in_backpack) in held {
        let Ok(class) = vm.space.heap.get(o).map(|x| x.class) else { continue };
        if !vm.space.classes.is_child_of(class, item_class) {
            continue;
        }
        // The card's title, as the game's script names the item (`GetShortHumanReadableName`).
        let name = match super::natives::call_method(vm, o, "GetShortHumanReadableName", Vec::new()) {
            Some(Value::Str(s)) => format!("{:?}", s.to_string()),
            other => format!("not named ({other:?})"),
        };
        let vm: &Vm = vm;
        let data = read(vm, o, "DefinitionData");
        let obj = |n: &str| match data.as_ref().and_then(|d| field(vm, d, n)) {
            Some(Value::Object(b)) => path_of(vm, b),
            _ => "None".into(),
        };
        out.push(format!(
            "manager {}: {} {name} equipped {:?} definition {} balance {} owner set {}",
            if in_backpack { "backpack" } else { "chain" },
            ow_attr::eval::class_path(&vm.space, o),
            read(vm, o, "bEquipped"),
            obj("ItemDefinition"),
            obj("BalanceDefinition"),
            object(vm, o, "Owner").is_some()
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn item_files_parse_their_keys_and_refuse_unknown_slots() {
        let text = "# invented\ndefinition Invented.Defs.ShieldDef\nbalance Invented.Bal.Shield_1\n\
                    manufacturer Invented.Mf.Acme\npart Alpha Invented.Parts.A\npart Material Invented.Parts.M\n\
                    part Title Invented.Names.T\nlevel 7\n";
        let g = parse_item_file(text).unwrap();
        assert_eq!(g.definition, "Invented.Defs.ShieldDef");
        assert_eq!(g.level, 7);
        assert_eq!(g.parts.len(), 3);
        assert_eq!(slot_field("alpha").as_deref(), Some("AlphaItemPartDefinition"));
        assert_eq!(slot_field("Material").as_deref(), Some("MaterialItemPartDefinition"));
        assert_eq!(slot_field("Title").as_deref(), Some("TitleItemNamePartDefinition"));
        assert!(parse_item_file("definition A.B\npart Body A.C\n").is_err(), "a weapon slot");
        assert!(parse_item_file("balance A.B\n").is_err(), "no definition");
        assert!(parse_item_file("definition A.B\nlevel 0\n").is_err(), "level out of range");
    }

    #[test]
    fn gear_lines_are_equipped_or_backpack() {
        let text = "a.txt\n3 b.txt\ngear shield.txt\ngear backpack relic.txt # a comment\n";
        let g = gear_lines(text, Path::new("/base")).unwrap();
        assert_eq!(g, vec![(true, PathBuf::from("/base/shield.txt")), (false, PathBuf::from("/base/relic.txt"))]);
        assert!(gear_lines("gear\n", Path::new(".")).is_err());
        assert!(gear_lines("gear a b c\n", Path::new(".")).is_err());
        assert!(is_gear_line("gear x") && !is_gear_line("gearbox.txt"));
    }
}
