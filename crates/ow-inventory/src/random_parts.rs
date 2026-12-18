//! Lane R14-LOOT (BL2_MMO fork, AI-assisted, Claude Code): `WillowItem.ChooseRandomParts(Item)` and
//! `WillowWeapon.ChooseRandomParts(Weapon)`, the per-slot part pick an item's or weapon's `InitializeInternal` script
//! runs after `ChoosePartListCollection` when `bSelectRandomPartsOnInitialization` is set (script read with
//! `research/script_disasm.py`).
//!
//! **Sources.** Coded from the own-words notes only (no native code was read in this lane; bl-sdk, REA and Ghidra
//! are not on this machine): NATIVE_WEAPON_RULES.md section 3 (the weighted pick, read from native code for weapons),
//! NATIVE_LOOT.md "WillowItem.ChooseRandomParts" (items use the same entry rule; low-medium confidence) and
//! NATIVE_ITEM_RULES.md section 1 (the relic weight hook). **Every rule is UNVERIFIED in the running game.**
//!
//! **The slots and their candidates** ([`merged_slots`]). The notes say the pick runs over "the merged runtime list"
//! (`RuntimePartListCollection`, built by the game at load, not cooked; WEAPON_BALANCE_DECODE.md section 2). That
//! merge is not native-read; this module builds it by the rule `ow_items::registry` uses (checked against the running
//! game's dumps on 243 of 249 weapon balances, WEAPON_BALANCE_DECODE.md section 2; `EPRM_Complete` UNVERIFIED): for
//! an item, the definition's own `<Slot>Parts` lists first; then, root first along `BaseDefinition`, each balance
//! step's collection (`WeaponPartListCollection` for a weapon; `PartListCollection`, else `ItemPartListCollection`,
//! for an item), whose enabled `<Slot>PartData` slots merge by its `PartReplacementMode` (Complete clears every slot
//! first, Additive appends to the slot, anything else replaces the slot). The walk stops at the step whose collection
//! is the one `ChoosePartListCollection` stored in `PartListCollection` (the script's choice through
//! `GetInventoryPartListCollection`); when no step holds it, the whole chain is merged (counted).
//!
//! **One slot** (NATIVE_WEAPON_RULES.md section 3), in slot order (weapons: Body, Grip, Barrel, Sight, Stock,
//! Elemental, Accessory1, Accessory2, Material; items: Alpha to Theta, Material):
//! - an entry with no `Part` is skipped;
//! - its weight is a flat 100 when its `Manufacturers` list is empty or the item has no manufacturer; else the
//!   manufacturer's own row gives the weight index (exact match), else the entry's `DefaultWeightIndex`; the index
//!   evaluates the holding list's `ConsolidatedAttributeInitData[i]` with the item as the context source (the `ow-attr`
//!   evaluator). An index outside the array is no weight (the entry is not a candidate);
//! - it weighs 0 when the item's game stage is below `trunc(min)` or above `trunc(max)` of its stage window
//!   (`MinGameStageIndex` / `MaxGameStageIndex`, evaluated the same way; an index outside the array is no bound);
//! - the relic hook (NATIVE_ITEM_RULES.md section 1): when the item definition sets
//!   `bAllowInventoryDefToModifyPartWeight` and the weight is above 0, a part whose `AttributeSlotUpgrades` name slots
//!   of which none is in the definition's `AttributeSlotEffects` weighs 0;
//! - the pick: [`ow_items::pick::pick`] (entries at or below 1e-8 left out, a repeated part keeps its first place with
//!   the later weight, `r = total * rand() / 32767`, closed intervals), drawn from the VM's `CrtStream::ItemRoll`
//!   stream (the game's own random sequence is not reproduced: UNVERIFIED). No candidate leaves the slot empty.
//!
//! The chosen parts are written into `DefinitionData`'s part fields; a slot with no candidate writes None. Nothing
//! else is written. An evaluator refusal of a weight or a bound is not hidden: the weight falls back to the
//! constant part of the initialisation data (`BaseValueConstant * BaseValueScaleConstant`), counted in
//! [`PartsReport::stand_ins`].

use std::rc::Rc;

use ow_attr::api::EvalCx;
use ow_core::rand::CrtStream;
use ow_object::ids::ObjRef;
use ow_object::layout::PropKind;
use ow_object::value::Value;
use ow_vm::api::{NativeCall, Vm};
use ow_vm::error::VmError;

/// The two natives' script functions.
pub const ITEM_NATIVE: &str = "WillowGame.WillowItem.ChooseRandomParts";
pub const WEAPON_NATIVE: &str = "WillowGame.WillowWeapon.ChooseRandomParts";

/// A flat entry's weight (NATIVE_WEAPON_RULES.md section 3).
pub const FLAT_WEIGHT: f64 = 100.0;

/// Which of the two the call is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Item,
    Weapon,
}

impl Kind {
    pub fn slots(self) -> [&'static str; 9] {
        match self {
            Kind::Weapon => ["Body", "Grip", "Barrel", "Sight", "Stock", "Elemental", "Accessory1", "Accessory2", "Material"],
            Kind::Item => ["Alpha", "Beta", "Gamma", "Delta", "Epsilon", "Zeta", "Eta", "Theta", "Material"],
        }
    }

    /// The `DefinitionData` field slot `slot` is written to.
    pub fn field(self, slot: &str) -> String {
        match self {
            Kind::Weapon => format!("{slot}PartDefinition"),
            Kind::Item => format!("{slot}ItemPartDefinition"),
        }
    }
}

/// An entry's weight source (module documentation).
#[derive(Debug, Clone)]
pub enum Weight {
    /// No manufacturer rows: a flat weight.
    Flat,
    /// The manufacturer rows (manufacturer, its init data or None for an index outside the array) and the entry's
    /// default init data (None likewise).
    Rows(Vec<(Option<ObjRef>, Option<Value>)>, Option<Value>),
}

/// One candidate entry as read: the part, its weight and window, each still unevaluated.
#[derive(Debug, Clone)]
pub struct Entry {
    pub part: ObjRef,
    pub weight: Weight,
    pub min: Option<Value>,
    pub max: Option<Value>,
}

/// What one call did, for the host's report.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PartsReport {
    /// Slots that got a part, slots left empty (no candidate) and slots absent from the merged list.
    pub filled: usize,
    pub empty: usize,
    pub absent: usize,
    /// Host stand-ins taken (each a short text), counted by the caller.
    pub stand_ins: Vec<String>,
    /// The merge steps, root first (`definition`, or the collection mode).
    pub steps: Vec<String>,
}

fn bad(what: &str, message: impl Into<String>) -> VmError {
    VmError::Script { function: what.to_string(), message: message.into() }
}

fn read(vm: &Vm, o: ObjRef, name: &str) -> Option<Value> {
    let class = vm.space.heap.get(o).ok()?.class;
    let p = vm.space.prop(class, name)?;
    vm.space.read(o, ow_object::ids::PropAddr::scalar(p)).ok().cloned()
}

fn obj(v: Option<&Value>) -> Option<ObjRef> {
    match v {
        Some(Value::Object(o)) | Some(Value::Interface(o)) => *o,
        _ => None,
    }
}

fn field(vm: &Vm, v: &Value, name: &str) -> Option<Value> {
    ow_attr::eval::field(&vm.space, v, name).ok().cloned()
}

fn int(v: Option<&Value>) -> Option<i64> {
    match v {
        Some(Value::Int(i)) => Some(i64::from(*i)),
        Some(Value::Byte(b)) => Some(i64::from(*b)),
        Some(Value::Float(f)) if f.is_finite() => Some(*f as i64),
        _ => None,
    }
}

fn truth(v: Option<&Value>) -> bool {
    matches!(v, Some(Value::Bool(true)))
}

fn loaded(vm: &mut Vm, o: ObjRef) {
    if vm.defs.is_unloaded(&vm.space, o) {
        let _ = vm.defs.ensure_loaded(&mut vm.space, o);
        let log = vm.defs.take_log();
        vm.log.extend(log);
    }
}

/// The enum text of byte property `name` of `o` (`None` when it is not an enum byte).
fn enum_text(vm: &Vm, o: ObjRef, name: &str) -> Option<String> {
    let class = vm.space.heap.get(o).ok()?.class;
    let p = vm.space.prop(class, name)?;
    let PropKind::Byte { enum_: Some(e) } = vm.space.classes.decl(p)?.kind else { return None };
    let Some(Value::Byte(b)) = read(vm, o, name) else { return None };
    let id = *vm.space.classes.enum_layout(e)?.values().get(usize::from(b))?;
    Some(vm.space.names.text(id).to_string())
}

fn class_short(vm: &Vm, o: ObjRef) -> String {
    ow_attr::eval::class_path(&vm.space, o).rsplit('.').next().unwrap_or("").to_string()
}

/// One list's `WeightedParts` rows as entries, their indices resolved against `consolidated` (unevaluated).
fn entries(vm: &Vm, rows: &Value, consolidated: &[Value]) -> Vec<Entry> {
    let at = |i: Option<i64>| -> Option<Value> { usize::try_from(i?).ok().and_then(|i| consolidated.get(i)).cloned() };
    let mut out = Vec::new();
    for row in rows.elements().unwrap_or_default() {
        let Some(part) = obj(field(vm, row, "Part").as_ref()) else { continue };
        let makers: Vec<Value> = field(vm, row, "Manufacturers").and_then(|m| m.elements().map(<[Value]>::to_vec)).unwrap_or_default();
        let weight = if makers.is_empty() {
            Weight::Flat
        } else {
            let rows = makers
                .iter()
                .map(|m| (obj(field(vm, m, "Manufacturer").as_ref()), at(int(field(vm, m, "DefaultWeightIndex").as_ref()))))
                .collect();
            Weight::Rows(rows, at(int(field(vm, row, "DefaultWeightIndex").as_ref())))
        };
        out.push(Entry {
            part,
            weight,
            min: at(int(field(vm, row, "MinGameStageIndex").as_ref())),
            max: at(int(field(vm, row, "MaxGameStageIndex").as_ref())),
        });
    }
    out
}

fn consolidated(vm: &Vm, o: ObjRef) -> Vec<Value> {
    read(vm, o, "ConsolidatedAttributeInitData").and_then(|v| v.elements().map(<[Value]>::to_vec)).unwrap_or_default()
}

type Slots = Vec<(String, Vec<Entry>)>;

fn slot_mut<'a>(slots: &'a mut Slots, name: &str) -> &'a mut Vec<Entry> {
    if let Some(i) = slots.iter().position(|(n, _)| n == name) {
        return &mut slots[i].1;
    }
    slots.push((name.to_string(), Vec::new()));
    &mut slots.last_mut().expect("just pushed").1
}

/// The balance's collection for this kind (module documentation).
fn step_collection(vm: &Vm, step: ObjRef, kind: Kind) -> Option<ObjRef> {
    let names: &[&str] = match kind {
        Kind::Weapon => &["WeaponPartListCollection"],
        Kind::Item => &["PartListCollection", "ItemPartListCollection"],
    };
    names.iter().find_map(|n| obj(read(vm, step, n).as_ref()))
}

/// The merged slots of the item (module documentation).
pub fn merged_slots(vm: &mut Vm, kind: Kind, definition: Option<ObjRef>, balance: Option<ObjRef>, chosen: Option<ObjRef>, report: &mut PartsReport) -> Slots {
    let mut slots: Slots = Vec::new();
    if kind == Kind::Item
        && let Some(d) = definition
    {
        loaded(vm, d);
        for slot in kind.slots() {
            let Some(list) = obj(read(vm, d, &format!("{slot}Parts")).as_ref()) else { continue };
            loaded(vm, list);
            let c = consolidated(vm, list);
            let rows = read(vm, list, "WeightedParts").unwrap_or(Value::None);
            *slot_mut(&mut slots, slot) = entries(vm, &rows, &c);
            report.steps.push(format!("definition {slot}"));
        }
    }
    // The chain, leaf first, then walked root first.
    let mut chain = Vec::new();
    let mut cursor = balance;
    while let Some(b) = cursor {
        if chain.contains(&b) || chain.len() >= 64 {
            break;
        }
        loaded(vm, b);
        chain.push(b);
        cursor = obj(read(vm, b, "BaseDefinition").as_ref());
    }
    chain.reverse();
    let stop = chosen.and_then(|c| chain.iter().position(|s| step_collection(vm, *s, kind) == Some(c)));
    if chosen.is_some() && stop.is_none() {
        report.stand_ins.push("ChooseRandomParts: PartListCollection is not a step's own collection; the whole chain merged".into());
    }
    let end = stop.map_or(chain.len(), |i| i + 1);
    for step in &chain[..end] {
        let Some(collection) = step_collection(vm, *step, kind) else { continue };
        loaded(vm, collection);
        // The collection's own class names its slots (an item balance can hold a weapon collection).
        let weapon_list = class_short(vm, collection) == "WeaponPartListCollectionDefinition";
        let own = if weapon_list { Kind::Weapon } else { kind };
        let mode = enum_text(vm, collection, "PartReplacementMode").unwrap_or_else(|| "EPRM_Additive".into());
        let c = consolidated(vm, collection);
        if mode == "EPRM_Complete" {
            slots.clear();
        }
        let mut names = Vec::new();
        for slot in own.slots() {
            let Some(data) = read(vm, collection, &format!("{slot}PartData")) else { continue };
            if !truth(field(vm, &data, "bEnabled").as_ref()) {
                continue;
            }
            let rows = field(vm, &data, "WeightedParts").unwrap_or(Value::None);
            let found = entries(vm, &rows, &c);
            let target = slot_mut(&mut slots, slot);
            if mode == "EPRM_Additive" {
                target.extend(found);
            } else {
                *target = found;
            }
            names.push(slot);
        }
        report.steps.push(format!("{mode} [{}]", names.join(",")));
    }
    slots
}

fn constant_part(vm: &Vm, init: &Value) -> f64 {
    let n = |name: &str, d: f64| match field(vm, init, name) {
        Some(Value::Float(x)) => f64::from(x),
        Some(Value::Int(x)) => f64::from(x),
        _ => d,
    };
    n("BaseValueConstant", 0.0) * n("BaseValueScaleConstant", 1.0)
}

/// `init` evaluated with `source` as the context (module documentation); a refusal takes the constant part.
fn evaluate(vm: &mut Vm, init: &Value, source: ObjRef, report: &mut PartsReport) -> f64 {
    let result = (|| -> Result<f32, VmError> {
        let data = ow_attr::eval::init_data(&vm.space, init)?;
        let attrs = vm.attrs.clone();
        Ok(attrs.evaluate_init(&data, Some(source), None, &mut EvalCx::new(vm))?)
    })();
    match result {
        Ok(v) => f64::from(v),
        Err(e) => {
            let text: String = e.to_string().lines().next().unwrap_or_default().chars().take(90).collect();
            report.stand_ins.push(format!("ChooseRandomParts: a weight or bound the evaluator refused took its constant part ({text})"));
            constant_part(vm, init)
        }
    }
}

fn weight_of(vm: &mut Vm, e: &Entry, manufacturer: Option<ObjRef>, source: ObjRef, report: &mut PartsReport) -> Option<f64> {
    let Weight::Rows(rows, default) = &e.weight else { return Some(FLAT_WEIGHT) };
    let Some(maker) = manufacturer else { return Some(FLAT_WEIGHT) };
    let init = match rows.iter().find(|(m, _)| *m == Some(maker)) {
        Some((_, own)) => own.clone(),
        None => default.clone(),
    }?;
    Some(evaluate(vm, &init, source, report))
}

fn slot_names(vm: &Vm, o: ObjRef, prop: &str) -> Vec<String> {
    read(vm, o, prop)
        .and_then(|v| v.elements().map(<[Value]>::to_vec))
        .unwrap_or_default()
        .iter()
        .filter_map(|row| match field(vm, row, "SlotName") {
            Some(Value::Name(n)) => Some(vm.space.names.text(n).to_string()),
            _ => None,
        })
        .filter(|n| !n.is_empty() && n != "None")
        .collect()
}

fn set_field(vm: &Vm, data: &mut Value, name: &str, v: Value) -> bool {
    let Value::Struct(sv) = data else { return false };
    let Some(layout) = vm.space.classes.struct_layout(sv.ty) else { return false };
    let Some((i, _)) = layout.fields().find(|(_, d)| vm.space.names.text(d.name).eq_ignore_ascii_case(name)) else { return false };
    match Rc::make_mut(sv).fields.get_mut(i as usize) {
        Some(slot) => {
            *slot = v;
            true
        }
        None => false,
    }
}

/// The native's body on item `me` (module documentation).
pub fn choose_random_parts(vm: &mut Vm, me: ObjRef, kind: Kind) -> Result<PartsReport, VmError> {
    let what = match kind {
        Kind::Item => ITEM_NATIVE,
        Kind::Weapon => WEAPON_NATIVE,
    };
    let mut report = PartsReport::default();
    let mut data = read(vm, me, "DefinitionData").ok_or_else(|| bad(what, "the receiver has no DefinitionData"))?;
    let definition = obj(field(vm, &data, if kind == Kind::Item { "ItemDefinition" } else { "WeaponTypeDefinition" }).as_ref());
    let balance = obj(field(vm, &data, "BalanceDefinition").as_ref());
    let manufacturer = obj(field(vm, &data, "ManufacturerDefinition").as_ref());
    let stage = int(field(vm, &data, "GameStage").as_ref()).unwrap_or(0) as f64;
    let chosen = obj(read(vm, me, "PartListCollection").as_ref());
    let slots = merged_slots(vm, kind, definition, balance, chosen, &mut report);
    let hook = definition.filter(|d| truth(read(vm, *d, "bAllowInventoryDefToModifyPartWeight").as_ref()));
    let defined: Vec<String> = hook.map(|d| slot_names(vm, d, "AttributeSlotEffects")).unwrap_or_default();
    for slot in kind.slots() {
        let Some((_, list)) = slots.iter().find(|(n, _)| n == slot) else {
            report.absent += 1;
            continue;
        };
        let mut weighted: Vec<(ObjRef, Option<f64>)> = Vec::with_capacity(list.len());
        for e in list {
            let low = e.min.as_ref().map(|v| evaluate(vm, v, me, &mut report));
            let high = e.max.as_ref().map(|v| evaluate(vm, v, me, &mut report));
            let outside = low.is_some_and(|l| stage < l.trunc()) || high.is_some_and(|h| h.trunc() < stage);
            let mut w = if outside { Some(0.0) } else { weight_of(vm, e, manufacturer, me, &mut report) };
            if hook.is_some() && w.is_some_and(|w| w > 0.0) {
                loaded(vm, e.part);
                let upgrades = slot_names(vm, e.part, "AttributeSlotUpgrades");
                if !upgrades.is_empty() && !upgrades.iter().any(|u| defined.contains(u)) {
                    w = Some(0.0);
                }
            }
            weighted.push((e.part, w));
        }
        let picked = ow_items::pick::pick(weighted, vm.rng.crt(CrtStream::ItemRoll));
        match picked.choice {
            Some(_) => report.filled += 1,
            None => report.empty += 1,
        }
        if !set_field(vm, &mut data, &kind.field(slot), Value::Object(picked.choice)) {
            return Err(bad(what, format!("DefinitionData has no {}", kind.field(slot))));
        }
    }
    let class = vm.space.heap.get(me)?.class;
    let p = vm.space.prop(class, "DefinitionData").ok_or_else(|| bad(what, "no DefinitionData"))?;
    vm.space.write(me, ow_object::ids::PropAddr::scalar(p), data.clone())?;
    let mut holders: Vec<ObjRef> = definition.into_iter().collect();
    for slot in kind.slots() {
        if let Some(part) = obj(field(vm, &data, &kind.field(slot)).as_ref()) {
            holders.push(part);
        }
    }
    let n = preload_slot_data(vm, &holders);
    if n > 0 {
        report.stand_ins.push(format!("ChooseRandomParts: host preparation loaded {n} attribute handles the slot data names"));
    }
    let n = preload_resources(vm, &holders);
    if n > 0 {
        report.stand_ins.push(format!("ChooseRandomParts: host preparation loaded {n} mesh and effect handles the parts name"));
    }
    Ok(report)
}

/// The classes whose handles [`preload_slot_data`] loads and walks into (by short name suffix).
const ATTRIBUTE_SUFFIXES: [&str; 4] = ["AttributeInitializationDefinition", "AttributeDefinition", "ValueResolver", "ContextResolver"];

fn objects_in(v: &Value, out: &mut Vec<ObjRef>) {
    match v {
        Value::Object(Some(o)) | Value::Interface(Some(o)) => out.push(*o),
        Value::Struct(sv) => sv.fields.iter().for_each(|f| objects_in(f, out)),
        Value::Array(items) => items.iter().for_each(|f| objects_in(f, out)),
        _ => {}
    }
}

/// **Host preparation, not a game rule (lane R14-LOOT).** The item's later `InitializeAttributeSlots` plans its
/// writes inside a load-free scope (`ow_attr::eval::load_free`: a lazy definition load counts as a write there, and an
/// unloaded handle is refused). In the game every definition a cooked item names is resident; in the fork's lazily
/// loaded store a freshly rolled item's slot data can still name unloaded handles (seen: a cash item's
/// `Init_CashPickupCalc`). So after the pick, the attribute-related handles that the definition's and each chosen
/// part's `AttributeSlotEffects` / `AttributeSlotUpgrades` reach (initialisation definitions, attributes, value and
/// context resolvers; through their own properties, at most 256 objects) are loaded. Answers how many were loaded.
pub fn preload_slot_data(vm: &mut Vm, holders: &[ObjRef]) -> usize {
    let mut queue: Vec<ObjRef> = Vec::new();
    for h in holders {
        loaded(vm, *h);
        for prop in ["AttributeSlotEffects", "AttributeSlotUpgrades"] {
            if let Some(v) = read(vm, *h, prop) {
                objects_in(&v, &mut queue);
            }
        }
    }
    walk_attributes(vm, queue)
}

/// [`preload_slot_data`]'s walk from `queue`: the attribute-related handles reached (at most 256 objects) are loaded;
/// answers how many.
fn walk_attributes(vm: &mut Vm, mut queue: Vec<ObjRef>) -> usize {
    let mut seen: Vec<ObjRef> = Vec::new();
    let mut n = 0;
    while let Some(o) = queue.pop() {
        if seen.contains(&o) || seen.len() >= 256 {
            continue;
        }
        seen.push(o);
        let class = class_short(vm, o);
        if !ATTRIBUTE_SUFFIXES.iter().any(|s| class.ends_with(s)) {
            continue;
        }
        if vm.defs.is_unloaded(&vm.space, o) {
            loaded(vm, o);
            n += 1;
        }
        let Ok(c) = vm.space.heap.get(o).map(|x| x.class) else { continue };
        let props: Vec<ow_object::ids::PropId> = vm.space.classes.props(c).map(|v| v.into_iter().map(|(p, _)| p).collect()).unwrap_or_default();
        for p in props {
            if let Ok(v) = vm.space.read(o, ow_object::ids::PropAddr::scalar(p)) {
                let v = v.clone();
                objects_in(&v, &mut queue);
            }
        }
    }
    n
}

/// The classes whose handles [`preload_resources`] loads (by short name).
const RESOURCE_CLASSES: [&str; 3] = ["SkeletalMesh", "StaticMesh", "EffectCollectionDefinition"];

/// A material or material instance class (by short name), loaded as the meshes are: `BuildWeaponMaterial` refuses an
/// unloaded parent material.
fn is_material_class(class: &str) -> bool {
    class == "Material" || class.starts_with("MaterialInstance")
}

/// **Host preparation, not a game rule** (BL2_MMO fork, decision 2026-12-18-13), as [`preload_slot_data`]: the
/// item's or weapon's later initialization sets its meshes (`SetSkeletalMesh`) and asks its effect collections
/// (`EffectCollectionDefinition.GetParticleEffect`), and both natives refuse an unloaded handle (a lazy load is a
/// write there), as does `BuildCompositeMesh` for an unloaded gestalt definition. In the game every object a cooked
/// part names is resident. So after the pick, a definition's `GestaltMesh` and its `GestaltSkeletalMesh`, materials (with
/// their `Parent` chains and the base material's `Expressions`, and a named skeletal mesh's own `Materials`), the skeletal meshes,
/// static meshes and effect collections that the definition and each chosen part name directly (their own properties,
/// struct fields and array elements included; one level, not followed further) are loaded, and so are the objects
/// a named effect collection's `ParticleEffects` entries hold, with the attribute handles their expressions reach
/// (walked as [`preload_slot_data`] walks). Answers how many were loaded.
pub fn preload_resources(vm: &mut Vm, holders: &[ObjRef]) -> usize {
    let mut found: Vec<ObjRef> = Vec::new();
    let mut n = 0;
    for h in holders {
        // The type's gestalt definition and its shared mesh (`BuildCompositeMesh` refuses either unloaded).
        if let Some(g) = obj(read(vm, *h, "GestaltMesh").as_ref()) {
            if vm.defs.is_unloaded(&vm.space, g) {
                loaded(vm, g);
                n += 1;
            }
            if let Some(m) = obj(read(vm, g, "GestaltSkeletalMesh").as_ref())
                && vm.defs.is_unloaded(&vm.space, m)
            {
                loaded(vm, m);
                n += 1;
            }
        }
        let Ok(c) = vm.space.heap.get(*h).map(|x| x.class) else { continue };
        let props: Vec<ow_object::ids::PropId> = vm.space.classes.props(c).map(|v| v.into_iter().map(|(p, _)| p).collect()).unwrap_or_default();
        for p in props {
            let dim = vm.space.classes.decl(p).map_or(1, |d| d.array_dim.max(1));
            for i in 0..u32::try_from(dim).unwrap_or(1) {
                let addr = if dim > 1 { ow_object::ids::PropAddr::element(p, i) } else { ow_object::ids::PropAddr::scalar(p) };
                if let Ok(v) = vm.space.read(*h, addr) {
                    let v = v.clone();
                    objects_in(&v, &mut found);
                }
            }
        }
    }
    let mut seen: Vec<ObjRef> = Vec::new();
    for o in found {
        if seen.contains(&o) {
            continue;
        }
        seen.push(o);
        let class = class_short(vm, o);
        if !RESOURCE_CLASSES.contains(&class.as_str()) && !is_material_class(&class) {
            continue;
        }
        if vm.defs.is_unloaded(&vm.space, o) {
            loaded(vm, o);
            n += 1;
        }
        // A material instance's parents (`GetScalarParameterValue` walks the chain), at most 8 deep.
        if is_material_class(&class) {
            let mut at = o;
            for _ in 0..8 {
                let Some(parent) = obj(read(vm, at, "Parent").as_ref()) else { break };
                if vm.defs.is_unloaded(&vm.space, parent) {
                    loaded(vm, parent);
                    n += 1;
                }
                at = parent;
            }
            // The base material at the end of the chain: `GetScalarParameterValue` reads its `Expressions` entries.
            if class_short(vm, at) == "Material"
                && let Some(v) = read(vm, at, "Expressions")
            {
                let mut exprs = Vec::new();
                objects_in(&v, &mut exprs);
                for e in exprs.into_iter().take(1024) {
                    if vm.defs.is_unloaded(&vm.space, e) {
                        loaded(vm, e);
                        n += 1;
                    }
                }
            }
        }
        // A skeletal mesh's own materials (`BuildWeaponMaterial`'s fallback parent reads the first).
        if class == "SkeletalMesh"
            && let Some(v) = read(vm, o, "Materials")
        {
            let mut mats = Vec::new();
            objects_in(&v, &mut mats);
            for m in mats {
                if vm.defs.is_unloaded(&vm.space, m) {
                    loaded(vm, m);
                    n += 1;
                }
            }
        }
        // An effect collection's entries: `GetParticleEffect` also refuses an unloaded `Expression` (its evaluator).
        if class == "EffectCollectionDefinition"
            && let Some(v) = read(vm, o, "ParticleEffects")
        {
            let mut inner = Vec::new();
            objects_in(&v, &mut inner);
            let mut reached = Vec::new();
            for e in inner {
                if vm.defs.is_unloaded(&vm.space, e) {
                    loaded(vm, e);
                    n += 1;
                }
                // The attributes an entry's expression reads (its own properties, walked as the slot data's).
                let Ok(c) = vm.space.heap.get(e).map(|x| x.class) else { continue };
                let props: Vec<ow_object::ids::PropId> = vm.space.classes.props(c).map(|v| v.into_iter().map(|(p, _)| p).collect()).unwrap_or_default();
                for p in props {
                    if let Ok(v) = vm.space.read(e, ow_object::ids::PropAddr::scalar(p)) {
                        let v = v.clone();
                        objects_in(&v, &mut reached);
                    }
                }
            }
            n += walk_attributes(vm, reached);
        }
    }
    n
}

/// Binds both natives by their declarations' own native keys (a package without the function binds nothing), each
/// call's report handed to `on_report`. The host binds them (lane R14-LOOT); the crate's pack does not.
pub fn register(vm: &mut Vm, on_report: Rc<dyn Fn(&Vm, Kind, &PartsReport)>) -> Result<usize, VmError> {
    let mut bound = 0;
    for (path, kind) in [(ITEM_NATIVE, Kind::Item), (WEAPON_NATIVE, Kind::Weapon)] {
        let Ok(id) = vm.find_function(path) else { continue };
        let Some(key) = vm.function(id).and_then(|d| d.native_key.clone()) else { continue };
        let on = Rc::clone(&on_report);
        vm.register_native(
            &key,
            Rc::new(move |c: &mut NativeCall<'_>| {
                let me = c.this.ok_or_else(|| bad(path, "called without a receiver"))?;
                let r = choose_random_parts(c.vm, me, kind)?;
                on(c.vm, kind, &r);
                Ok(Value::None)
            }),
        )?;
        bound += 1;
    }
    Ok(bound)
}
