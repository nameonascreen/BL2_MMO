//! Owner: BL2_MMO fork. `RegionDefinition.GetRegionGameStage(out int GameStage, out int AwesomeLevel, optional bool)`
//! bound in the live world, over upstream's port of the routine (`ow_balance::stage::region_game_stage`,
//! NATIVE_PROGRESSION.md section 2, "Region game stage"), which only the offline balance world called. AI-assisted
//! (Claude Code, BL2_MMO fork).
//!
//! The routine's inputs, as read here from the live world (each UNVERIFIED where the record is silent):
//! - the region: the call's `self`;
//! - the playthrough: the local controller's `GetCurrentPlaythrough()` (the world replication info's
//!   `CurrentPlaythrough`; decision 2026-12-17-02, was the player replication info's copy, which nothing sets);
//! - the player level: the replication info's `ExpLevel` when the local controller has a `Pawn`, else none (the
//!   record: "with no local player pawn it is `min`"); that the replication info's level is the pawn's is the offline
//!   world's same UNVERIFIED stand-in;
//! - the completed missions: the controller's `MissionPlaythroughs[playthrough].MissionList` entries whose `Status` is
//!   Complete (4);
//! - the stored stages: one [`RegionStages`] per run, a host service (the record stores them on the player controller;
//!   the host keeps them beside it, so they are not saved).
//!
//! The answer goes to the two out parameters (the awesome level only where the routine read one; the port leaves a
//! computed stage's awesome level unread, so that argument keeps its value). The return value, whose meaning no record
//! gives, is the declared type's answer for "found": true for a bool, the stage for an int (UNVERIFIED). A routine
//! gap (UVHM, a DLC region) is returned as the routine's `NotYet`, so the caller's stop names it.

use std::cell::RefCell;
use std::rc::Rc;

use ow_attr::api::EvalCx;
use ow_balance::stage::{RegionQuery, RegionStages, region_game_stage};
use ow_balance::types::{BalanceError, ExpLevel, Playthrough};
use ow_object::ids::ObjRef;
use ow_object::layout::PropKind;
use ow_object::value::Value;
use ow_vm::api::{NativeCall, Vm};
use ow_vm::error::VmError;

/// The region stages of this run's local player (module documentation).
#[derive(Default)]
pub struct HostRegionStages(pub RegionStages);

const NATIVES: [&str; 2] =
    ["WillowGame.WillowRegionDefinition.GetRegionGameStage", "GearboxFramework.RegionDefinition.GetRegionGameStage"];

pub fn register(vm: &mut Vm) -> Result<(), VmError> {
    if vm.service::<HostRegionStages>().is_none() {
        vm.add_service(HostRegionStages::default())?;
    }
    for path in NATIVES {
        ow_combat::hit::bind_fn(vm, path, get_region_game_stage)?;
    }
    Ok(())
}

fn balance_error(e: BalanceError) -> VmError {
    match e {
        BalanceError::NotYet(n) => n.into(),
        other => VmError::Script { function: "RegionDefinition.GetRegionGameStage".to_string(), message: other.to_string() },
    }
}

fn read(vm: &Vm, o: ObjRef, name: &str) -> Option<Value> {
    let class = vm.space.heap.get(o).ok()?.class;
    let p = vm.space.prop(class, name)?;
    vm.space.read(o, ow_object::ids::PropAddr::scalar(p)).ok().cloned()
}

fn int(v: Option<Value>) -> Option<i32> {
    match v? {
        Value::Int(i) => Some(i),
        Value::Byte(b) => Some(i32::from(b)),
        _ => None,
    }
}

fn struct_field(vm: &Vm, v: &Value, name: &str) -> Option<Value> {
    let Value::Struct(sv) = v else { return None };
    let layout = vm.space.classes.struct_layout(sv.ty)?;
    let (slot, _) = layout.fields().find(|(_, d)| vm.space.names.text(d.name).eq_ignore_ascii_case(name))?;
    sv.fields.get(slot as usize).cloned()
}

/// The missions the controller holds as Complete (4) in playthrough `pt`.
fn completed_missions(vm: &Vm, controller: ObjRef, pt: usize) -> Vec<ObjRef> {
    let Some(Value::Array(all)) = read(vm, controller, "MissionPlaythroughs") else { return Vec::new() };
    let Some(record) = all.get(pt) else { return Vec::new() };
    let Some(Value::Array(list)) = struct_field(vm, record, "MissionList") else { return Vec::new() };
    list.iter()
        .filter(|r| int(struct_field(vm, r, "Status")) == Some(4))
        .filter_map(|r| match struct_field(vm, r, "MissionDef") {
            Some(Value::Object(Some(d))) => Some(d),
            _ => None,
        })
        .collect()
}

fn get_region_game_stage(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let Some(region) = c.this else { return Ok(Value::None) };
    let controller = c.vm.service::<ow_world::actors::Actors>().and_then(|a| a.try_borrow().ok()?.local_players().first().copied());
    let pri = controller.and_then(|pc| match read(c.vm, pc, "PlayerReplicationInfo") {
        Some(Value::Object(Some(p))) => Some(p),
        _ => None,
    });
    // BL2_MMO fork (decision 2026-12-17-02): the playthrough as the controller's `GetCurrentPlaythrough()` answers it
    // (the world's replication info's `CurrentPlaythrough`); the player replication info's own copy is never set by
    // the script, and its native update was not read (UNVERIFIED).
    let pt_index = match controller {
        Some(pc) => ow_world::world::mission_numbers::current_playthrough(c.vm, pc)?,
        None => 0,
    };
    let playthrough = Playthrough::from_index(pt_index).map_err(balance_error)?;
    let has_pawn = controller.is_some_and(|pc| matches!(read(c.vm, pc, "Pawn"), Some(Value::Object(Some(_)))));
    let player_level = if has_pawn { pri.and_then(|p| int(read(c.vm, p, "ExpLevel"))).map(ExpLevel::new) } else { None };
    let completed = controller.map(|pc| completed_missions(c.vm, pc, usize::from(playthrough.index()))).unwrap_or_default();
    // The globals object's `TheGlobalsDefinition` (`GD_Globals.General.Globals` in the game's data).
    let globals_object =
        c.vm.service::<ow_world::query::WorldQuery>().and_then(|q| q.try_borrow().ok().and_then(|q| q.globals()));
    let Some(Value::Object(Some(globals))) = globals_object.and_then(|g| read(c.vm, g, "TheGlobalsDefinition")) else {
        return Err(VmError::Script {
            function: "RegionDefinition.GetRegionGameStage".to_string(),
            message: "no globals definition".to_string(),
        });
    };
    let service: Rc<RefCell<HostRegionStages>> = match c.vm.service::<HostRegionStages>() {
        Some(s) => s,
        None => c.vm.add_service(HostRegionStages::default())?,
    };
    let mut stages = std::mem::take(&mut service.borrow_mut().0);
    let q = RegionQuery::new(region, playthrough, player_level, &completed, controller);
    let sys = c.vm.attrs.clone();
    let result = region_game_stage(&sys, &mut EvalCx::new(c.vm), globals, &mut stages, &q);
    service.borrow_mut().0 = stages;
    let stage = result.map_err(balance_error)?;
    if c.arg_count() > 0 {
        c.set_out(0, Value::Int(stage.stage.0))?;
    }
    if let Some(awesome) = stage.awesome
        && c.arg_count() > 1
    {
        c.set_out(1, Value::Int(awesome.get()))?;
    }
    let kind = c.vm.function(c.function).and_then(|d| d.result.as_ref()).map(|r| r.kind.clone());
    Ok(match kind {
        Some(PropKind::Bool) => Value::Bool(true),
        Some(PropKind::Int) => Value::Int(stage.stage.0),
        Some(k) => c.vm.space.classes.zero_value(&k),
        None => Value::None,
    })
}
