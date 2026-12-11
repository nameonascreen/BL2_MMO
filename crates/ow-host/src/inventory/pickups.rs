//! Lane R11-INVENTORY (BL2_MMO fork, AI-assisted, Claude Code). The world's dropped pickups in play: the pickups the
//! game's script spawned (a drop from the menu: `ServerThrowInventory` -> `TossSpecificItem` -> `DropFrom` ->
//! `CreatePickup`), read each world tick and drawn by the play drawer with the dropped weapon's own gun (the loadout's
//! view model of the same identity, `crate::weapon::view::ViewModel::prepare_gun_in_world`). Decision:
//! [`crate::inventory::RECORD_R11`].
//!
//! **What is read** ([`scan`]): every live actor of the world whose class is on `Engine.DroppedPickup`'s chain, with
//! its `Location`, `Rotation`, its `Inventory` and that inventory's identity (`world_items::key_of_weapon`; an item
//! that is not a weapon gets no key and is listed but not drawn: the fork has no item mesh drawer). The world thread
//! publishes it ([`published`]).
//!
//! **Where it lies.** The script starts the toss with `SetPhysics(PHYS_Falling)` and a velocity; the world does not
//! step that physics, so [`settle`] follows the flight once (a host stand-in, below). The drawer then places the gun
//! on the floor below the pickup's location (a trace down through the
//! world thread's snapshot of play's level collision, [`floor_below`]): a host stand-in for the fall, UNVERIFIED (the game's falling and
//! rigid-body settle are native and not read). The pickup actor's own location is left as the world has it.

use std::sync::Mutex;

use ow_object::ids::ObjRef;
use ow_object::value::Value;
use ow_vm::api::Vm;

use super::world_items::{field, object, read};

/// One dropped pickup as plain data (it crosses to the play thread).
#[derive(Debug, Clone, PartialEq)]
pub struct WorldPickup {
    /// The pickup's class path.
    pub class: String,
    pub location: [f32; 3],
    /// Pitch, yaw, roll (unreal units).
    pub rotation: [i32; 3],
    /// The dropped weapon's identity (as `world_items::key_of_weapon`), None for an item that is not a weapon.
    pub key: Option<String>,
    /// The inventory's class path, or "None".
    pub inventory: String,
    /// The item's definition (`DefinitionData.ItemDefinition`) for an item that is not a weapon, as an object path;
    /// empty when there is none (for the report and the item drawer).
    pub definition: String,
    /// The item's own mesh (`WillowItem.Mesh`, set by `InitMeshes`) for an item that is not a weapon: the mesh
    /// object's path, and whether it is a static mesh (else skeletal); None when there is none.
    pub mesh: Option<(String, bool)>,
    /// The pickup actor's `bHidden`.
    pub hidden: bool,
    /// The floor below the pickup (a straight trace down [`FLOOR_REACH`] through play's level collision snapshot),
    /// None when nothing is hit or there is no snapshot.
    pub floor: Option<f32>,
    /// `Physics` (the enum byte) and `Velocity`, for the report.
    pub physics: u8,
    pub velocity: [f32; 3],
}

/// How far down the floor is looked for, uu (host choice).
pub const FLOOR_REACH: f64 = 4096.0;

fn floor_under(at: [f32; 3]) -> Option<f32> {
    let world = crate::world::damage::level_collision()?;
    let ray = crate::movement::collide::Shape::Cylinder { radius: 0.0, half_height: 0.0 };
    let from = at.map(f64::from);
    let hit = world.trace(&ray, from, [from[0], from[1], from[2] - FLOOR_REACH]);
    hit.blocked().then_some(hit.end[2] as f32)
}

static PUBLISHED: Mutex<(u64, Vec<WorldPickup>)> = Mutex::new((0, Vec::new()));

/// The pickups at the last world tick, and how many scans changed the list.
pub fn published() -> (u64, Vec<WorldPickup>) {
    PUBLISHED.lock().map(|g| g.clone()).unwrap_or_default()
}

fn vector(vm: &Vm, v: &Value) -> Option<[f32; 3]> {
    let f = |n: &str| match field(vm, v, n) {
        Some(Value::Float(x)) => Some(x),
        _ => None,
    };
    Some([f("X")?, f("Y")?, f("Z")?])
}

fn rotator(vm: &Vm, v: &Value) -> [i32; 3] {
    let i = |n: &str| match field(vm, v, n) {
        Some(Value::Int(x)) => x,
        _ => 0,
    };
    [i("Pitch"), i("Yaw"), i("Roll")]
}

/// The live dropped pickups of the world (module documentation).
pub fn scan(vm: &mut Vm) -> Vec<WorldPickup> {
    let Ok(Some(dropped)) = vm.find_class_if_present("Engine.DroppedPickup") else { return Vec::new() };
    let actors: Vec<ObjRef> = match vm.service::<ow_world::actors::Actors>() {
        Some(a) => match a.try_borrow() {
            Ok(a) => a.list().to_vec(),
            Err(_) => return Vec::new(),
        },
        None => return Vec::new(),
    };
    let mut out = Vec::new();
    for a in actors {
        if ow_world::actors::is_destroyed(&vm.space, a).unwrap_or(true) {
            continue;
        }
        let Ok(class) = vm.space.heap.get(a).map(|x| x.class) else { continue };
        if !vm.space.classes.is_child_of(class, dropped) {
            continue;
        }
        let Some(location) = read(vm, a, "Location").and_then(|v| vector(vm, &v)) else { continue };
        let rotation = read(vm, a, "Rotation").map_or([0; 3], |v| rotator(vm, &v));
        let inv = object(vm, a, "Inventory");
        let key = inv.and_then(|i| {
            let weapon = vm.space.classes.by_path("WillowGame.WillowWeapon")?;
            let c = vm.space.heap.get(i).ok()?.class;
            vm.space.classes.is_child_of(c, weapon).then(|| super::world_items::key_of_weapon(vm, i)).flatten()
        });
        let definition = if key.is_none()
            && let Some(i) = inv
            && let Some(data) = read(vm, i, "DefinitionData")
            && let Some(Value::Object(Some(d))) = field(vm, &data, "ItemDefinition")
        {
            ow_attr::eval::object_path(&vm.space, d)
        } else {
            String::new()
        };
        let mesh = if key.is_none()
            && let Some(i) = inv
            && let Some(Value::Object(Some(c))) = read(vm, i, "Mesh")
        {
            match (read(vm, c, "StaticMesh"), read(vm, c, "SkeletalMesh")) {
                (Some(Value::Object(Some(m))), _) => Some((crate::population::world::path_of(vm, m), true)),
                (_, Some(Value::Object(Some(m)))) => Some((crate::population::world::path_of(vm, m), false)),
                _ => None,
            }
        } else {
            None
        };
        out.push(WorldPickup {
            definition,
            mesh,
            hidden: matches!(read(vm, a, "bHidden"), Some(Value::Bool(true))),
            class: ow_attr::eval::class_path(&vm.space, a),
            location,
            rotation,
            key,
            inventory: inv.map_or_else(|| "None".into(), |i| ow_attr::eval::class_path(&vm.space, i)),
            floor: floor_under(location),
            physics: match read(vm, a, "Physics") {
                Some(Value::Byte(b)) => b,
                _ => 0,
            },
            velocity: read(vm, a, "Velocity").and_then(|v| vector(vm, &v)).unwrap_or([0.0; 3]),
        });
    }
    out
}

/// The pickups [`settle`] has landed (each once).
static SETTLED: Mutex<Vec<ObjRef>> = Mutex::new(Vec::new());

/// The longest flight [`settle`] follows, s, and its step (host choices).
const FLIGHT_SECONDS: f64 = 10.0;
const FLIGHT_STEP: f64 = 1.0 / 60.0;

/// Where a toss from `from` at `velocity` under `gravity` (uu/s^2, negative down) first meets `blocked`'s geometry:
/// the straight segments of the flight, `FLIGHT_STEP` apart, traced in turn; None when nothing is met within
/// `FLIGHT_SECONDS`. `blocked(a, b)` answers the end point of a hit between `a` and `b`, if any.
pub fn landing(from: [f64; 3], velocity: [f64; 3], gravity: f64, blocked: &mut dyn FnMut([f64; 3], [f64; 3]) -> Option<[f64; 3]>) -> Option<[f64; 3]> {
    let (mut p, mut v) = (from, velocity);
    let mut t = 0.0;
    while t < FLIGHT_SECONDS {
        v[2] += gravity * FLIGHT_STEP;
        let next = [p[0] + v[0] * FLIGHT_STEP, p[1] + v[1] * FLIGHT_STEP, p[2] + v[2] * FLIGHT_STEP];
        if let Some(hit) = blocked(p, next) {
            return Some(hit);
        }
        p = next;
        t += FLIGHT_STEP;
    }
    None
}

/// **The fall, a host stand-in** (UNVERIFIED): the script starts a dropped pickup with `SetPhysics(PHYS_Falling)` and a
/// `Velocity` (then rigid-body physics when the pickup uses it), but the world does not step the falling or rigid-body physics of an actor that is not the player's pawn (its actor
/// tick refuses it, as for the placed AI pawns). So once, for each pickup in `PHYS_Falling` or `PHYS_RigidBody` with a non-zero velocity (a toss; a placed pickup at rest
/// is left alone), the flight
/// is followed here through play's level collision snapshot under the world's `GravityZ` (the actor's `WorldInfo`; its
/// `DefaultGravityZ` when `GravityZ` is not set; neither: nothing done), and the pickup's `Location` is written to where it meets the geometry, raised by its
/// cylinder's `CollisionHeight` when it has one, and its `Velocity` zeroed. Its `Physics` is left as the script set
/// it, and no `Landed` or `HitWall` event is sent (the game's are native, not read). Returns a line per landing.
fn settle(vm: &mut Vm) -> Vec<String> {
    let Some(world) = crate::world::damage::level_collision() else { return Vec::new() };
    let Ok(Some(dropped)) = vm.find_class_if_present("Engine.DroppedPickup") else { return Vec::new() };
    let actors: Vec<ObjRef> = match vm.service::<ow_world::actors::Actors>().and_then(|a| a.try_borrow().ok().map(|a| a.list().to_vec())) {
        Some(a) => a,
        None => return Vec::new(),
    };
    let mut lines = Vec::new();
    for a in actors {
        if ow_world::actors::is_destroyed(&vm.space, a).unwrap_or(true) {
            continue;
        }
        let Ok(class) = vm.space.heap.get(a).map(|x| x.class) else { continue };
        if !vm.space.classes.is_child_of(class, dropped) || SETTLED.lock().map(|g| g.contains(&a)).unwrap_or(true) {
            continue;
        }
        // PHYS_Falling (2), or PHYS_RigidBody (10), which the pickup's own set-up switches a toss to when it uses
        // rigid-body physics (`bUseRBPhysics`); the world steps neither for it.
        if !matches!(read(vm, a, "Physics"), Some(Value::Byte(2 | 10))) {
            continue;
        }
        let (Some(at), Some(vel)) = (read(vm, a, "Location").and_then(|v| vector(vm, &v)), read(vm, a, "Velocity").and_then(|v| vector(vm, &v))) else {
            continue;
        };
        // Only a toss (a velocity): a placed pickup at rest is left where the level put it.
        if vel.iter().all(|v| *v == 0.0) {
            continue;
        }
        // The world's `GravityZ`, else its `DefaultGravityZ` (the value the engine starts `GravityZ` from; public UE3).
        let gravity = object(vm, a, "WorldInfo").and_then(|w| {
            ["GravityZ", "DefaultGravityZ"].iter().find_map(|n| match read(vm, w, n) {
                Some(Value::Float(g)) if g.is_finite() && g < 0.0 => Some((f64::from(g), *n)),
                _ => None,
            })
        });
        let Some((gravity, gravity_name)) = gravity else {
            if let Ok(mut g) = SETTLED.lock() {
                g.push(a);
            }
            lines.push("pickup fall (host stand-in): the world's GravityZ and DefaultGravityZ are not negative; left where it is".into());
            continue;
        };
        let ray = crate::movement::collide::Shape::Cylinder { radius: 0.0, half_height: 0.0 };
        let mut blocked = |p: [f64; 3], q: [f64; 3]| {
            let hit = world.trace(&ray, p, q);
            hit.blocked().then_some(hit.end)
        };
        if let Ok(mut g) = SETTLED.lock() {
            g.push(a);
        }
        let Some(land) = landing(at.map(f64::from), vel.map(f64::from), gravity, &mut blocked) else {
            lines.push(format!("pickup fall (host stand-in): no landing within {FLIGHT_SECONDS} s from ({:.0}, {:.0}, {:.0}); left where it is", at[0], at[1], at[2]));
            continue;
        };
        let half = object(vm, a, "CylinderComponent").and_then(|c| match read(vm, c, "CollisionHeight") {
            Some(Value::Float(h)) if h.is_finite() && h > 0.0 => Some(f64::from(h)),
            _ => None,
        });
        let target = [land[0], land[1], land[2] + half.unwrap_or(0.0)];
        let mut loc = read(vm, a, "Location").unwrap_or(Value::None);
        let mut zero = read(vm, a, "Velocity").unwrap_or(Value::None);
        let ok = ["X", "Y", "Z"].iter().enumerate().all(|(i, n)| {
            super::world_items::set_field(vm, &mut loc, n, Value::Float(target[i] as f32)).is_ok()
                && super::world_items::set_field(vm, &mut zero, n, Value::Float(0.0)).is_ok()
        });
        if ok && super::world_items::write(vm, a, "Location", loc).is_ok() && super::world_items::write(vm, a, "Velocity", zero).is_ok() {
            lines.push(format!(
                "pickup fall (host stand-in): from ({:.0}, {:.0}, {:.0}) at velocity ({:.0}, {:.0}, {:.0}), gravity {gravity:.0} ({gravity_name}): landed at ({:.0}, {:.0}, {:.0})",
                at[0], at[1], at[2], vel[0], vel[1], vel[2], target[0], target[1], target[2]
            ));
        }
    }
    lines
}

/// One world tick: lands new tosses ([`settle`]), scans and publishes; returns lines for the report (a landing, and
/// the list when it changed).
pub fn tick(vm: &mut Vm) -> Vec<String> {
    let mut lines = settle(vm);
    lines.extend(publish_scan(vm));
    lines
}

fn publish_scan(vm: &mut Vm) -> Option<String> {
    let now = scan(vm);
    let mut g = PUBLISHED.lock().ok()?;
    if g.1 == now {
        return None;
    }
    g.0 += 1;
    g.1 = now.clone();
    Some(if now.is_empty() {
        "world pickups: none".to_string()
    } else {
        format!(
            "world pickups: {}",
            now.iter()
                .map(|p| format!(
                    "{} holding {}{} at ({:.0}, {:.0}, {:.0}), floor {}, physics {}, velocity ({:.0}, {:.0}, {:.0}){}",
                    p.class,
                    p.inventory,
                    match (&p.definition, &p.mesh) {
                        (d, _) if d.is_empty() => String::new(),
                        (d, Some((m, st))) => format!(" ({d}, {} mesh {m})", if *st { "static" } else { "skeletal" }),
                        (d, None) => format!(" ({d}, no mesh)"),
                    },
                    p.location[0],
                    p.location[1],
                    p.location[2],
                    p.floor.map_or_else(|| "not found".to_string(), |z| format!("{z:.0}")),
                    p.physics,
                    p.velocity[0],
                    p.velocity[1],
                    p.velocity[2],
                    if p.key.is_some() { " (a weapon: drawn with its gun)" } else { " (not a weapon: not drawn)" }
                ))
                .collect::<Vec<_>>()
                .join("; ")
        )
    })
}

/// Where a pickup at `at` is drawn: on the floor `floor` found below it (the caller's trace), lifted by `lift` (half
/// the gun's height, so it lies on the floor), else where the world has it (module documentation).
pub fn floor_below(at: [f32; 3], floor: Option<f32>, lift: f32) -> [f32; 3] {
    match floor {
        Some(z) if z <= at[2] => [at[0], at[1], z + lift],
        _ => at,
    }
}

/// The world placement of a gun whose bind-pose bounds are `lo`..`hi`, lying at `at` (its box's bottom centre there),
/// turned by `yaw` (unreal units) about the vertical. Host presentation, UNVERIFIED.
pub fn gun_placement(lo: [f32; 3], hi: [f32; 3], at: [f32; 3], yaw: i32) -> Option<crate::frame::Mat4> {
    use crate::frame::{Placement, ToEngine, rotator_axes};
    let rotation = ow_core::units::Rotator::new(0, yaw, 0);
    let axes = rotator_axes(rotation);
    let m = [(f64::from(lo[0]) + f64::from(hi[0])) / 2.0, (f64::from(lo[1]) + f64::from(hi[1])) / 2.0, f64::from(lo[2])];
    let origin: [f32; 3] = [0, 1, 2].map(|i| (f64::from(at[i]) - (0..3).map(|k| axes[k][i] * m[k]).sum::<f64>()) as f32);
    Some(Placement::new(origin, rotation, 1.0, [1.0; 3]).affine()?.to_engine())
}

/// Pickups drawn so far, by key (the first draw of each is logged once).
static DRAWN: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Prepares the gun of each published pickup that holds one of the loadout's weapons (its view model found by
/// `crate::inventory::sync::id_of_key` among `views`; the held view model, `held_id`, is never taken, as its buffers
/// are the first-person draw's) at its place on the floor, and returns them for the scene's world-object pass.
pub fn prepare_guns<'a>(
    queue: &wgpu::Queue,
    encoder: &mut wgpu::CommandEncoder,
    vp: &crate::frame::Mat4,
    lighting: &crate::render::Lighting,
    held_id: u8,
    views: &'a mut [(u8, Option<crate::weapon::view::ViewModel>)],
) -> Vec<&'a crate::weapon::view::ViewModel> {
    let (_, pickups) = published();
    let mut ready = Vec::new();
    for p in &pickups {
        let Some(key) = &p.key else { continue };
        let Some(id) = super::sync::id_of_key(key) else { continue };
        if id == held_id || ready.contains(&id) {
            continue;
        }
        let Some(view) = views.iter_mut().find(|(i, _)| *i == id).and_then(|(_, v)| v.as_mut()) else { continue };
        let Some((lo, hi)) = view.gun_bounds() else { continue };
        let at = floor_below(p.location, p.floor, 0.0);
        let Some(place) = gun_placement(lo, hi, at, p.rotation[1]) else { continue };
        match view.prepare_gun_in_world(queue, encoder, &place, vp, lighting) {
            Ok(true) => {
                ready.push(id);
                if let Ok(mut d) = DRAWN.lock()
                    && !d.contains(key)
                {
                    d.push(key.clone());
                    println!(
                        "inventory (R11-INVENTORY) pickup drawn: {} (view model {id}) at ({:.0}, {:.0}, {:.0}) {}",
                        p.inventory,
                        at[0],
                        at[1],
                        at[2],
                        if p.floor.is_some() { "on the floor below the world's location" } else { "at the world's location (no floor found)" }
                    );
                }
            }
            Ok(false) => {}
            Err(e) => println!("inventory (R11-INVENTORY) pickup not drawn: {e}"),
        }
    }
    let views: &'a [(u8, Option<crate::weapon::view::ViewModel>)] = views;
    views.iter().filter(|(i, _)| ready.contains(i)).filter_map(|(_, v)| v.as_ref()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pickup_lies_on_the_floor_below_it_or_stays() {
        assert_eq!(floor_below([1.0, 2.0, 100.0], Some(10.0), 3.0), [1.0, 2.0, 13.0]);
        assert_eq!(floor_below([1.0, 2.0, 100.0], None, 3.0), [1.0, 2.0, 100.0]);
        assert_eq!(floor_below([1.0, 2.0, 100.0], Some(120.0), 3.0), [1.0, 2.0, 100.0], "a floor above is not taken");
    }

    #[test]
    fn a_toss_lands_where_its_flight_first_meets_the_floor() {
        // A floor at z = 0: thrown forward at 100 uu/s from z = 50 under -1000 uu/s^2; it lands ahead, on the floor.
        let mut floor = |a: [f64; 3], b: [f64; 3]| (b[2] <= 0.0).then(|| {
            let t = a[2] / (a[2] - b[2]);
            [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, 0.0]
        });
        let land = landing([0.0, 0.0, 50.0], [100.0, 0.0, 0.0], -1000.0, &mut floor).unwrap();
        assert!(land[2].abs() < 1e-9 && (land[0] - 31.6).abs() < 1.5, "{land:?}");
        // Nothing to meet: none.
        assert_eq!(landing([0.0; 3], [0.0; 3], -1000.0, &mut |_, _| None), None);
    }

    #[test]
    fn a_gun_box_bottom_centre_lands_on_the_spot() {
        let m = gun_placement([-10.0, -2.0, -3.0], [30.0, 2.0, 5.0], [100.0, 200.0, 50.0], 0).unwrap();
        // The box's bottom centre (10, 0, -3) in the gun's frame goes to the spot.
        let p = m.apply([10.0, 0.0, -3.0, 1.0]);
        let q = crate::frame::position_from_engine([p[0], p[1], p[2]]);
        for (a, b) in q.iter().zip([100.0, 200.0, 50.0]) {
            assert!((a - b).abs() < 1e-3, "{q:?}");
        }
    }
}
