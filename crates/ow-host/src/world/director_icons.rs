//! BL2_MMO fork (decision 2026-12-18-04; AI-assisted, Claude Code). The mission tracker's director icons
//! (`MissionTracker.IconHelper_Directors`, 14 entries of `Director`, `Location`, `ActionableMissionDefinition`,
//! `bHasMoreActionableMissions`, `bBegins`, `bEnds`), which the minimap and the map page show as new-mission and
//! turn-in icons, and the directors' own `GetAllDirectorData` and `GetMissionDirectorLocation`.
//!
//! Own words from the executable (the tracker's per-director icon update; the interactive object's and AI pawn's
//! `IMissionDirector` sides):
//! - A director's data is its directives definition's `MissionDirectives` (an interactive object's `Directives`, an AI
//!   pawn's `MissionDirectives`); its location is its `Location`.
//! - An entry: the director, its location, no actionable mission and no flags to start with. When the tracked mission
//!   (`ActiveMission`) is one the director ends, and it stands at status 2 or 3 and is not blocked, the entry stays
//!   so (the tracked mission's turn-in shows as its waypoint instead). Otherwise, for each of the director's missions:
//!   - it **begins** when the entry begins it, its status is NotStarted (0) or Failed (5), or Complete (4) and the
//!     mission `bRepeatable`, its dependencies are met (every one of `Dependencies` Complete, and no
//!     `ObjectiveDependency`), and it is not blocked;
//!   - it **ends** when the entry ends it, its status is 2 or 3, it is not blocked, and the entry's `BranchEnding`
//!     matches the mission's completed branch (0 needs none);
//!   - "not blocked": the tracker's `GlobalMissionBlocker` is None or this mission, and the mission is not in
//!     `BlockedMissions`.
//!   The first mission that begins becomes the actionable one; a later one sets `bHasMoreActionableMissions`. A mission
//!   that ends takes the actionable place over one that only begins (with `bHasMoreActionableMissions`), and a second
//!   one that ends sets `bHasMoreActionableMissions` too.
//!
//! Host stand-ins (UNVERIFIED): the game updates an entry at the director's events (registration, status changes); the
//! host rebuilds all of them, in `MissionDirectors` order, when a reader asks (`refresh`). An objective dependency
//! counts as not met, and a branch-specific ending (`BranchEnding` other than 0) as not matching: the completed branch
//! (`GetCompletedBranch`) is not ported.

use ow_object::ids::ObjRef;
use ow_object::value::Value;
use ow_vm::api::Vm;
use ow_vm::error::VmError;

use super::controller::record_status;
use super::saves::{read, struct_get};

const ENTRIES: usize = 14;

fn obj(v: Option<Value>) -> Option<ObjRef> {
    match v {
        Some(Value::Object(o)) | Some(Value::Interface(o)) => o,
        _ => None,
    }
}

fn flag(v: Option<Value>) -> bool {
    matches!(v, Some(Value::Bool(true)))
}

fn load(vm: &mut Vm, o: ObjRef) {
    if vm.defs.is_unloaded(&vm.space, o) {
        let _ = vm.defs.ensure_loaded(&mut vm.space, o);
        let log = vm.defs.take_log();
        vm.log.extend(log);
    }
}

fn is_a(vm: &Vm, o: ObjRef, class: &str) -> bool {
    let (Some(c), Ok(x)) = (vm.space.classes.by_path(class), vm.space.heap.get(o)) else { return false };
    vm.space.classes.is_child_of(x.class, c)
}

/// A director's `MissionDirectorData` list (module notes); empty for another class.
pub fn director_data(vm: &mut Vm, director: ObjRef) -> Vec<Value> {
    let field = if is_a(vm, director, "WillowGame.WillowInteractiveObject") {
        "Directives"
    } else if is_a(vm, director, "WillowGame.WillowAIPawn") {
        "MissionDirectives"
    } else {
        return Vec::new();
    };
    let Some(def) = obj(read(vm, director, field)) else { return Vec::new() };
    load(vm, def);
    match read(vm, def, "MissionDirectives") {
        Some(Value::Array(a)) => a.to_vec(),
        _ => Vec::new(),
    }
}

fn blocked(vm: &Vm, tracker: ObjRef, mission: ObjRef) -> bool {
    if let Some(b) = obj(read(vm, tracker, "GlobalMissionBlocker"))
        && b != mission
    {
        return true;
    }
    match read(vm, tracker, "BlockedMissions") {
        Some(Value::Array(a)) => a.iter().any(|e| {
            let Value::Struct(s) = e else { return false };
            matches!(s.fields.first(), Some(Value::Object(Some(m))) if *m == mission)
        }),
        _ => false,
    }
}

fn dependencies_met(vm: &mut Vm, tracker: ObjRef, mission: ObjRef) -> bool {
    if let Some(Value::Struct(dep)) = read(vm, mission, "ObjectiveDependency")
        && dep.fields.iter().any(|v| matches!(v, Value::Object(Some(_))))
    {
        return false;
    }
    let deps: Vec<ObjRef> = match read(vm, mission, "Dependencies") {
        Some(Value::Array(a)) => a.iter().filter_map(|v| obj(Some(v.clone()))).collect(),
        _ => Vec::new(),
    };
    deps.into_iter().all(|d| record_status(vm, tracker, d) == 4)
}

/// One director's entry: (actionable mission, more actionable, begins, ends).
fn entry(vm: &mut Vm, tracker: ObjRef, director: ObjRef) -> (Option<ObjRef>, bool, bool, bool) {
    let data = director_data(vm, director);
    let rows: Vec<(ObjRef, bool, bool, u8)> = data
        .iter()
        .filter_map(|d| {
            let m = obj(struct_get(vm, d, "MissionDefinition"))?;
            let branch = match struct_get(vm, d, "BranchEnding") {
                Some(Value::Byte(b)) => b,
                _ => 0,
            };
            Some((m, flag(struct_get(vm, d, "bBeginsMission")), flag(struct_get(vm, d, "bEndsMission")), branch))
        })
        .collect();
    let active = obj(read(vm, tracker, "ActiveMission"));
    if let Some(active) = active
        && rows.iter().any(|&(m, _, ends, branch)| m == active && ends && branch == 0)
        && matches!(record_status(vm, tracker, active), 2 | 3)
        && !blocked(vm, tracker, active)
    {
        return (None, false, false, false);
    }
    let mut checked = Vec::new();
    for (m, begins, ends, branch) in rows {
        load(vm, m);
        let status = record_status(vm, tracker, m);
        let starts = begins && {
            let repeatable = flag(read(vm, m, "bRepeatable"));
            (status == 0 || status == 5 || (status == 4 && repeatable))
                && dependencies_met(vm, tracker, m)
                && !blocked(vm, tracker, m)
        };
        let finishes = ends && matches!(status, 2 | 3) && !blocked(vm, tracker, m) && branch == 0;
        checked.push((m, starts, finishes));
    }
    fold(&checked)
}

/// The entry's (actionable, more, begins, ends) from each mission's (mission, begins now, ends now), in order (module
/// notes).
pub fn fold<T: Copy>(rows: &[(T, bool, bool)]) -> (Option<T>, bool, bool, bool) {
    let (mut actionable, mut more, mut begins_any, mut ends_any) = (None, false, false, false);
    for &(m, starts, finishes) in rows {
        let mut takes_over = false;
        if starts {
            begins_any = true;
        }
        if finishes {
            takes_over = actionable.is_some() && !ends_any;
            ends_any = true;
        }
        if starts || finishes {
            if actionable.is_some() && !takes_over {
                more = true;
            } else {
                actionable = Some(m);
                more |= takes_over;
            }
        }
    }
    (actionable, more, begins_any, ends_any)
}

#[cfg(test)]
mod tests {
    use super::fold;

    #[test]
    fn a_turn_in_takes_the_place_of_a_new_mission() {
        assert_eq!(fold(&[(1, true, false)]), (Some(1), false, true, false));
        assert_eq!(fold(&[(1, true, false), (2, true, false)]), (Some(1), true, true, false));
        assert_eq!(fold(&[(1, true, false), (2, false, true)]), (Some(2), true, true, true));
        assert_eq!(fold(&[(1, false, true), (2, false, true)]), (Some(1), true, false, true));
        assert_eq!(fold::<u8>(&[(1, false, false)]), (None, false, false, false));
    }
}

/// Rebuilds the tracker's `IconHelper_Directors` (module notes). Nothing without a tracker.
pub fn refresh(vm: &mut Vm) -> Result<(), VmError> {
    let Some(gri) = super::waypoint_slots::game_replication_info(vm) else { return Ok(()) };
    let Some(tracker) = obj(read(vm, gri, "MissionTracker")) else { return Ok(()) };
    let Some(kind) = super::saves::prop_kind(vm, tracker, "IconHelper_Directors") else { return Ok(()) };
    let directors: Vec<ObjRef> = match read(vm, tracker, "MissionDirectors") {
        Some(Value::Array(a)) => a.iter().filter_map(|v| obj(Some(v.clone()))).collect(),
        _ => Vec::new(),
    };
    let mut out = Vec::with_capacity(ENTRIES);
    for d in directors.into_iter().take(ENTRIES) {
        if ow_world::actors::is_destroyed(&vm.space, d).unwrap_or(true) {
            continue;
        }
        let (actionable, more, begins, ends) = entry(vm, tracker, d);
        let location = read(vm, d, "Location").unwrap_or(Value::None);
        let fields = [
            ("Director", Value::Interface(Some(d))),
            ("Location", location),
            ("ActionableMissionDefinition", Value::Object(actionable)),
            ("bHasMoreActionableMissions", Value::Bool(more)),
            ("bBegins", Value::Bool(begins)),
            ("bEnds", Value::Bool(ends)),
        ];
        if let Some(v) = super::saves::build_struct(vm, &kind, &fields) {
            out.push(v);
        }
    }
    while out.len() < ENTRIES {
        match super::saves::build_struct(vm, &kind, &[]) {
            Some(v) => out.push(v),
            None => break,
        }
    }
    super::saves::write_elements(vm, tracker, "IconHelper_Directors", &out)
}

/// Binds the directors' `GetAllDirectorData()` and `GetMissionDirectorLocation()` for interactive objects and AI pawns
/// (module notes).
pub fn register(vm: &mut Vm) -> Result<(), VmError> {
    for class in ["WillowGame.WillowInteractiveObject", "WillowGame.WillowAIPawn"] {
        ow_combat::hit::bind_fn(vm, &format!("{class}.GetAllDirectorData"), |c| {
            let Some(me) = c.this else { return Ok(Value::array(Vec::new())) };
            Ok(Value::array(director_data(c.vm, me)))
        })?;
        ow_combat::hit::bind_fn(vm, &format!("{class}.GetMissionDirectorLocation"), |c| {
            let Some(me) = c.this else { return Ok(Value::None) };
            Ok(read(c.vm, me, "Location").unwrap_or(Value::None))
        })?;
    }
    Ok(())
}
