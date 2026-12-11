//! Lane R14-LOOT (BL2_MMO fork, AI-assisted, Claude Code): `WillowVendingMachine.GenerateInventory()`, coded from the
//! own-words note NATIVE_MISSION_VENDORS_AND_ATTR_RESOLVER_GAPS.md section 3.1 (no native code read in this lane).
//! **Every rule is UNVERIFIED in the running game.** It replaces R12-POPULATION's empty-shelf stand-in.
//!
//! - The stock configuration is the first entry of the machine's `Loot` whose `ConfigurationName` is the machine's
//!   `InventoryConfigurationName`; none: nothing is generated (no shelf, no featured item).
//! - The attachment roll (shelf and featured alike): the configuration's `ItemAttachments` in order; per attachment one
//!   draw `roll = rand() * (1/32767)` (single precision), the attachment's probability evaluated with the machine as
//!   the context; its `ItemPool` is spawned (`ItemPool.SpawnBalancedInventoryFromPool`, [`super::loot::spawn_from_pool`])
//!   only when `prob > 0` and `roll <= prob`, at the machine's `GameStage` and `AwesomeLevel`. The draw comes from the
//!   VM's `CrtStream::LootPool` generator (the game's own `rand()` sequence is not reproduced).
//! - The shelf: the spawned items in order, no deduplication, at most 30 (`MaxItemsInShop`): each gets
//!   `SetOwner(machine)`, `ShopInventory[slot]` and `ItemLocation` 1; the rest are destroyed.
//! - The featured item: when `Loot` holds `FeaturedItemConfigurationName`, the machine's `GameStage` and `AwesomeLevel`
//!   are replaced for the roll by the truncated `FeaturedItemGameStage` / `FeaturedItemAwesomeLevel` (evaluated with
//!   the machine as context) and restored after it; the first spawned item gets `SetOwner(machine)`, the script event
//!   `SetFeaturedItem(item, point)` and `ItemLocation` 1; the others are destroyed.
//! - **Not applied (counted, UNVERIFIED):** the completed-mission filter (a `MissionItemDefinition` item whose linked
//!   objective the mission tracker reports complete is destroyed). The host's mission tracker is not read here; such an
//!   item is kept and counted. The configuration's own `ItemPoolList` argument is not passed (the native's argument
//!   list is the script declaration's; the slot it would fill is the variance formula, which stays None).

use ow_core::rand::{CrtStream, Rand15};
use ow_object::ids::{ObjRef, PropAddr};
use ow_object::value::Value;
use ow_vm::api::{NativeCall, Vm};
use ow_vm::error::VmError;

use super::world::{count, number_of, read, write};

pub const GENERATE: &str = "WillowGame.WillowVendingMachine.GenerateInventory";
/// `MaxItemsInShop` (the note).
pub const MAX_ITEMS_IN_SHOP: usize = 30;

fn field(vm: &Vm, v: &Value, n: &str) -> Option<Value> {
    crate::world::damage::struct_field(&vm.space, v, n)
}

fn name_text(vm: &Vm, v: Option<&Value>) -> String {
    match v {
        Some(Value::Name(n)) => vm.space.names.text(*n).to_string(),
        _ => String::new(),
    }
}

/// The first `Loot` configuration named `name` (module documentation).
fn configuration(vm: &Vm, machine: ObjRef, name: &str) -> Option<Value> {
    if name.is_empty() || name.eq_ignore_ascii_case("None") {
        return None;
    }
    let loot = read(vm, machine, "Loot")?;
    loot.elements()?.iter().find(|c| name_text(vm, field(vm, c, "ConfigurationName").as_ref()).eq_ignore_ascii_case(name)).cloned()
}

fn evaluate(vm: &mut Vm, init: Option<&Value>, machine: ObjRef) -> f64 {
    let Some(init) = init else { return 0.0 };
    match ow_combat::hit::evaluate_for(vm, init, Some(machine)) {
        Ok(v) => f64::from(v),
        Err(e) => {
            count(vm, format!("R14-LOOT stand-in: GenerateInventory: an attribute the evaluator refused read 0 ({})", e.to_string().lines().next().unwrap_or_default()));
            0.0
        }
    }
}

/// The attachment roll of `config` (module documentation): each spawned item with its attachment point.
fn roll(vm: &mut Vm, machine: ObjRef, config: &Value) -> Result<Vec<(ObjRef, Value)>, VmError> {
    let f = vm.find_function(super::loot::FROM_POOL)?;
    let attachments: Vec<Value> = field(vm, config, "ItemAttachments").and_then(|v| v.elements().map(<[Value]>::to_vec)).unwrap_or_default();
    let stage = read(vm, machine, "GameStage").as_ref().and_then(number_of).unwrap_or(1.0) as i32;
    let awesome = read(vm, machine, "AwesomeLevel").as_ref().and_then(number_of).unwrap_or(0.0) as i32;
    let mut out = Vec::new();
    for a in attachments {
        let draw = f32::from(vm.rng.crt(CrtStream::LootPool).rand15()) * (1.0f32 / 32767.0f32);
        let prob_init = field(vm, &a, "PoolProbability").or_else(|| field(vm, &a, "Probability"));
        let prob = evaluate(vm, prob_init.as_ref(), machine) as f32;
        if !(prob > 0.0 && draw <= prob) {
            count(vm, "R14-LOOT GenerateInventory: an attachment did not fire");
            continue;
        }
        let Some(Value::Object(Some(pool))) = field(vm, &a, "ItemPool") else {
            count(vm, "R14-LOOT GenerateInventory: an attachment with no item pool");
            continue;
        };
        let point = field(vm, &a, "AttachmentPointName").unwrap_or(Value::None);
        match super::loot::spawn_from_pool(vm, f, pool, stage, awesome, machine) {
            Ok(made) => out.extend(made.into_iter().map(|i| (i, point.clone()))),
            Err(text) => count(vm, format!("R14-LOOT GenerateInventory: a pool roll stopped: {text}")),
        }
    }
    Ok(out)
}

fn call_on(vm: &mut Vm, path: &str, on: ObjRef, args: Vec<Value>) -> Result<(), String> {
    let f = vm.find_function(path).map_err(|e| e.to_string())?;
    let params = vm.function(f).map(|d| d.params.clone()).unwrap_or_default();
    let mut full = args;
    while full.len() < params.len() {
        let k = &params[full.len()].kind;
        full.push(vm.space.classes.zero_value(k));
    }
    full.truncate(params.len());
    vm.call(f, Some(on), full).map(|_| ()).map_err(|e| e.to_string().lines().next().unwrap_or_default().to_string())
}

fn destroy(vm: &mut Vm, item: ObjRef) {
    if let Err(e) = call_on(vm, "Engine.Actor.Destroy", item, Vec::new()) {
        count(vm, format!("R14-LOOT GenerateInventory: a surplus item was not destroyed ({e})"));
    }
}

fn is_mission_item(vm: &Vm, item: ObjRef) -> bool {
    let Some(data) = read(vm, item, "DefinitionData") else { return false };
    let Some(Value::Object(Some(d))) = field(vm, &data, "ItemDefinition") else { return false };
    ow_attr::eval::class_path(&vm.space, d).ends_with("MissionItemDefinition")
}

fn shelve(vm: &mut Vm, machine: ObjRef, item: ObjRef) {
    if let Err(e) = call_on(vm, "Engine.Actor.SetOwner", item, vec![Value::Object(Some(machine))]) {
        count(vm, format!("R14-LOOT GenerateInventory: SetOwner refused ({e})"));
    }
    if !write(vm, item, "ItemLocation", Value::Byte(1)) {
        count(vm, "R14-LOOT GenerateInventory: an item declares no ItemLocation");
    }
}

/// `GenerateInventory` on `machine` (module documentation).
pub fn generate(vm: &mut Vm, machine: ObjRef) -> Result<(), VmError> {
    let stock = name_text(vm, read(vm, machine, "InventoryConfigurationName").as_ref());
    let Some(config) = configuration(vm, machine, &stock) else {
        count(vm, "R14-LOOT GenerateInventory: no Loot entry named InventoryConfigurationName (nothing generated)");
        return Ok(());
    };
    let spawned = roll(vm, machine, &config)?;
    let class = vm.space.heap.get(machine)?.class;
    let shelf = vm.space.prop(class, "ShopInventory");
    let mut slot = 0usize;
    for (item, _) in spawned {
        if is_mission_item(vm, item) {
            count(vm, "R14-LOOT stand-in: GenerateInventory kept a mission item (the completed-objective filter is not applied)");
        }
        if slot >= MAX_ITEMS_IN_SHOP {
            count(vm, "R14-LOOT GenerateInventory: an item past the 30-slot shelf destroyed");
            destroy(vm, item);
            continue;
        }
        shelve(vm, machine, item);
        if let Some(p) = shelf {
            let _ = vm.space.write(machine, PropAddr::element(p, slot as u32), Value::Object(Some(item)));
        }
        slot += 1;
    }
    count(vm, format!("R14-LOOT GenerateInventory: shelf stocked with {slot} items"));
    // The featured item.
    let featured = name_text(vm, read(vm, machine, "FeaturedItemConfigurationName").as_ref());
    if let Some(config) = configuration(vm, machine, &featured) {
        let (stage, awesome) = (read(vm, machine, "GameStage"), read(vm, machine, "AwesomeLevel"));
        let fs = read(vm, machine, "FeaturedItemGameStage");
        let fa = read(vm, machine, "FeaturedItemAwesomeLevel");
        let fs = evaluate(vm, fs.as_ref(), machine) as i32;
        let fa = evaluate(vm, fa.as_ref(), machine) as i32;
        write(vm, machine, "GameStage", Value::Int(fs));
        write(vm, machine, "AwesomeLevel", Value::Int(fa));
        let made = roll(vm, machine, &config);
        if let Some(v) = stage {
            write(vm, machine, "GameStage", v);
        }
        if let Some(v) = awesome {
            write(vm, machine, "AwesomeLevel", v);
        }
        let made = made?;
        let mut it = made.into_iter();
        match it.next() {
            None => count(vm, "R14-LOOT GenerateInventory: the featured roll spawned nothing"),
            Some((item, point)) => {
                if let Err(e) = call_on(vm, "Engine.Actor.SetOwner", item, vec![Value::Object(Some(machine))]) {
                    count(vm, format!("R14-LOOT GenerateInventory: SetOwner refused ({e})"));
                }
                match call_on(vm, "WillowGame.WillowVendingMachine.SetFeaturedItem", machine, vec![Value::Object(Some(item)), point]) {
                    Ok(()) => count(vm, "R14-LOOT GenerateInventory: featured item set"),
                    Err(e) => count(vm, format!("R14-LOOT GenerateInventory: SetFeaturedItem stopped: {e}")),
                }
                write(vm, item, "ItemLocation", Value::Byte(1));
            }
        }
        for (rest, _) in it {
            destroy(vm, rest);
        }
    }
    Ok(())
}

pub(crate) fn native(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    if let Some(m) = c.this {
        generate(c.vm, m)?;
    }
    Ok(Value::None)
}

// ------------------------------------------------------------------------------------------------- the shop's prices

/// `WillowVendingMachine.GetSellingPriceForInventory(Item, WPC, optional Quantity)`
/// (NATIVE_MISSION_VENDORS_AND_ATTR_RESOLVER_GAPS.md section 3.2, decision 2026-12-11-07): the shop's price for one
/// of its items. None is 0; the featured item's `FixedFeaturedItemCost`, or another item's `FixedItemCost`, when not
/// negative; else the markup (`FeaturedItemCommerceMarkup` for the featured item, `CommerceMarkup` otherwise, evaluated
/// with the item as the context source) times `MonetaryValue * Quantity` in single precision, truncated toward zero
/// and capped at the currency's cap. The currency is credits (this shop's, [`currency_sold_in`]). UNVERIFIED in the
/// game.
pub fn selling_price(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let Some(me) = c.this else { return Ok(Value::Int(0)) };
    let Some(item) = (match c.arg(0)? {
        Value::Object(o) => *o,
        _ => None,
    }) else {
        return Ok(Value::Int(0));
    };
    let quantity = if c.has(2) {
        match c.arg(2)? {
            Value::Int(q) => *q,
            _ => 1,
        }
    } else {
        1
    };
    let featured = matches!(read(c.vm, me, "FeaturedItem"), Some(Value::Object(Some(f))) if f == item);
    let fixed = if featured { "FixedFeaturedItemCost" } else { "FixedItemCost" };
    if let Some(Value::Int(cost)) = read(c.vm, me, fixed)
        && cost >= 0
    {
        return Ok(Value::Int(cost));
    }
    let markup_field = if featured { "FeaturedItemCommerceMarkup" } else { "CommerceMarkup" };
    let Some(data) = read(c.vm, me, markup_field) else {
        return Err(VmError::Script {
            function: SELLING_PRICE.into(),
            message: format!("the machine declares no {markup_field}"),
        });
    };
    let data = ow_attr::eval::init_data(&c.vm.space, &data).map_err(VmError::from)?;
    let sys = c.vm.attrs.clone();
    let markup = sys.evaluate_init(&data, Some(item), None, &mut ow_attr::api::EvalCx::new(c.vm)).map_err(VmError::from)?;
    let value = match read(c.vm, item, "MonetaryValue") {
        Some(Value::Int(v)) => v,
        _ => 0,
    };
    let price = (markup * value.saturating_mul(quantity) as f32).trunc();
    // Truncation toward zero to an int (out of range saturates: the note does not cover it).
    let price = price as i32;
    let form = currency_sold_in(c.vm, me);
    Ok(Value::Int(capped(form, price)))
}

pub const SELLING_PRICE: &str = "WillowGame.WillowVendingMachine.GetSellingPriceForInventory";
pub const CURRENCY_SOLD_IN: &str = "WillowGame.WillowVendingMachineBase.GetCurrencyTypeInventoryIsSoldIn";

/// `GetCappedCurrencyAmount(currency, amount)` as the note gives it: 0 past type 12, else at most the type's cap.
fn capped(form: u8, amount: i32) -> i32 {
    match form {
        0 => amount.min(99_999_999),
        1 => amount.min(500),
        2..=12 => amount.min(999),
        _ => 0,
    }
}

/// The currency a machine sells in: Eridium (1) for the Black Market, credits (0) otherwise. A host stand-in, not
/// read (the Black Market's upgrades cost Eridium in the game; its own price native is not ported). UNVERIFIED.
pub fn currency_sold_in(vm: &Vm, machine: ObjRef) -> u8 {
    let black_market = vm
        .space
        .classes
        .by_path("WillowGame.WillowVendingMachineBlackMarket")
        .zip(vm.space.heap.get(machine).ok().map(|o| o.class))
        .is_some_and(|(b, c)| vm.space.classes.is_child_of(c, b));
    u8::from(black_market)
}

/// `GetCurrencyTypeInventoryIsSoldIn(Item)`: [`currency_sold_in`] of the machine (the item is not read).
pub fn currency_native(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let Some(me) = c.this else { return Ok(Value::Byte(0)) };
    Ok(Value::Byte(currency_sold_in(c.vm, me)))
}
