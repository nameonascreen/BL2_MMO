//! Owner: lane V6-AUDIT. A walkable audit of a map's collision: the H4 mover (`movement::mover`) walked headless
//! along routes on the game's own navigation mesh, and straight at every placement that blocks only line traces,
//! counting invisible walls, fall-throughs, stuck spots and pass-throughs, each traced to the brush (and so the
//! placement, terrain, BSP or volume) responsible.
//!
//! AI-assisted (Claude Code). BL2_MMO fork. Decision:
//! `docs/decisions/2026-12/2026-12-08-08-walkable-audit-of-sanctuary-v6-audit.md`.
//!
//! **What a finding is.** "The host did this": the mover, the collision world and the routes are all the host's own
//! (the mover's walking step is a stand-in, `NATIVE_PLAYER_MOVEMENT.md`; the collision world is
//! `movement::level`), so every finding is UNVERIFIED as what the game does, and is a place for the maintainer to
//! check in the running game. Nothing here changes the collision world or the mover.
//!
//! **Routes** ([`endpoints`], [`tour`]): the centroids of the navigation triangles of each mesh's narrowest run
//! (`nav::NavMap::locate` at that run's radius; on Sanctuary the player's 42 uu cylinder is wider than the runs that
//! cover the town, so the narrowest run is the one with the coverage, and a stall in a gap narrower than the player is
//! the route's, not a collider's: the report gives the wall normal and brush to tell), one per cell of [`ROUTE_CELL`] uu in plan and [`FLOOR_BAND`] uu in height, the
//! first in triangle order; ordered by a greedy nearest-neighbour tour per mesh, each consecutive pair a route
//! (`NavMap::find_path`). The navigation mesh is the game's own data, built by its tools for the AI; that a pawn of
//! the player's size can walk wherever it reaches is the audit's premise, UNVERIFIED for the player.
//!
//! **Following a route** ([`follow`]): each tick the view turns to face the next waypoint and the move input is full
//! forward, through [`Mover::tick`] (no new mover). A waypoint within [`ARRIVE`] uu in plan is reached.
//! - *Stall*: walking, the pawn moved less than [`STALL_FRACTION`] of the full-speed distance over [`STALL_WINDOW`]
//!   seconds. The brush a [`BLOCKER_PROBE`] uu sweep along the heading runs into is the blocker (none: stuck with
//!   nothing in the way). The follower then skips the waypoint; a stall short of the last waypoint, or the
//!   [`MAX_STALLS`]th, ends the walk unreached.
//! - *Fall*: falling for more than [`FALL_SECONDS`] in one go, or more than [`FALL_DROP`] uu below the lowest
//!   waypoint. The route ends there.
//! - *Pass-through*: the pawn's cylinder sweep from the last location, or the cylinder standing at the new one,
//!   touches a brush of a placement that blocks only line traces ([`ghosts`]): with the component's
//!   `BlockNonZeroExtent` false, V6-MESHCOLL's rule lets the pawn through. Whether the pawn's centre was inside the
//!   *Deep* ([`PassThrough::deep`]) when a cylinder of half the pawn's radius and height, at the pawn's location or
//!   swept to it, touches that placement too: the pawn went at least half its radius into the shape, not just grazing
//!   its skin.
//!
//! **Probes** ([`probe_starts`]): for each line-only placement, up to [`PROBE_TRIES`] navigation floor points within
//! [`PROBE_REACH`] uu of its plan bounds whose floor is between the placement's bottom less the pawn's height and its
//! top, from which the standing pawn touches no line-only brush, nearest first and spread apart; from each the pawn
//! walks through the bounds' centre to [`PROBE_OVERSHOOT`] uu past the bounds, until one walk touches it. The result
//! (the best over the walks: walked inside, grazed, fell, blocked, not touched) says whether the pawn entered it, was
//! blocked first (and by what) or passed beside, over or under it.
//!
//! **Where a brush comes from** ([`origins`]): `movement::level::build` places mesh brushes first, each tagged with
//! its placement's index in `Scene::placements`, then terrain, BSP and volume brushes tagged `u32::MAX`, in that
//! order; the BSP and volume counts are the census's triangles and hulls less its refusals of each kind, so the rest
//! of the untagged brushes are terrain.

use std::fmt::Write as _;
use std::path::PathBuf;
use std::process::ExitCode;

use ow_core::DetMap;
use ow_core::fmt::fmt_f;
use ow_core::num::{atan2_f64, sqrt_f64};
use ow_core::units::Rotator;

use crate::movement::collide::{BLOCKS_EXTENT, Shape};
use crate::movement::geom::V3;
use crate::movement::level::CollisionCensus;
use crate::movement::{CollisionWorld, MoveInput, MovementParams, Mover, Physics};

/// Plan cell of the route endpoints, uu.
pub const ROUTE_CELL: f64 = 1024.0;
/// Height band of the route endpoints, uu (a floor above another is its own endpoint).
pub const FLOOR_BAND: f64 = 256.0;
/// A waypoint this near in plan is reached, uu.
pub const ARRIVE: f64 = 32.0;
/// The stall window, seconds, and the least share of full-speed distance it must cover.
pub const STALL_WINDOW: f64 = 1.0;
pub const STALL_FRACTION: f64 = 0.25;
/// How far along the heading a stall's blocker is looked for, uu (as `movement::walk::BLOCKER_PROBE`).
pub const BLOCKER_PROBE: f64 = 60.0;
/// Stalls after which a route is given up.
pub const MAX_STALLS: u32 = 3;
/// The longest one fall may last, seconds, and how far below the lowest waypoint the pawn may go, uu.
pub const FALL_SECONDS: f64 = 2.0;
pub const FALL_DROP: f64 = 400.0;
/// How long the pawn settles at a route's start before walking, seconds.
pub const SETTLE: f64 = 0.5;
/// How far from a placement's plan bounds a probe may start, uu, and how far past them it walks.
pub const PROBE_REACH: f64 = 1500.0;
pub const PROBE_OVERSHOOT: f64 = 100.0;
/// How many starts a probe tries, and how far apart in plan they must be, uu.
pub const PROBE_TRIES: usize = 4;
pub const PROBE_SPREAD: f64 = 300.0;
/// Stall findings within this plan cell (uu) and with the same cause are one spot.
pub const SPOT_CELL: f64 = 128.0;

/// Rotator units per radian (65,536 per turn).
const UNITS_PER_RADIAN: f64 = 32768.0 / std::f64::consts::PI;

/// Where a brush of the collision world comes from (module documentation).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Origin {
    /// A static mesh placement: its index in `Scene::placements`.
    Mesh(u32),
    Terrain,
    Bsp,
    Volume,
    /// The counts did not fit (the census and the brushes disagree): said, not guessed.
    Unknown,
}

impl Origin {
    pub fn label(&self) -> &'static str {
        match self {
            Origin::Mesh(_) => "mesh",
            Origin::Terrain => "terrain",
            Origin::Bsp => "bsp",
            Origin::Volume => "volume",
            Origin::Unknown => "unknown",
        }
    }
}

/// Each brush's origin, from its source tags in order and the number of BSP and volume brushes (module
/// documentation).
pub fn origins(sources: &[u32], bsp: usize, volumes: usize) -> Vec<Origin> {
    let untagged = sources.iter().filter(|&&s| s == u32::MAX).count();
    let fits = untagged >= bsp.saturating_add(volumes);
    let terrain = untagged.saturating_sub(bsp.saturating_add(volumes));
    let mut seen = 0usize;
    sources
        .iter()
        .map(|&s| {
            if s != u32::MAX {
                return Origin::Mesh(s);
            }
            let i = seen;
            seen += 1;
            if !fits {
                Origin::Unknown
            } else if i < terrain {
                Origin::Terrain
            } else if i < terrain + bsp {
                Origin::Bsp
            } else {
                Origin::Volume
            }
        })
        .collect()
}

/// The BSP and volume brush counts of a census: placed triangles and hulls less the refusals of each kind.
pub fn untagged_counts(c: &CollisionCensus) -> (usize, usize) {
    let refused = |prefix: &str| -> usize {
        c.brushes_refused.iter().filter(|(k, _)| k.starts_with(prefix)).map(|(_, n)| *n).sum()
    };
    (c.bsp_triangles.saturating_sub(refused("BSP:")), c.volume_hulls.saturating_sub(refused("volume:")))
}

/// The placements that block only line traces, as a world of their brushes alone (each keeps its placement tag), and
/// each placement's bounds.
pub struct Ghosts {
    pub world: CollisionWorld,
    pub bounds: DetMap<u32, (V3, V3)>,
}

/// The mesh placements of `world` none of whose brushes blocks an extent trace (module documentation).
pub fn ghosts(world: &CollisionWorld) -> Ghosts {
    let mut extent: DetMap<u32, bool> = DetMap::new();
    for (i, b) in world.brushes().iter().enumerate() {
        if b.source == u32::MAX {
            continue;
        }
        let blocks = world.mask(i) & BLOCKS_EXTENT != 0;
        let e = extent.entry(b.source).or_insert(false);
        *e |= blocks;
    }
    let mut brushes = Vec::new();
    let mut bounds: DetMap<u32, (V3, V3)> = DetMap::new();
    for b in world.brushes() {
        if b.source == u32::MAX || extent.get(&b.source).copied().unwrap_or(true) {
            continue;
        }
        let e = bounds.entry(b.source).or_insert((b.lo, b.hi));
        for k in 0..3 {
            e.0[k] = e.0[k].min(b.lo[k]);
            e.1[k] = e.1[k].max(b.hi[k]);
        }
        brushes.push(b.clone());
    }
    Ghosts { world: CollisionWorld::new(brushes), bounds }
}

/// A pass-through of one line-only placement on one walk.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PassThrough {
    pub placement: u32,
    /// Where the pawn first touched it.
    pub at: V3,
    pub ticks: u64,
    /// A half-size cylinder touched it on some tick (module documentation).
    pub deep: bool,
}

/// A stall: where, the heading, and the blocker brush and its normal (`None`: nothing within [`BLOCKER_PROBE`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stall {
    pub at: V3,
    pub heading: V3,
    pub blocker: Option<(u32, V3)>,
}

/// A fall: where it began (the last walking location), where it was found, the lowest waypoint's height, and how
/// long the pawn had been falling.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fall {
    pub from: V3,
    pub at: V3,
    pub floor_z: f64,
    pub seconds: f64,
}

/// What one walk did.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Followed {
    pub reached: bool,
    pub ticks: u64,
    pub end: V3,
    pub stalls: Vec<Stall>,
    pub fall: Option<Fall>,
    pub timed_out: bool,
    pub passes: Vec<PassThrough>,
}

fn hlen(v: V3) -> f64 {
    sqrt_f64(v[0] * v[0] + v[1] * v[1])
}

/// The yaw, rotator units, of plan direction `d`.
pub fn yaw_of(d: V3) -> i32 {
    // Bounded: atan2 is within -pi..pi, so the product is within one signed turn.
    (atan2_f64(d[1], d[0]) * UNITS_PER_RADIAN).round() as i32
}

/// The turn, rotator units, from `from` to `to` the short way.
pub fn turn(from: i32, to: i32) -> i32 {
    ow_assets::placement::normalize_axis(to.wrapping_sub(from))
}

/// The line-only placements the pawn at `at` (or sweeping `from`..`at`) touches.
fn touched(ghosts: &CollisionWorld, shape: &Shape, from: V3, at: V3) -> Vec<u32> {
    let mut out = Vec::new();
    for hit in [ghosts.trace(shape, from, at), ghosts.trace(shape, at, at)] {
        if let Some(b) = hit.brush.and_then(|b| ghosts.brushes().get(b as usize)) {
            if !out.contains(&b.source) {
                out.push(b.source);
            }
        }
    }
    out
}

/// Walks `mover` along `waypoints` (the first is where it starts) in `world`, at step `dt`, for at most `budget`
/// seconds, watching `ghosts` (module documentation, "Following a route").
pub fn follow(world: &CollisionWorld, ghosts: &Ghosts, mover: &mut Mover, waypoints: &[V3], dt: f64, budget: f64) -> Followed {
    let mut out = Followed { end: mover.location, ..Followed::default() };
    if !(dt > 0.0) || waypoints.is_empty() {
        return out;
    }
    let shape = mover.params.shape;
    let e = shape.extent();
    let half_shape = Shape::Cylinder { radius: e[0] * 0.5, half_height: e[2] * 0.5 };
    let full = mover.params.ground_speed * mover.params.speed_fraction;
    let floor_z = waypoints.iter().map(|w| w[2]).fold(f64::INFINITY, f64::min);
    let window = (STALL_WINDOW / dt).round().max(1.0) as u64;
    let limit = (budget / dt).round().max(1.0) as u64;
    let mut target = 1usize;
    let mut window_start = (mover.location, 0u64);
    let mut falling = 0.0;
    let mut fall_from = mover.location;
    let mut stalls = 0u32;
    let mut passes: DetMap<u32, PassThrough> = DetMap::new();
    loop {
        while target < waypoints.len() && hlen(sub(waypoints[target], mover.location)) < ARRIVE {
            target += 1;
            window_start = (mover.location, out.ticks);
        }
        if target >= waypoints.len() {
            out.reached = true;
            break;
        }
        if out.ticks >= limit {
            out.timed_out = true;
            break;
        }
        let to = sub(waypoints[target], mover.location);
        let yaw = turn(mover.view.yaw, yaw_of(to));
        let before = mover.location;
        mover.tick(world, &MoveInput::new(1.0, 0.0, false, yaw, 0), dt);
        out.ticks += 1;
        let inner = touched(&ghosts.world, &half_shape, before, mover.location);
        for placement in touched(&ghosts.world, &shape, before, mover.location) {
            let centre = inner.contains(&placement);
            let e = passes
                .entry(placement)
                .or_insert(PassThrough { placement, at: mover.location, ticks: 0, deep: false });
            e.ticks += 1;
            e.deep |= centre;
        }
        if mover.physics == Physics::Falling {
            falling += dt;
        } else {
            falling = 0.0;
            fall_from = mover.location;
        }
        if falling > FALL_SECONDS || mover.location[2] < floor_z - FALL_DROP {
            out.fall = Some(Fall { from: fall_from, at: mover.location, floor_z, seconds: falling });
            break;
        }
        if mover.physics == Physics::Walking && out.ticks - window_start.1 >= window {
            let moved = hlen(sub(mover.location, window_start.0));
            if moved < STALL_FRACTION * full * (out.ticks - window_start.1) as f64 * dt {
                let heading = norm_h(to);
                let blocker = heading.and_then(|h| {
                    let end = [
                        mover.location[0] + h[0] * BLOCKER_PROBE,
                        mover.location[1] + h[1] * BLOCKER_PROBE,
                        mover.location[2],
                    ];
                    let hit = world.trace(&shape, mover.location, end);
                    hit.brush.map(|b| (b, hit.normal))
                });
                out.stalls.push(Stall { at: mover.location, heading: heading.unwrap_or([0.0; 3]), blocker });
                stalls += 1;
                // A stall short of the last waypoint ends the walk unreached; before it, the waypoint is skipped.
                if stalls >= MAX_STALLS || target + 1 >= waypoints.len() {
                    break;
                }
                target += 1;
            }
            window_start = (mover.location, out.ticks);
        }
    }
    out.end = mover.location;
    out.passes = passes.into_values().collect();
    out
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn norm_h(v: V3) -> Option<V3> {
    let l = hlen(v);
    (l > 1e-9).then(|| [v[0] / l, v[1] / l, 0.0])
}

/// A pawn standing on floor point `floor`, lifted out of solid, settled for [`SETTLE`] seconds at `dt`. `None`: no
/// free height above the point.
pub fn stand(world: &CollisionWorld, floor: V3, dt: f64) -> Option<Mover> {
    let params = MovementParams::maya();
    let at = [floor[0], floor[1], floor[2] + params.shape.half_height() + 1.0];
    let mut mover = Mover::spawn(params, at, Rotator::new(0, 0, 0));
    mover.lift_out_of_solid(world)?;
    for _ in 0..(SETTLE / dt).round() as u64 {
        mover.tick(world, &MoveInput::new(0.0, 0.0, false, 0, 0), dt);
    }
    Some(mover)
}

/// How many nearest endpoints the tour tries for a joining path.
pub const TOUR_TRIES: usize = 32;

/// Group number stride: a floor point's group is its mesh times this plus its island.
pub const ISLAND_STRIDE: usize = 1 << 20;

/// The island of each triangle of `mesh`'s run of radius `radius` (the run whose radius equals it), numbered from 0
/// in triangle order; triangles outside the run get `usize::MAX`. Islands are joined through `neighbours` that stay in
/// the run.
pub fn islands(mesh: &ow_assets::navmesh::NavMesh, radius: f64) -> Vec<usize> {
    let mut starts: Vec<(usize, f64)> =
        mesh.path_sizes.iter().filter_map(|s| Some((usize::try_from(s.start_index).ok()?, f64::from(s.radius)))).collect();
    starts.sort_by(|a, b| a.0.cmp(&b.0));
    let mut out = vec![usize::MAX; mesh.polys.len()];
    let Some(i) = starts.iter().position(|s| s.1 == radius) else { return out };
    let lo = starts[i].0;
    let hi = starts.get(i + 1).map_or(mesh.polys.len(), |n| n.0).min(mesh.polys.len());
    let mut next = 0usize;
    for t in lo..hi {
        if out[t] != usize::MAX {
            continue;
        }
        out[t] = next;
        let mut stack = vec![t];
        while let Some(a) = stack.pop() {
            for &n in &mesh.polys[a].neighbours {
                let b = usize::from(n);
                if n != ow_assets::navmesh::NONE && (lo..hi).contains(&b) && out[b] == usize::MAX {
                    out[b] = next;
                    stack.push(b);
                }
            }
        }
        next += 1;
    }
    out
}

/// One endpoint per plan and height cell, the first of `points` in order (module documentation). `points` carry
/// their mesh index.
pub fn endpoints(points: &[(usize, V3)]) -> Vec<(usize, V3)> {
    let mut seen: DetMap<(usize, i64, i64, i64), ()> = DetMap::new();
    let mut out = Vec::new();
    for &(m, p) in points {
        let key = (m, (p[0] / ROUTE_CELL).floor() as i64, (p[1] / ROUTE_CELL).floor() as i64, (p[2] / FLOOR_BAND).floor() as i64);
        if seen.insert(key, ()).is_none() {
            out.push((m, p));
        }
    }
    out
}

/// A greedy nearest-neighbour tour over each group's endpoints, from its first; consecutive pairs are the routes.
/// The next point is the nearest of the [`TOUR_TRIES`] nearest left that `joins` (a path exists) from the current
/// one; when none joins, the tour jumps to the nearest left without a route. Ties go to the lower index.
pub fn tour(points: &[(usize, V3)], mut joins: impl FnMut(V3, V3) -> bool) -> Vec<(V3, V3)> {
    let mut meshes: Vec<usize> = points.iter().map(|p| p.0).collect();
    meshes.sort_unstable();
    meshes.dedup();
    let mut routes = Vec::new();
    for m in meshes {
        let mut left: Vec<V3> = points.iter().filter(|p| p.0 == m).map(|p| p.1).collect();
        if left.is_empty() {
            continue;
        }
        let mut at = left.remove(0);
        while !left.is_empty() {
            let mut order: Vec<(f64, usize)> = left
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    let d = sub(*p, at);
                    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2], i)
                })
                .collect();
            order.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            let pick = order.iter().take(TOUR_TRIES).find(|&&(_, i)| joins(at, left[i])).map(|&(_, i)| i);
            match pick {
                Some(i) => {
                    let next = left.remove(i);
                    routes.push((at, next));
                    at = next;
                }
                None => at = left.remove(order[0].1),
            }
        }
    }
    routes
}

/// Plan distance from `p` to the box `b`'s plan rectangle (0 inside).
fn plan_gap(p: V3, b: &(V3, V3)) -> f64 {
    let dx = (b.0[0] - p[0]).max(0.0).max(p[0] - b.1[0]);
    let dy = (b.0[1] - p[1]).max(0.0).max(p[1] - b.1[1]);
    sqrt_f64(dx * dx + dy * dy)
}

/// The probe's starts for a placement of bounds `b` among floor points `floors` (module documentation): up to
/// [`PROBE_TRIES`], nearest in plan first (ties to the lower index), each at least [`PROBE_SPREAD`] uu in plan from
/// those before it; `clear` says whether a pawn standing there touches no line-only brush.
pub fn probe_starts(b: &(V3, V3), floors: &[V3], pawn_height: f64, clear: impl Fn(V3) -> bool) -> Vec<V3> {
    let mut near: Vec<(f64, usize)> = floors
        .iter()
        .enumerate()
        .filter(|(_, p)| p[2] >= b.0[2] - pawn_height && p[2] <= b.1[2])
        .map(|(i, p)| (plan_gap(*p, b), i))
        .filter(|(g, _)| *g <= PROBE_REACH)
        .collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let mut out: Vec<V3> = Vec::new();
    for (_, i) in near {
        let p = floors[i];
        if out.iter().any(|q| hlen(sub(*q, p)) < PROBE_SPREAD) || !clear(p) {
            continue;
        }
        out.push(p);
        if out.len() >= PROBE_TRIES {
            break;
        }
    }
    out
}

/// The waypoints of a probe from `start` through the plan centre of `b`, to [`PROBE_OVERSHOOT`] past its far side.
pub fn probe_route(start: V3, b: &(V3, V3)) -> Vec<V3> {
    let c = [(b.0[0] + b.1[0]) * 0.5, (b.0[1] + b.1[1]) * 0.5, start[2]];
    let Some(d) = norm_h(sub(c, start)) else {
        // Starting under the centre: walk along X.
        return vec![start, [start[0] + (b.1[0] - b.0[0]) * 0.5 + PROBE_OVERSHOOT, start[1], start[2]]];
    };
    let half = hlen(sub(b.1, b.0)) * 0.5;
    vec![start, c, [c[0] + d[0] * (half + PROBE_OVERSHOOT), c[1] + d[1] * (half + PROBE_OVERSHOOT), start[2]]]
}

/// A placement's rough shape from its bounds and the floor it is met from (`floor_z`), for the report: the host's own
/// buckets (module documentation of the report tool).
pub fn shape_of(b: &(V3, V3), floor_z: f64, pawn_height: f64) -> &'static str {
    let size = sub(b.1, b.0);
    let (thin, wide) = (size[0].min(size[1]), size[0].max(size[1]));
    if b.0[2] > floor_z + pawn_height {
        "overhead"
    } else if b.1[2] < floor_z + 60.0 {
        "low (under 60 uu)"
    } else if wide <= 120.0 && size[2] >= 150.0 {
        "post or pillar"
    } else if thin <= 60.0 && wide >= 150.0 && size[2] >= 100.0 {
        "wall or panel"
    } else if b.1[2] < floor_z + 130.0 {
        "waist high (60 to 130 uu)"
    } else {
        "large solid"
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The command: `ow-host --game <install> --walk-audit [--map NAME] [--out DIR] [--routes N] [--probes N]`.

/// `--walk-audit` arguments.
#[derive(Debug, Clone, PartialEq)]
pub struct AuditArgs {
    pub game: PathBuf,
    pub map: String,
    pub out: Option<PathBuf>,
    /// At most this many routes and probes (`None`: all).
    pub routes: Option<usize>,
    pub probes: Option<usize>,
}

/// Parses `--walk-audit`'s flags.
pub fn parse_args(args: &[std::ffi::OsString]) -> Result<AuditArgs, String> {
    let mut game = None;
    let mut map = None;
    let mut out = None;
    let mut routes = None;
    let mut probes = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let a = a.to_str().ok_or("--walk-audit: a non-UTF-8 argument")?;
        let mut value = |what: &str| -> Result<String, String> {
            it.next().and_then(|v| v.to_str()).map(str::to_string).ok_or_else(|| format!("{a} needs {what}"))
        };
        match a {
            "--walk-audit" => {}
            "--game" => game = Some(PathBuf::from(value("a folder")?)),
            "--map" => map = Some(value("a package name")?),
            "--out" => out = Some(PathBuf::from(value("a folder")?)),
            "--routes" | "--probes" => {
                let n = value("a number")?.parse::<usize>().map_err(|_| format!("{a} needs a whole number"))?;
                if a == "--routes" { routes = Some(n) } else { probes = Some(n) }
            }
            other => return Err(format!("--walk-audit takes --game, --map, --out, --routes and --probes, not {other}")),
        }
    }
    Ok(AuditArgs {
        game: game.ok_or("--game is required")?,
        map: map.unwrap_or_else(|| "Sanctuary_P".into()),
        out,
        routes,
        probes,
    })
}

fn p3(v: V3) -> String {
    format!("{}\t{}\t{}", fmt_f(v[0], 1), fmt_f(v[1], 1), fmt_f(v[2], 1))
}

fn b6(b: &(V3, V3)) -> String {
    format!("{}\t{}", p3(b.0), p3(b.1))
}

/// What the report says about one brush origin.
pub struct Who {
    origin: Origin,
    level: String,
    path: String,
    mesh: String,
    owner_class: String,
    hidden: bool,
}

fn who(scene: &crate::scene::Scene, origin: Origin) -> Who {
    let mut w = Who { origin, level: String::new(), path: String::new(), mesh: String::new(), owner_class: String::new(), hidden: false };
    if let Origin::Mesh(i) = origin {
        if let Some((k, p)) = scene.placements.iter().nth(i as usize) {
            w.level = scene.levels.get(k.level as usize).map(|l| l.name.clone()).unwrap_or_default();
            w.path = p.path.clone();
            w.mesh = p.mesh.clone();
            w.owner_class = p.owner_class.clone();
            w.hidden = p.hidden.hidden_game || p.hidden.owner_hidden;
        }
    }
    w
}

fn who_tsv(w: &Who) -> String {
    let empty = |s: &str| if s.is_empty() { "-".to_string() } else { s.replace('\t', " ") };
    format!(
        "{}\t{}\t{}\t{}\t{}\t{}",
        w.origin.label(),
        empty(&w.level),
        empty(&w.path),
        empty(&w.mesh),
        empty(&w.owner_class),
        if w.hidden { "hidden" } else { "drawn" }
    )
}

/// The stall's category for the report: `low` when the blocker brush's top is within the pawn's step height above
/// its feet (a ledge the host's walking step did not take: should be passable, whatever the brush).
pub fn stall_category(w: Option<&Who>, low: bool) -> &'static str {
    match w {
        None => "stuck: nothing in the way",
        Some(_) if low => "blocked: ledge under the step height",
        Some(w) => match w.origin {
            Origin::Volume => "invisible wall: blocking volume",
            Origin::Mesh(_) if w.hidden => "invisible wall: hidden mesh",
            Origin::Mesh(_) => "blocked: drawn mesh",
            Origin::Terrain => "blocked: terrain",
            Origin::Bsp => "blocked: BSP",
            Origin::Unknown => "blocked: unknown origin",
        },
    }
}

/// The LOD 0 world bounds of every placement none of whose brushes blocks extent traces (the non-blocking ones and
/// the line-only ones), with its path and mesh: where a fall is checked for a floor that did not collide.
fn non_blocking_bounds(scene: &crate::scene::Scene, world: &CollisionWorld) -> Vec<(String, V3, V3)> {
    let mut blocking: DetMap<u32, ()> = DetMap::new();
    for (i, b) in world.brushes().iter().enumerate() {
        if b.source != u32::MAX && world.mask(i) & BLOCKS_EXTENT != 0 {
            blocking.insert(b.source, ());
        }
    }
    let mut out = Vec::new();
    for (i, (_, p)) in scene.placements.iter().enumerate() {
        if u32::try_from(i).is_ok_and(|i| blocking.contains_key(&i)) {
            continue;
        }
        let Some(crate::scene::SceneMesh { status: crate::scene::MeshStatus::Decoded(asset), .. }) = scene.meshes.get(p.mesh.as_str()) else {
            continue;
        };
        let Some(lod) = asset.lods.first() else { continue };
        let Some(affine) = crate::draw::world_affine(&p.pose) else { continue };
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for v in &lod.vertices {
            let q = affine.point([f64::from(v.position[0]), f64::from(v.position[1]), f64::from(v.position[2])]);
            for k in 0..3 {
                lo[k] = lo[k].min(q[k]);
                hi[k] = hi[k].max(q[k]);
            }
        }
        out.push((format!("{} ({})", p.path, p.mesh), lo, hi));
    }
    out
}

/// Of `bounds`, those containing plan point `at` with a height within 200 uu of its Z: candidates for a floor the
/// pawn fell through.
fn floor_candidates(bounds: &[(String, V3, V3)], at: V3) -> Vec<String> {
    bounds
        .iter()
        .filter(|(_, lo, hi)| {
            at[0] >= lo[0] && at[0] <= hi[0] && at[1] >= lo[1] && at[1] <= hi[1] && hi[2] >= at[2] - 200.0 && lo[2] <= at[2] + 200.0
        })
        .map(|(n, ..)| n.clone())
        .collect()
}

/// Runs the audit (module documentation) and writes its tables to `--out`.
pub fn run(args: &AuditArgs) -> ExitCode {
    match run_inner(args) {
        Ok(text) => {
            print!("{text}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("ow-host --walk-audit: {e}");
            ExitCode::from(1)
        }
    }
}

fn run_inner(args: &AuditArgs) -> Result<String, String> {
    use crate::movement::sanctuary;
    let install = crate::find_install(&args.game).map_err(|e| e.to_string())?;
    let (map, file) = sanctuary::resolve_map(&install.cooked, &args.map).map_err(|e| e.to_string())?;
    let loaded = sanctuary::load_at(&install.cooked, &map, file.as_deref())?;
    let scene = &loaded.scene;
    let world = &loaded.collision.world;
    let census = &loaded.collision.census;
    let mut text = loaded.text.clone();
    let dt = sanctuary::walk_dt();
    let params = MovementParams::maya();
    let radius = params.shape.extent()[0];
    let pawn_height = 2.0 * params.shape.half_height();

    let sources: Vec<u32> = world.brushes().iter().map(|b| b.source).collect();
    let (bsp, volumes) = untagged_counts(census);
    let origin = origins(&sources, bsp, volumes);
    let mut by_origin: DetMap<&'static str, usize> = DetMap::new();
    for o in &origin {
        *by_origin.entry(o.label()).or_insert(0) += 1;
    }
    let ghosts = ghosts(world);
    let _ = writeln!(
        text,
        "audit: brushes {} ({}); line-only placements {} with {} brushes",
        world.brushes().len(),
        by_origin.iter().map(|(k, n)| format!("{k} {n}")).collect::<Vec<_>>().join(", "),
        ghosts.bounds.len(),
        ghosts.world.brushes().len()
    );

    // The floor points: navigation triangle centroids a pawn of Maya's radius stands on.
    let (nav, problems) = crate::nav::NavMap::from_scene(scene, &loaded.defs);
    for p in &problems {
        let _ = writeln!(text, "audit: navigation mesh refused: {p}");
    }
    // The runs (path sizes) of each mesh, and the radius the routes use: the narrowest run's (module documentation).
    let mut nav_radius = f64::INFINITY;
    for (name, mesh) in nav.meshes() {
        let mut runs: Vec<(i64, f64, f64)> =
            mesh.path_sizes.iter().map(|s| (i64::from(s.start_index), f64::from(s.radius), f64::from(s.height))).collect();
        runs.sort_by(|a, b| a.0.cmp(&b.0));
        let parts: Vec<String> = runs
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let end = runs.get(i + 1).map_or(mesh.polys.len() as i64, |n| n.0);
                format!("radius {} height {} triangles {}", fmt_f(r.1, 1), fmt_f(r.2, 1), end - r.0)
            })
            .collect();
        for r in &runs {
            if r.1 > 0.0 {
                nav_radius = nav_radius.min(r.1);
            }
        }
        let _ = writeln!(text, "audit: navigation mesh {name}: {} triangles; runs: {}", mesh.polys.len(), parts.join("; "));
    }
    if !nav_radius.is_finite() {
        return Err("no navigation run with a positive radius".into());
    }
    let _ = writeln!(
        text,
        "audit: routes use the narrowest run, radius {} (the player's cylinder is {}): a stall where the gap is narrower than the player is the route's, not a collider's",
        fmt_f(nav_radius, 1),
        fmt_f(radius, 1)
    );
    // Each floor point's group: its mesh and its island of the run (triangles joined through neighbours inside the
    // run), so a route never joins two islands with no path between them.
    let mut floors: Vec<(usize, V3)> = Vec::new();
    for (m, (_, mesh)) in nav.meshes().iter().enumerate() {
        let island = islands(mesh, nav_radius);
        for poly in &mesh.polys {
            let c = poly.verts.iter().filter_map(|&i| mesh.vertices.get(usize::from(i))).fold([0.0; 3], |a, v| {
                [a[0] + f64::from(v[0]) / 3.0, a[1] + f64::from(v[1]) / 3.0, a[2] + f64::from(v[2]) / 3.0]
            });
            if let Some(placed) = nav.locate([c[0], c[1], c[2] + 1.0], nav_radius) {
                if let Some(&k) = island.get(placed.triangle as usize).filter(|_| placed.mesh == m) {
                    floors.push((m * ISLAND_STRIDE + k, placed.on_floor));
                }
            }
        }
    }
    floors.sort_by(|a, b| a.0.cmp(&b.0));
    floors.dedup_by(|a, b| a.0 == b.0 && a.1 == b.1);
    let ends = endpoints(&floors);
    let mut routes = tour(&ends, |a, b| nav.find_path(a, b, nav_radius).is_ok());
    if let Some(n) = args.routes {
        routes.truncate(n);
    }
    let _ = writeln!(
        text,
        "audit: navigation meshes {}, floor points {}, route endpoints {} (on a route: {}), routes {}",
        nav.meshes().len(),
        floors.len(),
        ends.len(),
        {
            let mut on: Vec<[u64; 3]> =
                routes.iter().flat_map(|(a, b)| [*a, *b]).map(|p| p.map(f64::to_bits)).collect();
            on.sort_unstable();
            on.dedup();
            on.len()
        },
        routes.len()
    );

    let mut findings = String::from(
        "kind\tcategory\tx\ty\tz\torigin\tlevel\tplacement\tmesh\towner_class\tvisibility\tlo_x\tlo_y\tlo_z\thi_x\thi_y\thi_z\tshape\tdetail\tcount\n",
    );
    let mut route_rows = String::from("route\tfrom_x\tfrom_y\tfrom_z\tto_x\tto_y\tto_z\tresult\tdetail\n");
    let mut counts: DetMap<String, usize> = DetMap::new();
    let mut bump = |k: String| *counts.entry(k).or_insert(0) += 1;
    // Stall spots across routes: (cell, origin) -> (first stall, who, count).
    let mut spots: DetMap<(i64, i64, i64, Origin, bool), (Stall, usize)> = DetMap::new();
    let mut route_passes: DetMap<u32, (PassThrough, usize)> = DetMap::new();
    let mut falls = Vec::new();
    for (r, (a, b)) in routes.iter().enumerate() {
        let path = match nav.find_path(*a, *b, nav_radius) {
            Ok(p) => p,
            Err(e) => {
                bump(format!("route refused: {}", short(&e.to_string())));
                let _ = writeln!(route_rows, "{r}\t{}\t{}\trefused\t{e}", p3(*a), p3(*b));
                continue;
            }
        };
        let support = match path.check_collision(world, nav_radius, params.shape.half_height()) {
            Ok(()) => "collision supports the path".to_string(),
            Err(e) => e.to_string(),
        };
        let Some(mut mover) = stand(world, path.waypoints[0], dt) else {
            bump("route start: no free height".into());
            let _ = writeln!(route_rows, "{r}\t{}\t{}\tno free start\t{support}", p3(*a), p3(*b));
            continue;
        };
        let budget = path.length / (params.ground_speed * params.speed_fraction) * 2.0 + 5.0;
        let f = follow(world, &ghosts, &mut mover, &path.waypoints, dt, budget);
        let result = if f.fall.is_some() {
            "fell"
        } else if f.reached && f.stalls.is_empty() {
            "reached"
        } else if f.reached {
            "reached with stalls"
        } else if f.timed_out {
            "timed out"
        } else {
            "gave up"
        };
        bump(format!("route {result}"));
        let _ = writeln!(route_rows, "{r}\t{}\t{}\t{result}\t{support}; stalls {}; passes {}", p3(*a), p3(*b), f.stalls.len(), f.passes.len());
        for s in &f.stalls {
            let o = s.blocker.and_then(|(b, _)| origin.get(b as usize).copied()).unwrap_or(Origin::Unknown);
            let key = (
                (s.at[0] / SPOT_CELL).floor() as i64,
                (s.at[1] / SPOT_CELL).floor() as i64,
                (s.at[2] / SPOT_CELL).floor() as i64,
                o,
                s.blocker.is_some(),
            );
            spots.entry(key).or_insert((*s, 0)).1 += 1;
        }
        for p in &f.passes {
            let e = route_passes.entry(p.placement).or_insert((*p, 0));
            e.0.deep |= p.deep;
            e.1 += 1;
        }
        if let Some(fall) = f.fall {
            falls.push(fall);
        }
    }
    for ((.., o, has), (s, n)) in spots.iter() {
        let w = has.then(|| who(scene, *o));
        let bounds = s.blocker.and_then(|(b, _)| world.brushes().get(b as usize)).map(|b| (b.lo, b.hi));
        let feet = s.at[2] - params.shape.half_height();
        let low = bounds.is_some_and(|b| b.1[2] - feet <= params.max_step_height);
        let cat = stall_category(w.as_ref(), low);
        bump(format!("stall spot: {cat}"));
        let detail = match s.blocker {
            Some((_, nrm)) => format!(
                "heading {} {}; wall normal {} {} {}; brush top {} uu above the feet (step height {})",
                fmt_f(s.heading[0], 2),
                fmt_f(s.heading[1], 2),
                fmt_f(nrm[0], 2),
                fmt_f(nrm[1], 2),
                fmt_f(nrm[2], 2),
                fmt_f(bounds.map_or(0.0, |b| b.1[2] - feet), 1),
                fmt_f(params.max_step_height, 0)
            ),
            None => format!("heading {} {}", fmt_f(s.heading[0], 2), fmt_f(s.heading[1], 2)),
        };
        let _ = writeln!(
            findings,
            "stall\t{cat}\t{}\t{}\t{}\t{}\t{detail}\t{n}",
            p3(s.at),
            w.as_ref().map_or_else(|| "-\t-\t-\t-\t-\t-".to_string(), who_tsv),
            bounds.map_or_else(|| "-\t-\t-\t-\t-\t-".to_string(), |b| b6(&b)),
            "-"
        );
    }
    let fall_bounds = if falls.is_empty() { Vec::new() } else { non_blocking_bounds(scene, world) };
    for f in &falls {
        let under = world.trace(&Shape::Cylinder { radius: 0.0, half_height: 0.0 }, [f.from[0], f.from[1], f.from[2]], [f.from[0], f.from[1], f.from[2] - 5000.0]);
        let below = match under.brush {
            Some(b) => {
                let w = who(scene, origin.get(b as usize).copied().unwrap_or(Origin::Unknown));
                format!("first collision under the fall at z {} ({} {})", fmt_f(under.end[2], 1), w.origin.label(), if w.path.is_empty() { "-" } else { w.path.as_str() })
            }
            None => "no collision under the fall within 5000 uu".into(),
        };
        let foot = f.from[2] - params.shape.half_height();
        let mut cands = floor_candidates(&fall_bounds, [f.from[0], f.from[1], foot]);
        for c in floor_candidates(&fall_bounds, [f.at[0], f.at[1], foot]) {
            if !cands.contains(&c) {
                cands.push(c);
            }
        }
        bump(if cands.is_empty() { "fall: no drawn non-blocking placement under it".into() } else { "fall: drawn non-blocking placement under it".into() });
        let _ = writeln!(
            findings,
            "fall\t{}\t{}\t-\t-\t-\t-\t-\t-\t-\t-\t-\t-\t-\t-\t-\tfell from {} for {} s, route floor z {}; {below}; non-blocking placements there: {}\t1",
            if cands.is_empty() { "fall-through: no collider" } else { "fall-through: non-blocking placement" },
            p3(f.at),
            p3(f.from).replace('\t', " "),
            fmt_f(f.seconds, 2),
            fmt_f(f.floor_z, 1),
            if cands.is_empty() { "none".to_string() } else { cands.join("; ") }
        );
    }
    for (placement, (p, n)) in route_passes.iter() {
        let w = who(scene, Origin::Mesh(*placement));
        let b = ghosts.bounds.get(placement).copied().unwrap_or(([0.0; 3], [0.0; 3]));
        let cat = if p.deep { "pass-through: walked inside" } else { "pass-through: grazed" };
        bump(format!("route {cat}"));
        let _ = writeln!(
            findings,
            "route-pass\t{cat}\t{}\t{}\t{}\t{}\tline-only placement, BlockNonZeroExtent false\t{n}",
            p3(p.at),
            who_tsv(&w),
            b6(&b),
            shape_of(&b, p.at[2] - params.shape.half_height(), pawn_height)
        );
    }

    // Probes at every line-only placement.
    let floor_points: Vec<V3> = floors.iter().map(|f| f.1).collect();
    let mut probe_rows = String::from(
        "placement_index\tstatus\tx\ty\tz\torigin\tlevel\tplacement\tmesh\towner_class\tvisibility\tlo_x\tlo_y\tlo_z\thi_x\thi_y\thi_z\tshape\tdetail\n",
    );
    let half = params.shape.half_height();
    let shape = params.shape;
    let placements: Vec<(u32, (V3, V3))> = ghosts.bounds.iter().map(|(k, b)| (*k, *b)).collect();
    let take = args.probes.unwrap_or(placements.len());
    for (placement, b) in placements.into_iter().take(take) {
        let w = who(scene, Origin::Mesh(placement));
        let clear = |p: V3| {
            let at = [p[0], p[1], p[2] + half + 1.0];
            !ghosts.world.trace(&shape, at, at).blocked() && !world.trace(&shape, at, at).start_solid
        };
        let starts = probe_starts(&b, &floor_points, pawn_height, clear);
        // The best result over the walks: (rank, status, where, detail, floor).
        let mut best: (u8, &'static str, V3, String, f64) = if starts.is_empty() {
            (0, "out of reach", [0.0; 3], format!("no clear navigation floor within {} uu", fmt_f(PROBE_REACH, 0)), b.0[2])
        } else {
            (0, "no free start", starts[0], "no free height at any start".into(), starts[0][2])
        };
        for (n, start) in starts.iter().enumerate() {
            let Some(mut mover) = stand(world, *start, dt) else { continue };
            let route = probe_route(*start, &b);
            let len: f64 = route.windows(2).map(|w| hlen(sub(w[1], w[0]))).sum();
            let f = follow(world, &ghosts, &mut mover, &route, dt, len / params.ground_speed * 2.0 + 3.0);
            let mine = f.passes.iter().find(|p| p.placement == placement);
            let from = format!("start {} of {} at {}", n + 1, starts.len(), p3(*start).replace('\t', " "));
            let r: (u8, &'static str, V3, String, f64) = match (mine, f.stalls.first(), f.fall) {
                (Some(p), ..) if p.deep => (5, "walked inside", p.at, format!("{} ticks touching; {from}", p.ticks), start[2]),
                (Some(p), ..) => (4, "grazed", p.at, format!("{} ticks touching; {from}", p.ticks), start[2]),
                (None, _, Some(fall)) => (3, "fell before reaching", fall.from, format!("fell; {from}"), start[2]),
                (None, Some(s), _) => {
                    let bw = s.blocker.and_then(|(br, _)| origin.get(br as usize).copied()).map(|o| who(scene, o));
                    let by = match bw {
                        Some(bw) => format!("by {} {} ({})", bw.origin.label(), if bw.path.is_empty() { "-" } else { &bw.path }, if bw.mesh.is_empty() { "-" } else { &bw.mesh }),
                        None => "stuck with nothing in the way".into(),
                    };
                    (1, "blocked before reaching", s.at, format!("{by}; {from}"), start[2])
                }
                (None, None, None) => (2, "not touched", *start, format!("walked through its plan bounds without touching it; {from}"), start[2]),
            };
            if r.0 > best.0 {
                best = r;
            }
            if best.0 >= 4 {
                break;
            }
        }
        let (_, status, at, detail, floor_z) = best;
        bump(format!("probe: {status}"));
        let _ = writeln!(probe_rows, "{placement}\t{status}\t{}\t{}\t{}\t{}\t{detail}", p3(at), who_tsv(&w), b6(&b), shape_of(&b, floor_z, pawn_height));
        if matches!(status, "walked inside" | "grazed") {
            let _ = writeln!(
                findings,
                "probe-pass\tpass-through: {status}\t{}\t{}\t{}\t{}\tline-only placement, BlockNonZeroExtent false\t1",
                p3(at),
                who_tsv(&w),
                b6(&b),
                shape_of(&b, floor_z, pawn_height)
            );
        }
    }

    for (k, n) in counts.iter() {
        let _ = writeln!(text, "audit count: {k}: {n}");
    }
    if let Some(dir) = &args.out {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        for (name, body) in [("findings.tsv", &findings), ("routes.tsv", &route_rows), ("probes.tsv", &probe_rows), ("summary.txt", &text)] {
            std::fs::write(dir.join(name), body).map_err(|e| format!("{name}: {e}"))?;
        }
        let _ = writeln!(text, "audit: tables written to {}", dir.display());
    }
    Ok(text)
}

/// The first clause of an error, for a count key.
fn short(e: &str) -> String {
    e.split([':', '(']).next().unwrap_or(e).trim().to_string()
}

#[cfg(test)]
#[path = "audit_tests.rs"]
mod tests;
