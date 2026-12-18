//! BL2_MMO fork (decisions 2026-12-16-03 and -04; AI-assisted, Claude Code). The Status menu's map page
//! (`StatusMenuMapGFxObject`): its frame, header, transform, markers, centre and quick-access zoom.
//!
//! **Read in the executable** (`Borderlands2.exe`, own words; the listings stay under ignored `local/analysis/`). Each
//! exec calls a direct function; the fields it touches were matched to the class's declaration order (`ViewSize`
//! 0x1c0, `ViewOffset` 0x1c8, `DesiredCenter` 0x1d0, the flags at 0x1d8, `CurrScaleVal` 0x1e0,
//! `UnrealUnitsPerPixel` 0x1f4, `MapPlaceholderClip` 0x1f8, `MaskClip` 0x1fc, `InfoBoxClip` 0x200).
//!
//! - **InitMapFrameVars()**: `MaskClip` is the page's `mask` child; with one, `ViewSize` is its `_width` and
//!   `_height` and `ViewOffset` its `_x` and `_y`. `MapPlaceholderClip` is the `mapPlaceholder` child; with one,
//!   `ClipSize` is its `_width` and `_height`, both of `CoordScale` are 0.25 / `UnrealUnitsPerPixel`, and when both
//!   of `DesiredCenter` are below 0.0001 in size, `bDesiredCenterDirty` is set. `InfoBoxClip` is the `infoPanel`
//!   child; with one, it is made visible.
//! - **SetMapHeader()**: the current map's name (the world's map package name) looked up in the globals' level
//!   dependency list by `PersistentMap`: its `LevelName`, or `[FIXME: LevelName not specified]` when that is empty;
//!   `[ERROR: Level not in level list]` when no entry matches. It goes to the page's `header.mapName` text (the
//!   executable also strips a play-in-editor prefix, which the host never has).
//! - **GetUnrealMapScale()**: `CurrScaleVal` times 0.01.
//!
//! - **The map transform** (each `UpdateObjects` first): with a `TacticalMapVolume`, `Transform` is the inverse of
//!   the rotation by `MapYawOffset` (yaw only) and translation to the centre of the volume's brush bounds; without one,
//!   the identity. A world point goes to map coordinates as: `p'` = `p` through `Transform`; `s` = `CurrScaleVal` *
//!   0.01; map X = (`p'.Y` + 0.5) * `CoordScale.X` * `s`, map Y = (0.5 - `p'.X`) * `CoordScale.Y` * `s`. Angles are
//!   in degrees: (yaw - `MapYawOffset`) * 360 / 65536.
//! - **UpdateObjects(bForce)**: when `bDesiredCenterDirty` and the owner has a pawn, `DesiredCenter` is the pawn's map
//!   position, and `bDesiredCenterDirty` gives way to `bCenterDirty`. Each `MapObjects` entry loses `bIsDirty`; then,
//!   the first that applies: a remote player's replication info (not kept by the host: the host adds none); a
//!   `Player`'s pawn (its position and its angle); a `Vehicle` (angle + 90); a waypoint or area waypoint (the
//!   tracker's waypoint table, not kept by the host yet); and only with `bForce`, a `Landmark` (with its angle), a
//!   `ClientInteractiveObject`, or a non-zero `CustomObjectLoc`. One that applied gets `TransformedLocation` (its map
//!   position minus `DesiredCenter`), `Angle`, `Scale` 1 and `bIsDirty`.
//! - **FindPlayers()**: one entry per other player (none in the host's single player), then one for the owner:
//!   `Player`, `AS_IconClipPath` `players`, `AS_IconClipFrame` `player`, `bShowInfoBox`, `InfoBoxTitle` =
//!   `Title_Player`, `InfoBoxDesc` = the replication info's `GetHumanReadableName()`; then `bPlayersDirty`.
//! - **Fog of war** (script: `extStatusMenuMapPostMapMovieLoad` toggles each discovered area's blob): the save's discovered
//!   areas reach `PlayerSaveGame.WorldDiscoveryList` in `saves.rs`.
//! - **FindObjects()**: its sources are the compass targets (interactive objects with a compass icon; decision
//!   2026-12-18-05), the tracker's waypoint and area-waypoint tables, its vehicles and its mission givers (each in
//!   `find_objects`).
//! - **ApplyFlash()**: each entry that is dirty (or all, when `bPlayersDirty`) goes to the movie: without an
//!   `AS_IconPath`, `addLandmark(AS_IconClipPath, x, y, angle, scale, AS_IconClipFrame, AS_IconClipInnerFrame,
//!   bOptional)`, whose result becomes `AS_IconPath`; with one, `updateLandmark(AS_IconPath, ...)` with the same
//!   arguments; `bIsDirty` stays only while `AS_IconPath` is empty. With `bPlayersDirty`, the player slots after the
//!   players are hidden (`HidePlayerInfo(i)`, i up to 3) and the flag clears (the shown slots' `SetPlayerInfo` text is
//!   not ported). With `bCenterDirty`, `MapPlaceholderClip` moves to minus `DesiredCenter` and, with a volume, turns
//!   by `MapYawOffset` * -360 / 65536 degrees; the flag clears and `UpdateInfoBox()` runs (`update_info_box`).
//! - **QuickAccessInit()** (the map opened by its own key): the transform as above; the points are the owner's pawn
//!   and the tracker's waypoints (not kept by the host, so with one point nothing more happens). With two or more,
//!   at `CurrScaleVal` 100 their map box gives the centre; `CurrScaleVal` becomes the larger scale that fits the box
//!   in `ViewSize` (times 100 times 0.5), held to `MinScale`..`MaxScale`; `DesiredCenter` is that centre at the new
//!   scale, and `bDesiredCenterDirty` gives way to `bCenterDirty`.
//!
//! All UNVERIFIED in the running game.

use ow_combat::hit::bind_fn;
use ow_object::ids::ObjRef;
use ow_object::value::Value;
use ow_vm::api::Vm;
use ow_vm::error::VmError;

use ruffle_core::external::Value as Ext;

use super::saves::{build_struct, prop_kind, read, struct_get, struct_set, write};
use super::skill_tree_ui::{call, child};

const C: &str = "WillowGame.StatusMenuMapGFxObject.";

fn float(vm: &mut Vm, on: ObjRef, member: &str) -> Result<f32, VmError> {
    Ok(match call(vm, on, "GetFloat", vec![Value::string(member)])? {
        Value::Float(f) => f,
        _ => 0.0,
    })
}

fn set_vec2(vm: &mut Vm, o: ObjRef, name: &str, x: f32, y: f32) -> Result<(), VmError> {
    let Some(kind) = prop_kind(vm, o, name) else { return Ok(()) };
    if let Some(v) = build_struct(vm, &kind, &[("X", Value::Float(x)), ("Y", Value::Float(y))]) {
        write(vm, o, name, v)?;
    }
    Ok(())
}

fn vec2(vm: &Vm, o: ObjRef, name: &str) -> (f32, f32) {
    let Some(v) = read(vm, o, name) else { return (0.0, 0.0) };
    let f = |n: &str| match super::saves::struct_get(vm, &v, n) {
        Some(Value::Float(f)) => f,
        _ => 0.0,
    };
    (f("X"), f("Y"))
}

fn init_map_frame_vars(vm: &mut Vm, me: ObjRef) -> Result<(), VmError> {
    let mask = child(vm, me, "mask")?;
    write(vm, me, "MaskClip", Value::Object(mask))?;
    if let Some(m) = mask {
        let (w, h) = (float(vm, m, "_width")?, float(vm, m, "_height")?);
        set_vec2(vm, me, "ViewSize", w, h)?;
        let (x, y) = (float(vm, m, "_x")?, float(vm, m, "_y")?);
        set_vec2(vm, me, "ViewOffset", x, y)?;
    }
    let place = child(vm, me, "mapPlaceholder")?;
    write(vm, me, "MapPlaceholderClip", Value::Object(place))?;
    if let Some(p) = place {
        let (w, h) = (float(vm, p, "_width")?, float(vm, p, "_height")?);
        set_vec2(vm, me, "ClipSize", w, h)?;
        let upp = match read(vm, me, "UnrealUnitsPerPixel") {
            Some(Value::Float(f)) => f,
            _ => 0.0,
        };
        let s = 0.25 / upp;
        set_vec2(vm, me, "CoordScale", s, s)?;
        let (cx, cy) = vec2(vm, me, "DesiredCenter");
        if cx.abs() < 0.0001 && cy.abs() < 0.0001 {
            write(vm, me, "bDesiredCenterDirty", Value::Bool(true))?;
        }
    }
    let info = child(vm, me, "infoPanel")?;
    write(vm, me, "InfoBoxClip", Value::Object(info))?;
    if let Some(i) = info {
        call(vm, i, "SetVisible", vec![Value::Bool(true)])?;
    }
    Ok(())
}

fn set_map_header(vm: &mut Vm, me: ObjRef) -> Result<(), VmError> {
    let map = vm.service::<super::travel::LoadedMap>().map(|m| m.borrow().0.clone()).unwrap_or_default();
    let mut name = "[ERROR: Level not in level list]".to_string();
    for (persistent, level) in super::text_list::level_names(vm) {
        if persistent.eq_ignore_ascii_case(&map) {
            name = if level.is_empty() { "[FIXME: LevelName not specified]".to_string() } else { level };
            break;
        }
    }
    let Some(header) = child(vm, me, "header")? else { return Ok(()) };
    let Some(text) = child(vm, header, "mapName")? else { return Ok(()) };
    call(vm, text, "SetString", vec![Value::string("text"), Value::string(&name)])?;
    Ok(())
}

fn f32_of(v: Option<Value>) -> f32 {
    match v {
        Some(Value::Float(f)) => f,
        Some(Value::Int(i)) => i as f32,
        _ => 0.0,
    }
}

fn int_of(v: Option<Value>) -> i32 {
    match v {
        Some(Value::Int(i)) => i,
        Some(Value::Byte(b)) => i32::from(b),
        _ => 0,
    }
}

fn obj_of(v: Option<Value>) -> Option<ObjRef> {
    match v {
        Some(Value::Object(o)) => o,
        _ => None,
    }
}

fn bool_of(v: Option<Value>) -> bool {
    matches!(v, Some(Value::Bool(true)))
}

fn str_of(v: Option<Value>) -> String {
    match v {
        Some(Value::Str(s)) => s.to_string(),
        _ => String::new(),
    }
}

/// The three named float fields of a struct value (a vector's X, Y, Z).
fn vec3_of(vm: &Vm, v: &Value, names: [&str; 3]) -> Option<[f32; 3]> {
    let mut out = [0.0; 3];
    for (k, n) in names.iter().enumerate() {
        out[k] = match struct_get(vm, v, n)? {
            Value::Float(f) => f,
            Value::Int(i) => i as f32,
            _ => return None,
        };
    }
    Some(out)
}

fn location(vm: &Vm, actor: ObjRef) -> Option<[f32; 3]> {
    vec3_of(vm, &read(vm, actor, "Location")?, ["X", "Y", "Z"])
}

fn yaw(vm: &Vm, actor: ObjRef) -> i32 {
    read(vm, actor, "Rotation").and_then(|r| struct_get(vm, &r, "Yaw")).map_or(0, |v| int_of(Some(v)))
}

/// The engine's table sine and cosine of a rotator angle (16384 steps a turn).
fn sin_cos(angle: i32) -> (f32, f32) {
    let step = |a: i32| ((a >> 2) & 0x3fff) as f64 * std::f64::consts::TAU / 16384.0;
    (step(angle).sin() as f32, step(angle.wrapping_add(0x4000)).sin() as f32)
}

/// The world-space centre of a volume's brush bounds: its brush hulls' points placed by the actor's pre-pivot, scale,
/// rotation and location, boxed. None when the brush does not read.
pub(crate) fn brush_center(vm: &Vm, volume: ObjRef) -> Option<[f32; 3]> {
    let brush = obj_of(read(vm, volume, "BrushComponent"))?;
    let (package, index) = match vm.space.heap.get(brush).ok()?.origin {
        ow_object::heap::Origin::Export { package, index } | ow_object::heap::Origin::Resource { package, index } => {
            (package, index)
        }
        _ => return None,
    };
    let body = ow_assets::collision::read_brush_aggregate(vm.defs.packages().get(package), index).ok()?;
    let at = location(vm, volume)?;
    let scale = match read(vm, volume, "DrawScale") {
        Some(Value::Float(f)) => f,
        _ => 1.0,
    };
    let s3 = read(vm, volume, "DrawScale3D").and_then(|v| vec3_of(vm, &v, ["X", "Y", "Z"])).unwrap_or([1.0; 3]);
    let pivot = read(vm, volume, "PrePivot").and_then(|v| vec3_of(vm, &v, ["X", "Y", "Z"])).unwrap_or([0.0; 3]);
    let r = read(vm, volume, "Rotation").and_then(|v| vec3_of(vm, &v, ["Pitch", "Yaw", "Roll"])).unwrap_or([0.0; 3]);
    let axes = ow_assets::placement::rotator_axes(ow_core::units::Rotator::new(r[0] as i32, r[1] as i32, r[2] as i32));
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for h in &body.hulls {
        for v in &h.vertices {
            // UE3's brush transform: minus the pre-pivot, scaled, rotated, then moved.
            let l = [
                (v[0] - f64::from(pivot[0])) * f64::from(s3[0] * scale),
                (v[1] - f64::from(pivot[1])) * f64::from(s3[1] * scale),
                (v[2] - f64::from(pivot[2])) * f64::from(s3[2] * scale),
            ];
            for k in 0..3 {
                let w = at[k] + (l[0] * axes[0][k] + l[1] * axes[1][k] + l[2] * axes[2][k]) as f32;
                lo[k] = lo[k].min(w);
                hi[k] = hi[k].max(w);
            }
        }
    }
    (lo[0] <= hi[0]).then(|| [(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5, (lo[2] + hi[2]) * 0.5])
}

fn write_matrix(vm: &mut Vm, me: ObjRef, m: [[f32; 4]; 4]) -> Result<(), VmError> {
    let Some(kind) = prop_kind(vm, me, "Transform") else { return Ok(()) };
    let Some(zero) = build_struct(vm, &kind, &[]) else { return Ok(()) };
    let mut out = zero;
    for (row, name) in m.iter().zip(["XPlane", "YPlane", "ZPlane", "WPlane"]) {
        let Some(plane) = struct_get(vm, &out, name) else { continue };
        let mut p = plane;
        for (x, f) in row.iter().zip(["X", "Y", "Z", "W"]) {
            p = struct_set(vm, &p, f, Value::Float(*x));
        }
        out = struct_set(vm, &out, name, p);
    }
    write(vm, me, "Transform", out)
}

fn read_matrix(vm: &Vm, me: ObjRef) -> [[f32; 4]; 4] {
    let mut m = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]];
    let Some(t) = read(vm, me, "Transform") else { return m };
    for (row, name) in m.iter_mut().zip(["XPlane", "YPlane", "ZPlane", "WPlane"]) {
        let Some(p) = struct_get(vm, &t, name) else { continue };
        for (x, f) in row.iter_mut().zip(["X", "Y", "Z", "W"]) {
            if let Some(Value::Float(v)) = struct_get(vm, &p, f) {
                *x = v;
            }
        }
    }
    m
}

/// The inverse of the rotation by `yaw` (rows X = (c, s, 0), Y = (-s, c, 0), Z = (0, 0, 1)) then the move to `o`: the
/// transposed rotation, and the origin taken back through it.
fn inverse_yaw_at(yaw: i32, o: [f32; 3]) -> [[f32; 4]; 4] {
    let (s, c) = sin_cos(yaw);
    [[c, -s, 0.0, 0.0], [s, c, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [-(o[0] * c + o[1] * s), -(-o[0] * s + o[1] * c), -o[2], 1.0]]
}

/// The map transform (module notes).
fn update_transform(vm: &mut Vm, me: ObjRef) -> Result<(), VmError> {
    let mut m = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]];
    if let Some(volume) = obj_of(read(vm, me, "TacticalMapVolume")) {
        match brush_center(vm, volume) {
            Some(o) => {
                m = inverse_yaw_at(int_of(read(vm, me, "MapYawOffset")), o);
            }
            None => super::saves::note(vm, "map: the tactical map volume's brush bounds do not read"),
        }
    }
    write_matrix(vm, me, m)
}

/// A world point in map coordinates (module notes).
fn to_map(vm: &Vm, me: ObjRef, p: [f32; 3]) -> (f32, f32) {
    let m = read_matrix(vm, me);
    let x = m[0][0] * p[0] + m[3][0] + m[1][0] * p[1] + m[2][0] * p[2];
    let y = m[0][1] * p[0] + m[3][1] + m[1][1] * p[1] + m[2][1] * p[2];
    let s = f32_of(read(vm, me, "CurrScaleVal")) * 0.01;
    let (sx, sy) = vec2(vm, me, "CoordScale");
    ((y + 0.5) * sx * s, (0.5 - x) * sy * s)
}

fn degrees(yaw: i32, offset: i32) -> f32 {
    (yaw - offset) as f32 * 0.005_493_164
}

fn entries(vm: &Vm, me: ObjRef) -> Vec<Value> {
    match read(vm, me, "MapObjects") {
        Some(Value::Array(a)) => a.as_ref().clone(),
        _ => Vec::new(),
    }
}

fn set_entries(vm: &mut Vm, me: ObjRef, list: Vec<Value>) -> Result<(), VmError> {
    write(vm, me, "MapObjects", Value::array(list))
}

fn new_entry(vm: &Vm, me: ObjRef, fields: &[(&str, Value)]) -> Option<Value> {
    build_struct(vm, &prop_kind(vm, me, "MapObjects")?, fields)
}

fn flag(vm: &Vm, me: ObjRef, name: &str) -> bool {
    bool_of(read(vm, me, name))
}

fn update_objects(vm: &mut Vm, me: ObjRef, force: bool) -> Result<(), VmError> {
    update_transform(vm, me)?;
    let pawn = obj_of(read(vm, me, "PlayerOwner")).and_then(|pc| obj_of(read(vm, pc, "Pawn")));
    if flag(vm, me, "bDesiredCenterDirty")
        && let Some(at) = pawn.and_then(|p| location(vm, p))
    {
        let (x, y) = to_map(vm, me, at);
        set_vec2(vm, me, "DesiredCenter", x, y)?;
        write(vm, me, "bDesiredCenterDirty", Value::Bool(false))?;
        write(vm, me, "bCenterDirty", Value::Bool(true))?;
    }
    let offset = int_of(read(vm, me, "MapYawOffset"));
    let (cx, cy) = vec2(vm, me, "DesiredCenter");
    let mut list = entries(vm, me);
    for e in &mut list {
        *e = struct_set(vm, e, "bIsDirty", Value::Bool(false));
        let get = |n: &str| struct_get(vm, e, n);
        let mut placed: Option<((f32, f32), f32)> = None;
        let mut area: Option<(f32, &str)> = None;
        if obj_of(get("WPRI")).is_some() {
            // A remote player's replicated position: the host adds no such entry (module notes).
        } else if let Some(player) = obj_of(get("Player")) {
            if let Some(p) = obj_of(read(vm, player, "Pawn"))
                && let Some(at) = location(vm, p)
            {
                placed = Some((to_map(vm, me, at), degrees(yaw(vm, p), offset)));
            }
        } else if let Some(v) = obj_of(get("Vehicle")) {
            if let Some(at) = location(vm, v) {
                placed = Some((to_map(vm, me, at), degrees(yaw(vm, v), offset) + 90.0));
            }
        } else if bool_of(get("bWaypoint")) {
            let i = int_of(get("WaypointIndex"));
            if (0..6).contains(&i)
                && let Some((at, _, _)) = super::waypoint_slots::slot(vm, "ActiveWaypoints", i as usize)
                && at != [0.0; 3]
            {
                placed = Some((to_map(vm, me, at), 0.0));
            }
        } else if bool_of(get("bAreaWaypoint")) {
            let i = int_of(get("WaypointIndex"));
            if (0..4).contains(&i)
                && let Some((at, _, radius)) = super::waypoint_slots::slot(vm, "ActiveAreaWaypoints", i as usize)
                && at != [0.0; 3]
            {
                let (sx, _) = vec2(vm, me, "CoordScale");
                let size = radius as f32 * sx * f32_of(read(vm, me, "CurrScaleVal")) * 0.01 * 2.0;
                let inner = if size <= 100.0 {
                    "1x"
                } else if size <= 200.0 {
                    "2x"
                } else if size <= 300.0 {
                    "3x"
                } else {
                    "4x"
                };
                area = Some((size, inner));
                placed = Some((to_map(vm, me, at), 0.0));
            }
        } else if force {
            if let Some(l) = obj_of(get("Landmark")) {
                if let Some(at) = location(vm, l) {
                    placed = Some((to_map(vm, me, at), degrees(yaw(vm, l), offset)));
                }
            } else if let Some(o) = obj_of(get("ClientInteractiveObject")) {
                if let Some(at) = location(vm, o) {
                    placed = Some((to_map(vm, me, at), 0.0));
                }
            } else if let Some(at) = get("CustomObjectLoc").and_then(|v| vec3_of(vm, &v, ["X", "Y", "Z"]))
                && at != [0.0; 3]
            {
                placed = Some((to_map(vm, me, at), 0.0));
            }
        }
        if let Some(((x, y), angle)) = placed {
            let mut v = struct_set(vm, e, "bIsDirty", Value::Bool(true));
            if let Some(t) = struct_get(vm, &v, "TransformedLocation") {
                let t = struct_set(vm, &t, "X", Value::Float(x - cx));
                let t = struct_set(vm, &t, "Y", Value::Float(y - cy));
                v = struct_set(vm, &v, "TransformedLocation", t);
            }
            v = struct_set(vm, &v, "Angle", Value::Float(angle));
            v = struct_set(vm, &v, "Scale", Value::Float(area.map_or(1.0, |a| a.0)));
            if let Some((_, inner)) = area {
                v = struct_set(vm, &v, "AS_IconClipInnerFrame", Value::string(inner));
            }
            *e = v;
        }
    }
    set_entries(vm, me, list)
}

fn find_players(vm: &mut Vm, me: ObjRef) -> Result<(), VmError> {
    let Some(pc) = obj_of(read(vm, me, "PlayerOwner")) else {
        write(vm, me, "bPlayersDirty", Value::Bool(true))?;
        return Ok(());
    };
    let name = match obj_of(read(vm, pc, "PlayerReplicationInfo")) {
        Some(pri) => match call(vm, pri, "GetHumanReadableName", Vec::new())? {
            Value::Str(s) => s.to_string(),
            _ => String::new(),
        },
        None => String::new(),
    };
    let title = read(vm, me, "Title_Player").unwrap_or(Value::string(""));
    if let Some(e) = new_entry(
        vm,
        me,
        &[
            ("Player", Value::Object(Some(pc))),
            ("AS_IconClipPath", Value::string("players")),
            ("AS_IconClipFrame", Value::string("player")),
            ("bShowInfoBox", Value::Bool(true)),
            ("InfoBoxTitle", title),
            ("InfoBoxDesc", Value::string(&name)),
        ],
    ) {
        let mut list = entries(vm, me);
        list.push(e);
        set_entries(vm, me, list)?;
    }
    write(vm, me, "bPlayersDirty", Value::Bool(true))
}

fn apply_flash(vm: &mut Vm, me: ObjRef) -> Result<(), VmError> {
    let players_dirty = flag(vm, me, "bPlayersDirty");
    let mut list = entries(vm, me);
    let mut shown = 1;
    for e in &mut list {
        if !players_dirty && !bool_of(struct_get(vm, e, "bIsDirty")) {
            continue;
        }
        let get = |n: &str| struct_get(vm, e, n);
        let (x, y) = get("TransformedLocation").map_or((0.0, 0.0), |t| {
            (f32_of(struct_get(vm, &t, "X")), f32_of(struct_get(vm, &t, "Y")))
        });
        let path = str_of(get("AS_IconPath"));
        let add = path.is_empty();
        let args = vec![
            Ext::String(if add { str_of(get("AS_IconClipPath")) } else { path.clone() }),
            Ext::Number(f64::from(x)),
            Ext::Number(f64::from(y)),
            Ext::Number(f64::from(f32_of(get("Angle")))),
            Ext::Number(f64::from(f32_of(get("Scale")))),
            Ext::String(str_of(get("AS_IconClipFrame"))),
            Ext::String(str_of(get("AS_IconClipInnerFrame"))),
            Ext::Bool(bool_of(get("bOptional"))),
        ];
        let is_remote = obj_of(get("WPRI")).is_some();
        let path = if add {
            match super::movies::object_invoke(vm, me, "addLandmark", args)? {
                Some(Ext::String(p)) => p,
                _ => String::new(),
            }
        } else {
            super::movies::object_invoke(vm, me, "updateLandmark", args)?;
            path
        };
        let mut v = struct_set(vm, e, "AS_IconPath", Value::string(&path));
        v = struct_set(vm, &v, "bIsDirty", Value::Bool(path.is_empty()));
        *e = v;
        if is_remote {
            shown += 1;
        }
    }
    set_entries(vm, me, list)?;
    if players_dirty {
        for i in shown..4 {
            call(vm, me, "HidePlayerInfo", vec![Value::Int(i)])?;
        }
        write(vm, me, "bPlayersDirty", Value::Bool(false))?;
    }
    if flag(vm, me, "bCenterDirty") {
        if let Some(clip) = obj_of(read(vm, me, "MapPlaceholderClip")) {
            let (cx, cy) = vec2(vm, me, "DesiredCenter");
            call(vm, clip, "SetFloat", vec![Value::string("_x"), Value::Float(-cx)])?;
            call(vm, clip, "SetFloat", vec![Value::string("_y"), Value::Float(-cy)])?;
            if obj_of(read(vm, me, "TacticalMapVolume")).is_some() {
                let r = int_of(read(vm, me, "MapYawOffset")) as f32 * -0.005_493_164;
                call(vm, clip, "SetFloat", vec![Value::string("_rotation"), Value::Float(r)])?;
            }
        }
        write(vm, me, "bCenterDirty", Value::Bool(false))?;
        update_info_box(vm, me)?;
    }
    Ok(())
}

/// `UpdateInfoBox()` (decision 2026-12-18-08; own words from the executable). With an `InfoBoxClip` and the cursor
/// (`CursorPos`, relative to the view's centre) inside the view (|x| * 2 <= `ViewSize.X`, the same for y), the entry
/// nearest the cursor that has `bShowInfoBox` and lies within `InfoBoxDistance` (an area waypoint: within its slot's
/// radius scaled as its icon, when that is larger) is picked; an entry with a custom location, or one after an area pick,
/// replaces the pick even when farther. No pick: the box plays `out` (when one was shown) and `InfoBoxIconIndex` becomes
/// -1. A pick: the box plays `in` when none was shown; for a new pick, `inner.MapInfoTitle.text` := `InfoBoxTitle`,
/// `inner.MapInfoDesc.htmlText` := `InfoBoxDesc` (markup resolved), `inner.MapInfoBkgd._height` := the description's
/// `textHeight` + 58, and the box goes beside the icon: `_x` = icon x + `_width` * -0.55 (0.55 when the icon is in the
/// view's left eighth, x < `ViewSize.X` * 0.125), `_y` = icon y + 50 + `_height` * 0.55 (-0.55 when y >
/// `ViewSize.Y` * -0.175). Not ported: the movie flag that stops the search, the `InfoboxPopup` sound, and the gamepad
/// case that keeps the box in place. UNVERIFIED.
fn update_info_box(vm: &mut Vm, me: ObjRef) -> Result<(), VmError> {
    let Some(info) = obj_of(read(vm, me, "InfoBoxClip")) else { return Ok(()) };
    let (cx, cy) = vec2(vm, me, "CursorPos");
    let (vw, vh) = vec2(vm, me, "ViewSize");
    let list = entries(vm, me);
    let mut best: i32 = -1;
    if cx.abs() * 2.0 <= vw && cy.abs() * 2.0 <= vh {
        let gri = super::waypoint_slots::game_replication_info(vm);
        let near = {
            let d = match read(vm, me, "InfoBoxDistance") {
                Some(Value::Float(f)) => f,
                _ => 0.0,
            };
            d * d
        };
        let (sx, _) = vec2(vm, me, "CoordScale");
        let scale = match read(vm, me, "CurrScaleVal") {
            Some(Value::Float(f)) => f,
            _ => 0.0,
        };
        let (mut best_d, mut best_area) = (100_000_000.0f32, false);
        for (i, e) in list.iter().enumerate() {
            let at = struct_get(vm, e, "TransformedLocation").map(|v| {
                let f = |n: &str| match struct_get(vm, &v, n) {
                    Some(Value::Float(f)) => f,
                    _ => 0.0,
                };
                (f("X"), f("Y"))
            });
            let Some((x, y)) = at else { continue };
            let d2 = (x - cx) * (x - cx) + (y - cy) * (y - cy);
            let custom = struct_get(vm, e, "CustomObjectLoc").and_then(|v| vec3_of(vm, &v, ["X", "Y", "Z"])).is_some_and(|l| l != [0.0; 3]);
            let mut area = bool_of(struct_get(vm, e, "bAreaWaypoint"));
            let mut reach = near;
            if area && gri.is_some() {
                let index = int_of(struct_get(vm, e, "WaypointIndex"));
                let radius = super::waypoint_slots::slot(vm, "ActiveAreaWaypoints", index.max(0) as usize).map_or(0, |s| s.2);
                let r = radius as f32 * sx * scale * 0.01;
                reach = r * r;
                if reach < near {
                    reach = near;
                    area = false;
                }
            }
            if bool_of(struct_get(vm, e, "bShowInfoBox")) && d2 < reach && (d2 < best_d || custom || best_area) {
                best_area = area;
                best_d = d2;
                best = i as i32;
            }
        }
    }
    let shown = int_of(read(vm, me, "InfoBoxIconIndex"));
    if best == -1 {
        if shown != -1 {
            call(vm, info, "GotoAndPlay", vec![Value::string("out")])?;
        }
        write(vm, me, "InfoBoxIconIndex", Value::Int(-1))?;
        return Ok(());
    }
    if shown == -1 {
        call(vm, info, "GotoAndPlay", vec![Value::string("in")])?;
    }
    if shown == best {
        return Ok(());
    }
    let Some(inner) = child(vm, info, "inner")? else { return Ok(()) };
    let (Some(title), Some(desc), Some(bkgd)) =
        (child(vm, inner, "MapInfoTitle")?, child(vm, inner, "MapInfoDesc")?, child(vm, inner, "MapInfoBkgd")?)
    else {
        return Ok(());
    };
    write(vm, me, "InfoBoxIconIndex", Value::Int(best))?;
    let e = &list[best as usize];
    let text = |n: &str| match struct_get(vm, e, n) {
        Some(Value::Str(s)) => s.to_string(),
        _ => String::new(),
    };
    let (t, d) = (text("InfoBoxTitle"), text("InfoBoxDesc"));
    let d = super::movies::resolve_text(vm, &d).unwrap_or(d);
    call(vm, title, "SetString", vec![Value::string("text"), Value::string(&t)])?;
    call(vm, desc, "SetString", vec![Value::string("htmlText"), Value::string(&d)])?;
    let h = float(vm, desc, "textHeight")?;
    call(vm, bkgd, "SetFloat", vec![Value::string("_height"), Value::Float(h + 58.0)])?;
    let (x, y) = struct_get(vm, e, "TransformedLocation")
        .map(|v| {
            let f = |n: &str| match struct_get(vm, &v, n) {
                Some(Value::Float(f)) => f,
                _ => 0.0,
            };
            (f("X"), f("Y"))
        })
        .unwrap_or((0.0, 0.0));
    let kx = if x < vw * 0.125 { 0.55 } else { -0.55 };
    let w = float(vm, info, "_width")?;
    call(vm, info, "SetFloat", vec![Value::string("_x"), Value::Float(x + w * kx)])?;
    let ky = if vh * -0.175 < y { -0.55 } else { 0.55 };
    let hh = float(vm, info, "_height")?;
    call(vm, info, "SetFloat", vec![Value::string("_y"), Value::Float(y + 50.0 + hh * ky)])?;
    Ok(())
}

fn push_entry(vm: &mut Vm, me: ObjRef, fields: &[(&str, Value)]) -> Result<(), VmError> {
    if let Some(e) = new_entry(vm, me, fields) {
        let mut list = entries(vm, me);
        list.push(e);
        set_entries(vm, me, list)?;
    }
    Ok(())
}

fn vector_value(vm: &Vm, me: ObjRef, at: [f32; 3]) -> Option<Value> {
    let e = new_entry(vm, me, &[])?;
    let v = struct_get(vm, &e, "CustomObjectLoc")?;
    let v = struct_set(vm, &v, "X", Value::Float(at[0]));
    let v = struct_set(vm, &v, "Y", Value::Float(at[1]));
    Some(struct_set(vm, &v, "Z", Value::Float(at[2])))
}

fn str_prop(vm: &Vm, o: ObjRef, name: &str) -> Value {
    Value::string(&str_of(read(vm, o, name)))
}

fn find_objects(vm: &mut Vm, me: ObjRef) -> Result<(), VmError> {
    // 1. The compass targets (decision 2026-12-18-05): every interactive object on the compass (the globals' list; here
    // every live `WillowInteractiveObject`, UNVERIFIED stand-in), not hidden, whose `CompassIcon` is below 17 and whose
    // `CompassIconFrames` entry is not empty. A travel station whose `AssociatedStationDefinitionName` is not in the
    // owner's `ActivatedTeleportersList` shows `questionmark` instead. Its info box: `GetMapDisplayHeader` as the
    // title and `GetMapDisplayName` as the text (the object's `IMapDisplayInfo`).
    add_compass_targets(vm, me)?;
    let Some(gri) = super::waypoint_slots::game_replication_info(vm) else { return Ok(()) };
    super::waypoint_slots::refresh(vm)?;
    super::director_icons::refresh(vm)?;
    // 2. The point waypoint slots.
    for i in 0..super::waypoint_slots::POINT_SLOTS {
        let Some((at, objective, _)) = super::waypoint_slots::slot(vm, "ActiveWaypoints", i) else { continue };
        if at == [0.0; 3] {
            continue;
        }
        let Some(loc) = vector_value(vm, me, at) else { continue };
        let mut fields = vec![
            ("bWaypoint", Value::Bool(true)),
            ("WaypointIndex", Value::Int(i as i32)),
            ("CustomObjectLoc", loc),
            ("AS_IconClipPath", Value::string("landmarks")),
            ("AS_IconClipFrame", Value::string("objective")),
        ];
        match objective {
            Some(o) => {
                let title = str_prop(vm, me, "Title_Objective");
                let desc = Value::string(&super::waypoint_slots::objective_name(vm, o));
                let optional = matches!(read(vm, o, "bObjectiveIsOptional"), Some(Value::Bool(true)));
                fields.extend([
                    ("bShowInfoBox", Value::Bool(true)),
                    ("InfoBoxTitle", title),
                    ("InfoBoxDesc", desc),
                    ("bOptional", Value::Bool(optional)),
                ]);
            }
            // A slot with no objective is a mission director's turn-in marker. The game checks the tracked mission's
            // turn-in data against this level before it gives the box (not ported: read as true here, UNVERIFIED):
            // the title is the mission's name and the text `MissionTurnIn`.
            None => {
                let mission = obj_of(read(vm, gri, "MissionTracker")).and_then(|t| obj_of(read(vm, t, "ActiveMission")));
                if let Some(mission) = mission {
                    let _ = vm.defs.ensure_loaded(&mut vm.space, mission);
                    let title = str_prop(vm, mission, "MissionName");
                    let desc = str_prop(vm, me, "MissionTurnIn");
                    fields.extend([("bShowInfoBox", Value::Bool(true)), ("InfoBoxTitle", title), ("InfoBoxDesc", desc)]);
                }
            }
        }
        push_entry(vm, me, &fields)?;
    }
    // 3. The area waypoint slots.
    for i in 0..super::waypoint_slots::AREA_SLOTS {
        let Some((at, objective, _)) = super::waypoint_slots::slot(vm, "ActiveAreaWaypoints", i) else { continue };
        if at == [0.0; 3] {
            continue;
        }
        let Some(loc) = vector_value(vm, me, at) else { continue };
        let mut fields = vec![
            ("bAreaWaypoint", Value::Bool(true)),
            ("WaypointIndex", Value::Int(i as i32)),
            ("CustomObjectLoc", loc),
            ("AS_IconClipPath", Value::string("landmarks")),
            ("AS_IconClipFrame", Value::string("areaWaypoint")),
            ("AS_IconClipInnerFrame", Value::string("1x")),
        ];
        if let Some(o) = objective {
            let title = str_prop(vm, me, "Title_AreaObjective");
            let desc = Value::string(&super::waypoint_slots::objective_name(vm, o));
            fields.extend([("bShowInfoBox", Value::Bool(true)), ("InfoBoxTitle", title), ("InfoBoxDesc", desc)]);
        }
        push_entry(vm, me, &fields)?;
    }
    // 4. The players' spawned vehicles (their info box text comes from an interface not ported; counted).
    let vehicles: Vec<ObjRef> = super::saves::read_elements(vm, gri, "PlayerSpawnedVehicles")
        .into_iter()
        .filter_map(|v| obj_of(Some(v)))
        .collect();
    for v in vehicles {
        super::saves::note(vm, "map: a vehicle's info box text is not ported");
        push_entry(
            vm,
            me,
            &[
                ("Vehicle", Value::Object(Some(v))),
                ("AS_IconClipPath", Value::string("landmarks")),
                ("AS_IconClipFrame", Value::string("Vehicle")),
            ],
        )?;
    }
    // 5. The tracker's mission director icons (`IconHelper_Directors`).
    if let Some(tracker) = obj_of(read(vm, gri, "MissionTracker")) {
        let directors = super::saves::read_elements(vm, tracker, "IconHelper_Directors");
        for d in directors {
            let ends = bool_of(struct_get(vm, &d, "bEnds"));
            let begins = bool_of(struct_get(vm, &d, "bBegins"));
            if !ends && !begins {
                continue;
            }
            // Read as: an icon without its mission ends the whole search here (UNVERIFIED reading of the jump).
            let Some(mission) = obj_of(struct_get(vm, &d, "ActionableMissionDefinition")) else { return Ok(()) };
            let at = struct_get(vm, &d, "Location").and_then(|v| vec3_of(vm, &v, ["X", "Y", "Z"])).unwrap_or([0.0; 3]);
            let Some(loc) = vector_value(vm, me, at) else { continue };
            let _ = vm.defs.ensure_loaded(&mut vm.space, mission);
            let mut desc = str_of(read(vm, mission, "MissionName"));
            if bool_of(struct_get(vm, &d, "bHasMoreActionableMissions")) {
                desc = format!("{desc}\n{}", str_of(read(vm, me, "AndMore")));
            }
            let (frame, title) =
                if ends { ("missionComplete", "Title_MissionComplete") } else { ("missionNew", "Title_MissionAvailable") };
            let title = str_prop(vm, me, title);
            push_entry(
                vm,
                me,
                &[
                    ("AS_IconClipPath", Value::string("landmarks")),
                    ("AS_IconClipFrame", Value::string(frame)),
                    ("CustomObjectLoc", loc),
                    ("bShowInfoBox", Value::Bool(true)),
                    ("InfoBoxTitle", title),
                    ("InfoBoxDesc", Value::string(&desc)),
                ],
            )?;
        }
    }
    // 6. The owner's custom waypoint.
    if custom_location(vm, me).is_some_and(|at| at != [0.0; 3]) {
        add_custom_objective(vm, me)?;
        write(vm, me, "bCenterDirty", Value::Bool(true))?;
        update_objects(vm, me, true)?;
        apply_flash(vm, me)?;
    }
    Ok(())
}

fn add_compass_targets(vm: &mut Vm, me: ObjRef) -> Result<(), VmError> {
    let frames = super::saves::read_elements(vm, me, "CompassIconFrames");
    let Some(class) = vm.space.classes.by_path("WillowGame.WillowInteractiveObject") else { return Ok(()) };
    let actors: Vec<ObjRef> = match vm.service::<ow_world::actors::Actors>() {
        Some(a) => a.try_borrow().map(|a| a.list().to_vec()).unwrap_or_default(),
        None => return Ok(()),
    };
    let visited: Vec<String> = obj_of(read(vm, me, "PlayerOwner"))
        .and_then(|pc| match read(vm, pc, "ActivatedTeleportersList") {
            Some(Value::Array(a)) => Some(a.iter().map(|v| name_text(vm, v)).collect()),
            _ => None,
        })
        .unwrap_or_default();
    for a in actors {
        let Ok(x) = vm.space.heap.get(a) else { continue };
        if !vm.space.classes.is_child_of(x.class, class) || ow_world::actors::is_destroyed(&vm.space, a).unwrap_or(true) {
            continue;
        }
        if matches!(read(vm, a, "bHidden"), Some(Value::Bool(true))) {
            continue;
        }
        let icon = match read(vm, a, "CompassIcon") {
            Some(Value::Byte(b)) => b as usize,
            _ => continue,
        };
        if icon >= 17 {
            continue;
        }
        let mut frame = str_of(frames.get(icon).cloned());
        if frame.is_empty() {
            continue;
        }
        let station = read(vm, a, "AssociatedStationDefinitionName").map(|v| name_text(vm, &v)).unwrap_or_default();
        if !station.is_empty() && !station.eq_ignore_ascii_case("None") && !visited.iter().any(|v| v.eq_ignore_ascii_case(&station)) {
            frame = "questionmark".into();
        }
        let title = call(vm, a, "GetMapDisplayHeader", Vec::new()).unwrap_or(Value::string(""));
        let desc = call(vm, a, "GetMapDisplayName", Vec::new()).unwrap_or(Value::string(""));
        push_entry(
            vm,
            me,
            &[
                ("ClientInteractiveObject", Value::Object(Some(a))),
                ("AS_IconClipPath", Value::string("landmarks")),
                ("AS_IconClipFrame", Value::string(&frame)),
                ("bShowInfoBox", Value::Bool(true)),
                ("InfoBoxTitle", title),
                ("InfoBoxDesc", desc),
            ],
        )?;
    }
    Ok(())
}

fn name_text(vm: &Vm, v: &Value) -> String {
    match v {
        Value::Name(n) => vm.space.names.text(*n).to_string(),
        Value::Str(s) => s.to_string(),
        _ => String::new(),
    }
}

fn custom_location(vm: &Vm, me: ObjRef) -> Option<[f32; 3]> {
    let pc = obj_of(read(vm, me, "PlayerOwner"))?;
    vec3_of(vm, &read(vm, pc, "CustomWaypointLocation")?, ["X", "Y", "Z"])
}

/// The first entry whose `AS_IconClipFrame` is `CustomObjective` (case ignored), or -1.
fn custom_index(vm: &Vm, me: ObjRef) -> i32 {
    entries(vm, me)
        .iter()
        .position(|e| str_of(struct_get(vm, e, "AS_IconClipFrame")).eq_ignore_ascii_case("CustomObjective"))
        .map_or(-1, |i| i as i32)
}

fn add_custom_objective(vm: &mut Vm, me: ObjRef) -> Result<(), VmError> {
    let at = custom_location(vm, me);
    let i = custom_index(vm, me);
    if i == -1 {
        let title = str_prop(vm, me, "Title_CustomObjective");
        let desc = str_prop(vm, me, "CustomObjectiveToggle");
        let mut fields = vec![
            ("AS_IconClipPath", Value::string("landmarks")),
            ("AS_IconClipFrame", Value::string("CustomObjective")),
            ("bShowInfoBox", Value::Bool(true)),
            ("InfoBoxTitle", title),
            ("InfoBoxDesc", desc),
        ];
        if let Some(at) = at
            && let Some(loc) = vector_value(vm, me, at)
        {
            fields.extend([("CustomObjectLoc", loc), ("bIsDirty", Value::Bool(true))]);
        }
        return push_entry(vm, me, &fields);
    }
    let (Some(at), mut list) = (at, entries(vm, me)) else { return Ok(()) };
    let Some(loc) = vector_value(vm, me, at) else { return Ok(()) };
    if let Some(e) = list.get_mut(i as usize) {
        let v = struct_set(vm, e, "CustomObjectLoc", loc);
        *e = struct_set(vm, &v, "bIsDirty", Value::Bool(true));
    }
    set_entries(vm, me, list)
}

fn remove_custom_objective(vm: &mut Vm, me: ObjRef) -> Result<(), VmError> {
    let i = custom_index(vm, me);
    if i < 0 {
        return Ok(());
    }
    let mut list = entries(vm, me);
    let Some(e) = list.get(i as usize) else { return Ok(()) };
    let path = str_of(struct_get(vm, e, "AS_IconPath"));
    super::movies::object_invoke(vm, me, "removeLandmark", vec![Ext::String(path)])?;
    list.remove(i as usize);
    set_entries(vm, me, list)
}

/// A map point back in the world (the inverse of `to_map`, at the transform's height).
fn from_map(vm: &Vm, me: ObjRef, p: (f32, f32)) -> [f32; 3] {
    let m = read_matrix(vm, me);
    let k = 1.0 / (f32_of(read(vm, me, "CurrScaleVal")) * 0.01);
    let (sx, sy) = vec2(vm, me, "CoordScale");
    let a = -((k * p.1) / sy - 0.5) - m[3][0];
    let b = ((k * p.0) / sx - 0.5) - m[3][1];
    let c = -m[3][2];
    [
        m[0][0] * a + m[0][1] * b + m[0][2] * c,
        m[1][0] * a + m[1][1] * b + m[1][2] * c,
        m[2][0] * a + m[2][1] * b + m[2][2] * c,
    ]
}

fn place_custom_objective(vm: &mut Vm, me: ObjRef) -> Result<(), VmError> {
    let i = custom_index(vm, me);
    let pc = obj_of(read(vm, me, "PlayerOwner"));
    let selected = int_of(read(vm, me, "InfoBoxIconIndex"));
    if i != -1 && selected != -1 && selected == i {
        // Choosing the custom waypoint's own marker removes it.
        if let Some(pc) = pc
            && let Some(zero) = vector_value(vm, me, [0.0; 3])
        {
            write(vm, pc, "CustomWaypointLocation", zero)?;
        }
        remove_custom_objective(vm, me)?;
    } else {
        let (cx, cy) = vec2(vm, me, "DesiredCenter");
        let (ux, uy) = vec2(vm, me, "CursorPos");
        let at = from_map(vm, me, (cx + ux, cy + uy));
        if let Some(pc) = pc
            && let Some(v) = vector_value(vm, me, at)
        {
            write(vm, pc, "CustomWaypointLocation", v)?;
        }
        add_custom_objective(vm, me)?;
    }
    write(vm, me, "bCenterDirty", Value::Bool(true))?;
    update_objects(vm, me, true)?;
    apply_flash(vm, me)
}

fn quick_access_init(vm: &mut Vm, me: ObjRef) -> Result<(), VmError> {
    update_transform(vm, me)?;
    let mut points = Vec::new();
    if let Some(at) = obj_of(read(vm, me, "PlayerOwner"))
        .and_then(|pc| obj_of(read(vm, pc, "Pawn")))
        .and_then(|p| location(vm, p))
    {
        points.push(at);
    }
    super::waypoint_slots::refresh(vm)?;
    for (name, n) in [("ActiveWaypoints", 6), ("ActiveAreaWaypoints", 4)] {
        for i in 0..n {
            if let Some((at, _, _)) = super::waypoint_slots::slot(vm, name, i)
                && at != [0.0; 3]
            {
                points.push(at);
            }
        }
    }
    if points.len() < 2 {
        return Ok(());
    }
    write(vm, me, "CurrScaleVal", Value::Float(100.0))?;
    let (mut lo, mut hi) = ([1.0e7f32; 2], [-1.0e7f32; 2]);
    for p in &points {
        let (x, y) = to_map(vm, me, *p);
        lo = [lo[0].min(x), lo[1].min(y)];
        hi = [hi[0].max(x), hi[1].max(y)];
    }
    let (cx, cy) = ((lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5);
    let (sx, sy) = vec2(vm, me, "CoordScale");
    // The centre back in the transformed space at scale 100 (k = 1).
    let (ty, tx) = (cx / sx - 0.5, 0.5 - cy / sy);
    let (vw, vh) = vec2(vm, me, "ViewSize");
    let fit = (vw / (hi[0] - lo[0])).min(vh / (hi[1] - lo[1])) * 100.0 * 0.5;
    let min = f32_of(read(vm, me, "MinScale"));
    let max = f32_of(read(vm, me, "MaxScale"));
    let scale = if fit < min {
        min
    } else if fit >= max {
        max
    } else {
        fit
    };
    write(vm, me, "CurrScaleVal", Value::Float(scale))?;
    let k = scale * 0.01;
    set_vec2(vm, me, "DesiredCenter", (ty + 0.5) * sx * k, (0.5 - tx) * sy * k)?;
    write(vm, me, "bDesiredCenterDirty", Value::Bool(false))?;
    write(vm, me, "bCenterDirty", Value::Bool(true))
}

pub fn register(vm: &mut Vm) -> Result<(), VmError> {
    bind_fn(vm, &format!("{C}QuickAccessInit"), |c| {
        if let Some(me) = c.this {
            quick_access_init(c.vm, me)?;
        }
        Ok(Value::None)
    })?;
    bind_fn(vm, &format!("{C}UpdateObjects"), |c| {
        let force = matches!(c.arg(0), Ok(Value::Bool(true)));
        if let Some(me) = c.this {
            update_objects(c.vm, me, force)?;
        }
        Ok(Value::None)
    })?;
    bind_fn(vm, &format!("{C}FindPlayers"), |c| {
        if let Some(me) = c.this {
            find_players(c.vm, me)?;
        }
        Ok(Value::None)
    })?;
    bind_fn(vm, &format!("{C}FindObjects"), |c| {
        if let Some(me) = c.this {
            find_objects(c.vm, me)?;
        }
        Ok(Value::None)
    })?;
    bind_fn(vm, &format!("{C}GetCustomObjectiveIndex"), |c| {
        Ok(Value::Int(c.this.map_or(-1, |me| custom_index(c.vm, me))))
    })?;
    bind_fn(vm, &format!("{C}HasCustomObjective"), |c| {
        Ok(Value::Bool(c.this.is_some_and(|me| custom_index(c.vm, me) != -1)))
    })?;
    bind_fn(vm, &format!("{C}AddCustomObjective"), |c| {
        if let Some(me) = c.this {
            add_custom_objective(c.vm, me)?;
        }
        Ok(Value::None)
    })?;
    bind_fn(vm, &format!("{C}RemoveCustomObjective"), |c| {
        if let Some(me) = c.this {
            remove_custom_objective(c.vm, me)?;
        }
        Ok(Value::None)
    })?;
    bind_fn(vm, &format!("{C}PlaceCustomObjective"), |c| {
        if let Some(me) = c.this {
            place_custom_objective(c.vm, me)?;
        }
        Ok(Value::None)
    })?;
    bind_fn(vm, &format!("{C}ApplyFlash"), |c| {
        if let Some(me) = c.this {
            apply_flash(c.vm, me)?;
        }
        Ok(Value::None)
    })?;
    bind_fn(vm, &format!("{C}UpdateInfoBox"), |c| {
        if let Some(me) = c.this {
            update_info_box(c.vm, me)?;
        }
        Ok(Value::None)
    })?;
    bind_fn(vm, &format!("{C}InitMapFrameVars"), |c| {
        if let Some(me) = c.this {
            init_map_frame_vars(c.vm, me)?;
        }
        Ok(Value::None)
    })?;
    bind_fn(vm, &format!("{C}SetMapHeader"), |c| {
        if let Some(me) = c.this {
            set_map_header(c.vm, me)?;
        }
        Ok(Value::None)
    })?;
    bind_fn(vm, &format!("{C}GetUnrealMapScale"), |c| {
        let Some(me) = c.this else { return Ok(Value::Float(0.0)) };
        let s = match read(c.vm, me, "CurrScaleVal") {
            Some(Value::Float(f)) => f,
            _ => 0.0,
        };
        Ok(Value::Float(s * 0.01))
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{degrees, inverse_yaw_at, sin_cos};

    fn apply(m: &[[f32; 4]; 4], p: [f32; 3]) -> [f32; 3] {
        let mut out = [0.0; 3];
        for (k, o) in out.iter_mut().enumerate() {
            *o = m[0][k] * p[0] + m[1][k] * p[1] + m[2][k] * p[2] + m[3][k];
        }
        out
    }

    #[test]
    fn the_inverse_takes_the_origin_to_zero_and_undoes_the_yaw() {
        let o = [100.0, -50.0, 7.0];
        let m = inverse_yaw_at(0x4000, o);
        let at = apply(&m, o);
        assert!(at.iter().all(|x| x.abs() < 1e-3), "{at:?}");
        // A quarter turn: the rotated X axis is world +Y, so a point one unit along +Y from the origin is local +X.
        let p = apply(&m, [o[0], o[1] + 1.0, o[2]]);
        assert!((p[0] - 1.0).abs() < 1e-4 && p[1].abs() < 1e-4, "{p:?}");
    }

    #[test]
    fn table_angles_and_degrees() {
        let (s, c) = sin_cos(0);
        assert!(s.abs() < 1e-6 && (c - 1.0).abs() < 1e-6);
        assert!((degrees(0x4000, 0) - 90.0).abs() < 1e-3);
        assert!((degrees(0, 0x4000) + 90.0).abs() < 1e-3);
    }
}
