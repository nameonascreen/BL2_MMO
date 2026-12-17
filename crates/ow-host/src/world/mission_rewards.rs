//! BL2_MMO fork (decision 2026-12-16-02; AI-assisted, Claude Code). `MissionDefinition`'s reward natives for any
//! mission, as the Status menu's mission log asks them (`UpdateMissionDetails`): `GetGameStage`,
//! `GetCurrencyRewardType`, `GetCurrencyReward` and `GetExperienceReward`. Upstream's mission bridge binds the same
//! natives only for the mission its script runs (`ow_mission::bridge`); the live world has no bridge, so the log
//! stopped at the first of them.
//!
//! **Read in the executable** (`Borderlands2.exe`, own words; listings stay under ignored `local/analysis/`). Field
//! offsets were matched to the class's declaration (`GameStageRegion` 0xf8, `Reward` 0xfc, `AlternativeReward`
//! 0x148, `GameStage` 0x1b8, `bGameStageLocked` bit 5 of 0xa4; the objective's `ObjectiveCount` 0x44,
//! `OptionalCurrencyRewardType` 0x45, `bObjectiveIsOptional` bit 2 of 0x54).
//!
//! - **GetGameStage** (the balanced-actor interface's): with `bGameStageLocked`, `GameStage` as it is; else 0 without
//!   a `GameStageRegion`; else the region's `GetRegionGameStage(out GameStage, out AwesomeLevel, false)` writes the
//!   mission's `GameStage` and `AwesomeLevel`, and `GameStage` is the answer.
//! - **GetCurrencyRewardType(bAlt)**: the reward's (`Reward`, or `AlternativeReward` with `bAlt`) `CurrencyRewardType`.
//! - **GetCurrencyReward(WPC, bAlt)**: credits (type 0): the game stage is brought up to date (above), then the
//!   globals' `MissionCreditRewardFormula` times the reward's `CreditRewardMultiplier`, each evaluated with the
//!   controller as the source and the mission as the override source; another currency: its `OtherCurrencyReward`
//!   the same way; truncated. A mission with objectives answers 0 when the world has no mission tracker. Then, for
//!   each `ObjectiveDefs` entry that is `bObjectiveIsOptional`, of the same currency and complete (below): the formula
//!   times its `OptionalCreditRewardMultiplier` (credits) or its `OptionalOtherCurrencyReward`, evaluated likewise and
//!   truncated, is added (the credit term's evaluation through the executable's helper is read as the main term's
//!   form; UNVERIFIED).
//! - **GetExperienceReward(WPC, bAlt)**: the reward's `ExperienceRewardPercentage` plus each complete optional
//!   objective's `OptionalExperienceRewardPercentage`, through `ow_balance::xp::mission_xp` (the experience a level
//!   needs between the mission's stage and the next, times the percentage and the playthrough multiplier; the
//!   executable's sum, NATIVE_PROGRESSION.md section 2) at the stage above, the controller's playthrough and level.
//! - **An optional objective is complete** when the tracker's record of its mission (the world's
//!   `MissionTracker.MissionList`, by `MissionDef`) has a status 0 to 5 and its `ObjectivesProgress` at the objective's
//!   index equals `ObjectiveCount`. For an objective that is `bRememberItemsWithinObjective` the executable first
//!   translates the progress through a function of the objective that is not read here: such an objective counts
//!   as not complete (UNVERIFIED gap, said in the log).
//!
//! - **GetMissionRewardPresentation(out RewardPresentations, bAlt)** (decision 2026-12-17-02): appends one
//!   `MissionRewardPresentationData` per reward item to the array (the mission log calls it for the reward and the
//!   alternative reward in turn): each non-None `RewardItems` balance; then each `RewardItemPools` pool whose
//!   `MinGameStageRequirement` / `MaxGameStageRequirement` (attributes evaluated with the mission as the context; 0
//!   means no bound) hold the mission's game stage, through the first entry of its `BalancedItems`: while that entry
//!   names a pool with entries, that pool's first entry; then the entry's `InvBalanceDefinition`. A balance with no
//!   card presentation adds nothing. For one balance:
//!   - **The presentation**: the `Presentation` of its part-list collection's associated definition
//!     (`AssociatedWeaponType` / `AssociatedItem`), or of its `InventoryDefinition` when it has no collection.
//!   - **The rarity**: with a weapon collection, the first non-zero part `Rarity` of the Barrel slot plus that of the
//!     Body slot; with an item collection, the first part `Rarity` from 1 to 7 among the Material slot then Alpha to
//!     Theta, and when none, with an `ItemDefinition`, the same over its own `MaterialParts` then `AlphaParts` to
//!     `ThetaParts`, else its `BaseRarity` when below 8; else 0. Part rarities are evaluated with the part as the
//!     context (UNVERIFIED: which context the executable passes was not settled). The game reads the balance's
//!     run-time collection (`RuntimePartListCollection`, built at load); the host merges the `BaseDefinition` chain's
//!     collections as `ow_inventory::random_parts::merged_slots` does (UNVERIFIED stand-in).
//!
//! All UNVERIFIED in the running game.

use ow_attr::api::EvalCx;
use ow_combat::hit::bind_fn;
use ow_object::ids::ObjRef;
use ow_object::value::Value;
use ow_vm::api::{NativeCall, Vm};
use ow_vm::error::VmError;

use super::saves::{read, struct_get, write};

const M: &str = "WillowGame.MissionDefinition.";

fn err(function: &str, message: impl Into<String>) -> VmError {
    VmError::Script { function: format!("MissionDefinition.{function}"), message: message.into() }
}

fn obj(vm: &Vm, o: ObjRef, name: &str) -> Option<ObjRef> {
    match read(vm, o, name) {
        Some(Value::Object(x)) => x,
        _ => None,
    }
}

fn int_of(v: Option<Value>) -> i32 {
    match v {
        Some(Value::Int(i)) => i,
        Some(Value::Byte(b)) => i32::from(b),
        _ => 0,
    }
}

fn flag(vm: &Vm, o: ObjRef, name: &str) -> bool {
    matches!(read(vm, o, name), Some(Value::Bool(true)))
}

fn arg_bool(c: &NativeCall<'_>, i: usize) -> bool {
    matches!(c.arg(i), Ok(Value::Bool(true)))
}

fn mission(c: &mut NativeCall<'_>) -> Option<ObjRef> {
    let m = c.this?;
    let _ = c.vm.defs.ensure_loaded(&mut c.vm.space, m);
    Some(m)
}

/// `GetGameStage` (module notes).
pub(crate) fn game_stage(vm: &mut Vm, mission: ObjRef) -> Result<i32, VmError> {
    if flag(vm, mission, "bGameStageLocked") {
        return Ok(int_of(read(vm, mission, "GameStage")));
    }
    let Some(region) = obj(vm, mission, "GameStageRegion") else { return Ok(0) };
    let _ = vm.defs.ensure_loaded(&mut vm.space, region);
    let class = vm.space.heap.get(region)?.class;
    let f = vm
        .find_method(class, "GetRegionGameStage", None)?
        .ok_or_else(|| err("GetGameStage", "the region has no GetRegionGameStage"))?;
    let (stage, awesome) = (read(vm, mission, "GameStage"), read(vm, mission, "AwesomeLevel"));
    let r = vm.call(f, Some(region), vec![stage.unwrap_or(Value::Int(0)), awesome.unwrap_or(Value::Int(0)), Value::Bool(false)])?;
    if let Some(v) = r.outs.first() {
        write(vm, mission, "GameStage", v.clone())?;
    }
    if let Some(v) = r.outs.get(1) {
        write(vm, mission, "AwesomeLevel", v.clone())?;
    }
    Ok(int_of(read(vm, mission, "GameStage")))
}

fn reward(vm: &Vm, mission: ObjRef, alt: bool, what: &str) -> Result<Value, VmError> {
    read(vm, mission, if alt { "AlternativeReward" } else { "Reward" })
        .filter(|v| v.as_struct().is_some())
        .ok_or_else(|| err(what, "the mission has no reward data"))
}

/// One `AttributeInitializationData` evaluated with `source` and the mission as the override source.
fn evaluate(vm: &mut Vm, data: &Value, source: Option<ObjRef>, mission: ObjRef, what: &str) -> Result<f32, VmError> {
    let init = ow_attr::eval::init_data(&vm.space, data).map_err(|e| err(what, e.to_string()))?;
    let sys = vm.attrs.clone();
    Ok(sys.evaluate_init(&init, source, Some(mission), &mut EvalCx::new(vm))?)
}

/// The world's mission tracker.
fn tracker(vm: &Vm) -> Option<ObjRef> {
    let wi = vm.service::<ow_world::actors::Actors>()?.try_borrow().ok()?.world_info()?;
    let gri = obj(vm, wi, "GRI")?;
    obj(vm, gri, "MissionTracker")
}

/// The mission's optional objectives that are complete (module notes), in `ObjectiveDefs` order.
fn complete_optional(vm: &mut Vm, mission: ObjRef) -> Vec<ObjRef> {
    let objectives: Vec<ObjRef> = match read(vm, mission, "ObjectiveDefs") {
        Some(Value::Array(a)) => a.iter().filter_map(|v| if let Value::Object(Some(o)) = v { Some(*o) } else { None }).collect(),
        _ => return Vec::new(),
    };
    let record = tracker(vm).and_then(|t| match read(vm, t, "MissionList") {
        Some(Value::Array(l)) => {
            l.iter().find(|r| matches!(struct_get(vm, r, "MissionDef"), Some(Value::Object(Some(m))) if m == mission)).cloned()
        }
        _ => None,
    });
    let Some(record) = record else { return Vec::new() };
    if int_of(struct_get(vm, &record, "Status")) > 5 {
        return Vec::new();
    }
    let progress: Vec<i32> = match struct_get(vm, &record, "ObjectivesProgress") {
        Some(Value::Array(a)) => a.iter().map(|v| int_of(Some(v.clone()))).collect(),
        _ => Vec::new(),
    };
    let mut out = Vec::new();
    for (i, o) in objectives.into_iter().enumerate() {
        let _ = vm.defs.ensure_loaded(&mut vm.space, o);
        if !flag(vm, o, "bObjectiveIsOptional") {
            continue;
        }
        if flag(vm, o, "bRememberItemsWithinObjective") {
            vm.log.push(
                "MissionDefinition rewards: an optional objective that remembers items counts as not complete (its \
                 progress translation is not read; decision 2026-12-16-02)"
                    .to_string(),
            );
            continue;
        }
        if progress.get(i).is_some_and(|&p| p == int_of(read(vm, o, "ObjectiveCount"))) {
            out.push(o);
        }
    }
    out
}

fn currency_reward(vm: &mut Vm, mission: ObjRef, wpc: Option<ObjRef>, alt: bool) -> Result<i32, VmError> {
    const WHAT: &str = "GetCurrencyReward";
    let r = reward(vm, mission, alt, WHAT)?;
    let kind = int_of(struct_get(vm, &r, "CurrencyRewardType"));
    // Credits: the globals' `MissionCreditRewardFormula` times the reward's multiplier (both evaluated with the
    // controller and the mission), truncated.
    let formula = if kind == 0 {
        game_stage(vm, mission)?;
        let g = super::movies::globals_definition(vm).ok_or_else(|| err(WHAT, "no globals definition"))?;
        let _ = vm.defs.ensure_loaded(&mut vm.space, g);
        let f = read(vm, g, "MissionCreditRewardFormula").ok_or_else(|| err(WHAT, "no MissionCreditRewardFormula"))?;
        Some(evaluate(vm, &f, wpc, mission, WHAT)?)
    } else {
        None
    };
    let main = struct_get(vm, &r, if kind == 0 { "CreditRewardMultiplier" } else { "OtherCurrencyReward" })
        .ok_or_else(|| err(WHAT, "the reward has no currency value"))?;
    let v = evaluate(vm, &main, wpc, mission, WHAT)?;
    let mut total = (formula.map_or(v, |f| f * v)) as i32;
    if matches!(read(vm, mission, "ObjectiveDefs"), Some(Value::Array(a)) if !a.is_empty()) && tracker(vm).is_none() {
        // The executable answers 0 for a mission with objectives when the world has no mission tracker.
        return Ok(0);
    }
    for o in complete_optional(vm, mission) {
        if int_of(read(vm, o, "OptionalCurrencyRewardType")) != kind {
            continue;
        }
        let name = if kind == 0 { "OptionalCreditRewardMultiplier" } else { "OptionalOtherCurrencyReward" };
        if let Some(v) = read(vm, o, name) {
            let x = evaluate(vm, &v, wpc, mission, WHAT)?;
            total = total.wrapping_add((formula.map_or(x, |f| f * x)) as i32);
        }
    }
    Ok(total)
}

fn experience_reward(vm: &mut Vm, mission: ObjRef, wpc: Option<ObjRef>, alt: bool) -> Result<i32, VmError> {
    const WHAT: &str = "GetExperienceReward";
    let r = reward(vm, mission, alt, WHAT)?;
    let pct = struct_get(vm, &r, "ExperienceRewardPercentage").ok_or_else(|| err(WHAT, "no ExperienceRewardPercentage"))?;
    let pct = ow_attr::eval::init_data(&vm.space, &pct).map_err(|e| err(WHAT, e.to_string()))?;
    let mut optional = Vec::new();
    for o in complete_optional(vm, mission) {
        if let Some(v) = read(vm, o, "OptionalExperienceRewardPercentage") {
            optional.push(ow_attr::eval::init_data(&vm.space, &v).map_err(|e| err(WHAT, e.to_string()))?);
        }
    }
    let stage = game_stage(vm, mission)?;
    let pri = wpc.and_then(|w| obj(vm, w, "PlayerReplicationInfo"));
    // The controller's `GetCurrentPlaythrough()` (decision 2026-12-17-02; the replication info's copy is never set).
    let playthrough = match wpc {
        Some(w) => ow_world::world::mission_numbers::current_playthrough(vm, w)?,
        None => 0,
    };
    let level = pri.map_or(1, |p| int_of(read(vm, p, "ExpLevel")));
    let playthrough = ow_balance::types::Playthrough::from_index(playthrough).map_err(|e| err(WHAT, e.to_string()))?;
    let path = ow_core::ObjectPath::parse(ow_mission::bridge::CURVE_PATH).map_err(|e| err(WHAT, e.to_string()))?;
    let found = vm.defs.find(&mut vm.space, &path);
    vm.log.extend(vm.defs.take_log());
    let Ok(Some(curve)) = found else { return Err(err(WHAT, "the experience curve is not in the install")) };
    let _ = vm.defs.ensure_loaded(&mut vm.space, curve);
    let x = ow_balance::xp::MissionXp::new(ow_balance::types::GameStage(stage), pct, wpc, playthrough, ow_balance::types::ExpLevel::new(level))
        .with_optional(optional);
    let sys = vm.attrs.clone();
    ow_balance::xp::mission_xp(&sys, &mut EvalCx::new(vm), curve, &x).map_err(|e| match e {
        ow_balance::types::BalanceError::NotYet(n) => n.into(),
        other => err(WHAT, other.to_string()),
    })
}

fn is_a(vm: &mut Vm, o: ObjRef, class: &str) -> bool {
    let Ok(c) = vm.find_class(class) else { return false };
    vm.space.heap.get(o).is_ok_and(|x| vm.space.classes.is_child_of(x.class, c))
}

fn load(vm: &mut Vm, o: ObjRef) {
    let _ = vm.defs.ensure_loaded(&mut vm.space, o);
}

/// A part's `Rarity`, evaluated (0 when it has none or does not evaluate).
fn part_rarity(vm: &mut Vm, part: ObjRef) -> i32 {
    load(vm, part);
    let Some(data) = read(vm, part, "Rarity") else { return 0 };
    let Ok(init) = ow_attr::eval::init_data(&vm.space, &data) else { return 0 };
    let sys = vm.attrs.clone();
    match sys.evaluate_init(&init, Some(part), None, &mut EvalCx::new(vm)) {
        Ok(x) if x.is_finite() => x.trunc() as i32,
        _ => 0,
    }
}

/// The first part of `parts` whose rarity passes `keep`, as that rarity; 0 when none.
fn first_rarity(vm: &mut Vm, parts: &[ObjRef], keep: impl Fn(i32) -> bool) -> i32 {
    for &p in parts {
        let r = part_rarity(vm, p);
        if keep(r) {
            return r;
        }
    }
    0
}

fn slot_parts(slots: &[(String, Vec<ow_inventory::random_parts::Entry>)], slot: &str) -> Vec<ObjRef> {
    slots.iter().find(|(n, _)| n == slot).map(|(_, e)| e.iter().map(|e| e.part).collect()).unwrap_or_default()
}

fn list_parts(vm: &mut Vm, list: Option<ObjRef>) -> Vec<ObjRef> {
    let Some(list) = list else { return Vec::new() };
    load(vm, list);
    match read(vm, list, "WeightedParts") {
        Some(Value::Array(a)) => a.iter().filter_map(|e| match struct_get(vm, e, "Part") {
            Some(Value::Object(Some(p))) => Some(p),
            _ => None,
        }).collect(),
        _ => Vec::new(),
    }
}

/// The balance's collections along its `BaseDefinition` chain, leaf first.
fn chain_collections(vm: &mut Vm, balance: ObjRef) -> Vec<ObjRef> {
    let mut out = Vec::new();
    let mut cursor = Some(balance);
    let mut seen = std::collections::HashSet::new();
    while let Some(b) = cursor {
        if !seen.insert(b) {
            break;
        }
        load(vm, b);
        for n in ["WeaponPartListCollection", "PartListCollection", "ItemPartListCollection"] {
            if let Some(c) = obj(vm, b, n) {
                load(vm, c);
                out.push(c);
                break;
            }
        }
        cursor = obj(vm, b, "BaseDefinition");
    }
    out
}

/// One balance's presentation entry (module notes), or None.
fn presentation_of(vm: &mut Vm, balance: ObjRef) -> Option<(ObjRef, u8)> {
    load(vm, balance);
    let collections = chain_collections(vm, balance);
    let weapon = collections.iter().any(|&c| is_a(vm, c, "WillowGame.WeaponPartListCollectionDefinition"));
    let item = !weapon && collections.iter().any(|&c| is_a(vm, c, "WillowGame.ItemPartListCollectionDefinition"));
    let associated = if collections.is_empty() {
        obj(vm, balance, "InventoryDefinition")
    } else {
        collections.iter().find_map(|&c| obj(vm, c, "AssociatedWeaponType").or_else(|| obj(vm, c, "AssociatedItem")))
    };
    let associated = associated?;
    load(vm, associated);
    let presentation = obj(vm, associated, "Presentation")?;
    let mut report = ow_inventory::random_parts::PartsReport::default();
    let rarity = if weapon {
        let slots = ow_inventory::random_parts::merged_slots(vm, ow_inventory::random_parts::Kind::Weapon, None, Some(balance), None, &mut report);
        let barrel = slot_parts(&slots, "Barrel");
        let body = slot_parts(&slots, "Body");
        let a = first_rarity(vm, &barrel, |r| r as u8 != 0) as u8;
        let b = first_rarity(vm, &body, |r| r as u8 != 0) as u8;
        a.wrapping_add(b)
    } else {
        let mut r = 0;
        if item {
            let slots = ow_inventory::random_parts::merged_slots(vm, ow_inventory::random_parts::Kind::Item, None, Some(balance), None, &mut report);
            for slot in ["Material", "Alpha", "Beta", "Gamma", "Delta", "Epsilon", "Zeta", "Eta", "Theta"] {
                let parts = slot_parts(&slots, slot);
                r = first_rarity(vm, &parts, |r| (1..8).contains(&r));
                if r != 0 {
                    break;
                }
            }
        }
        if r == 0
            && let Some(def) = obj(vm, balance, "InventoryDefinition")
            && is_a(vm, def, "WillowGame.ItemDefinition")
        {
            load(vm, def);
            for slot in ["Material", "Alpha", "Beta", "Gamma", "Delta", "Epsilon", "Zeta", "Eta", "Theta"] {
                let list = obj(vm, def, &format!("{slot}Parts"));
                let parts = list_parts(vm, list);
                r = first_rarity(vm, &parts, |r| (1..8).contains(&r));
                if r != 0 {
                    break;
                }
            }
            if r == 0
                && let Some(data) = read(vm, def, "BaseRarity")
                && let Ok(init) = ow_attr::eval::init_data(&vm.space, &data)
            {
                let sys = vm.attrs.clone();
                if let Ok(x) = sys.evaluate_init(&init, Some(def), None, &mut EvalCx::new(vm))
                    && x.is_finite()
                    && (x.trunc() as i32) < 8
                {
                    r = x.trunc() as i32;
                }
            }
        }
        r as u8
    };
    Some((presentation, rarity))
}

/// The pool's balance by first entries (module notes).
fn pool_balance(vm: &mut Vm, pool: ObjRef) -> Option<ObjRef> {
    let first = |vm: &mut Vm, p: ObjRef| -> Option<Value> {
        load(vm, p);
        match read(vm, p, "BalancedItems") {
            Some(Value::Array(a)) => a.first().cloned(),
            _ => None,
        }
    };
    let mut entry = first(vm, pool)?;
    for _ in 0..64 {
        let next = match struct_get(vm, &entry, "ItmPoolDefinition") {
            Some(Value::Object(Some(p))) => p,
            _ => break,
        };
        match first(vm, next) {
            Some(e) => entry = e,
            None => break,
        }
    }
    match struct_get(vm, &entry, "InvBalanceDefinition") {
        Some(Value::Object(Some(b))) => Some(b),
        _ => None,
    }
}

fn reward_presentations(vm: &mut Vm, mission: ObjRef, alt: bool) -> Result<Vec<(ObjRef, u8)>, VmError> {
    let r = reward(vm, mission, alt, "GetMissionRewardPresentation")?;
    let mut out = Vec::new();
    if let Some(Value::Array(items)) = struct_get(vm, &r, "RewardItems") {
        for v in items.iter() {
            if let Value::Object(Some(b)) = v
                && let Some(p) = presentation_of(vm, *b)
            {
                out.push(p);
            }
        }
    }
    if let Some(Value::Array(pools)) = struct_get(vm, &r, "RewardItemPools") {
        let pools: Vec<ObjRef> = pools.iter().filter_map(|v| if let Value::Object(Some(p)) = v { Some(*p) } else { None }).collect();
        if pools.is_empty() {
            return Ok(out);
        }
        let stage = game_stage(vm, mission)?;
        for pool in pools {
            load(vm, pool);
            let bound = |vm: &mut Vm, name: &str| -> i32 {
                let Some(attr) = obj(vm, pool, name) else { return 0 };
                let sys = vm.attrs.clone();
                sys.value_from_context(attr, Some(mission), &mut EvalCx::new(vm)).map_or(0, |x| x as i32)
            };
            let (min, max) = (bound(vm, "MinGameStageRequirement"), bound(vm, "MaxGameStageRequirement"));
            if (min == 0 || min <= stage) && (max == 0 || stage <= max)
                && let Some(b) = pool_balance(vm, pool)
                && let Some(p) = presentation_of(vm, b)
            {
                out.push(p);
            }
        }
    }
    Ok(out)
}

pub fn register(vm: &mut Vm) -> Result<(), VmError> {
    // GetObjectiveIndex(Objective) (decision 2026-12-17-02, read in the executable): the objective's index in
    // `ObjectiveDefs`, -1 when absent.
    bind_fn(vm, &format!("{M}GetObjectiveIndex"), |c| {
        let o = ow_combat::hit::arg_object(c, 0).ok().flatten();
        let Some(m) = mission(c) else { return Ok(Value::Int(-1)) };
        let Some(o) = o else { return Ok(Value::Int(-1)) };
        Ok(Value::Int(match read(c.vm, m, "ObjectiveDefs") {
            Some(Value::Array(a)) => a.iter().position(|v| matches!(v, Value::Object(Some(x)) if *x == o)).map_or(-1, |i| i as i32),
            _ => -1,
        }))
    })?;
    bind_fn(vm, &format!("{M}GetMissionRewardPresentation"), |c| {
        let alt = arg_bool(c, 1);
        let Some(m) = mission(c) else { return Ok(Value::None) };
        let mut list = match c.arg(0)? {
            Value::Array(a) => a.as_ref().clone(),
            _ => Vec::new(),
        };
        let entries = reward_presentations(c.vm, m, alt)?;
        let ty = c
            .vm
            .space
            .classes
            .struct_by_path("WillowGame.IMission.MissionRewardPresentationData")
            .ok_or_else(|| err("GetMissionRewardPresentation", "no MissionRewardPresentationData struct"))?;
        let kind = ow_object::layout::PropKind::Struct(ty);
        for (p, rarity) in entries {
            if let Some(v) = super::saves::build_struct(
                c.vm,
                &kind,
                &[("PresentationDefinition", Value::Object(Some(p))), ("Rarity", Value::Byte(rarity))],
            ) {
                list.push(v);
            }
        }
        c.set_out(0, Value::array(list))?;
        Ok(Value::None)
    })?;
    bind_fn(vm, &format!("{M}GetGameStage"), |c| {
        let Some(m) = mission(c) else { return Ok(Value::Int(0)) };
        Ok(Value::Int(game_stage(c.vm, m)?))
    })?;
    bind_fn(vm, &format!("{M}GetCurrencyRewardType"), |c| {
        let alt = arg_bool(c, 0);
        let Some(m) = mission(c) else { return Ok(Value::Byte(0)) };
        let r = reward(c.vm, m, alt, "GetCurrencyRewardType")?;
        Ok(Value::Byte(u8::try_from(int_of(struct_get(c.vm, &r, "CurrencyRewardType"))).unwrap_or(0)))
    })?;
    bind_fn(vm, &format!("{M}GetCurrencyReward"), |c| {
        let (wpc, alt) = (ow_combat::hit::arg_object(c, 0).ok().flatten(), arg_bool(c, 1));
        let Some(m) = mission(c) else { return Ok(Value::Int(0)) };
        Ok(Value::Int(currency_reward(c.vm, m, wpc, alt)?))
    })?;
    bind_fn(vm, &format!("{M}GetExperienceReward"), |c| {
        let (wpc, alt) = (ow_combat::hit::arg_object(c, 0).ok().flatten(), arg_bool(c, 1));
        let Some(m) = mission(c) else { return Ok(Value::Int(0)) };
        Ok(Value::Int(experience_reward(c.vm, m, wpc, alt)?))
    })?;
    Ok(())
}
