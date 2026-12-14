//! Owner: lane H4-MOVEMENT. `ow-host --game <install> --walk`: Sanctuary's scene, its collision, and the scripted
//! walk from its player start, run headless at the fixed simulation step, printed as text (counts, sampled
//! positions, the segments with their path digests, and the result). Nothing is written to a file and nothing is
//! drawn. [`load`] and [`spawn`] are shared with the play mode (`ow-host`'s `play`, lane H4-PLAY), so both start from the
//! same collision and the same pawn.
//!
//! AI-assisted (Claude Code). Decision: `docs/decisions/2026-11/2026-11-16-52-*`.

use std::fmt::Write as _;
use std::time::Instant;

use ow_core::fmt::fmt_f;
use ow_core::sim::DEFAULT_STEP_SECONDS;
use ow_core::{PackageName, ParityMode};
use ow_defs::DefStore;
use ow_defs::identity::IdentityPolicy;
use ow_object::heap::ObjectSpace;

use super::collide::CollisionWorld;
use super::level::{self, CollisionCensus, LevelCollision};
use super::mover::{MovementParams, Mover, Physics};
use super::walk::{self, SANCTUARY_SCRIPT, WalkReport};
use std::path::{Path, PathBuf};

use crate::scene::{Scene, SceneAssets};

/// The map the walk loads.
pub const MAP: &str = "Sanctuary_P";

/// Lane V6-MESHCOLL: how many times the walk is repeated for its timing line.
pub const TIMING_REPEATS: u64 = 20;

/// Samples printed: one every this many ticks (a quarter second at 1/60 s).
pub const SAMPLE_EVERY: u64 = 15;

/// The text report and whether the walk passed.
pub struct WalkRun {
    pub text: String,
    pub passed: bool,
}

fn p3(v: [f64; 3]) -> String {
    format!("{} {} {}", fmt_f(v[0], 2), fmt_f(v[1], 2), fmt_f(v[2], 2))
}

fn physics(p: Physics) -> &'static str {
    match p {
        Physics::Walking => "walking",
        Physics::Falling => "falling",
    }
}

/// A map loaded for movement: its scene, the store and object space it was read with, its collision, and the load
/// report's text.
pub struct Loaded {
    pub scene: Scene,
    pub defs: DefStore,
    pub space: ObjectSpace,
    pub collision: LevelCollision,
    pub text: String,
}

/// The package a map name means in the install's cooked folder `cooked`: the name itself when it has `<name>.upk`,
/// else `<name>_P` when it has that (so `Sanctuary` is `Sanctuary_P`), else the name as given (the load then reports
/// it missing). Each file is found in its own case (`ow_core::install::resolve`, review r1 of #675); two that differ
/// only in case are an error. The file found is returned with the name (review r2 of #675), so the scene's first load
/// opens that file rather than looking the name up again ([`Scene::load_at`]); `None` when neither file exists.
pub fn resolve_map(cooked: &Path, name: &str) -> Result<(String, Option<PathBuf>), ow_core::install::PathCaseError> {
    let found = |n: &str| -> Result<Option<PathBuf>, ow_core::install::PathCaseError> {
        let Some(path) = ow_core::install::resolve(cooked, &format!("{n}.upk"))? else { return Ok(None) };
        // A metadata failure other than absence is an error, not "no such file" (review r2 of #675).
        match std::fs::metadata(&path) {
            Ok(m) => Ok(m.is_file().then_some(path)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(ow_core::install::PathCaseError::Io { path, message: e.to_string() }),
        }
    };
    if let Some(path) = found(name)? {
        return Ok((name.to_string(), Some(path)));
    }
    let p = format!("{name}_P");
    Ok(match found(&p)? {
        Some(path) => (p, Some(path)),
        None => (name.to_string(), None),
    })
}

/// BL2_MMO fork (decision 2026-12-14-05): the package store over `cooked` and each of the install's DLC folders
/// (`<game>/DLC/<name>`, in name order), listed after the base game's packages so the base game's scan order is
/// unchanged; the store the host's world reads with (`ow-host` `world::installed_packages`), so the scene finds a
/// DLC definition a save names (a DLC head on the menu figure). Licensing is not read (UNVERIFIED).
pub fn installed_store(cooked: &Path) -> Result<ow_package::PackageStore, String> {
    let mut store = ow_package::PackageStore::open(cooked.to_path_buf()).map_err(|e| format!("definition store: {e}"))?;
    if let Some(game) = cooked.parent().and_then(Path::parent) {
        let mut dlcs: Vec<std::path::PathBuf> =
            std::fs::read_dir(game.join("DLC")).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
        dlcs.sort();
        for dlc in dlcs {
            store.add_root(dlc).map_err(|e| format!("definition store: {e}"))?;
        }
    }
    Ok(store)
}

/// Loads map `map` from the install's cooked folder `cooked` (ParityMode::Off, as every host run) and builds its
/// collision.
pub fn load(cooked: &Path, map: &str) -> Result<Loaded, String> {
    load_at(cooked, map, None)
}

/// [`load`] with the persistent level read from `file` when given (the file [`resolve_map`] selected).
pub fn load_at(cooked: &Path, map: &str, file: Option<&Path>) -> Result<Loaded, String> {
    let started = Instant::now();
    let mut defs = DefStore::new(installed_store(cooked)?, IdentityPolicy::FirstInScanOrder, ParityMode::Off);
    let mut space = ObjectSpace::new();
    let assets = SceneAssets::new(cooked.to_path_buf());
    let name = PackageName::parse(map).map_err(|e| format!("{map}: {e:?}"))?;
    let scene = Scene::load_at(&mut defs, &mut space, &assets, &name, file).map_err(|e| format!("scene: {e}"))?;
    let scene_time = started.elapsed();
    let built = Instant::now();
    let collision = level::build(&scene, &mut defs, &mut space);
    let build_time = built.elapsed();
    let mut text = String::new();
    let _ = writeln!(
        text,
        "scene: {map}, {} levels, {} placements, loaded in {} s; collision built in {} s",
        scene.levels.len(),
        scene.placements.len(),
        fmt_f(scene_time.as_secs_f64(), 1),
        fmt_f(build_time.as_secs_f64(), 1)
    );
    census_text(&mut text, &collision.census);
    Ok(Loaded { scene, defs, space, collision, text })
}

/// Maya at the scene's first player start, facing its yaw, lifted out of solid when she starts in it (a host
/// stand-in, [`Mover::lift_out_of_solid`]); the spawn lines go to `out`.
pub fn spawn(scene: &Scene, world: &CollisionWorld, out: &mut String) -> Result<Mover, String> {
    spawn_with(scene, world, MovementParams::maya(), out)
}

/// Lane R3-MOVE: [`spawn`] with movement numbers `params` (the play mode's, read from the packages by
/// [`super::pawn_data::read_player`]; `--walk` keeps [`MovementParams::maya`]).
pub fn spawn_with(scene: &Scene, world: &CollisionWorld, params: MovementParams, out: &mut String) -> Result<Mover, String> {
    spawn_arriving(scene, world, params, &std::env::var(TRAVEL_FROM_ENV).unwrap_or_default(), out)
}

/// BL2_MMO fork (lane R6-TRAVEL): [`spawn_with`] arriving from map `from` (what [`TRAVEL_FROM_ENV`] names for a new
/// process; an in-process travel names it itself).
pub fn spawn_arriving(scene: &Scene, world: &CollisionWorld, params: MovementParams, from: &str, out: &mut String) -> Result<Mover, String> {
    let arrival;
    let start = match scene.player_starts.values().next() {
        Some(s) => s,
        None => match travel_arrival(scene, from) {
            Some(a) => {
                arrival = a;
                &arrival
            }
            None => return Err("the scene has no player start".into()),
        },
    };
    let l = start.pose.location;
    let location = [f64::from(l[0]), f64::from(l[1]), f64::from(l[2])];
    let mut view = start.pose.rotation;
    view.pitch = 0;
    view.roll = 0;
    let _ = writeln!(
        out,
        "spawn: {} ({}) at {} yaw {}; {} player start(s)",
        start.path,
        start.class,
        p3(location),
        view.yaw,
        scene.player_starts.len()
    );
    let mut mover = Mover::spawn(params, location, view);
    match mover.lift_out_of_solid(world) {
        Some(lift) => {
            let _ = writeln!(out, "spawn: lifted {} uu out of solid (host stand-in)", fmt_f(lift, 0));
        }
        None => {
            let _ = writeln!(out, "spawn: inside solid and no free height within {} uu", fmt_f(super::mover::SPAWN_LIFT, 0));
        }
    }
    Ok(mover)
}

/// The environment variable a travel sets to the map it left (BL2_MMO fork, `ow-host`'s travel relaunch).
pub const TRAVEL_FROM_ENV: &str = "OW_TRAVEL_FROM";

/// How far in front of an arrival station the player is placed, along its facing (BL2_MMO fork stand-in).
const ARRIVAL_AHEAD: f32 = 300.0;

/// A spawn for a map with no player start (BL2_MMO fork; the game's maps entered by travel have none): the placed
/// level-travel station that leads back to map `from` (what [`TRAVEL_FROM_ENV`] names), else the first level-travel station,
/// else the first travel station; the player stands [`ARRIVAL_AHEAD`] uu in front of it, facing away from it. A host
/// stand-in, UNVERIFIED: the game's own arrival point (the station's `TeleportDest`, its offset, and how the travel
/// names the destination station) is not read.
pub fn travel_arrival(scene: &Scene, from: &str) -> Option<crate::scene::PlayerStart> {
    let stations: Vec<&crate::scene::TravelStationPlace> = scene.travel_stations.values().collect();
    let pick = stations
        .iter()
        .find(|s| !from.is_empty() && s.destination_level.as_deref().is_some_and(|d| d.eq_ignore_ascii_case(from)))
        .or_else(|| stations.iter().find(|s| s.destination_level.is_some()))
        .or_else(|| stations.first())?;
    let mut place = pick.station.clone();
    let yaw = f64::from(place.pose.rotation.yaw) * std::f64::consts::PI / 32768.0;
    place.pose.location[0] += (ARRIVAL_AHEAD as f64 * yaw.cos()) as f32;
    place.pose.location[1] += (ARRIVAL_AHEAD as f64 * yaw.sin()) as f32;
    place.path = format!("{} (arrival in front of a travel station, host stand-in)", place.path);
    Some(place)
}

/// The walk's time step: the simulation's fixed step.
pub fn walk_dt() -> f64 {
    f64::from(DEFAULT_STEP_SECONDS)
}

/// H4's Sanctuary walk from `mover` in `world`: [`SANCTUARY_SCRIPT`] at [`walk_dt`], sampled every
/// [`SAMPLE_EVERY`] ticks. `ow-host --walk` ([`run`]) and the slice gate's `sanctuary-walk` driver both call this,
/// so their script and time step cannot drift apart.
pub fn scripted_walk(world: &CollisionWorld, mover: &mut Mover) -> WalkReport {
    walk::run(world, mover, &SANCTUARY_SCRIPT, walk_dt(), SAMPLE_EVERY)
}

/// Loads Sanctuary from the install's cooked folder `cooked`, builds its collision and runs the walk.
pub fn run(cooked: &Path) -> Result<WalkRun, String> {
    let loaded = load(cooked, MAP)?;
    let mut out = loaded.text.clone();
    let mut mover = spawn(&loaded.scene, &loaded.collision.world, &mut out)?;
    let dt = walk_dt();
    let start = mover;
    let walked = Instant::now();
    let report = scripted_walk(&loaded.collision.world, &mut mover);
    let walk_time = walked.elapsed();
    walk_text(&mut out, &report, dt);
    blockers(&mut out, &loaded.scene, &loaded.collision.world, &report);
    let _ = writeln!(out, "walk: {} ticks in {} s of real time", report.ticks, fmt_f(walk_time.as_secs_f64(), 3));
    // Lane V6-MESHCOLL: the same walk repeated, for a per-tick cost that does not round to zero.
    let repeated = Instant::now();
    for _ in 0..TIMING_REPEATS {
        let mut m = start;
        scripted_walk(&loaded.collision.world, &mut m);
    }
    let per_tick = repeated.elapsed().as_secs_f64() * 1e6 / ((TIMING_REPEATS * report.ticks.max(1)) as f64);
    let _ = writeln!(out, "walk timing: {TIMING_REPEATS} repeats, {} us per tick", fmt_f(per_tick, 2));
    Ok(WalkRun { text: out, passed: report.passed() })
}

/// For each stalled segment: the placement and mesh of the brush it ran into, so a reader can tell which wall it was.
fn blockers(out: &mut String, scene: &Scene, world: &CollisionWorld, r: &WalkReport) {
    for (i, s) in r.segments.iter().enumerate().filter(|(_, s)| s.stalled) {
        let Some(b) = s.blocker else {
            let _ = writeln!(out, "segment {i} stalled with nothing in the way: STUCK");
            continue;
        };
        let Some(brush) = world.brushes().get(b.brush as usize) else { continue };
        let placement = scene.placements.iter().nth(brush.source as usize);
        let level = placement.and_then(|(k, _)| scene.levels.get(k.level as usize)).map_or("?", |l| l.name.as_str());
        let placement = placement.map(|(_, p)| p);
        let _ = writeln!(
            out,
            "segment {i} stalled at a wall: normal {} of {} {} ({}), brush bounds {} .. {}",
            p3(b.normal),
            level,
            placement.map_or("?", |p| p.path.as_str()),
            placement.map_or("?", |p| p.mesh.as_str()),
            p3(brush.lo),
            p3(brush.hi)
        );
    }
}

fn census_text(out: &mut String, c: &CollisionCensus) {
    let _ = writeln!(
        out,
        "collision: placements {}, blocking {}, not blocking {} (of them by a class-default flag: {}), flags unreadable {}",
        c.placements,
        c.blocking,
        c.not_blocking,
        c.not_blocking_by_class_default,
        c.flags_unreadable.values().sum::<usize>()
    );
    for (reason, n) in c.flags_unreadable.iter() {
        let _ = writeln!(out, "  flags unreadable: {n} x {reason}");
    }
    let _ = writeln!(
        out,
        "  blocking placements: with hulls {}, mesh without body {}, body refused {}, body empty {}, mesh not decoded {}, pose refused {}",
        c.placed_with_hulls, c.mesh_without_body, c.body_refused, c.body_empty, c.mesh_not_decoded, c.pose_refused
    );
    let _ = writeln!(
        out,
        "  meshes of blocking placements: with a body {} ({} hulls), without a body {}, body refused {}",
        c.meshes_with_body,
        c.body_hulls,
        c.meshes_without_body,
        c.meshes_body_refused.values().sum::<usize>()
    );
    for (reason, n) in c.meshes_body_refused.iter() {
        let _ = writeln!(out, "  body refused: {n} x {reason}");
    }
    // Lane V6-MESHCOLL: what each kind of trace uses, and the kDOP reads.
    let m = &c.mesh;
    let _ = writeln!(
        out,
        "  mesh collision (V6-MESHCOLL): blocks neither trace {}, line only {}, extent only {}, bCollideComplex {}, split shapes {}, triangle brushes {}, per-poly with no triangle {}",
        m.blocks_neither, m.line_only, m.extent_only, m.collide_complex, m.split, m.triangles, m.per_poly_empty
    );
    for (what, map) in [("extent traces", &m.extent), ("line traces", &m.line)] {
        let parts: Vec<String> = map.iter().map(|(k, n)| format!("{k} {n}")).collect();
        let _ = writeln!(out, "  mesh collision: {what} use: {}", parts.join(", "));
    }
    let _ = writeln!(
        out,
        "  mesh collision: meshes kDOP read {} (equal to LOD 0's collision sections {}, no triangle {}), UseSimpleBoxCollision false {}, UseSimpleLineCollision false {}",
        m.meshes_kdop, m.meshes_kdop_match_sections, m.meshes_kdop_empty, m.meshes_simple_box_false, m.meshes_simple_line_false
    );
    for (label, map) in [
        ("kDOP refused (meshes)", &m.meshes_kdop_refused),
        ("mesh flags unreadable (meshes)", &m.meshes_flags_unreadable),
        ("per-poly refused (placements)", &m.per_poly_refused),
        ("flags unreadable (placements)", &m.flags_unreadable),
    ] {
        for (reason, n) in map.iter() {
            let _ = writeln!(out, "  mesh collision: {label}: {n} x {reason}");
        }
    }
    let _ = writeln!(
        out,
        "  brushes placed {}, refused {}",
        c.brushes,
        c.brushes_refused.values().sum::<usize>()
    );
    let by_level: Vec<String> = c.brushes_by_level.iter().map(|(l, n)| format!("{l} {n}")).collect();
    let _ = writeln!(out, "  brushes by level: {}", by_level.join(", "));
    let _ = writeln!(
        out,
        "  terrain (BL2_MMO fork): {} actor(s) read, {} cells placed as prisms",
        c.terrains_read, c.terrain_cells
    );
    for (reason, n) in c.terrains_refused.iter() {
        let _ = writeln!(out, "  terrain refused: {n} x {reason}");
    }
    let _ = writeln!(
        out,
        "  BSP (BL2_MMO fork): {} root model(s) read, {} triangles placed as prisms",
        c.bsp_models_read, c.bsp_triangles
    );
    for (reason, n) in c.bsp_refused.iter() {
        let _ = writeln!(out, "  BSP refused: {n} x {reason}");
    }
    let _ = writeln!(
        out,
        "  blocking volumes (BL2_MMO fork): {} blocking ({} hulls), {} not blocking, {} dynamic left out",
        c.volumes_blocking, c.volume_hulls, c.volumes_not_blocking, c.volumes_dynamic
    );
    for (reason, n) in c.volumes_refused.iter() {
        let _ = writeln!(out, "  volume refused: {n} x {reason}");
    }
    let beyond = c
        .brushes_refused
        .get(super::collide::BrushError::OutOfBounds.to_string().as_str())
        .copied()
        .unwrap_or(0);
    let _ = writeln!(
        out,
        "  world bound +-{} uu: {beyond} hull(s) refused beyond it",
        fmt_f(super::collide::WORLD_BOUND, 0)
    );
    for (reason, n) in c.brushes_refused.iter() {
        let _ = writeln!(out, "  brush refused: {n} x {reason}");
    }
    for (what, n, not_yet) in &c.not_yet {
        let _ = writeln!(out, "  not yet: {what}: {n} ({not_yet})");
    }
}

fn walk_text(out: &mut String, r: &WalkReport, dt: f64) {
    for s in &r.samples {
        let _ = writeln!(
            out,
            "t={} seg={} at {} v {} {} yaw {}",
            fmt_f(s.tick as f64 * dt, 2),
            s.segment,
            p3(s.location),
            p3(s.velocity),
            physics(s.physics),
            s.yaw
        );
    }
    for (i, s) in r.segments.iter().enumerate() {
        let _ = writeln!(
            out,
            "segment {i} {}: from {} to {}, moved {} of {} at full speed, landings {}, stepped up {}, digest {:016x}{}",
            s.name,
            p3(s.start),
            p3(s.end),
            fmt_f(s.moved, 1),
            fmt_f(s.full_speed, 1),
            s.landings,
            fmt_f(s.stepped_up, 1),
            s.digest.0,
            if s.stuck {
                ", STUCK"
            } else if s.stalled {
                ", stalled at a wall"
            } else {
                ""
            }
        );
    }
    let landing = r.first_landing.map_or_else(|| "never".to_string(), p3);
    let _ = writeln!(
        out,
        "result: {} (fell through: {}, stuck: {}); travelled {} uu, first landing {}, lowest z {}, longest fall {} s, start-solid ticks {}, ticks {}, digest {:016x}",
        if r.passed() { "PASS" } else { "FAIL" },
        r.fell_through,
        r.stuck,
        fmt_f(r.travelled, 1),
        landing,
        fmt_f(r.lowest_z, 2),
        fmt_f(r.longest_fall, 2),
        r.start_solid_ticks,
        r.ticks,
        r.digest.0
    );
}

#[cfg(test)]
mod travel_arrival_tests {
    use super::*;
    use crate::scene::{ActorPose, ExportKey, PlayerStart, SceneAssets, TravelStationPlace};

    fn station(export: i32, x: f32, destination: Option<&str>) -> (ExportKey, TravelStationPlace) {
        let pose = ActorPose { location: [x, 0.0, 0.0], rotation: Default::default(), draw_scale: 1.0, draw_scale3d: [1.0; 3] };
        let place = TravelStationPlace {
            station: PlayerStart { path: format!("Toy.Station_{export}"), class: "Toy.LevelStation".into(), pose },
            destination_level: destination.map(str::to_string),
        };
        (ExportKey { level: 0, export }, place)
    }

    /// BL2_MMO fork: the arrival prefers the station leading back to the map left, then a level-travel station, then
    /// any station, and stands in front of it along its facing (invented names and places).
    #[test]
    fn the_arrival_is_the_station_back_to_the_map_left() {
        let mut scene = Scene::empty("ToyMap", SceneAssets::new("."));
        assert!(travel_arrival(&scene, "Elsewhere").is_none(), "no station, no arrival");
        for (k, v) in [station(1, 100.0, None), station(2, 200.0, Some("ToyA")), station(3, 300.0, Some("ToyB"))] {
            scene.travel_stations.insert(k, v);
        }
        let back = travel_arrival(&scene, "toyb").unwrap();
        assert!(back.path.starts_with("Toy.Station_3"), "{}", back.path);
        assert_eq!(back.pose.location, [300.0 + ARRIVAL_AHEAD, 0.0, 0.0], "in front, yaw 0 faces +X");
        assert!(travel_arrival(&scene, "Unknown").unwrap().path.starts_with("Toy.Station_2"), "first level station");
        assert!(travel_arrival(&scene, "").unwrap().path.starts_with("Toy.Station_2"));
    }
}
