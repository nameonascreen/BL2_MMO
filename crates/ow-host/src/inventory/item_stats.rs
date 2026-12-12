//! BL2_MMO fork (AI-assisted, Claude Code). A shield's card rows from the world's item: decision 2026-12-11-20.
//!
//! `WillowItem.GetInventoryStatNumberData` is native and has no note. The fork's offline item rule
//! (`ow_items::stats::item_rule`, from `tools/prepare_stock_shield.py` and the script's `WillowItem.InitializeInternal`
//! and `ApplyAllExternalAttributeEffects`) says which effects reach the shield pool; this module runs the same rule
//! on the world's item, with every value evaluated by `ow-attr` with the item as the source (the world's evaluator,
//! not the offline tool's constants):
//!
//! 1. the definition's `ExternalAttributeEffects`, then each item part's and each name part's;
//! 2. the external slots that are not `bRunEffectsAsSkill`, activated by the holders' `AttributeSlotUpgrades` in
//!    order (at most `AttributeSlotMaxActivated`, default 19) and graded over `AttributeSlotBaseGrade` and the
//!    upgrades' `GradeIncrease` (`ow_items::stats::slot_value`);
//! 3. each of the three pool attributes folded over the pool's base 0 (`ow_items::stats::Stacks::fold`).
//!
//! Which rows the native shows, its labels (localized), its rounding and its arrows are not read: the labels are the
//! offline card's (`SHIELD_STATS`), the numbers rounded by [`shown`]. UNVERIFIED in game.

use ow_attr::api::EvalCx;
use ow_object::ids::ObjRef;
use ow_object::value::Value;
use ow_vm::api::Vm;

use super::world_items::{field, path_of, read};

/// `EModifierType` by its value (`ow_items::stats`, `MT_Scale` 0, `MT_PreAdd` 1, `MT_PostAdd` 2).
fn modifier_kind(v: Option<Value>) -> &'static str {
    match v {
        Some(Value::Byte(1)) => "MT_PreAdd",
        Some(Value::Byte(2)) => "MT_PostAdd",
        _ => "MT_Scale",
    }
}

fn object(v: Option<Value>) -> Option<ObjRef> {
    match v {
        Some(Value::Object(o)) => o,
        _ => None,
    }
}

fn int(v: Option<Value>) -> Option<i64> {
    match v {
        Some(Value::Int(n)) => Some(i64::from(n)),
        Some(Value::Byte(b)) => Some(i64::from(b)),
        _ => None,
    }
}

fn truthy(v: Option<Value>) -> bool {
    matches!(v, Some(Value::Bool(true)))
}

fn number(v: Option<Value>) -> f64 {
    match v {
        Some(Value::Float(f)) => f64::from(f),
        Some(Value::Int(n)) => f64::from(n),
        Some(Value::Byte(b)) => f64::from(b),
        _ => 0.0,
    }
}

fn name_text(vm: &Vm, v: Option<Value>) -> String {
    match v {
        Some(Value::Name(n)) => vm.space.names.text(n).to_string(),
        _ => String::new(),
    }
}

fn elements(v: Option<Value>) -> Vec<Value> {
    match v {
        Some(Value::Array(a)) => a.iter().cloned().collect(),
        _ => Vec::new(),
    }
}

/// An `AttributeInitializationData` evaluated with `item` as the source.
fn init_value(vm: &mut Vm, item: ObjRef, data: Option<Value>) -> Result<f64, String> {
    let Some(data) = data else { return Ok(0.0) };
    let d = ow_attr::eval::init_data(&vm.space, &data).map_err(|e| e.to_string())?;
    let sys = vm.attrs.clone();
    let v = sys.evaluate_init(&d, Some(item), None, &mut EvalCx::new(vm)).map_err(|e| e.to_string())?;
    Ok(f64::from(v))
}

/// Whether `item` is a `WillowShield`.
pub fn is_shield(vm: &Vm, item: ObjRef) -> bool {
    let Some(shield) = vm.space.classes.by_path("WillowGame.WillowShield") else { return false };
    vm.space.heap.get(item).is_ok_and(|o| vm.space.classes.is_child_of(o.class, shield))
}

/// The grenade mod card's rows: label and the mod's own attribute (decision 2026-12-11-21; the attributes its
/// definition's `ItemAttributeEffects` and internal slots modify, read from the packages; which rows the game's card
/// shows is not read, UNVERIFIED).
pub const GRENADE_STATS: [(&str, &str); 3] = [
    ("Damage", "D_Attributes.GrenadeMod.GrenadeDamage"),
    ("Blast Radius", "D_Attributes.GrenadeMod.BlastRadius"),
    ("Fuse Time", "D_Attributes.GrenadeMod.FuseTime"),
];

/// Whether `item` is a `WillowGrenadeMod`.
pub fn is_grenade_mod(vm: &Vm, item: ObjRef) -> bool {
    let Some(class) = vm.space.classes.by_path("WillowGame.WillowGrenadeMod") else { return false };
    vm.space.heap.get(item).is_ok_and(|o| vm.space.classes.is_child_of(o.class, class))
}

/// The shield card's numbers for `item` by label (module documentation), or why they could not be made.
pub fn shield_numbers(vm: &mut Vm, item: ObjRef) -> Result<Vec<(&'static str, f64)>, String> {
    let rows: Vec<(&'static str, &'static str)> = ow_items::stats::SHIELD_STATS.to_vec();
    item_numbers(vm, item, true, &rows)
}

/// BL2_MMO fork (decision 2026-12-11-21): a grenade mod's card numbers: the same rule on the item's own side, its
/// holders' `ItemAttributeEffects` and the internal slots (`bExternalSlot` false), each attribute folded over 0
/// (the mod attributes' own bases are not read: UNVERIFIED).
pub fn grenade_numbers(vm: &mut Vm, item: ObjRef) -> Result<Vec<(&'static str, f64)>, String> {
    // A row that comes to exactly 0 is left out: its attribute's base is not read, so a 0 says "nothing modified it"
    // rather than a value (Fuse Time read 0.00 on the test grenade; host choice).
    Ok(item_numbers(vm, item, false, &GRENADE_STATS)?.into_iter().filter(|(_, v)| *v != 0.0).collect())
}

/// The item rule (module documentation) for `rows`: the external side (`ExternalAttributeEffects`, external slots)
/// when `external`, else the item's own (`ItemAttributeEffects`, internal slots).
fn item_numbers(vm: &mut Vm, item: ObjRef, external: bool, rows: &[(&'static str, &'static str)]) -> Result<Vec<(&'static str, f64)>, String> {
    let data = read(vm, item, "DefinitionData").ok_or("no DefinitionData")?;
    let definition = object(field(vm, &data, "ItemDefinition")).ok_or("no ItemDefinition")?;
    let mut holders = vec![definition];
    for slot in ow_items::registry::ITEM_SLOTS {
        holders.extend(object(field(vm, &data, &format!("{slot}ItemPartDefinition"))));
    }
    for name in ["PrefixItemNamePartDefinition", "TitleItemNamePartDefinition"] {
        holders.extend(object(field(vm, &data, name)));
    }
    let mut stacks = ow_items::stats::Stacks::default();
    for &holder in &holders {
        let effects = if external { "ExternalAttributeEffects" } else { "ItemAttributeEffects" };
        for effect in elements(read(vm, holder, effects)) {
            let Some(attribute) = object(field(vm, &effect, "AttributeToModify")) else { continue };
            let amount = init_value(vm, item, field(vm, &effect, "BaseModifierValue"))?;
            let kind = modifier_kind(field(vm, &effect, "ModifierType"));
            stacks.add(&path_of(vm, Some(attribute)), kind, amount);
        }
    }
    let base_grade = match read(vm, definition, "AttributeSlotBaseGrade") {
        Some(v @ Value::Struct(_)) => init_value(vm, item, Some(v))?,
        _ => 1.0,
    };
    let base_grade = if base_grade == 0.0 { 1.0 } else { base_grade };
    let limit = int(read(vm, definition, "AttributeSlotMaxActivated")).filter(|n| (1..=19).contains(n)).unwrap_or(19);
    let mut increases: Vec<(String, f64)> = Vec::new();
    let mut active: Vec<String> = Vec::new();
    for &holder in &holders {
        for upgrade in elements(read(vm, holder, "AttributeSlotUpgrades")) {
            let slot = name_text(vm, field(vm, &upgrade, "SlotName"));
            let increase = number(field(vm, &upgrade, "GradeIncrease"));
            match increases.iter_mut().find(|(n, _)| *n == slot) {
                Some((_, v)) => *v += increase,
                None => increases.push((slot.clone(), increase)),
            }
            let full = i64::try_from(active.len()).map_or(true, |n| n >= limit);
            if truthy(field(vm, &upgrade, "bActivateSlot")) && !active.contains(&slot) && !full {
                active.push(slot);
            }
        }
    }
    for effect in elements(read(vm, definition, "AttributeSlotEffects")) {
        let slot = name_text(vm, field(vm, &effect, "SlotName"));
        let Some(attribute) = object(field(vm, &effect, "AttributeToModify")) else { continue };
        if !active.contains(&slot) || truthy(field(vm, &effect, "bExternalSlot")) != external || truthy(field(vm, &effect, "bRunEffectsAsSkill")) {
            continue;
        }
        let mut grade = (base_grade + 0.5).floor() + increases.iter().find(|(n, _)| *n == slot).map_or(0.0, |(_, v)| *v);
        if truthy(field(vm, &effect, "bEnforceMaximumGrade")) && grade > number(field(vm, &effect, "MaximumGrade")) {
            grade = number(field(vm, &effect, "MaximumGrade"));
        }
        if truthy(field(vm, &effect, "bEnforceMinimumGrade")) && grade < number(field(vm, &effect, "MinimumGrade")) {
            grade = number(field(vm, &effect, "MinimumGrade"));
        }
        let base = init_value(vm, item, field(vm, &effect, "BaseModifierValue"))?;
        let per = init_value(vm, item, field(vm, &effect, "PerGradeUpgrade"))?;
        let kind = modifier_kind(field(vm, &effect, "ModifierType"));
        stacks.add(&path_of(vm, Some(attribute)), kind, ow_items::stats::slot_value(grade, base, per));
    }
    Ok(rows.iter().map(|(label, attr)| (*label, stacks.fold(attr, f64::from(ow_items::stats::SHIELD_POOL_BASE), false))).collect())
}

/// A row's number as the card shows it: Capacity and Recharge Rate whole, Recharge Delay to two places, half up
/// (host choice: the game's shield presentation rounding was not read, UNVERIFIED).
pub fn shown(label: &str, value: f64) -> String {
    if label == "Recharge Delay" || label == "Fuse Time" {
        format!("{:.2}", (value * 100.0 + 0.5).floor() / 100.0)
    } else {
        format!("{}", (value + 0.5).floor() as i64)
    }
}

/// The compare arrow of `mine` against `other` for row `label` (`TopStatData.CompareArrow`: 0 none, 1 up, 2 down,
/// 3 same); a lower recharge delay is the better one (host choice, UNVERIFIED).
pub fn arrow(label: &str, mine: f64, other: Option<f64>) -> u8 {
    let Some(o) = other else { return 0 };
    let better = if label == "Recharge Delay" || label == "Fuse Time" { mine < o } else { mine > o };
    if (mine - o).abs() < 1e-6 {
        3
    } else if better {
        1
    } else {
        2
    }
}

#[cfg(test)]
mod tests {
    use super::{arrow, shown};

    #[test]
    fn capacity_and_rate_are_whole_and_delay_has_two_places() {
        assert_eq!(shown("Capacity", 218.322), "218");
        assert_eq!(shown("Recharge Rate", 18.5), "19");
        assert_eq!(shown("Recharge Delay", 5.884), "5.88");
    }

    #[test]
    fn a_lower_delay_is_better_and_a_higher_capacity_is() {
        assert_eq!(arrow("Capacity", 400.0, Some(300.0)), 1);
        assert_eq!(arrow("Recharge Delay", 2.0, Some(3.0)), 1);
        assert_eq!(arrow("Recharge Delay", 3.0, Some(2.0)), 2);
        assert_eq!(arrow("Capacity", 300.0, Some(300.0)), 3);
        assert_eq!(arrow("Capacity", 300.0, None), 0);
    }
}
