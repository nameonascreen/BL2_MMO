//! BL2_MMO fork (decision 2026-12-17-01; AI-assisted, Claude Code). The tracked mission's waypoint slots on the game
//! replication info: `WillowGameReplicationInfo.ActiveWaypoints` (6 point slots: `WaypointLocation`, `WaypointActor`,
//! `WaypointObjective`, `bCanTransition`) and `ActiveAreaWaypoints` (4 area slots: `WaypointLocation`,
//! `WaypointRadius`, `WaypointActor`, `WaypointObjective`), which the map page and the HUD read.
//!
//! Which registered components of the tracker's tracked mission (`ActiveMission`) are shown, by class (read in the
//! executable; the objective rule as `docs/verification/NATIVE_OBJECTIVE_TRIGGERS.md`, "MissionTracker.RegisterWaypoint"):
//! - a `MissionObjectiveWaypointComponent`: while the mission is not Complete (status 4) unless `bRepeatable`, its
//!   linked objective is updatable (`IsMissionObjectiveActive`) and, when it lists set restrictions, one of them is
//!   active (`IsObjectiveSetActive`);
//! - a `MissionDirectiveWaypointComponent` (a mission director's turn-in marker): while its `LinkedMission`'s status is
//!   2 or 3 and its `BranchEnding` is 0 (a branch-specific one would compare `GetCompletedBranch`, not ported: hidden);
//! - another class: not shown (counted).
//!
//! The game keeps the slots on `WillowGameInfo` (6 point records of actor, objective and component list; 4 area records
//! of actor, radius and objective) and they reach the replication info's arrays. A point slot is per actor: its
//! objective is its first objective component's (None for a turn-in marker alone); an objective component with
//! `WaypointRadius` > 0 takes an area slot instead. A marker that stays shown keeps its slot; a new one takes the first
//! free slot; overflow is not shown.
//!
//! Host stand-ins (UNVERIFIED): the game refreshes the components at the tracker's events (objective updates, set
//! advances, clears, status changes and a change of tracked mission) and keeps the slots in step; the host recomputes
//! the slots when a reader asks (`refresh`), from the same predicate. `bCanTransition` (a waypoint toward another level)
//! is left false. The location is the owner's at refresh time.

use ow_object::ids::ObjRef;
use ow_object::value::Value;
use ow_vm::api::Vm;
use ow_vm::error::VmError;

use super::controller::{MissionWaypoints, record_status};
use super::saves::{read, struct_get, struct_set};
use super::skill_tree_ui::call;

pub const POINT_SLOTS: usize = 6;
pub const AREA_SLOTS: usize = 4;

fn obj(v: Option<Value>) -> Option<ObjRef> {
    match v {
        Some(Value::Object(o)) => o,
        _ => None,
    }
}

/// The world's game replication info.
pub fn game_replication_info(vm: &Vm) -> Option<ObjRef> {
    let wi = vm.service::<ow_world::actors::Actors>()?.try_borrow().ok()?.world_info()?;
    obj(read(vm, wi, "GRI"))
}

/// What a registered component asks for, by its class (module notes): None when it is not shown.
enum Want {
    /// An objective's marker: its owner, objective and radius (> 0 for an area slot).
    Objective(ObjRef, ObjRef, i32),
    /// A mission director's turn-in marker: its owner.
    Directive(ObjRef),
}

fn is_a(vm: &mut Vm, o: ObjRef, class: &str) -> bool {
    let Ok(c) = vm.find_class(class) else { return false };
    vm.space.heap.get(o).is_ok_and(|x| vm.space.classes.is_child_of(x.class, c))
}

fn want(vm: &mut Vm, tracker: ObjRef, mission: ObjRef, component: ObjRef) -> Result<Option<Want>, VmError> {
    let Some(owner) = obj(read(vm, component, "Owner")) else {
        super::saves::note(vm, "waypoints: a registered waypoint component has no owner");
        return Ok(None);
    };
    if is_a(vm, component, "WillowGame.MissionDirectiveWaypointComponent") {
        let linked = obj(read(vm, component, "LinkedMission")).unwrap_or(mission);
        let status = record_status(vm, tracker, linked);
        if status != 2 && status != 3 {
            return Ok(None);
        }
        let branch = match read(vm, component, "BranchEnding") {
            Some(Value::Byte(b)) => b,
            _ => 0,
        };
        if branch != 0 {
            // `GetCompletedBranch` (branching objective sets) is not ported: a branch-specific marker stays hidden.
            super::saves::note(vm, "waypoints: a branch-specific turn-in marker (GetCompletedBranch not ported)");
            return Ok(None);
        }
        return Ok(Some(Want::Directive(owner)));
    }
    if !is_a(vm, component, "WillowGame.MissionObjectiveWaypointComponent") {
        super::saves::note(vm, "waypoints: a waypoint component of another class (not shown)");
        return Ok(None);
    }
    let repeatable = matches!(read(vm, mission, "bRepeatable"), Some(Value::Bool(true)));
    if record_status(vm, tracker, mission) == 4 && !repeatable {
        return Ok(None);
    }
    let Some(info) = read(vm, component, "WaypointInfo") else { return Ok(None) };
    let Some(objective) = obj(struct_get(vm, &info, "LinkedObjective")) else { return Ok(None) };
    if !matches!(call(vm, tracker, "IsMissionObjectiveActive", vec![Value::Object(Some(objective))])?, Value::Bool(true))
    {
        return Ok(None);
    }
    let sets: Vec<ObjRef> = match struct_get(vm, &info, "ObjectiveSetRestrictions") {
        Some(Value::Array(a)) => a.iter().filter_map(|v| obj(Some(v.clone()))).collect(),
        _ => Vec::new(),
    };
    let mut ok = sets.is_empty();
    for s in sets {
        if matches!(call(vm, tracker, "IsObjectiveSetActive", vec![Value::Object(Some(s))])?, Value::Bool(true)) {
            ok = true;
            break;
        }
    }
    if !ok {
        return Ok(None);
    }
    let radius = match read(vm, component, "WaypointRadius") {
        Some(Value::Int(r)) => r,
        _ => 0,
    };
    Ok(Some(Want::Objective(owner, objective, radius)))
}

fn held(vm: &Vm, list: &[Value], actor: ObjRef) -> Option<usize> {
    list.iter().position(|v| obj(struct_get(vm, v, "WaypointActor")) == Some(actor))
}

fn slot_array(vm: &Vm, gri: ObjRef, name: &str) -> Vec<Value> {
    super::saves::read_elements(vm, gri, name)
}

/// A slot's contents: the actor, the objective (None for a turn-in marker) and the radius.
type Slot = Option<(ObjRef, Option<ObjRef>, i32)>;

/// Recomputes the slots (module notes). Does nothing without a replication info or tracker.
pub fn refresh(vm: &mut Vm) -> Result<(), VmError> {
    let Some(gri) = game_replication_info(vm) else { return Ok(()) };
    let Some(tracker) = obj(read(vm, gri, "MissionTracker")) else { return Ok(()) };
    let mut point: Vec<Slot> = vec![None; POINT_SLOTS];
    let mut area: Vec<Slot> = vec![None; AREA_SLOTS];
    let old_points = slot_array(vm, gri, "ActiveWaypoints");
    let old_areas = slot_array(vm, gri, "ActiveAreaWaypoints");
    let mut registered = Vec::new();
    if let Some(mission) = obj(read(vm, tracker, "ActiveMission"))
        && let Some(cell) = vm.service::<MissionWaypoints>()
    {
        let list = cell.borrow().0.get(&(tracker, mission)).cloned().unwrap_or_default();
        registered.extend(list.into_iter().map(|c| (mission, c)));
    }
    // Point markers share a slot per actor; the slot's objective is its first objective component's.
    let mut points_wanted: Vec<(ObjRef, Option<ObjRef>)> = Vec::new();
    let mut areas_wanted: Vec<(ObjRef, ObjRef, i32)> = Vec::new();
    for (mission, c) in registered {
        match want(vm, tracker, mission, c)? {
            Some(Want::Objective(actor, objective, radius)) if radius > 0 => areas_wanted.push((actor, objective, radius)),
            Some(Want::Objective(actor, objective, _)) => match points_wanted.iter_mut().find(|p| p.0 == actor) {
                Some(p) if p.1.is_none() => p.1 = Some(objective),
                Some(_) => {}
                None => points_wanted.push((actor, Some(objective))),
            },
            Some(Want::Directive(actor)) => {
                if !points_wanted.iter().any(|p| p.0 == actor) {
                    points_wanted.push((actor, None));
                }
            }
            None => {}
        }
    }
    let mut pending: Vec<(bool, ObjRef, Option<ObjRef>, i32)> = Vec::new();
    for (actor, objective) in points_wanted {
        match held(vm, &old_points, actor) {
            Some(i) if i < point.len() && point[i].is_none() => point[i] = Some((actor, objective, 0)),
            _ => pending.push((false, actor, objective, 0)),
        }
    }
    for (actor, objective, radius) in areas_wanted {
        match held(vm, &old_areas, actor) {
            Some(i) if i < area.len() && area[i].is_none() => area[i] = Some((actor, Some(objective), radius)),
            _ => pending.push((true, actor, Some(objective), radius)),
        }
    }
    for (is_area, actor, objective, radius) in pending {
        let slots = if is_area { &mut area } else { &mut point };
        match slots.iter_mut().find(|s| s.is_none()) {
            Some(s) => *s = Some((actor, objective, radius)),
            None => super::saves::note(vm, "waypoints: slot overflow (not shown)"),
        }
    }
    write_slots(vm, gri, "ActiveWaypoints", &old_points, &point, false)?;
    write_slots(vm, gri, "ActiveAreaWaypoints", &old_areas, &area, true)
}

fn write_slots(
    vm: &mut Vm,
    gri: ObjRef,
    name: &str,
    old: &[Value],
    slots: &[Slot],
    is_area: bool,
) -> Result<(), VmError> {
    let mut out = Vec::with_capacity(slots.len());
    for (i, s) in slots.iter().enumerate() {
        let Some(base) = old.get(i).cloned() else { continue };
        let (loc_actor, objective, radius) = match s {
            Some((a, o, r)) => (Some(*a), *o, *r),
            None => (None, None, 0),
        };
        let mut v = base;
        let loc = loc_actor.and_then(|a| read(vm, a, "Location"));
        if let Some(mut l) = struct_get(vm, &v, "WaypointLocation") {
            for f in ["X", "Y", "Z"] {
                let x = match &loc {
                    Some(p) => match struct_get(vm, p, f) {
                        Some(Value::Float(x)) => x,
                        _ => 0.0,
                    },
                    None => 0.0,
                };
                l = struct_set(vm, &l, f, Value::Float(x));
            }
            v = struct_set(vm, &v, "WaypointLocation", l);
        }
        v = struct_set(vm, &v, "WaypointActor", Value::Object(loc_actor));
        v = struct_set(vm, &v, "WaypointObjective", Value::Object(objective));
        if is_area {
            v = struct_set(vm, &v, "WaypointRadius", Value::Int(radius));
        } else {
            v = struct_set(vm, &v, "bCanTransition", Value::Bool(false));
        }
        out.push(v);
    }
    if out.is_empty() {
        return Ok(());
    }
    super::saves::write_elements(vm, gri, name, &out)
}

/// Slot `i` of `name` (`ActiveWaypoints` or `ActiveAreaWaypoints`): its location, objective and radius.
pub fn slot(vm: &Vm, name: &str, i: usize) -> Option<([f32; 3], Option<ObjRef>, i32)> {
    let gri = game_replication_info(vm)?;
    let list = slot_array(vm, gri, name);
    let v = list.get(i)?;
    let l = struct_get(vm, v, "WaypointLocation")?;
    let mut at = [0.0f32; 3];
    for (k, f) in ["X", "Y", "Z"].iter().enumerate() {
        if let Some(Value::Float(x)) = struct_get(vm, &l, f) {
            at[k] = x;
        }
    }
    let objective = obj(struct_get(vm, v, "WaypointObjective"));
    let radius = match struct_get(vm, v, "WaypointRadius") {
        Some(Value::Int(r)) => r,
        _ => 0,
    };
    Some((at, objective, radius))
}

/// `MissionObjectiveDefinition.GetObjectiveName()` (read in the executable): `ProgressMessage` with its trailing
/// punctuation (each final character the C library counts as punctuation, `iswpunct`) cut off.
pub fn objective_name(vm: &mut Vm, objective: ObjRef) -> String {
    let _ = vm.defs.ensure_loaded(&mut vm.space, objective);
    let text = match read(vm, objective, "ProgressMessage") {
        Some(Value::Str(s)) => s.to_string(),
        _ => String::new(),
    };
    trim_trailing_punctuation(&text).to_string()
}

/// `text` without its trailing punctuation. `iswpunct` in the C locale counts the printable ASCII characters that are
/// not letters, digits or space; a non-ASCII character is counted when it is neither alphanumeric nor white space
/// (UNVERIFIED for those: the game's locale is not read).
fn trim_trailing_punctuation(text: &str) -> &str {
    text.trim_end_matches(|c: char| {
        c.is_ascii_punctuation() || (!c.is_ascii() && !c.is_alphanumeric() && !c.is_whitespace())
    })
}

pub fn register(vm: &mut Vm) -> Result<(), VmError> {
    ow_combat::hit::bind_fn(vm, "WillowGame.MissionObjectiveDefinition.GetObjectiveName", |c| {
        let Some(me) = c.this else { return Ok(Value::string("")) };
        Ok(Value::string(&objective_name(c.vm, me)))
    })
}

#[cfg(test)]
mod tests {
    use super::trim_trailing_punctuation as t;

    #[test]
    fn trailing_punctuation_goes_and_the_rest_stays() {
        assert_eq!(t("Kill the bandits!"), "Kill the bandits");
        assert_eq!(t("Find Roland..."), "Find Roland");
        assert_eq!(t("Talk to Lilith (optional)"), "Talk to Lilith (optional");
        assert_eq!(t("Go to: the dam"), "Go to: the dam");
        assert_eq!(t("Done "), "Done ");
        assert_eq!(t(""), "");
    }
}
