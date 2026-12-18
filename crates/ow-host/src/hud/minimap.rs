//! BL2_MMO fork (AI-assisted, Claude Code; decision 2026-12-18-02). The minimap's map: the level's tactical map movie
//! loaded into the HUD's minimap and placed under the player, as `HUDWidget_Minimap`'s natives do (own words from the
//! executable: `Init`, `InitOverheadMapVolume`, `SetMapMovie`, `Update`; listings stay under ignored `local/analysis/`).
//!
//! - **Set-up** (`Init`, `InitOverheadMapVolume`): the world radius is the HUD movie definition's `MinimapRadius`. The
//!   map is player relative unless the controller's `bAbsoluteMinimap` is set. The world's map info
//!   (`WorldInfo.GetMapInfo`, a `WillowMapInfo`) gives `TacticalMapVolume` and `TacticalMapMovie`; without both there
//!   is no map. Units per pixel are `WillowTacticalMapVolume`'s configured `UnrealUnitsPerPixel` (the class default)
//!   times 4; a value under 1 stops the set-up. The map's yaw offset is the volume's `NorthOffsetInDegreesClockwise`
//!   times 65536 / 360, as an integer. The minimap clip's `setMapMovie` gets the map movie's load path
//!   (`SwfMovie.GetPathForLoadMovie`).
//! - **Each update** (`Update`): the player's place is the pawn's `Location` (the view point without a pawn) and the
//!   yaw the controller's `Rotation.Yaw`. With `d` the place minus the centre of the volume's brush bounds and
//!   `k` = 48 / world radius, the map clip `mapPlaceholder` goes to x = k (s dx - c dy), y = k (c dx + s dy), where
//!   (s, c) are the engine's table sine and cosine of the player's yaw (player relative) or of the map's yaw offset.
//!   Its rotation is minus that yaw in degrees, and both scales are 100 * units per pixel * 48 / world radius percent.
//!   The north marker's place uses the yaw minus the map's yaw offset (`crate::hud::north_marker`).
//!
//! - **Station and mission icons** (decision 2026-12-18-03; `Init`'s icon pools and the matching parts of `Update`
//!   and its per-icon placement). The set-up attaches pools of icon clips to the minimap clip, hidden: 8 `icon_shop`
//!   (`shop0`...), 4 each of `icon_healthstation`, `icon_vss`, `icon_travel station`, `icon_level transition` and
//!   `icon_customize`, and 14 each of `icon_new mission` and `icon_mission turnin`. Each update, every interactive
//!   object on the compass (not hidden; the globals' list, here every live `WillowInteractiveObject`) whose
//!   `CompassIcon` is a shop (4), health (5), catch-a-ride (7), travel station (14), customization station (15) or
//!   level transition (16), within the minimap's outer radius (sqrt((1.2083 r)^2 + r^2), in the ground plane), takes
//!   the next clip of its pool; the tracker's 14 `IconHelper_Directors` give a turn-in icon when `bEnds` is set, else a
//!   new-mission icon when `bBegins` is. An icon's place: the offset from the player turned by minus the player's yaw
//!   (or by the map's yaw offset), divided by the radius, gives (u, v); on screen x = 48 v, y = -48 u. A station icon
//!   outside the box (|v| > 1.2083 or |u| > 1) is hidden; a mission icon is pulled in to the box's edge. Scale and
//!   alpha 100, rotation 0. Clips not taken are hidden. After the pools, `MaskedClip` and then `DirArrow` (the player
//!   arrow) go to the next free depths, so the arrow draws over the icons.
//!
//! - **Objective icons** (decision 2026-12-18-06): 6 `objective clip` (`objective0`...; `Init` hides each one's
//!   `edgeArrow`), one per non-empty point slot of the replication info's `ActiveWaypoints`, pulled in to the box's
//!   edge like the mission icons. Its `objective.optional` child shows when the slot's objective is
//!   `bObjectiveIsOptional`. Its scale is 200 * (max + (min - max) t) percent, with the HUD definition's
//!   `CompassIconScaleMax`/`Min` and t the ground distance over the radius placed between `CompassIconScaleMinRange`
//!   (0) and `...MaxRange` (1), clamped. `above` or `below` shows when the height difference is over 300 and its
//!   angle over the ground distance is wider than half the view's field of view (the controller's `FOVAngle` here;
//!   UNVERIFIED which value the game reads). The objective alpha (`AlphaForInWorldObjectives` under a condition not
//!   read) stays 100.
//!
//! - **The custom waypoint** (decision 2026-12-18-07): one `CustomObjective` icon (`customobjective0`) at the
//!   controller's `CustomWaypointLocation` when it is not zero, pulled in to the edge, scaled 100 * the same blend.
//!
//! **Not ported:** the other icons (area objectives, threats, allies, vehicles), the merging of icons at one place, the radius lerp in vehicles (`UpdateTargetRadius`) and the absolute mode's
//! direction arrow. UNVERIFIED as a whole: compared with no frame of the running game.

use ow_object::ids::{ObjRef, PropAddr};
use ow_object::value::Value;
use ow_vm::api::Vm;

/// What the set-up found for one world (the map movie's URL and the numbers `Update` uses).
#[derive(Debug, Clone, PartialEq)]
pub struct Setup {
    pub url: String,
    pub origin: [f32; 3],
    pub units_per_pixel: f32,
    pub world_radius: f32,
    pub map_yaw_offset: i32,
    pub relative: bool,
}

/// Where the map clip goes this tick.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    pub x: f64,
    pub y: f64,
    pub scale: f64,
    pub rotation: f64,
    /// The yaw the north marker uses (player yaw minus the map's yaw offset), rotator units.
    pub north_yaw: i32,
}

/// The engine's table sine and cosine of a rotator angle (16384 steps a turn).
pub fn sin_cos(angle: i32) -> (f64, f64) {
    let step = |a: i32| ((a >> 2) & 0x3fff) as f64 * std::f64::consts::TAU / 16384.0;
    (step(angle).sin(), step(angle.wrapping_add(0x4000)).sin())
}

/// The map clip's placement for the player at `at` with view yaw `yaw` (module notes).
pub fn place(s: &Setup, at: [f32; 3], yaw: i32) -> Placement {
    let k = 48.0 / f64::from(s.world_radius);
    let dx = f64::from(at[0] - s.origin[0]);
    let dy = f64::from(at[1] - s.origin[1]);
    let turn = if s.relative { yaw & 0xffff } else { s.map_yaw_offset };
    let (sn, cs) = sin_cos(turn);
    Placement {
        x: k * (sn * dx - cs * dy),
        y: k * (cs * dx + sn * dy),
        scale: 100.0 * f64::from(s.units_per_pixel) * 48.0 / f64::from(s.world_radius),
        rotation: f64::from(turn) * -360.0 / 65536.0,
        north_yaw: (yaw & 0xffff).wrapping_sub(s.map_yaw_offset),
    }
}

/// The icon pools the set-up attaches (symbol, instance name prefix, count), in `Init`'s order for these.
pub const POOLS: &[(&str, &str, usize)] = &[
    ("icon_healthstation", "hstation", 4),
    ("icon_shop", "shop", 8),
    ("icon_vss", "vss", 4),
    ("icon_travel station", "ftstation", 4),
    ("icon_level transition", "ltstation", 4),
    ("icon_customize", "cstation", 4),
    ("icon_new mission", "eligible", 14),
    ("icon_mission turnin", "redeemable", 14),
    ("objective clip", "objective", 6),
    ("CustomObjective", "customobjective", 1),
];

/// The pool (instance prefix) for an interactive object's `ERadarIconType`, for the station icons.
pub fn station_pool(icon: u8) -> Option<&'static str> {
    Some(match icon {
        4 => "shop",
        5 => "hstation",
        7 => "vss",
        14 => "ftstation",
        15 => "cstation",
        16 => "ltstation",
        _ => return None,
    })
}

/// One icon clip's state this tick: its instance name, shown or not, and its place.
#[derive(Debug, Clone, PartialEq)]
pub struct IconPlace {
    pub name: String,
    pub visible: bool,
    pub x: f64,
    pub y: f64,
    /// Both scales in percent, when the icon sets them (objectives).
    pub scale: Option<f64>,
    /// Child clips shown or hidden with it (an objective's `objective.optional`, `above`, `below`).
    pub children: Vec<(&'static str, bool)>,
}

/// The objective icons' look (module notes): (scale percent, above, below) for an objective `at` seen from `player`.
/// `scales` are the HUD definition's `CompassIconScaleMax`, `CompassIconScaleMin`, `CompassIconScaleMaxRange` and
/// `CompassIconScaleMinRange`; `fov` the view's field of view in degrees.
pub fn objective_look(radius: f64, scales: [f64; 4], fov: f64, player: [f32; 3], at: [f32; 3]) -> (f64, bool, bool) {
    let (dx, dy) = (f64::from(at[0] - player[0]), f64::from(at[1] - player[1]));
    let flat = dx.hypot(dy);
    let [max, min, max_range, min_range] = scales;
    let span = max_range - min_range;
    let t = if span.abs() > 1e-9 { ((flat / radius - min_range) / span).clamp(0.0, 1.0) } else { 0.0 };
    let scale = ((min - max) * t + max) * 200.0;
    let dz = f64::from(at[2] - player[2]);
    let steep = dz.abs() > 300.0 && dz.abs().atan2(flat) > fov.to_radians() * 0.5;
    (scale, steep && dz > 0.0, steep && dz < 0.0)
}

/// An icon's place for something at `at` (module notes): `None` when it is hidden (outside the box and not pulled in).
pub fn icon_place(s: &Setup, player: [f32; 3], yaw: i32, at: [f32; 3], clamp: bool) -> Option<(f64, f64)> {
    let dx = f64::from(at[0] - player[0]);
    let dy = f64::from(at[1] - player[1]);
    let turn = (if s.relative { yaw & 0xffff } else { s.map_yaw_offset }).wrapping_neg();
    let (sn, cs) = sin_cos(turn);
    let r = f64::from(s.world_radius);
    let (mut u, mut v) = ((cs * dx - sn * dy) / r, (sn * dx + cs * dy) / r);
    const RATIO: f64 = 1.2083333730697632;
    if v.abs() > RATIO || u.abs() > 1.0 {
        if !clamp {
            return None;
        }
        let a = 1.0 / (v.abs() * 0.8275862336158752);
        let b = 1.0 / u.abs();
        let (ua, va, ub, vb) = (u * a, v * a, u * b, v * b);
        (u, v) = if ua * ua + va * va <= ub * ub + vb * vb { (ua, va) } else { (ub, vb) };
    }
    Some((v * 48.0, -(u * 48.0)))
}

fn read(vm: &Vm, o: ObjRef, name: &str) -> Option<Value> {
    let class = vm.space.heap.get(o).ok()?.class;
    let p = vm.space.prop(class, name)?;
    vm.space.read(o, PropAddr::scalar(p)).ok().cloned()
}

fn object(vm: &Vm, o: ObjRef, name: &str) -> Option<ObjRef> {
    match read(vm, o, name)? {
        Value::Object(x) => x,
        _ => None,
    }
}

fn float(vm: &Vm, o: ObjRef, name: &str) -> Option<f32> {
    match read(vm, o, name)? {
        Value::Float(f) => Some(f),
        _ => None,
    }
}

/// The HUD movie's `MyMinimapWidget` (the native set-up makes it; not read): a `HUDWidget_Minimap` standing for the
/// minimap clip, its `MyHUDMovie` the movie. The minimap's own `extInitMinimapFogOfWar` call then reaches the
/// widget's `InitFogOfWarBlobs` (script), which clears the fog over the areas the player has discovered.
pub fn make_widget(vm: &mut Vm, movie: ObjRef) -> Result<(), String> {
    let w = crate::world::movies::wrap_path(vm, movie, "WillowGame.HUDWidget_Minimap", crate::hud::MINIMAP)
        .map_err(|e| e.to_string())?
        .ok_or("the HUD movie is not playing")?;
    let set = |vm: &mut Vm, o: ObjRef, name: &str, v: Value| -> Result<(), String> {
        let class = vm.space.heap.get(o).map_err(|e| e.to_string())?.class;
        let p = vm.space.prop(class, name).ok_or_else(|| format!("no {name}"))?;
        vm.space.write(o, PropAddr::scalar(p), v).map_err(|e| e.to_string())
    };
    set(vm, w, "MyHUDMovie", Value::Object(Some(movie)))?;
    set(vm, movie, "MyMinimapWidget", Value::Object(Some(w)))
}

/// Attaches the icon pools to the minimap clip of `movie`, hidden (module notes). The game's native calls go to the
/// display object directly; the minimap's script class hides the movie clip methods (`attachMovie` reads undefined on
/// the clip), so they are called as `MovieClip.prototype.<method>.call(clip, ...)`: the wrapper's "apply" of `call`
/// on the function, the clip passed by reference (U+0001 and its path). The game's depth is -1 (the next free one);
/// here the icons take depths from 1000 up in pool order (seen: with `getNextHighestDepth` depths the map and the
/// player arrow stopped drawing in the host; not understood, UNVERIFIED). Must run with the root on its HUD frame (the
/// minimap does not exist before).
pub fn make_pools(vm: &mut Vm, movie: ObjRef) -> Result<(), String> {
    use ruffle_core::external::Value as Ext;
    let s = |x: &str| Ext::String(x.to_string());
    let minimap = crate::hud::MINIMAP;
    let clip = format!("\u{1}{minimap}");
    let on_clip = |vm: &mut Vm, method: &str, mut args: Vec<Ext>| -> Result<Option<Ext>, String> {
        args.insert(0, s(&clip));
        let f = format!("_global.MovieClip.prototype.{method}");
        crate::world::movies::call_movie(vm, movie, vec![s(&f), s("apply"), s("call"), Ext::List(args)]).map_err(|e| e.to_string())
    };
    let mut depth = 999.0;
    for (symbol, prefix, count) in POOLS {
        for i in 0..*count {
            let name = format!("{prefix}{i}");
            depth += 1.0;
            match on_clip(vm, "attachMovie", vec![s(symbol), s(&name), Ext::Number(depth)])? {
                Some(Ext::Undefined) | None => return Err(format!("{symbol} not attached")),
                _ => {}
            }
            let path = format!("{minimap}.{name}");
            crate::world::movies::call_movie(vm, movie, vec![s(&path), s("set"), s("_visible"), Ext::Bool(false)])
                .map_err(|e| e.to_string())?;
            if *prefix == "objective" {
                // `Init` hides the objective clip's edge arrow.
                let arrow = format!("{path}.edgeArrow");
                crate::world::movies::call_movie(vm, movie, vec![s(&arrow), s("set"), s("_visible"), Ext::Bool(false)])
                    .map_err(|e| e.to_string())?;
            }
        }
    }
    // As `Init` does after its pools: the minimap's `MaskedClip`, then its `DirArrow` (the player arrow), each to the
    // next free depth, so the arrow draws over the icons.
    for child in ["MaskedClip", "DirArrow"] {
        depth += 1.0;
        let f = "_global.MovieClip.prototype.swapDepths";
        let args = Ext::List(vec![s(&format!("\u{1}{minimap}.{child}")), Ext::Number(depth)]);
        crate::world::movies::call_movie(vm, movie, vec![s(f), s("apply"), s("call"), args]).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn location(vm: &Vm, o: ObjRef) -> Option<[f32; 3]> {
    let v = read(vm, o, "Location")?;
    let l = ow_world::fork_pose::vector(&v)?;
    Some([l[0] as f32, l[1] as f32, l[2] as f32])
}

fn byte(vm: &Vm, o: ObjRef, name: &str) -> u8 {
    match read(vm, o, name) {
        Some(Value::Byte(b)) => b,
        Some(Value::Int(n)) => n as u8,
        _ => 0,
    }
}

/// This tick's station and mission icons, one entry per pool clip (module notes).
/// What the objective icons' look reads: the HUD definition's four compass icon scales and the view's field of view.
#[derive(Debug, Clone, Copy)]
pub struct Look {
    pub scales: [f64; 4],
    pub fov: f64,
}

/// The [`Look`] for `controller`: its HUD definition's `CompassIconScaleMax`, `...Min`, `...MaxRange`, `...MinRange`
/// (1 when unread) and its `FOVAngle` (90 when unread; UNVERIFIED which field of view the game compares with).
pub fn look(vm: &Vm, controller: ObjRef) -> Look {
    let def = object(vm, controller, "myHUD").and_then(|h| object(vm, h, "HUDDef"));
    let f = |n: &str| def.and_then(|d| float(vm, d, n)).map_or(1.0, f64::from);
    Look {
        scales: [f("CompassIconScaleMax"), f("CompassIconScaleMin"), f("CompassIconScaleMaxRange"), f("CompassIconScaleMinRange")],
        fov: float(vm, controller, "FOVAngle").map_or(90.0, f64::from),
    }
}

pub fn icons(vm: &Vm, s: &Setup, look: Look, controller: Option<ObjRef>, player: [f32; 3], yaw: i32) -> Vec<IconPlace> {
    let mut taken: std::collections::BTreeMap<&str, Vec<(f64, f64)>> = std::collections::BTreeMap::new();
    let r = f64::from(s.world_radius);
    let outer = ((r * 1.2083333730697632).powi(2) + r * r).sqrt();
    if let Some(class) = vm.space.classes.by_path("WillowGame.WillowInteractiveObject")
        && let Some(actors) = vm.service::<ow_world::actors::Actors>().and_then(|a| a.try_borrow().ok().map(|a| a.list().to_vec()))
    {
        for a in actors {
            let Ok(x) = vm.space.heap.get(a) else { continue };
            if !vm.space.classes.is_child_of(x.class, class) || ow_world::actors::is_destroyed(&vm.space, a).unwrap_or(true) {
                continue;
            }
            let Some(pool) = station_pool(byte(vm, a, "CompassIcon")) else { continue };
            if matches!(read(vm, a, "bHidden"), Some(Value::Bool(true))) {
                continue;
            }
            let Some(at) = location(vm, a) else { continue };
            let d = (f64::from(at[0] - player[0])).hypot(f64::from(at[1] - player[1]));
            if d > outer {
                continue;
            }
            let cap = POOLS.iter().find(|p| p.1 == pool).map_or(0, |p| p.2);
            let list = taken.entry(pool).or_default();
            if list.len() < cap
                && let Some(p) = icon_place(s, player, yaw, at, false)
            {
                list.push(p);
            }
        }
    }
    if let Some(gri) = crate::world::waypoint_slots::game_replication_info(vm)
        && let Some(Value::Object(Some(tracker))) = read(vm, gri, "MissionTracker")
    {
        for d in crate::world::saves::read_elements(vm, tracker, "IconHelper_Directors") {
            let flag = |n: &str| matches!(crate::world::saves::struct_get(vm, &d, n), Some(Value::Bool(true)));
            let pool = if flag("bEnds") {
                "redeemable"
            } else if flag("bBegins") {
                "eligible"
            } else {
                continue;
            };
            let Some(at) = crate::world::saves::struct_get(vm, &d, "Location").and_then(|v| ow_world::fork_pose::vector(&v))
            else {
                continue;
            };
            let at = [at[0] as f32, at[1] as f32, at[2] as f32];
            let list = taken.entry(pool).or_default();
            if list.len() < 14
                && let Some(p) = icon_place(s, player, yaw, at, true)
            {
                list.push(p);
            }
        }
    }
    let mut objectives: Vec<IconPlace> = Vec::new();
    for i in 0..crate::world::waypoint_slots::POINT_SLOTS {
        let Some((at, objective, _)) = crate::world::waypoint_slots::slot(vm, "ActiveWaypoints", i) else { continue };
        if at == [0.0; 3] {
            continue;
        }
        let Some((x, y)) = icon_place(s, player, yaw, at, true) else { continue };
        let optional = objective.is_some_and(|o| matches!(read(vm, o, "bObjectiveIsOptional"), Some(Value::Bool(true))));
        let (scale, above, below) = objective_look(r, look.scales, look.fov, player, at);
        objectives.push(IconPlace {
            name: String::new(),
            visible: true,
            x,
            y,
            scale: Some(scale),
            children: vec![("objective.optional", optional), ("above", above), ("below", below)],
        });
    }
    // The owner's custom waypoint (decision 2026-12-18-07): one icon, pulled in to the edge, scaled 100 * the blend.
    let mut custom: Vec<IconPlace> = Vec::new();
    if let Some(pc) = controller
        && let Some(at) = read(vm, pc, "CustomWaypointLocation").and_then(|v| ow_world::fork_pose::vector(&v))
        && at != [0.0; 3]
    {
        let at = [at[0] as f32, at[1] as f32, at[2] as f32];
        if let Some((x, y)) = icon_place(s, player, yaw, at, true) {
            let (scale, _, _) = objective_look(r, look.scales, look.fov, player, at);
            custom.push(IconPlace { name: String::new(), visible: true, x, y, scale: Some(scale / 2.0), children: Vec::new() });
        }
    }
    let mut out = Vec::new();
    for (_, prefix, count) in POOLS {
        let pooled = match *prefix {
            "objective" => Some(&objectives),
            "customobjective" => Some(&custom),
            _ => None,
        };
        if let Some(list) = pooled {
            for i in 0..*count {
                let name = format!("{prefix}{i}");
                out.push(match list.get(i) {
                    Some(o) => IconPlace { name, ..o.clone() },
                    None => IconPlace { name, visible: false, x: 0.0, y: 0.0, scale: None, children: Vec::new() },
                });
            }
            continue;
        }
        let list = taken.get(prefix).cloned().unwrap_or_default();
        for i in 0..*count {
            let name = format!("{prefix}{i}");
            out.push(match list.get(i) {
                Some(&(x, y)) => IconPlace { name, visible: true, x, y, scale: None, children: Vec::new() },
                None => IconPlace { name, visible: false, x: 0.0, y: 0.0, scale: None, children: Vec::new() },
            });
        }
    }
    out
}

/// The set-up for the current world (module notes), or why there is none.
pub fn setup(vm: &mut Vm, controller: ObjRef) -> Result<Setup, String> {
    let movie_def = object(vm, controller, "myHUD")
        .and_then(|h| object(vm, h, "HUDDef"))
        .and_then(|d| object(vm, d, "HUDMovieDefinition"))
        .ok_or("no HUD movie definition")?;
    let world_radius = float(vm, movie_def, "MinimapRadius").filter(|r| *r > 0.0).ok_or("no MinimapRadius")?;
    let relative = !matches!(read(vm, controller, "bAbsoluteMinimap"), Some(Value::Bool(true)));
    // The controller's own world info (as the map page's script reads it).
    let world_info = object(vm, controller, "WorldInfo").ok_or("no world info")?;
    let f = vm.find_function("Engine.WorldInfo.GetMapInfo").map_err(|e| e.to_string())?;
    let info = match vm.call(f, Some(world_info), Vec::new()).map_err(|e| e.to_string())?.ret {
        Value::Object(Some(i)) => i,
        _ => return Err("WorldInfo.GetMapInfo gave none".into()),
    };
    // The map info is a definition handle until something loads it (the map page's script does, by reading it).
    let loaded = vm.defs.ensure_loaded(&mut vm.space, info);
    vm.log.extend(vm.defs.take_log());
    loaded.map_err(|e| format!("the map info does not load: {e}"))?;
    let volume = object(vm, info, "TacticalMapVolume").ok_or("the map info has no TacticalMapVolume")?;
    let map_movie = object(vm, info, "TacticalMapMovie").ok_or("the map info has no TacticalMapMovie")?;
    let defaults = vm.defs.class_default(&mut vm.space, "WillowGame.WillowTacticalMapVolume");
    vm.log.extend(vm.defs.take_log());
    let configured = defaults.ok().and_then(|d| float(vm, d, "UnrealUnitsPerPixel")).unwrap_or(1.0);
    if configured < 1.0 {
        return Err(format!("UnrealUnitsPerPixel {configured} under 1"));
    }
    let north = float(vm, volume, "NorthOffsetInDegreesClockwise").unwrap_or(0.0);
    let origin = crate::world::map_screen::brush_center(vm, volume).ok_or("the volume's brush bounds do not read")?;
    let g = vm.find_function("GFxUI.SwfMovie.GetPathForLoadMovie").map_err(|e| e.to_string())?;
    let url = match vm.call(g, Some(map_movie), Vec::new()).map_err(|e| e.to_string())?.ret {
        Value::Str(s) if !s.is_empty() => s.to_string(),
        _ => return Err("the map movie's load path is empty".into()),
    };
    Ok(Setup {
        url,
        origin,
        units_per_pixel: configured * 4.0,
        world_radius,
        map_yaw_offset: (north * 182.0444) as i32,
        relative,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(relative: bool, offset: i32) -> Setup {
        Setup {
            url: String::new(),
            origin: [100.0, 200.0, 0.0],
            units_per_pixel: 128.0,
            world_radius: 4800.0,
            map_yaw_offset: offset,
            relative,
        }
    }

    #[test]
    fn the_map_moves_against_the_player_and_turns_with_the_view() {
        // Facing north (yaw 0), 100 units north of the centre: the map moves down by k * 100.
        let p = place(&s(true, 0), [200.0, 200.0, 0.0], 0);
        assert!((p.x).abs() < 1e-9 && (p.y - 1.0).abs() < 1e-9);
        assert!((p.scale - 128.0).abs() < 1e-9);
        assert_eq!(p.rotation, 0.0);
        // 100 units east: the map moves left.
        let p = place(&s(true, 0), [100.0, 300.0, 0.0], 0);
        assert!((p.x + 1.0).abs() < 1e-9 && p.y.abs() < 1e-9);
        // Facing east (yaw 16384): the map turns -90 degrees and east is up.
        let p = place(&s(true, 0), [100.0, 300.0, 0.0], 16384);
        assert!(p.x.abs() < 1e-9 && (p.y - 1.0).abs() < 1e-9);
        assert_eq!(p.rotation, -90.0);
        // Absolute: the map's own offset turns it, not the view.
        let p = place(&s(false, 0), [100.0, 300.0, 0.0], 16384);
        assert_eq!(p.rotation, 0.0);
        assert_eq!(place(&s(true, 8192), [0.0; 3], 16384).north_yaw, 8192);
    }

    #[test]
    fn objectives_shrink_with_distance_and_mark_above_and_below() {
        // Max 0.5 at <= 0.25 radius, min 0.25 at >= 1 radius (invented values).
        let sc = [0.5, 0.25, 1.0, 0.25];
        let near = objective_look(1000.0, sc, 90.0, [0.0; 3], [100.0, 0.0, 0.0]);
        assert_eq!(near, (100.0, false, false));
        let far = objective_look(1000.0, sc, 90.0, [0.0; 3], [5000.0, 0.0, 0.0]);
        assert_eq!(far.0, 50.0);
        // 400 up over 100 across: steeper than half a 90-degree view.
        assert_eq!(objective_look(1000.0, sc, 90.0, [0.0; 3], [100.0, 0.0, 400.0]).1, true);
        assert_eq!(objective_look(1000.0, sc, 90.0, [0.0; 3], [100.0, 0.0, -400.0]).2, true);
        // 200 up is under the 300 floor.
        assert_eq!(objective_look(1000.0, sc, 90.0, [0.0; 3], [10.0, 0.0, 200.0]).1, false);
    }

    #[test]
    fn icons_sit_where_the_map_puts_them_and_missions_stay_on_the_edge() {
        let st = s(true, 0);
        // 1000 units north while facing north: straight up, 48 * 1000 / 4800 = 10.
        let (x, y) = icon_place(&st, [0.0; 3], 0, [1000.0, 0.0, 0.0], false).unwrap();
        assert!(x.abs() < 1e-9 && (y + 10.0).abs() < 1e-9);
        // The same point while facing east: on the left.
        let (x, y) = icon_place(&st, [0.0; 3], 16384, [1000.0, 0.0, 0.0], false).unwrap();
        assert!((x + 10.0).abs() < 1e-9 && y.abs() < 1e-9);
        // Far north: a station is hidden, a mission is pulled to the top edge (u = 1).
        assert_eq!(icon_place(&st, [0.0; 3], 0, [20000.0, 0.0, 0.0], false), None);
        let (x, y) = icon_place(&st, [0.0; 3], 0, [20000.0, 0.0, 0.0], true).unwrap();
        assert!(x.abs() < 1e-9 && (y + 48.0).abs() < 1e-9);
    }
}
