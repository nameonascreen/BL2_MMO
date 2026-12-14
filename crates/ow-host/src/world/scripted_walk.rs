//! BL2_MMO fork (decision 2026-12-13-12): a host stand-in for the AI mind's scripted walk, so that
//! `WillowSeqAct_AIScripted` cutscene moves (Tiny Tina's, Marcus') happen and finish. AI-assisted (Claude Code).
//!
//! The Rust host runs no AI (ROADMAP "No AI runs"). The game walks a scripted pawn with the mind's state
//! `FollowMoveNodes` over the nav mesh. NATIVE_KISMET_MATINEE.md ("State FollowMoveNodes") records the loop. This
//! stand-in follows that loop's order, with straight-line movement in place of path following:
//! 1. **Walk.** While the mind holds a `WillowSeqAct_AIScripted` (decision 2026-12-13-11) and its `ScriptedMoveTarget`
//!    is set, the mind's `Pawn` moves straight toward the target, horizontally. Its height eases to the target's. It
//!    faces along the way. The speed is the pawn's `GroundSpeed` times the node's `AISpeedPercentageHere` when that
//!    is above 0. Stance speeds are data not read.
//! 2. **Arrive.** Arrival is within the node's `PawnArrivalRadius`, or 128 (the recorded default for an actor path)
//!    when it is 0. The node's `SeqEvent_ArrivedAtMoveNode` events (the Kismet events whose `Originator` it is) then
//!    get `CheckActivate(node, pawn)`, the effect of the game's `TriggerEventClass` on the node.
//! 3. **Hold.** The pawn waits out the node's `HoldTime`.
//! 4. **Leave.** The node's `SeqEvent_LeavingMoveNode` events likewise. The next node is a weighted random
//!    pick over the enabled `NextNodes` (NATIVE_AMBIENT_NPC.md's reading of the unread native `GetNextMoveNode`).
//! 5. **End.** With a next node it becomes the `ScriptedMoveTarget`, and the loop goes on. With none, the mind's script
//!    `ClearScriptedMove(false)` runs, which releases the latent action.
//!
//! **Not done:** the node's `Behaviors`, its special moves and perches, `bFaceNodeDirection`'s turn, collision and the
//! nav mesh. Each gap is counted in the run's report. **Every value and rule here is UNVERIFIED in the running game.**

use ow_core::DetMap;
use ow_object::ids::{ObjRef, PropAddr};
use ow_object::value::Value;
use ow_vm::api::Vm;

/// The recorded default arrival radius of an actor path (NATIVE_KISMET_MATINEE.md, `CreateActorPath`).
const DEFAULT_ARRIVAL: f32 = 128.0;

/// One mind's walk.
#[derive(Debug, Clone)]
struct Walk {
    node: ObjRef,
    /// Seconds of `HoldTime` left after arriving; `None` while walking.
    hold: Option<f32>,
}

/// The walks in progress, by mind, and the counts for the report.
#[derive(Debug, Clone, Default)]
pub struct Walks {
    walks: DetMap<ObjRef, Walk>,
    pub arrivals: usize,
    pub ends: usize,
    pub behaviors_skipped: usize,
    pub notes: Vec<String>,
    /// Move-node events to fire, for the Kismet runner: (node, event class, instigator). The runner fires the node's
    /// events of that class through `CheckActivate` (its originator index; `GeneratedEvents` is not filled, see
    /// the decision).
    pub triggers: Vec<(ObjRef, &'static str, ObjRef)>,
}

fn read(vm: &Vm, o: ObjRef, name: &str) -> Option<Value> {
    let class = vm.space.heap.get(o).ok()?.class;
    let p = vm.space.prop(class, name)?;
    vm.space.read(o, PropAddr::scalar(p)).ok().cloned()
}

fn write(vm: &mut Vm, o: ObjRef, name: &str, v: Value) {
    let Ok(class) = vm.space.heap.get(o).map(|h| h.class) else { return };
    if let Some(p) = vm.space.prop(class, name) {
        let _ = vm.space.write(o, PropAddr::scalar(p), v);
    }
}

fn object(vm: &Vm, o: ObjRef, name: &str) -> Option<ObjRef> {
    match read(vm, o, name) {
        Some(Value::Object(x)) => x,
        _ => None,
    }
}

fn float(vm: &Vm, o: ObjRef, name: &str) -> Option<f32> {
    match read(vm, o, name) {
        Some(Value::Float(f)) => Some(f),
        _ => None,
    }
}

fn location(vm: &Vm, o: ObjRef) -> Option<[f32; 3]> {
    let v = read(vm, o, "Location")?;
    let f = |n: &str| match crate::world::field(&vm.space, &v, n) {
        Some(Value::Float(x)) => Some(*x),
        _ => None,
    };
    Some([f("X")?, f("Y")?, f("Z")?])
}

/// `v` with struct fields `names` set to `values`.
fn with_fields(vm: &Vm, v: &Value, names: &[&str], values: &[Value]) -> Option<Value> {
    let s = v.as_struct()?;
    let layout = vm.space.classes.struct_layout(s.ty)?;
    let mut out = s.clone();
    for (name, value) in names.iter().zip(values) {
        let (entry, _) = layout.field(vm.space.names.find(name)?)?;
        *out.fields.get_mut(usize::try_from(entry).ok()?)? = value.clone();
    }
    Some(Value::Struct(std::rc::Rc::new(out)))
}

fn trigger(triggers: &mut Vec<(ObjRef, &'static str, ObjRef)>, node: ObjRef, class: &'static str, instigator: ObjRef) {
    triggers.push((node, class, instigator));
}

/// Step 4's pick: weighted random over the enabled `NextNodes` (a non-positive weight counts as 1).
fn next_node(vm: &mut Vm, node: ObjRef) -> Option<ObjRef> {
    let Some(Value::Array(list)) = read(vm, node, "NextNodes") else { return None };
    let mut options: Vec<(ObjRef, f32)> = Vec::new();
    for entry in list.iter() {
        let Some(Value::Object(Some(n))) = crate::world::field(&vm.space, entry, "Node").cloned() else { continue };
        let _ = vm.defs.ensure_loaded(&mut vm.space, n);
        if matches!(read(vm, n, "bEnabled"), Some(Value::Bool(false))) {
            continue;
        }
        let w = match crate::world::field(&vm.space, entry, "Weight") {
            Some(Value::Float(w)) if *w > 0.0 => *w,
            _ => 1.0,
        };
        options.push((n, w));
    }
    match options.len() {
        0 => None,
        1 => Some(options[0].0),
        _ => {
            use ow_core::rand::ScriptRng;
            let total: f32 = options.iter().map(|o| o.1).sum();
            let mut r = vm.rng.engine_seeded().frand() * total;
            for (n, w) in &options {
                if r < *w {
                    return Some(*n);
                }
                r -= w;
            }
            options.last().map(|o| o.0)
        }
    }
}

impl Walks {
    /// No walk in progress.
    pub fn is_idle(&self) -> bool {
        self.walks.is_empty()
    }

    /// One step of `dt` seconds for each mind in `minds` (the holders of a `WillowSeqAct_AIScripted`).
    pub fn step(&mut self, vm: &mut Vm, minds: &[ObjRef], dt: f32) {
        self.walks.retain(|m, _| minds.contains(m));
        for &mind in minds {
            let Some(target) = object(vm, mind, "ScriptedMoveTarget") else {
                self.walks.remove(&mind);
                continue;
            };
            let Some(pawn) = object(vm, mind, "Pawn") else { continue };
            let _ = vm.defs.ensure_loaded(&mut vm.space, target);
            let walk = self.walks.entry(mind).or_insert(Walk { node: target, hold: None });
            if walk.node != target {
                *walk = Walk { node: target, hold: None };
            }
            let mut walk = walk.clone();
            match walk.hold {
                None => {
                    let (Some(at), Some(goal)) = (location(vm, pawn), location(vm, target)) else { continue };
                    let (dx, dy) = (goal[0] - at[0], goal[1] - at[1]);
                    let dist = ow_core::num::sqrt_f64(f64::from(dx * dx + dy * dy)) as f32;
                    let radius = float(vm, target, "PawnArrivalRadius").filter(|r| *r > 0.0).unwrap_or(DEFAULT_ARRIVAL);
                    if dist <= radius {
                        self.arrivals += 1;
                        if std::env::var_os("OW_WALK_TRACE").is_some() {
                            let next: Vec<String> = match read(vm, target, "NextNodes") {
                                Some(Value::Array(a)) => a.iter().filter_map(|e| match crate::world::field(&vm.space, e, "Node") {
                                    Some(Value::Object(Some(n))) => Some(format!("{n:?}")),
                                    _ => None,
                                }).collect(),
                                _ => Vec::new(),
                            };
                            let events = match read(vm, target, "GeneratedEvents") {
                                Some(Value::Array(a)) => a.len(),
                                _ => 0,
                            };
                            eprintln!("walk: mind {mind:?} pawn {pawn:?} arrived at {target:?} {goal:?} hold {:?} next {next:?} events {events}", float(vm, target, "HoldTime"));
                        }
                        trigger(&mut self.triggers, target, "GearboxFramework.SeqEvent_ArrivedAtMoveNode", pawn);
                        if matches!(read(vm, target, "Behaviors"), Some(Value::Array(a)) if !a.is_empty()) {
                            self.behaviors_skipped += 1;
                        }
                        walk.hold = Some(float(vm, target, "HoldTime").unwrap_or(0.0).max(0.0));
                    } else {
                        let pct = float(vm, target, "AISpeedPercentageHere").filter(|p| *p > 0.0).unwrap_or(1.0);
                        let speed = float(vm, pawn, "GroundSpeed").unwrap_or(0.0) * pct;
                        let stepped = (speed * dt).min(dist);
                        let t = if dist > 0.0 { stepped / dist } else { 1.0 };
                        let new = [at[0] + dx * t, at[1] + dy * t, at[2] + (goal[2] - at[2]) * t];
                        if let Some(loc) = read(vm, pawn, "Location")
                            && let Some(v) = with_fields(vm, &loc, &["X", "Y", "Z"], &new.map(Value::Float))
                        {
                            write(vm, pawn, "Location", v);
                        }
                        let yaw = ow_core::num::round_half_away_f32((ow_core::num::atan2_f64(f64::from(dy), f64::from(dx)) * 32768.0 / std::f64::consts::PI) as f32) as i32;
                        if let Some(rot) = read(vm, pawn, "Rotation")
                            && let Some(v) = with_fields(vm, &rot, &["Yaw"], &[Value::Int(yaw)])
                        {
                            write(vm, pawn, "Rotation", v);
                        }
                    }
                }
                Some(left) => {
                    let left = left - dt;
                    if left > 0.0 {
                        walk.hold = Some(left);
                    } else {
                        trigger(&mut self.triggers, target, "GearboxFramework.SeqEvent_LeavingMoveNode", pawn);
                        match next_node(vm, target) {
                            Some(n) => {
                                write(vm, mind, "ScriptedMoveTarget", Value::Object(Some(n)));
                                walk = Walk { node: n, hold: None };
                            }
                            None => {
                                self.ends += 1;
                                self.walks.remove(&mind);
                                if std::env::var_os("OW_WALK_TRACE").is_some() {
                                    eprintln!("walk: mind {mind:?} ends at {target:?}; ClearScriptedMove");
                                }
                                match ow_world::actors::send_event(vm, mind, "ClearScriptedMove", vec![Value::Bool(false)]) {
                                    Ok(true) => {}
                                    Ok(false) => self.notes.push("ClearScriptedMove: the mind has no such function".to_string()),
                                    Err(e) => self.notes.push(format!("ClearScriptedMove: {}", e.to_string().lines().next().unwrap_or_default())),
                                }
                                continue;
                            }
                        }
                    }
                }
            }
            self.walks.insert(mind, walk);
        }
    }
}
