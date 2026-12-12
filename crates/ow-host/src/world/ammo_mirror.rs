//! BL2_MMO fork (AI-assisted, Claude Code; decision 2026-12-12-08): the play side's ammo, mirrored into the game.
//!
//! The play mode runs the held gun and the grenades from its own ammo pools (`crate::loadout`, `crate::melee`), built
//! in the loadout's VM. The game's own pools are the local player controller's (`ResourcePoolManager`), which the
//! inventory's ammo panel reads (`AmmoPanelGFxObject.SetAmmoCount`: the controller's pool for each ammo resource,
//! current over maximum). Nothing carried the play side's rounds over, so the panel showed the game's pool (0 for a
//! fresh character) while the HUD showed the play gun's.
//!
//! Each tick the play side sends `(resource path, GetAmmoCount)` for every pool it owns; here each count is written
//! into the controller's pool whose definition's `Resource` has that path, through the pool native's own
//! `SetCurrentValue` rule (`ow_world::pools::set_current`), and only when it differs. The play side stays the one that
//! spends and refills; the game's pool follows it. A host bridge between two copies, not a game rule.
//!
//! Not done: the other way round (a game script that changes a pool, such as an ammo pickup handled by the game, is
//! not carried back to the play gun).

use ow_object::ids::{ObjRef, PropAddr};
use ow_object::value::Value;
use ow_vm::api::Vm;

/// Writes each `(resource path, count)` into the local player controller's pool of that resource (module notes).
pub fn apply(vm: &mut Vm, ammo: &[(String, i32)]) {
    let Some(manager) = controller_manager(vm) else { return };
    let Ok(pools) = ow_world::pools::pools_of(&vm.space, manager) else { return };
    for (_, pool) in pools {
        let Some(resource) = resource_path(vm, pool) else { continue };
        let Some((_, count)) = ammo.iter().find(|(r, _)| r.eq_ignore_ascii_case(&resource)) else { continue };
        let current = match read(vm, pool, "CurrentValue") {
            Some(Value::Float(f)) => f,
            _ => continue,
        };
        let want = *count as f32;
        if (current - want).abs() >= 0.5 {
            let _ = ow_world::pools::set_current(vm, pool, want);
        }
    }
}

fn read(vm: &Vm, o: ObjRef, name: &str) -> Option<Value> {
    let class = vm.space.heap.get(o).ok()?.class;
    let p = vm.space.prop(class, name)?;
    vm.space.read(o, PropAddr::scalar(p)).ok().cloned()
}

/// The local player controller's `ResourcePoolManager`.
fn controller_manager(vm: &Vm) -> Option<ObjRef> {
    let (pc, _) = super::player_pawn(vm)?;
    match read(vm, pc, "ResourcePoolManager")? {
        Value::Object(Some(m)) => Some(m),
        _ => None,
    }
}

/// The path of `pool`'s definition's `Resource`.
fn resource_path(vm: &Vm, pool: ObjRef) -> Option<String> {
    let Value::Object(Some(def)) = read(vm, pool, "Definition")? else { return None };
    let Value::Object(Some(res)) = read(vm, def, "Resource")? else { return None };
    ow_vm::path_name::path_name(vm, res).ok()
}
