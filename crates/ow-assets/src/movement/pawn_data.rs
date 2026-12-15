//! Lane R3-MOVE (BL2_MMO fork, AI-assisted, Claude Code): the player's movement numbers read from the installed
//! packages, for the play mode and `--walk`. Decision: `docs/decisions/2026-12/` (R3-MOVE, "Sprint, crouch and
//! jump move the player").
//!
//! **Where each value is read** (`NATIVE_PLAYER_MOVEMENT.md` section 1 names the same objects):
//! - the player class definition ([`MAYA_CLASS`]): `GroundSpeed`, `JumpZ`, `CrouchedPct`, `SprintingPct`,
//!   `SprintSettings` and `PawnArchetypePath`;
//! - the pawn archetype it names: `BaseEyeHeight`, `CrouchHeight`, `CrouchRadius`, `bCanCrouch`, `AccelRate`,
//!   `MaxStepHeight`, `WalkableFloorZ`, and its `CylinderComponent`'s `CollisionRadius` and `CollisionHeight`;
//! - the pawn class's default object (`WillowGame.WillowPlayerPawn`): `BaseEyeHeight`, which `SetBaseEyeheight`
//!   restores on standing up (`default.BaseEyeHeight`);
//! - the sprint definition: its attribute effects on `FootSpeed` of modifier type scale;
//! - the globals (`GD_Globals.General.Globals`): `PlayerAirControl`;
//! - the player input class's default object (`WillowGame.WillowPlayerInput`): `DoubleClickTime`.
//!
//! A value that does not read keeps [`MovementParams::maya`]'s and the report says so. How the class values reach the
//! possessed pawn is native and was not read (section 1, Open): taking the class's `GroundSpeed`, `JumpZ`,
//! `CrouchedPct` and `SprintingPct` over the pawn's own is the record's reading, UNVERIFIED. Every number here is a
//! cooked value, UNVERIFIED as what the running game moves by.

use ow_core::ObjectPath;
use ow_core::fmt::fmt_py_repr;
use ow_defs::DefStore;
use ow_object::heap::ObjectSpace;
use ow_object::value::Value;
use ow_object::ids::ObjRef;

use super::collide::Shape;
use super::mover::MovementParams;
use crate::scene::{read, struct_field};

/// Maya's player class definition (the slice's character).
pub const MAYA_CLASS: &str = "GD_Siren.Character.CharClass_Siren";
/// The globals definition.
pub const GLOBALS: &str = "GD_Globals.General.Globals";
/// The player pawn class and the player input class, for their default objects.
pub const PAWN_CLASS: &str = "WillowGame.WillowPlayerPawn";
pub const INPUT_CLASS: &str = "WillowGame.WillowPlayerInput";
/// The attribute the sprint definition scales the ground speed through (section 2: it resolves to `GroundSpeed`).
pub const FOOT_SPEED: &str = "FootSpeed";

/// The parameters read, with one report line per value.
#[derive(Debug, Clone)]
pub struct PawnData {
    pub params: MovementParams,
    pub lines: Vec<String>,
    /// Values read and values left at the fallback.
    pub read: usize,
    pub missed: usize,
}

fn find(defs: &mut DefStore, space: &mut ObjectSpace, path: &str) -> Result<ObjRef, String> {
    let parsed = ObjectPath::parse(path).map_err(|e| format!("{path}: {e:?}"))?;
    let found = defs.find(space, &parsed).map_err(|e| format!("{path}: {e}"))?;
    let o = found.ok_or_else(|| format!("{path} not found"))?;
    defs.ensure_loaded(space, o).map_err(|e| format!("{path}: {e}"))?;
    Ok(o)
}

fn number(v: Option<&Value>, name: &str) -> Result<f64, String> {
    match v {
        Some(Value::Float(f)) => Ok(f64::from(*f)),
        Some(Value::Int(i)) => Ok(f64::from(*i)),
        Some(v) => Err(format!("{name} is a {}", v.kind_name())),
        None => Err(format!("no {name}")),
    }
}

fn float(space: &ObjectSpace, o: ObjRef, name: &str) -> Result<f64, String> {
    number(read(space, o, name)?, name)
}

fn object(space: &ObjectSpace, o: ObjRef, name: &str) -> Result<Option<ObjRef>, String> {
    match read(space, o, name)? {
        Some(Value::Object(r)) => Ok(*r),
        Some(v) => Err(format!("{name} is a {}", v.kind_name())),
        None => Err(format!("no {name}")),
    }
}

/// An object's path, for the report (`Outer.Name`).
fn path_of(space: &ObjectSpace, o: ObjRef) -> String {
    let mut parts = Vec::new();
    let mut at = Some(o);
    while let Some(r) = at {
        let Ok(obj) = space.heap.get(r) else { break };
        parts.push(space.names.text(obj.name).into_owned());
        at = obj.outer;
        if parts.len() > 64 {
            break;
        }
    }
    parts.reverse();
    parts.join(".")
}

struct Report {
    lines: Vec<String>,
    read: usize,
    missed: usize,
}

impl Report {
    fn take(&mut self, what: &str, from: &str, value: Result<f64, String>, slot: &mut f64) {
        match value {
            Ok(v) if v.is_finite() => {
                self.lines.push(format!("movement data: {what} {} ({from})", fmt_py_repr(v)));
                self.read += 1;
                *slot = v;
            }
            Ok(v) => self.miss(what, &format!("{v} is not finite"), *slot),
            Err(e) => self.miss(what, &e, *slot),
        }
    }

    fn miss(&mut self, what: &str, why: &str, kept: f64) {
        self.lines.push(format!("movement data: {what} not read ({why}); kept {}", fmt_py_repr(kept)));
        self.missed += 1;
    }
}

/// The modifiers a sprint definition puts on `FootSpeed`, of type scale: the positive and the non-positive sums
/// (the attribute stack formula keeps them apart, section 2). Each effect is a struct whose fields name the
/// attribute (`AttributeToModify`), the modifier type (`ModifierType`, an enum read by its value name) and the
/// value (`BaseModifierValue.BaseValueConstant`); an effect whose value holds more than the constant (an attribute or
/// a curve) is reported and left out. Returns the sums and the number of effects taken.
pub fn foot_speed_scale(space: &ObjectSpace, sprint: ObjRef) -> Result<(f64, f64, usize, Vec<String>), String> {
    let effects = match read(space, sprint, "AttributeEffects")? {
        Some(Value::Array(a)) => a.as_ref().clone(),
        Some(v) => return Err(format!("AttributeEffects is a {}", v.kind_name())),
        None => return Err("the sprint definition declares no AttributeEffects".into()),
    };
    let (mut up, mut down, mut taken, mut notes) = (0.0, 0.0, 0usize, Vec::new());
    for effect in &effects {
        let Some(Value::Object(Some(attr))) = struct_field(space, effect, "AttributeToModify") else { continue };
        if !path_of(space, *attr).ends_with(FOOT_SPEED) {
            continue;
        }
        let kind = match struct_field(space, effect, "ModifierType") {
            Some(Value::Byte(b)) => enum_name(space, effect, "ModifierType", *b).unwrap_or_else(|| b.to_string()),
            _ => return Err("a FootSpeed effect has no ModifierType byte".into()),
        };
        if kind != "MT_Scale" {
            notes.push(format!("a FootSpeed effect of type {kind} left out"));
            continue;
        }
        let Some(base) = struct_field(space, effect, "BaseModifierValue") else {
            return Err("a FootSpeed effect has no BaseModifierValue".into());
        };
        let constant = number(struct_field(space, base, "BaseValueConstant"), "BaseValueConstant")?;
        let extra = ["BaseValueAttribute", "InitializationDefinition"]
            .iter()
            .any(|f| matches!(struct_field(space, base, f), Some(Value::Object(Some(_)))));
        if extra {
            notes.push("a FootSpeed effect's value is not only its constant; left out".into());
            continue;
        }
        let scale = match struct_field(space, base, "BaseValueScaleConstant") {
            Some(Value::Float(s)) => f64::from(*s),
            _ => 1.0,
        };
        let v = constant * scale;
        if v > 0.0 {
            up += v;
        } else {
            down += v;
        }
        taken += 1;
    }
    Ok((up, down, taken, notes))
}

/// The value name of enum field `field` of struct `v` holding `n`, from the field's declared enum.
fn enum_name(space: &ObjectSpace, v: &Value, field: &str, n: u8) -> Option<String> {
    let s = v.as_struct()?;
    let layout = space.classes.struct_layout(s.ty)?;
    let (_, decl) = layout.field(space.names.find(field)?)?;
    let ow_object::layout::PropKind::Byte { enum_: Some(e) } = &decl.kind else { return None };
    let values = space.classes.enum_layout(*e)?.values();
    Some(space.names.text(*values.get(usize::from(n))?).to_string())
}

/// Reads the movement numbers of player class `class_path` (module documentation), starting from `fallback`.
pub fn read_player(defs: &mut DefStore, space: &mut ObjectSpace, class_path: &str, fallback: MovementParams) -> PawnData {
    let mut p = fallback;
    let mut r = Report { lines: Vec::new(), read: 0, missed: 0 };
    let class = match find(defs, space, class_path) {
        Ok(c) => Some(c),
        Err(e) => {
            r.lines.push(format!("movement data: the class {class_path}: {e}; every value kept"));
            r.missed += 1;
            None
        }
    };
    let mut pawn = None;
    if let Some(c) = class {
        r.take("GroundSpeed", class_path, float(space, c, "GroundSpeed"), &mut p.ground_speed);
        r.take("JumpZ", class_path, float(space, c, "JumpZ"), &mut p.jump_z);
        r.take("CrouchedPct", class_path, float(space, c, "CrouchedPct"), &mut p.crouched_pct);
        r.take("SprintingPct", class_path, float(space, c, "SprintingPct"), &mut p.sprinting_pct);
        match object(space, c, "SprintSettings") {
            Ok(Some(sprint)) => {
                let _ = defs.ensure_loaded(space, sprint);
                let name = path_of(space, sprint);
                p.can_sprint = true;
                r.take("BobScalar", &name, float(space, sprint, "BobScalar"), &mut p.sprint_bob_scalar);
                match foot_speed_scale(space, sprint) {
                    Ok((up, down, n, notes)) => {
                        r.lines.push(format!(
                            "movement data: sprint FootSpeed scale +{} / {} from {n} effect(s) ({name}); sprint speed {}",
                            fmt_py_repr(up),
                            fmt_py_repr(down),
                            fmt_py_repr(MovementParams { sprint_foot_speed_scale_up: up, sprint_foot_speed_scale_down: down, ..p }.sprint_ground_speed())
                        ));
                        r.lines.extend(notes.into_iter().map(|n| format!("movement data: {n}")));
                        r.read += 1;
                        p.sprint_foot_speed_scale_up = up;
                        p.sprint_foot_speed_scale_down = down;
                    }
                    Err(e) => r.miss("the sprint FootSpeed scale", &e, p.sprint_foot_speed_scale_up),
                }
            }
            Ok(None) => {
                r.lines.push(format!("movement data: {class_path} has no SprintSettings: no sprint"));
                p.can_sprint = false;
            }
            Err(e) => r.miss("SprintSettings", &e, 0.0),
        }
        let archetype = match read(space, c, "PawnArchetypePath") {
            Ok(Some(Value::Str(s))) => Ok(s.to_string()),
            Ok(Some(v)) => Err(format!("PawnArchetypePath is a {}", v.kind_name())),
            Ok(None) => Err("no PawnArchetypePath".into()),
            Err(e) => Err(e),
        };
        match archetype.and_then(|path| find(defs, space, &path).map(|o| (o, path))) {
            Ok(found) => pawn = Some(found),
            Err(e) => {
                r.lines.push(format!("movement data: the pawn archetype: {e}; its values kept"));
                r.missed += 1;
            }
        }
    }
    if let Some((o, path)) = pawn {
        r.take("BaseEyeHeight", &path, float(space, o, "BaseEyeHeight"), &mut p.base_eye_height);
        r.take("AccelRate", &path, float(space, o, "AccelRate"), &mut p.accel_rate);
        r.take("Bob", &path, float(space, o, "Bob"), &mut p.bob);
        r.take("BobBaseValue", &path, float(space, o, "BobBaseValue"), &mut p.bob_base_value);
        r.take("MaxStepHeight", &path, float(space, o, "MaxStepHeight"), &mut p.max_step_height);
        r.take("WalkableFloorZ", &path, float(space, o, "WalkableFloorZ"), &mut p.walkable_floor_z);
        let (mut radius, mut half) = match p.shape {
            Shape::Cylinder { radius, half_height } | Shape::Capsule { radius, half_height } => (radius, half_height),
        };
        match object(space, o, "CylinderComponent") {
            Ok(Some(cyl)) => {
                let _ = defs.ensure_loaded(space, cyl);
                r.take("CollisionRadius", &path, float(space, cyl, "CollisionRadius"), &mut radius);
                r.take("CollisionHeight", &path, float(space, cyl, "CollisionHeight"), &mut half);
            }
            Ok(None) => r.miss("CylinderComponent", "none", 0.0),
            Err(e) => r.miss("CylinderComponent", &e, 0.0),
        }
        p.shape = Shape::Cylinder { radius, half_height: half };
        let (mut c_radius, mut c_half) = match p.crouch_shape {
            Shape::Cylinder { radius, half_height } | Shape::Capsule { radius, half_height } => (radius, half_height),
        };
        r.take("CrouchRadius", &path, float(space, o, "CrouchRadius"), &mut c_radius);
        r.take("CrouchHeight", &path, float(space, o, "CrouchHeight"), &mut c_half);
        p.crouch_shape = Shape::Cylinder { radius: c_radius, half_height: c_half };
        match read(space, o, "bCanCrouch") {
            Ok(Some(Value::Bool(b))) => {
                r.lines.push(format!("movement data: bCanCrouch {b} ({path})"));
                r.read += 1;
                p.can_crouch = *b;
            }
            Ok(v) => r.miss("bCanCrouch", &format!("{v:?}"), f64::from(u8::from(p.can_crouch))),
            Err(e) => r.miss("bCanCrouch", &e, f64::from(u8::from(p.can_crouch))),
        }
    }
    let standing = defs
        .class_default(space, PAWN_CLASS)
        .map_err(|e| e.to_string())
        .and_then(|o| float(space, o, "BaseEyeHeight"));
    r.take("standing BaseEyeHeight (class default)", PAWN_CLASS, standing, &mut p.standing_eye_height);
    let air = find(defs, space, GLOBALS).and_then(|g| float(space, g, "PlayerAirControl"));
    r.take("PlayerAirControl", GLOBALS, air, &mut p.air_control);
    let click = defs
        .class_default(space, INPUT_CLASS)
        .map_err(|e| e.to_string())
        .and_then(|o| float(space, o, "DoubleClickTime"));
    r.take("DoubleClickTime (class default)", INPUT_CLASS, click, &mut p.double_click_time);
    r.lines.push(format!(
        "movement data: {} values read, {} kept; run {}, crouched {}, sprint {} uu/s; crouched eye height {}",
        r.read,
        r.missed,
        fmt_py_repr(p.ground_speed * p.speed_fraction),
        fmt_py_repr(p.ground_speed * p.speed_fraction * p.crouched_pct),
        fmt_py_repr(p.sprint_ground_speed() * p.speed_fraction * p.sprinting_pct),
        fmt_py_repr(p.crouched_eye_height())
    ));
    PawnData { params: p, lines: r.lines, read: r.read, missed: r.missed }
}

/// BL2_MMO fork (decision 2026-12-15-13): the path of the `BodyClass` of the pawn archetype that the player class
/// definition at `class_path` names (`PawnArchetypePath`), the body class the first-person arms, the holds and the
/// melee are read from.
pub fn body_class_of(defs: &mut DefStore, space: &mut ObjectSpace, class_path: &str) -> Result<String, String> {
    let class = find(defs, space, class_path)?;
    let archetype = match read(space, class, "PawnArchetypePath")? {
        Some(Value::Str(s)) => s.to_string(),
        Some(v) => return Err(format!("PawnArchetypePath is a {}", v.kind_name())),
        None => return Err("no PawnArchetypePath".into()),
    };
    let pawn = find(defs, space, &archetype)?;
    let body = object(space, pawn, "BodyClass")?.ok_or_else(|| format!("{archetype} has no BodyClass"))?;
    let path = defs.handle_path(body);
    defs.ensure_loaded(space, body).map_err(|e| format!("{}: {e}", path.clone().unwrap_or_default()))?;
    Ok(path.unwrap_or_else(|| path_of(space, body)))
}
