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
//! **Not ported:** the minimap's icons (objectives, enemies, allies, vehicles, stations: the rest of `Update`), the
//! radius lerp in vehicles (`UpdateTargetRadius`), the fog of war over the minimap, and the absolute mode's direction
//! arrow. UNVERIFIED as a whole: compared with no frame of the running game.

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
}
