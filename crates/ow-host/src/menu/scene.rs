//! Lane R3-MENUBG (BL2_MMO fork, visual parity plan): the front end's 3D background, the scene the game draws behind
//! its menu movies. AI-assisted (Claude Code). Decision: `docs/decisions/2026-12/` "the front end's 3D background".
//!
//! Tools: bl-sdk and REA are not installed on the lane's machine, so nothing here was read from the running game or
//! decoded with REA, and the executable was not analysed. The evidence is the installed packages (`ow-package
//! --exports` / `--object-dump` on `Menumap.upk`) and the installed script (`research/script_disasm.py`); the listings
//! stay under ignored `local/analysis/r3-menubg/`. Every rule below is UNVERIFIED in the running game.
//!
//! **What the packages and the script say.**
//! - The front end's map is `Menumap` (`WorldInfo.IsMenuLevel` compares the map name with it, `crate::world::controller`).
//!   Its persistent level streams no other level.
//! - `WillowGameReplicationInfo.PostBeginPlay` caches, on a menu level, the first `WillowSeqAct_InterpMenu` of the game
//!   sequence (`CacheMenuMatinee`, through `Sequence.FindSeqObjectsByClass`) as `MenuMatinee`; the viewport's
//!   `InputAxis` feeds it the mouse (`WillowSeqAct_InterpMenu.InputAxis`, native, not read). Menumap holds one:
//!   `Main_Sequence.WillowSeqAct_InterpMenu_0`, whose `Data` is an `InterpData` of 30 s with four groups: `Cube` (a
//!   move track on a hidden `InterpActor`), `Camera` (a `FOVAngle` float track on a `CameraActor`), `ModulateBlackBG`
//!   (a material parameter track) and a director group whose one cut (time 0) views the `Camera` group.
//! - The `CameraActor` is hard-attached to the `Cube` actor (`Base`, `bHardAttach`, `RelativeLocation`,
//!   `RelativeRotation`); the cube's move track turns it a whole turn about Z over the 30 s (with a small pitch sway),
//!   so the camera circles the primary `PlayerStandIn` (the cube stands on it), looking at it.
//! - The figure: the level's `PlayerStandIn` with `bIsPrimary` shows the primary player's character
//!   (`WillowPlayerController.RefreshPlayerStandIn` loads the cached save's `PlayerClassDefinition.PawnArchetypePath`;
//!   `PlayerStandIn.Initialize` builds the body from the pawn's `BodyClass`, moves the primary's mesh by
//!   `BodyClassDefinition.PrimaryStandInOffset`, and sets the tree's `WillowAnimNodeBlendThirdPersonMenu`).
//!
//! **What this module does.**
//! - World side ([`world_tick`], once per world tick after Kismet): finds the menu Matinee (the GRI's `MenuMatinee`,
//!   else the first object of its class: a stand-in for `CacheMenuMatinee`), and while it plays (the fork's Kismet
//!   plays it as a `SeqAct_Interp`: its move and property tracks), resolves its director's cut at `Position` to a group,
//!   the group to its bound actor (the op's variable link of that name), and the actor's pose: hard-attached, its
//!   `Base`'s current pose composed with its relative location and rotation ([`attach_pose`]; the fork's Kismet moves
//!   the base, not the attached actor). The view and the actor's `FOVAngle` are published for the window
//!   ([`current_view`], [`fov_override_h_deg`]).
//! - Host side: the primary stand-in's figure ([`load_stand_in`]): the class the menu shows, its pawn archetype and
//!   body offset read from the packages, drawn by the pawn layer (`crate::anim::pawns`) with the pawn's own tree.
//! - Captures ([`capture_view`]): the same rig read from the scene's store, the base's pose evaluated from its move
//!   track at a Matinee time (`crate::world::matinee::track`), since a capture runs no world.
//!
//! **Checked structurally:** the attach composition reproduces the camera's stored placement in the package from its
//! base's stored placement and its relative offset ([`attach_check`], printed at load).
//!
//! **UNVERIFIED / not ported:** the InterpMenu's native rules (`AutoPlayRate`, `ManualPlayRate`, `IdleTime`, the mouse
//! and gamepad input): the fork's Kismet plays it as a plain `SeqAct_Interp` at its `PlayRate`; the director's cut
//! rule (the last cut at or before the position, as public UE3; one cut here); hard attachment as public UE3; the
//! stand-in body build (`InitializeBodyComposition` modes 4 and 5, not read: the pawn archetype's mesh component
//! stands in) and its animation (the pawn's own tree with the host's idle inputs; the menu blend node is not read);
//! which class a fresh profile's menu shows (the host's front end loads the first class of its sorted list).

use std::sync::Mutex;

use ow_core::units::Rotator;
use ow_core::ObjectPath;
use ow_defs::DefStore;
use ow_object::heap::ObjectSpace;
use ow_object::ids::{ObjRef, PropAddr};
use ow_object::value::Value;

use crate::frame::{Affine, rotator_axes};

/// The menu Matinee's class (`WillowGameReplicationInfo.CacheMenuMatinee` looks for it).
pub const MENU_OP_CLASS: &str = "WillowGame.WillowSeqAct_InterpMenu";
/// The front end's character stand-in.
pub const STAND_IN_CLASS: &str = "WillowGame.PlayerStandIn";
const DIRECTOR_GROUP: &str = "Engine.InterpGroupDirector";
const DIRECTOR_TRACK: &str = "Engine.InterpTrackDirector";
const MOVE_TRACK: &str = "Engine.InterpTrackMove";
const LEVEL_PREFIX: &str = "TheWorld.PersistentLevel.";

/// The menu camera's view: eye (uu), rotation, and the camera actor's `FOVAngle` (horizontal degrees at the game's
/// 16:9 reference, `crate::world::fov`) when it reads.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MenuView {
    pub eye: [f32; 3],
    pub rotation: Rotator,
    pub fov_h_deg: Option<f32>,
}

// ------------------------------------------------------------------------------------------------------ maths

/// UE3's `FMatrix::Rotator` (public engine maths): pitch and yaw from the X axis, roll from the Z axis against the Y
/// axis of the roll-free rotation. Rounded to the nearest rotator unit.
pub fn rotator_of_rows(rows: &[[f64; 3]; 3]) -> Rotator {
    use ow_core::num::{atan2_f64, round_half_even, sqrt_f64, trunc_i64_wrap_i32};
    let units = |rad: f64| trunc_i64_wrap_i32(round_half_even(rad * 32768.0 / std::f64::consts::PI));
    let [x, y, z] = *rows;
    let pitch = units(atan2_f64(x[2], sqrt_f64(x[0] * x[0] + x[1] * x[1])));
    let yaw = units(atan2_f64(x[1], x[0]));
    let sy = rotator_axes(Rotator::new(pitch, yaw, 0))[1];
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let roll = units(atan2_f64(dot(z, sy), dot(y, sy)));
    Rotator::new(pitch, yaw, roll)
}

/// A hard-attached actor's world pose (public UE3: the relative location in the base's frame, the relative rotation
/// before the base's): `Affine(rel).then(Affine(base))`.
pub fn attach_pose(base_loc: [f32; 3], base_rot: Rotator, rel_loc: [f32; 3], rel_rot: Rotator) -> ([f32; 3], Rotator) {
    let f = |v: [f32; 3]| v.map(f64::from);
    let rel = Affine { rows: rotator_axes(rel_rot), translation: f(rel_loc) };
    let base = Affine { rows: rotator_axes(base_rot), translation: f(base_loc) };
    let world = rel.then(&base);
    (world.translation.map(|c| c as f32), rotator_of_rows(&world.rows))
}

/// The inverse of a rigid transform (rows orthonormal): rows transposed, translation `-t * rows^T`.
pub fn inverse_rigid(a: &Affine) -> Affine {
    let r = a.rows;
    let rows = [[r[0][0], r[1][0], r[2][0]], [r[0][1], r[1][1], r[2][1]], [r[0][2], r[1][2], r[2][2]]];
    let t = a.translation;
    let translation = std::array::from_fn(|j| -(t[0] * rows[0][j] + t[1] * rows[1][j] + t[2] * rows[2][j]));
    Affine { rows, translation }
}

/// The director's view group at `position`: the last cut at or before it (public UE3; UNVERIFIED for BL2).
pub fn cut_at(cuts: &[(f32, String)], position: f32) -> Option<&str> {
    cuts.iter().filter(|(t, _)| *t <= position).next_back().map(|(_, g)| g.as_str())
}

// ------------------------------------------------------------------------------------------------- property reads

fn read(space: &ObjectSpace, o: ObjRef, name: &str) -> Option<Value> {
    let class = space.heap.get(o).ok()?.class;
    let p = space.prop(class, name)?;
    space.read(o, PropAddr::scalar(p)).ok().cloned()
}

fn field<'v>(space: &ObjectSpace, v: &'v Value, name: &str) -> Option<&'v Value> {
    ow_assets::scene::struct_field(space, v, name)
}

fn text(space: &ObjectSpace, v: &Value) -> Option<String> {
    match v {
        Value::Name(n) => Some(space.names.text(*n).into_owned()),
        Value::Str(s) => Some(s.to_string()),
        _ => None,
    }
}

fn object(v: Option<&Value>) -> Option<ObjRef> {
    match v {
        Some(Value::Object(o)) => *o,
        _ => None,
    }
}

fn objects(v: Option<&Value>) -> Vec<ObjRef> {
    match v {
        Some(Value::Array(a)) => a.iter().filter_map(|x| object(Some(x))).collect(),
        _ => Vec::new(),
    }
}

fn float(space: &ObjectSpace, o: ObjRef, name: &str) -> Option<f32> {
    match read(space, o, name)? {
        Value::Float(f) if f.is_finite() => Some(f),
        _ => None,
    }
}

fn is_a(defs: &mut DefStore, space: &mut ObjectSpace, o: ObjRef, class: &str) -> bool {
    let Ok(base) = defs.class_id(space, class) else { return false };
    space.heap.get(o).is_ok_and(|x| space.classes.is_child_of(x.class, base))
}

fn loaded(defs: &mut DefStore, space: &mut ObjectSpace, o: ObjRef) -> Result<ObjRef, String> {
    defs.ensure_loaded(space, o).map_err(|e| e.to_string())?;
    Ok(o)
}

// ------------------------------------------------------------------------------------------------------- the rig

/// What the menu camera hangs on (module notes).
#[derive(Debug, Clone, PartialEq)]
pub struct Rig {
    pub op: ObjRef,
    /// The director's cut at the position read: the group it views.
    pub group: String,
    /// The group's bound actor (the camera).
    pub camera: ObjRef,
    /// Its base, when it is attached: the actor, `bHardAttach`, `RelativeLocation`, `RelativeRotation`.
    pub base: Option<(ObjRef, bool, [f32; 3], Rotator)>,
    /// The base's move track in the same Matinee, when one of its groups binds the base.
    pub base_track: Option<ObjRef>,
}

/// The op's variable links: description and the objects their variables hold (a `SeqVar_Object`'s `ObjValue`).
fn links(defs: &mut DefStore, space: &mut ObjectSpace, op: ObjRef) -> Vec<(String, Vec<ObjRef>)> {
    let raw: Vec<(String, Vec<ObjRef>)> = match read(space, op, "VariableLinks") {
        Some(Value::Array(a)) => a
            .iter()
            .map(|l| {
                (
                    field(space, l, "LinkDesc").and_then(|v| text(space, v)).unwrap_or_default(),
                    objects(field(space, l, "LinkedVariables")),
                )
            })
            .collect(),
        _ => Vec::new(),
    };
    raw.into_iter()
        .map(|(desc, vars)| {
            let held = vars
                .into_iter()
                .filter_map(|v| {
                    loaded(defs, space, v).ok()?;
                    // A `SeqVar_Object` holds its object in `ObjValue`; an `InterpData` is linked as itself.
                    match read(space, v, "ObjValue") {
                        Some(Value::Object(o)) => o,
                        _ => Some(v),
                    }
                })
                .collect();
            (desc, held)
        })
        .collect()
}

/// Reads the rig of menu Matinee `op` at `position` (module notes): `Err` names what did not read.
pub fn read_rig(defs: &mut DefStore, space: &mut ObjectSpace, op: ObjRef, position: f32) -> Result<Rig, String> {
    loaded(defs, space, op)?;
    let links = links(defs, space, op);
    let data = links
        .iter()
        .find(|(d, _)| d == "Data")
        .and_then(|(_, v)| v.first().copied())
        .ok_or("the op links no Data")?;
    loaded(defs, space, data)?;
    let groups = objects(read(space, data, "InterpGroups").as_ref());
    let mut cuts: Vec<(f32, String)> = Vec::new();
    let mut named: Vec<(String, ObjRef)> = Vec::new();
    for g in &groups {
        loaded(defs, space, *g)?;
        let tracks = objects(read(space, *g, "InterpTracks").as_ref());
        if is_a(defs, space, *g, DIRECTOR_GROUP) {
            for t in tracks {
                loaded(defs, space, t)?;
                if !is_a(defs, space, t, DIRECTOR_TRACK) {
                    continue;
                }
                if let Some(Value::Array(keys)) = read(space, t, "CutTrack") {
                    for k in keys.iter() {
                        let time = match field(space, k, "Time") {
                            Some(Value::Float(f)) => *f,
                            _ => return Err("a director cut's Time does not read".into()),
                        };
                        let group = field(space, k, "TargetCamGroup").and_then(|v| text(space, v)).ok_or("a cut's TargetCamGroup does not read")?;
                        cuts.push((time, group));
                    }
                }
            }
        } else if let Some(name) = read(space, *g, "GroupName").and_then(|v| text(space, &v)) {
            named.push((name, *g));
        }
    }
    cuts.sort_by(|a, b| a.0.total_cmp(&b.0));
    let group = cut_at(&cuts, position).ok_or("the director has no cut at this position")?.to_string();
    let bound = |name: &str| links.iter().find(|(d, _)| d == name).and_then(|(_, v)| v.first().copied());
    let camera = bound(&group).ok_or_else(|| format!("the op binds no actor to group {group}"))?;
    loaded(defs, space, camera)?;
    let base = match object(read(space, camera, "Base").as_ref()) {
        Some(b) => {
            loaded(defs, space, b)?;
            let hard = matches!(read(space, camera, "bHardAttach"), Some(Value::Bool(true)));
            let rel_loc = ow_assets::scene::read_vector(space, camera, "RelativeLocation")?;
            let rel_rot = ow_assets::scene::read_rotator(space, camera, "RelativeRotation")?;
            Some((b, hard, rel_loc, rel_rot))
        }
        None => None,
    };
    // The base's move track: a group of the same Matinee bound to the base.
    let mut base_track = None;
    if let Some((b, ..)) = base {
        for (name, g) in &named {
            if bound(name) != Some(b) {
                continue;
            }
            for t in objects(read(space, *g, "InterpTracks").as_ref()) {
                loaded(defs, space, t)?;
                if is_a(defs, space, t, MOVE_TRACK) {
                    base_track = Some(t);
                }
            }
        }
    }
    Ok(Rig { op, group, camera, base, base_track })
}

/// The camera's pose from the actors' current poses (the world: the fork's Kismet has moved the base).
pub fn view_now(space: &ObjectSpace, rig: &Rig) -> Result<MenuView, String> {
    let fov_h_deg = float(space, rig.camera, "FOVAngle").filter(|f| *f > 0.0 && *f < 180.0);
    let (eye, rotation) = match rig.base {
        Some((b, true, rel_loc, rel_rot)) => {
            let bl = ow_assets::scene::read_vector(space, b, "Location")?;
            let br = ow_assets::scene::read_rotator(space, b, "Rotation")?;
            attach_pose(bl, br, rel_loc, rel_rot)
        }
        _ => (
            ow_assets::scene::read_vector(space, rig.camera, "Location")?,
            ow_assets::scene::read_rotator(space, rig.camera, "Rotation")?,
        ),
    };
    Ok(MenuView { eye, rotation, fov_h_deg })
}

/// The camera's pose at Matinee time `t` with no world (captures): the base's pose from its move track (a world-frame
/// track gives the pose; a track relative to the initial pose is composed with the base's stored pose, as the fork's
/// Kismet composes it), then the attachment.
pub fn view_at(space: &ObjectSpace, rig: &Rig, t: f32) -> Result<MenuView, String> {
    use crate::world::matinee::track::{MoveFrame, RotMode, read_move};
    let (Some((b, true, rel_loc, rel_rot)), Some(track)) = (rig.base, rig.base_track) else {
        return view_now(space, rig);
    };
    let track = read_move(space, track).map_err(|e| e.to_string())?;
    let (key_loc, key_rot) = track.key_pose(t);
    let stored_loc = ow_assets::scene::read_vector(space, b, "Location")?;
    let stored_rot = ow_assets::scene::read_rotator(space, b, "Rotation")?;
    let (loc, rot) = match track.frame {
        MoveFrame::World => (key_loc, key_rot),
        // As the fork's Kismet: the key at `t`, then the inverse of the key at the start (position 0), then the
        // actor's pose at the start (here the stored one).
        MoveFrame::RelativeToInitial => {
            let f = |v: [f32; 3]| v.map(f64::from);
            let (l0, r0) = track.key_pose(0.0);
            let key = Affine { rows: rotator_axes(key_rot), translation: f(key_loc) };
            let start = inverse_rigid(&Affine { rows: rotator_axes(r0), translation: f(l0) });
            let stored = Affine { rows: rotator_axes(stored_rot), translation: f(stored_loc) };
            let w = key.then(&start).then(&stored);
            (w.translation.map(|c| c as f32), rotator_of_rows(&w.rows))
        }
    };
    let rot = if track.rot_mode == RotMode::Ignore { stored_rot } else { rot };
    let (eye, rotation) = attach_pose(loc, rot, rel_loc, rel_rot);
    let fov_h_deg = float(space, rig.camera, "FOVAngle").filter(|f| *f > 0.0 && *f < 180.0);
    Ok(MenuView { eye, rotation, fov_h_deg })
}

/// The structural check of the attach rule on the packages' stored poses: how far the camera's stored location is from
/// its base's stored pose composed with its relative offset (uu), and whether the rotations agree to a unit. `None`
/// when the camera is not hard-attached.
pub fn attach_check(space: &ObjectSpace, rig: &Rig) -> Option<Result<(f32, bool), String>> {
    let (b, true, rel_loc, rel_rot) = rig.base? else { return None };
    Some((|| {
        let (loc, rot) = attach_pose(
            ow_assets::scene::read_vector(space, b, "Location")?,
            ow_assets::scene::read_rotator(space, b, "Rotation")?,
            rel_loc,
            rel_rot,
        );
        let stored = ow_assets::scene::read_vector(space, rig.camera, "Location")?;
        let stored_rot = crate::frame::normalize(ow_assets::scene::read_rotator(space, rig.camera, "Rotation")?);
        let d = (0..3).map(|i| (loc[i] - stored[i]).powi(2)).sum::<f32>().sqrt();
        let r = crate::frame::normalize(rot);
        let near = |a: i32, b: i32| (crate::frame::normalize_axis(a.wrapping_sub(b))).abs() <= 1;
        Ok((d, near(r.pitch, stored_rot.pitch) && near(r.yaw, stored_rot.yaw) && near(r.roll, stored_rot.roll)))
    })())
}

// ------------------------------------------------------------------------------------------- the levels' exports

/// The `TheWorld.PersistentLevel.<name>` exports of `scene`'s levels whose class is `class` or a subclass, as
/// `<level file>.<path>` object paths (the selection `crate::anim::pawns::placed` makes for pawns), plus the
/// Kismet ops under the level's sequences when `ops` is set.
fn level_exports(defs: &mut DefStore, space: &mut ObjectSpace, scene: &crate::scene::Scene, class: &str, ops: bool) -> Vec<ObjRef> {
    let Ok(base) = defs.class_id(space, class) else { return Vec::new() };
    let mut out = Vec::new();
    for level in &scene.levels {
        let candidates: Vec<(String, String)> = {
            let pkg = defs.packages().get(level.package);
            (1..=i32::try_from(pkg.exports.len()).unwrap_or(0))
                .filter_map(|i| {
                    let path = pkg.path_of(i).ok()?;
                    let rest = path.strip_prefix(LEVEL_PREFIX)?;
                    if rest.contains('.') != ops {
                        return None;
                    }
                    let entry = pkg.object(i).ok()?;
                    let class = match entry.class {
                        c if c < 0 => pkg.path_of(c).ok()?,
                        c if c > 0 => format!("{}.{}", pkg.name, pkg.path_of(c).ok()?),
                        _ => return None,
                    };
                    Some((format!("{}.{path}", pkg.name), class))
                })
                .collect()
        };
        for (path, c) in candidates {
            if !defs.class_id(space, &c).is_ok_and(|id| space.classes.is_child_of(id, base)) {
                continue;
            }
            let Ok(p) = ObjectPath::parse(&path) else { continue };
            if let Ok(Some(o)) = defs.find(space, &p) {
                out.push(o);
            }
        }
    }
    out
}

/// The menu Matinee placed in `scene`'s levels (captures and the load report).
pub fn scene_menu_op(defs: &mut DefStore, space: &mut ObjectSpace, scene: &crate::scene::Scene) -> Option<ObjRef> {
    level_exports(defs, space, scene, MENU_OP_CLASS, true).into_iter().next()
}

// ---------------------------------------------------------------------------------------------- the stand-in

/// The primary stand-in's figure as read from the packages.
#[derive(Debug, Clone, PartialEq)]
pub struct StandIn {
    pub path: String,
    pub location: [f32; 3],
    pub rotation: Rotator,
    pub class: String,
    pub archetype: String,
    /// `BodyClassDefinition.PrimaryStandInOffset`, added to the mesh's translation (the actor's frame).
    pub offset: [f32; 3],
}

/// The class the menu's primary stand-in shows: the class of the newest save in the host's save folder
/// (`crate::world::saves`), else the first class of the host front end's sorted list (`crate::world::character::
/// UI_ORDER`, whose default save the host's front end loads with no save; UNVERIFIED as the game's choice).
pub fn stand_in_class() -> (String, &'static str) {
    if let Some(dir) = crate::world::saves::save_dir() {
        let mut best: Option<(std::time::SystemTime, std::path::PathBuf)> = None;
        for f in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let p = f.path();
            if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("sav"))
                && let Ok(t) = f.metadata().and_then(|m| m.modified())
                && best.as_ref().is_none_or(|(b, _)| t > *b)
            {
                best = Some((t, p));
            }
        }
        if let Some(class) = best.and_then(|(_, p)| crate::world::saves::class_of_file(&p)) {
            return (class, "the newest save's class");
        }
    }
    (crate::world::character::UI_ORDER[0].to_string(), "no save: the first class of the front end's list")
}

/// Reads the primary stand-in of `scene`'s levels and the figure it shows (module notes).
pub fn read_stand_in(defs: &mut DefStore, space: &mut ObjectSpace, scene: &crate::scene::Scene) -> Result<StandIn, String> {
    let all = level_exports(defs, space, scene, STAND_IN_CLASS, false);
    let mut primary = None;
    for o in &all {
        loaded(defs, space, *o)?;
        if matches!(read(space, *o, "bIsPrimary"), Some(Value::Bool(true))) {
            primary = Some(*o);
            break;
        }
    }
    let o = primary.ok_or_else(|| format!("no primary PlayerStandIn among the levels' {} stand-ins", all.len()))?;
    let path = ow_attr::eval::object_path(space, o);
    let location = ow_assets::scene::read_vector(space, o, "Location")?;
    let rotation = ow_assets::scene::read_rotator(space, o, "Rotation")?;
    let (class, _) = stand_in_class();
    let parsed = ObjectPath::parse(&class).map_err(|e| format!("{class}: {e}"))?;
    let def = defs.find(space, &parsed).map_err(|e| e.to_string())?.ok_or_else(|| format!("{class} is not in the packages"))?;
    loaded(defs, space, def)?;
    let archetype = read(space, def, "PawnArchetypePath").and_then(|v| text(space, &v)).filter(|s| !s.is_empty()).ok_or_else(|| format!("{class} names no PawnArchetypePath"))?;
    let pawn = defs
        .find(space, &ObjectPath::parse(&archetype).map_err(|e| format!("{archetype}: {e}"))?)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("{archetype} is not in the packages"))?;
    loaded(defs, space, pawn)?;
    let offset = match object(read(space, pawn, "BodyClass").as_ref()) {
        Some(body) => {
            loaded(defs, space, body)?;
            ow_assets::scene::read_vector(space, body, "PrimaryStandInOffset").unwrap_or([0.0; 3])
        }
        None => [0.0; 3],
    };
    Ok(StandIn { path, location, rotation, class, archetype, offset })
}

// ---------------------------------------------------------------------------------------------- the head (R7-POLISH)

/// Lane R7-POLISH: the package that holds each class's default customizations (`GD_DefaultCustoms_MainGame.Siren.
/// Head_Default` is the definition the installed `CD_Siren_Head_Default.Default` names as its `MyDefinition`).
pub const DEFAULT_CUSTOMS: &str = "GD_DefaultCustoms_MainGame";

fn class_values(v: Option<&Value>) -> Vec<ow_object::ids::ClassId> {
    match v {
        Some(Value::Array(a)) => a.iter().filter_map(|x| if let Value::Class(Some(c)) = x { Some(*c) } else { None }).collect(),
        Some(Value::Class(Some(c))) => vec![*c],
        _ => Vec::new(),
    }
}

fn class_name(space: &ObjectSpace, c: ow_object::ids::ClassId) -> String {
    space.classes.get_layout(c).map(|l| l.path().as_str().to_string()).unwrap_or_default()
}

/// A class's default object's string or name property (`Default__<Class>` in the class's package).
fn default_text(defs: &mut DefStore, space: &mut ObjectSpace, class_path: &str, prop: &str) -> Option<String> {
    let (pkg, name) = class_path.rsplit_once('.')?;
    let path = ObjectPath::parse(&format!("{pkg}.Default__{name}")).ok()?;
    let o = defs.find(space, &path).ok().flatten()?;
    loaded(defs, space, o).ok()?;
    read(space, o, prop).and_then(|v| text(space, &v))
}

/// Lane R7-POLISH: the stand-in's head, as read from the packages. The body composition's `CustomHead` entry holds a
/// placeholder; the head the game shows is a customization applied by natives that were not read
/// (`PlayerStandIn.GetDesiredCustomizationOfType`, `AllowFallbackToDefaultCustomizations`, `CustomizationData_Head.
/// ApplyCustomizationToInstanceDataSet`). The save's applied customizations are not decoded (`ow_save::model` has no
/// such field yet), so this takes the class's default head, the fallback's evident target: among the customization
/// definitions of the defaults package, the one whose `CustomizationType` is the head type and whose `UsageFlags` hold
/// one of the class's `EligibleUsage`, named `<type name>_Default` (`CustomizationType_Head.CustomizationTypeName`,
/// "Head") when several agree. Which definition the native falls back to is not read: this choice is UNVERIFIED. Its
/// data object is `<PackageName>.<CustomizationDataName>` (a
/// `CustomizationData_Head`, streamed in its own `_SF` package), whose `HeadMesh` is the head; its
/// `InstanceDataName` must be the body composition's `CustomHead`. Returns the mesh and a report line.
pub fn default_head(defs: &mut DefStore, space: &mut ObjectSpace, class: &str) -> Result<(ObjRef, String), String> {
    const HEAD_TYPE: &str = "WillowGame.CustomizationType_Head";
    let def = defs
        .find(space, &ObjectPath::parse(class).map_err(|e| format!("{class}: {e}"))?)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("{class} is not in the packages"))?;
    loaded(defs, space, def)?;
    let usages = class_values(read(space, def, "EligibleUsage").as_ref());
    let type_name = default_text(defs, space, HEAD_TYPE, "CustomizationTypeName").ok_or("CustomizationType_Head names no CustomizationTypeName")?;
    // Every customization definition of the defaults package (`DefStore::exports_of_class`: the install's class
    // index), kept when it agrees: the head type, a usage flag of the class's.
    // BL2_MMO fork: read from the files that hold the defaults package only, not the whole install's class index.
    let paths = defs.exports_of_class_in(DEFAULT_CUSTOMS, "WillowGame.CustomizationDefinition").map_err(|e| e.to_string())?;
    let prefix = format!("{}.", DEFAULT_CUSTOMS.to_ascii_lowercase());
    let wanted = format!("{type_name}_Default").to_ascii_lowercase();
    let mut agreeing: Vec<(bool, String, ObjRef)> = Vec::new();
    let mut looked = 0usize;
    for p in paths {
        let path = p.as_str().to_string();
        if !path.to_ascii_lowercase().starts_with(&prefix) {
            continue;
        }
        looked += 1;
        let Some(cd) = defs.find(space, &p).ok().flatten() else { continue };
        if loaded(defs, space, cd).is_err() {
            continue;
        }
        let ty = class_values(read(space, cd, "CustomizationType").as_ref()).first().map(|c| class_name(space, *c)).unwrap_or_default();
        let flags = class_values(read(space, cd, "UsageFlags").as_ref());
        if ty.eq_ignore_ascii_case(HEAD_TYPE) && flags.iter().any(|f| usages.contains(f)) {
            let named = path.rsplit('.').next().is_some_and(|n| n.eq_ignore_ascii_case(&wanted));
            agreeing.push((named, path, cd));
        }
    }
    // The one named `<type name>_Default`, else the only one.
    let pick = match agreeing.iter().filter(|a| a.0).count() {
        1 => agreeing.iter().find(|a| a.0),
        _ if agreeing.len() == 1 => agreeing.first(),
        _ => None,
    };
    if let Some((_, path, cd)) = pick {
        let cd = *cd;
        let package = read(space, cd, "PackageName").and_then(|v| text(space, &v)).unwrap_or_default();
        let data_name = read(space, cd, "CustomizationDataName").and_then(|v| text(space, &v)).unwrap_or_default();
        let data_path = format!("{package}.{data_name}");
        let data = ObjectPath::parse(&data_path)
            .ok()
            .and_then(|p| defs.find(space, &p).ok().flatten())
            .ok_or_else(|| format!("{path} names {data_path}, which is not in this install's packages"))?;
        loaded(defs, space, data)?;
        let slot = read(space, data, "InstanceDataName").and_then(|v| text(space, &v)).unwrap_or_default();
        if !slot.eq_ignore_ascii_case("CustomHead") {
            return Err(format!("{data_path}: InstanceDataName {slot}, not the body composition's CustomHead"));
        }
        let mesh = object(read(space, data, "HeadMesh").as_ref()).ok_or_else(|| format!("{data_path} names no HeadMesh"))?;
        let mesh_path = ow_attr::eval::object_path(space, mesh);
        return Ok((mesh, format!("{path} ({} agreeing of {looked} defaults) -> {data_path}, HeadMesh {mesh_path}", agreeing.len())));
    }
    let tried = format!("{} of {looked} defaults agree: {:?}", agreeing.len(), agreeing.iter().map(|a| a.1.as_str()).collect::<Vec<_>>());
    Err(format!("no default head for {class} ({tried})"))
}

/// Loads the primary stand-in's figure as a pawn of the layer (`roots`: the `--world-pawns` clip folders), and the
/// report lines. The figure stands at the stand-in moved by the body offset in the stand-in's frame.
pub fn load_stand_in(
    defs: &mut DefStore,
    space: &mut ObjectSpace,
    scene: &mut crate::scene::Scene,
    roots: &[std::path::PathBuf],
) -> (Option<crate::anim::pawns::Pawn>, Vec<String>) {
    let mut lines = Vec::new();
    let s = match read_stand_in(defs, space, scene) {
        Ok(s) => s,
        Err(e) => {
            lines.push(format!("menu scene (R3-MENUBG): no stand-in figure: {e}"));
            return (None, lines);
        }
    };
    let (_, why) = stand_in_class();
    let axes = rotator_axes(s.rotation);
    let at: [f32; 3] = std::array::from_fn(|j| {
        s.location[j] + (0..3).map(|i| s.offset[i] as f64 * axes[i][j]).sum::<f64>() as f32
    });
    lines.push(format!(
        "menu scene (R3-MENUBG): stand-in {} at {:?} yaw {} shows {} ({why}), pawn {}, body offset {:?}",
        s.path, s.location, s.rotation.yaw, s.class, s.archetype, s.offset
    ));
    let Some(placement) = crate::anim::pawns::world_placement(at, s.rotation) else {
        lines.push("menu scene (R3-MENUBG): the stand-in's location is not finite".into());
        return (None, lines);
    };
    match crate::anim::pawns::load_archetype(defs, space, scene, &s.path, &s.archetype, roots, placement) {
        Ok(mut pawn) => {
            pawn.world_path = None; // a fixed figure: the world places no actor of this path
            // Lane R4-MENUFIX: `PlayerStandIn.Initialize` sets `bMakeThirdPerson` on the tree's menu blend: its menu child.
            pawn.select.push(("menu".to_string(), 1));
            let menu_nodes: Vec<String> = pawn
                .tree
                .as_ref()
                .map(|t| {
                    t.nodes
                        .values()
                        .filter(|n| matches!(&n.kind, crate::anim::tree::Kind::List { selector: crate::anim::tree::data::Selector::Menu, .. }))
                        .map(|n| format!("{} (children {:?})", n.path, n.children.iter().map(|c| c.name.as_str()).collect::<Vec<_>>()))
                        .collect()
                })
                .unwrap_or_default();
            lines.push(format!("menu scene (R4-MENUFIX): the figure's tree has {} menu blend node(s), child 1 selected: {menu_nodes:?}", menu_nodes.len()));
            // Lane R7-POLISH: the head, posed by the body's bones (`default_head`).
            match default_head(defs, space, &s.class).and_then(|(mesh, line)| {
                let extra = crate::anim::pawns::follower_extra(defs, space, scene, mesh, "CustomHead".into(), &pawn)?;
                Ok((extra, line))
            }) {
                Ok((extra, line)) => {
                    let map = extra.follow.as_deref().unwrap_or_default();
                    let matched = map.iter().filter(|m| m.is_some()).count();
                    lines.push(format!(
                        "menu scene (R7-POLISH): head {line}: {} vertices, {matched} of {} bones follow the body's bones by name",
                        extra.mesh.vertices.len(),
                        map.len()
                    ));
                    pawn.extras.push(extra);
                }
                Err(e) => lines.push(format!("menu scene (R7-POLISH): no head drawn: {e}")),
            }
            (Some(pawn), lines)
        }
        Err(e) => {
            lines.push(format!("menu scene (R3-MENUBG): the stand-in's pawn did not load: {e}"));
            (None, lines)
        }
    }
}

/// The capture's view of the menu at Matinee time `t` (module notes), and its report line.
pub fn capture_view(defs: &mut DefStore, space: &mut ObjectSpace, scene: &crate::scene::Scene, t: f32) -> Result<(MenuView, String), String> {
    let op = scene_menu_op(defs, space, scene).ok_or_else(|| format!("no {MENU_OP_CLASS} in the levels"))?;
    let rig = read_rig(defs, space, op, t)?;
    let view = view_at(space, &rig, t)?;
    let check = match attach_check(space, &rig) {
        Some(Ok((d, rot))) => format!("attach check on the stored poses: {d:.3} uu, rotation {}", if rot { "within 1 unit" } else { "differs" }),
        Some(Err(e)) => format!("attach check not read: {e}"),
        None => "not hard-attached".into(),
    };
    let line = format!(
        "capture menu (R3-MENUBG): time {t} s, group {}, eye {:?}, rotation {:?}, FOV {:?}; {check}",
        rig.group, view.eye, view.rotation, view.fov_h_deg
    );
    Ok((view, line))
}

// ------------------------------------------------------------------------------------------------ world side

/// The view the world last published, for the window (main thread).
static VIEW: Mutex<Option<MenuView>> = Mutex::new(None);

/// The menu camera's view while the menu Matinee plays (module notes); `None` otherwise.
pub fn current_view() -> Option<MenuView> {
    VIEW.lock().ok().and_then(|v| *v)
}

/// The menu camera's horizontal FOV while its view is current.
pub fn fov_override_h_deg() -> Option<f64> {
    current_view().and_then(|v| v.fov_h_deg).map(f64::from)
}

/// Lane R6-TRAVEL hook: the menu camera's view is let go when the level changes (the next world publishes its own).
pub fn clear_view() {
    publish(None);
}

fn publish(view: Option<MenuView>) {
    if let Ok(mut v) = VIEW.lock() {
        *v = view;
    }
}

/// The world-side state: the menu op once found, and counts for the report.
#[derive(Debug, Default)]
pub struct MenuScene {
    op: Option<Option<ObjRef>>,
    last: Option<Result<MenuView, String>>,
    pub counts: std::collections::BTreeMap<String, usize>,
    /// Lane R4-MENUFIX: seconds the menu Matinee has played with no menu input (the host sends none to it).
    idle: f32,
}

impl MenuScene {
    /// The report lines (`menu scene ...`).
    pub fn lines(&self) -> Vec<String> {
        let mut out: Vec<String> = self.counts.iter().map(|(k, n)| format!("menu scene {k} x{n}")).collect();
        match &self.last {
            Some(Ok(v)) => out.push(format!("menu scene view: eye {:?} rotation {:?} FOV {:?}", v.eye, v.rotation, v.fov_h_deg)),
            Some(Err(e)) => out.push(format!("menu scene view not read: {e}")),
            None => {}
        }
        out
    }
}

/// The menu Matinee: the GRI's `MenuMatinee` (the game's own cache), else the first object of its class (a stand-in
/// for `CacheMenuMatinee` when the GRI did not cache it).
fn find_op(vm: &mut ow_vm::api::Vm) -> Option<ObjRef> {
    let wi = vm.service::<ow_world::actors::Actors>().and_then(|a| a.try_borrow().ok()?.world_info());
    if let Some(gri) = wi.and_then(|w| object(read(&vm.space, w, "GRI").as_ref()))
        && let Some(op) = object(read(&vm.space, gri, "MenuMatinee").as_ref())
    {
        return Some(op);
    }
    // Not the class default object: the level's own op.
    let class = vm.defs.class_id(&mut vm.space, MENU_OP_CLASS).ok()?;
    vm.space.heap.handles().into_iter().find(|o| {
        vm.space.heap.get(*o).is_ok_and(|x| !x.destroyed && vm.space.classes.is_child_of(x.class, class))
            && !ow_attr::eval::object_path(&vm.space, *o).contains("Default__")
    })
}

/// The Kismet ops whose output links reach `op`: their path, the output's description and the input index.
fn feeders(vm: &mut ow_vm::api::Vm, op: ObjRef) -> Vec<(String, String, i32)> {
    let Ok(base) = vm.defs.class_id(&mut vm.space, "Engine.SequenceOp") else { return Vec::new() };
    let mut out = Vec::new();
    for o in vm.space.heap.handles() {
        if !vm.space.heap.get(o).is_ok_and(|x| !x.destroyed && vm.space.classes.is_child_of(x.class, base)) {
            continue;
        }
        let Some(Value::Array(outs)) = read(&vm.space, o, "OutputLinks") else { continue };
        for l in outs.iter() {
            let desc = field(&vm.space, l, "LinkDesc").and_then(|v| text(&vm.space, v)).unwrap_or_default();
            if let Some(Value::Array(links)) = field(&vm.space, l, "Links") {
                for k in links.iter() {
                    if object(field(&vm.space, k, "LinkedOp")) == Some(op) {
                        let input = match field(&vm.space, k, "InputLinkIdx") {
                            Some(Value::Int(i)) => *i,
                            _ => -1,
                        };
                        out.push((ow_attr::eval::object_path(&vm.space, o), desc.clone(), input));
                    }
                }
            }
        }
    }
    out
}

/// Lane R4-MENUFIX: the menu Matinee's play rate after `idle` seconds with no menu input: 0 (the camera holds its
/// start, the view the level's camera was placed at) until the op's `IdleTime`, then its `AutoPlayRate`. A stand-in for
/// the op's native update (not read), from its property names only: UNVERIFIED. Mouse input (`InputAxis`,
/// `ManualPlayRate`, the sensitivity scales) is not modelled. `None` when the op holds none of these.
pub fn menu_rate(space: &ObjectSpace, op: ObjRef, idle: f32) -> Option<f32> {
    let wait = float(space, op, "IdleTime")?;
    let auto = float(space, op, "AutoPlayRate")?;
    Some(if idle < wait { 0.0 } else { auto })
}

/// Once per world tick, after Kismet (module notes): publishes the menu camera's view while the menu Matinee plays.
/// Nothing happens on a map without one.
pub fn world_tick(vm: &mut ow_vm::api::Vm, dt: f32) {
    if vm.service::<MenuScene>().is_none() {
        let _ = vm.add_service(MenuScene::default());
    }
    let Some(svc) = vm.service::<MenuScene>() else { return };
    let cached = svc.borrow().op;
    let op = match cached {
        Some(op) => op,
        None => {
            let op = find_op(vm);
            let mut s = svc.borrow_mut();
            s.op = Some(op);
            // Which ops link into it (the report says what starts it).
            if let Some(o) = op {
                for (from, desc, input) in feeders(vm, o) {
                    *s.counts.entry(format!("menu Matinee fed by {from} output {desc:?} to input {input}")).or_default() += 1;
                }
            }
            let what = match op {
                Some(o) => format!("menu Matinee found: {}", ow_attr::eval::object_path(&vm.space, o)),
                None => "menu Matinee absent (not a menu level)".to_string(),
            };
            *s.counts.entry(what).or_default() += 1;
            op
        }
    };
    let Some(op) = op else { return };
    let playing = matches!(read(&vm.space, op, "bIsPlaying"), Some(Value::Bool(true)));
    if !playing {
        publish(None);
        *svc.borrow_mut().counts.entry("ticks with the menu Matinee not playing (no menu view)".into()).or_default() += 1;
        return;
    }
    // Lane R4-MENUFIX: the menu Matinee's rate (`menu_rate`), written where the fork's Kismet reads it.
    let idle = {
        let mut s = svc.borrow_mut();
        s.idle += dt.max(0.0);
        s.idle
    };
    if let Some(rate) = menu_rate(&vm.space, op, idle) {
        let class = vm.space.heap.get(op).map(|x| x.class).ok();
        if let Some(p) = class.and_then(|c| vm.space.prop(c, "PlayRate")) {
            let _ = vm.space.write(op, PropAddr::scalar(p), Value::Float(rate));
        }
    }
    let position = float(&vm.space, op, "Position").unwrap_or(0.0);
    let ow_vm::api::Vm { defs, space, .. } = vm;
    let view = read_rig(defs, space, op, position).and_then(|rig| view_now(space, &rig));
    let mut s = svc.borrow_mut();
    match &view {
        Ok(v) => {
            publish(Some(*v));
            *s.counts.entry("ticks with the menu view published".into()).or_default() += 1;
        }
        Err(e) => {
            publish(None);
            *s.counts.entry(format!("ticks with the menu view not read: {e}")).or_default() += 1;
        }
    }
    s.last = Some(view);
}

#[cfg(test)]
mod tests;
