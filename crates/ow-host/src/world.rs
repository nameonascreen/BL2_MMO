//! Owner: lane H-WORLD. The loaded world behind the play mode: a map's placed actors in an `ow_world` [`World`]
//! (W5-MAPLOAD's `load_map`), ticked once per play step, with the placed pawns' transforms handed back for drawing.
//!
//! AI-assisted (Claude Code). Decision: `docs/decisions/2026-11/2026-11-19-01-*`.
//!
//! **Where the world runs.** `World` and its `Vm` are `!Send` (D18), and the VM wants a deep stack
//! (`ow_vm::interp::STACK_SIZE`, as `ow-cli` runs every VM command). So [`WorldLink::spawn`] starts one thread with
//! that stack, builds the world *on* it from `Send` inputs (a builder closure), and serves tick requests over two
//! channels. A tick is a request and a wait for its answer: the play loop stays a function of its inputs, and the
//! world sees exactly one tick per play step, of the play step's length, whatever the frame times. Nothing but
//! [`WorldFrame`] and [`LoadSummary`] (plain data) comes back across the channel.
//!
//! **What a tick does.** `World::tick(dt)`, which advances the world clock and writes `WorldInfo.TimeSeconds`,
//! `RealTimeSeconds` and `DeltaSeconds`, then ticks the actors (`ow_world::world`, module notes). Afterwards the link
//! reads back `TimeSeconds`, `DeltaSeconds` and each placed pawn's `Location` and `Rotation`.
//!
//! **When a tick fails** (an unread native's `NotYet`, a script error), the world is *halted*: the error is kept with
//! the tick it happened on, and no later tick runs, because a world stopped partway through its actor pass is not a
//! state the next tick should build on. Nothing is rolled back (the hub's ruling on the delta review of #436): by the
//! failure inside the actor pass the tick has advanced the clock, written the `WorldInfo` time fields and may have
//! run earlier actors' script, so the halt says it stopped after partial writes ([`Halt::partial_writes`]). A tick
//! refused before the clock advanced (a NaN delta) wrote nothing and says so (review r3 of #436). Either way the world
//! refuses every later tick itself ([`step`] on a halted frame does nothing), not only its link. The play mode goes on (the pawn's movement is the host's, not the world's);
//! [`WorldFrame::halted`] says why the world stopped, and the play report prints it. No `NotYet` is turned into a
//! value here (rule R3).
//!
//! **The physics step.** The world asks its host for the physics of every actor whose `Physics` is not `PHYS_None`.
//! [`install_physics`] answers with [`physics_rule`] per mode (lane H-PHYSICS-MODES, decision 2026-11-19-22): an
//! interpolating actor no loaded Matinee op names moves nothing; every other mode answers `NotYet` naming its
//! question. The Matinee scan ([`matinee_bound`]) runs once, after the map load.
//!
//! **What stays `NotYet`** before any tick: W5-MAPLOAD's three pending steps (the begin-play pass, the game info,
//! the local player), listed in [`LoadSummary::pending`]. In Off the fork's bring-up (`bringup`) runs them after the
//! load; each one it ran is taken off that list (BL2_MMO fork), so the list keeps only steps that did not run.
//!
//! **Pawns.** A placed actor whose class derives from `Engine.Pawn` is reported with its object path, class, archetype
//! path (from its export's archetype, when it has one) and its `Location` / `Rotation` after each tick. The drawer
//! reads each pawn's look from the archetype through its own store (`crate::anim::pawns`), so drawing never reads
//! from, or loads into, the world's object space.

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use ow_attr::AttributeSystem;
use ow_balance::types::{
    AwesomeLevel, BalanceSnapshot, ExpLevel, GameStage, LevelCapUpgrades, OpLevel, PlayerCount, Playthrough,
};
use ow_core::units::Rotator;
use ow_core::{PackageName, ParityMode};
use ow_defs::DefStore;
use ow_defs::identity::IdentityPolicy;
use ow_object::heap::{ObjectSpace, Origin};
use ow_object::ids::{ObjRef, PropAddr};
use ow_object::value::Value;
use ow_vm::api::{NativePack, Vm};
use ow_vm::error::VmError;
use ow_world::world::mapload::{MapReport, load_map};
use ow_world::world::{BalanceState, World, WorldError};

/// The class whose placed subclasses are reported as pawns.
pub const PAWN_CLASS: &str = "Engine.Pawn";

/// One placed pawn as the world last left it.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq)]
pub struct PawnActor {
    /// The actor's full object path: its map file's package name, then its path in that file
    /// (`Sanctuary_P.TheWorld.PersistentLevel.WillowAIPawn_3`), so two levels' actors of the same name stay apart.
    pub path: String,
    /// Its class path.
    pub class: String,
    /// The object path of its export's archetype, when the export names one.
    pub archetype: Option<String>,
    /// `Location`, uu.
    pub location: [f32; 3],
    /// `Rotation`.
    pub rotation: Rotator,
    /// Lane R6-DAMAGE hook: its collision cylinder, hit shape, health, shield and state (`world::damage`).
    pub vitals: damage::PawnVitals,
    /// BL2_MMO fork (decision 2026-12-13-01): the clip a Matinee anim-control track poses it with now, if any.
    pub matinee_anim: Option<kismet::MatineeAnim>,
    /// BL2_MMO fork (decision 2026-12-13-02): `bHidden` (a Matinee visibility track writes it).
    pub hidden: bool,
}

/// What a tick left: the world clock as the `WorldInfo` holds it, the pawns, and why the world stopped if it did.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Default)]
pub struct WorldFrame {
    /// World ticks that ran to their end.
    pub ticks: u64,
    /// `WorldInfo.TimeSeconds` and `DeltaSeconds` after the last tick (`None` where the class declares none).
    pub time_seconds: Option<f32>,
    pub delta_seconds: Option<f32>,
    pub pawns: Vec<PawnActor>,
    /// Placed pawns left out because their transform cannot be read: path and reason.
    pub unplaced: Vec<String>,
    pub halted: Option<Halt>,
    /// The fork's Kismet report after the tick (`kismet::KismetReport::lines`); empty without the runtime.
    pub kismet: Vec<String>,
    /// BL2_MMO fork: the world thread's time per stage this tick, for the frame profiler (`crate::profile`).
    pub timings: Vec<(&'static str, Duration)>,
    /// BL2_MMO fork: profile lines this tick produced (Kismet op classes and actor classes by time, every
    /// [`PROFILE_EVERY`] ticks while profiling is on); empty on other ticks.
    pub profile_lines: Vec<String>,
    /// The fork: the local player's pawn after the tick (the game's own, spawned by `RestartPlayer`), when there is one.
    pub player: Option<PlayerPose>,
    /// The fork: the player controller's `PlayerClass` definition (which Vault Hunter the pawn is).
    pub player_archetype: Option<String>,
    /// The fork: a map travel the script asked for (`travel`), kept once asked.
    pub travel: Option<travel::TravelTo>,
    /// Lane V2-MOVERS hook: the mover actors' poses and hidden flags after the tick (`crate::draw::movers`).
    pub movers: Vec<crate::draw::movers::MoverActor>,
    /// Lane V2-MOVERS hook: mover actors whose pose or hidden flag differs from their first read-back.
    pub movers_changed: usize,
    /// Lane V2-STREAMING hook: every level request the world's Kismet made so far, in order (`crate::streaming`).
    pub level_requests: Vec<crate::streaming::KismetAction>,
    /// Lane V4-MAPFX hook: each `Engine.Emitter` actor's path and `bCurrentlyActive` after the tick
    /// (`crate::particles::placed`).
    pub emitters: Vec<(String, bool)>,
    /// Lane V5-SCREENFX hook: the local player's health, shield, down state and status effects after the tick
    /// (`crate::post::screen::read_vitals`).
    pub vitals: Option<crate::post::screen::Vitals>,
    /// Lane R6-DAMAGE hook: what play's hits did on the world this tick (`world::damage`), in the order sent.
    pub hit_outcomes: Vec<damage::HitOutcome>,
    /// Lane R6-DAMAGE hook: the damage side's report lines this tick (the test enemy's spawn).
    pub damage_notes: Vec<String>,
    /// BL2_MMO fork (decision 2026-12-12-14): the local player's cinematic mode and screen fade after the tick.
    pub cinematic: Option<cinematic::Cinematic>,
}

/// BL2_MMO fork: a player pawn's pose in the game's units (uu, Z-up; rotator units).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayerPose {
    /// The collision cylinder's centre (the pawn's `Location`).
    pub location: [f64; 3],
    pub yaw: i32,
    pub pitch: i32,
}

/// Why the world stopped ticking (module notes).
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq)]
pub struct Halt {
    /// The tick that failed, counting from 1.
    pub tick: u64,
    pub message: String,
    /// The failure is a `NotYet` (an unread rule or an absent layer), not a script or data error.
    pub not_yet: bool,
    /// The failed tick may have written part of its step before it stopped: the clock, the `WorldInfo` time fields
    /// and earlier actors' state. Set from the phase the tick reached (review r3 of #436): true once the world clock
    /// advanced, the tick's first write, and for a panic (its phase is not known); false for a tick refused before it
    /// (a bad delta, a refused time dilation, a bad tick group) and when the tick finished and reading the world back
    /// failed. Either way the halt is terminal (module notes).
    pub partial_writes: bool,
}

/// What loading the map did, as plain data.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LoadSummary {
    pub map: String,
    pub mode: Option<ParityMode>,
    /// The world's actor list after the load (the persistent `WorldInfo` first).
    pub actors: usize,
    /// Per level: name, listed entries, placed, refused.
    pub levels: Vec<(String, usize, usize, usize)>,
    /// Refused actors by class with the first reason, over all levels.
    pub refused: Vec<(String, usize, String)>,
    pub missing_levels: Vec<String>,
    /// The `NotYet`s the map load leaves (W5-MAPLOAD's three).
    pub pending: Vec<String>,
    /// The fork's bring-up report (`bringup`), one line each; empty when it did not run.
    pub bringup: Vec<String>,
    /// The pawns as placed, before any tick.
    pub pawns: Vec<PawnActor>,
    /// Placed pawns left out because their transform cannot be read: path and reason.
    pub unplaced: Vec<String>,
    /// How long opening the store and loading the map took.
    pub load_time: Duration,
    /// Lane R12-POPULATION hook: the interactive objects the population spawned at the start (`crate::population`).
    pub populated: Vec<crate::population::PopulatedObject>,
    /// Lane R12-POPULATION hook: the population's start report.
    pub population: Vec<String>,
}

impl LoadSummary {
    /// The summary of `report` for a world whose actor list is `actors` long.
    pub fn from_report(map: &str, mode: ParityMode, report: &MapReport, actors: usize) -> LoadSummary {
        let mut refused = Vec::new();
        let mut levels = Vec::new();
        for level in &report.levels {
            let mut n = 0;
            for (class, r) in &level.refused {
                n += r.count;
                refused.push((class.clone(), r.count, r.first.clone()));
            }
            levels.push((level.name.clone(), level.listed, level.placed_total, n));
        }
        LoadSummary {
            map: map.to_string(),
            mode: Some(mode),
            actors,
            levels,
            refused,
            missing_levels: report.missing_levels.clone(),
            pending: report.pending.iter().map(ToString::to_string).collect(),
            ..LoadSummary::default()
        }
    }

    /// The report's lines: one for the load, one per level, one per refused class and pending step.
    pub fn text(&self) -> String {
        use std::fmt::Write as _;
        let mut out = String::new();
        let placed: usize = self.levels.iter().map(|l| l.2).sum();
        let refused: usize = self.levels.iter().map(|l| l.3).sum();
        let _ = writeln!(
            out,
            "world {} ({:?}): {} actors in the world, {placed} placed and {refused} refused over {} levels, {} pawns, \
             loaded in {} ms",
            self.map,
            self.mode.unwrap_or(ParityMode::Off),
            self.actors,
            self.levels.len(),
            self.pawns.len(),
            self.load_time.as_millis()
        );
        for (name, listed, placed, refused) in &self.levels {
            let _ = writeln!(out, "world level {name}: listed {listed}, placed {placed}, refused {refused}");
        }
        for (class, n, first) in &self.refused {
            let _ = writeln!(out, "world refused {class} x{n}: {first}");
        }
        for name in &self.missing_levels {
            let _ = writeln!(out, "world missing level {name}");
        }
        for p in &self.pending {
            let _ = writeln!(out, "world pending: {p}");
        }
        for b in &self.bringup {
            let _ = writeln!(out, "world {b}");
        }
        for p in &self.pawns {
            let _ = writeln!(out, "world pawn {}", pawn_text(p));
        }
        for p in &self.unplaced {
            let _ = writeln!(out, "world pawn left out: {p}");
        }
        for l in &self.population {
            let _ = writeln!(out, "world {l}"); // Lane R12-POPULATION hook
        }
        out
    }
}

/// One pawn's line: path, class, archetype, location and yaw.
pub fn pawn_text(p: &PawnActor) -> String {
    let f = |x: f32| ow_core::fmt::fmt_f(f64::from(x), 2);
    format!(
        "{} ({}, archetype {}) at {} {} {} yaw {}",
        p.path,
        p.class,
        p.archetype.as_deref().unwrap_or("none"),
        f(p.location[0]),
        f(p.location[1]),
        f(p.location[2]),
        p.rotation.yaw
    )
}

/// The world as the play loop sees it: one tick per play step. [`WorldLink`] is the real one; tests give their own.
pub trait WorldTick {
    /// Ticks the world by `dt` seconds (once halted: does nothing) and returns what it left.
    fn tick(&mut self, dt: f32) -> WorldFrame;
    /// BL2_MMO fork: the host player's pose, written into the game's player pawn before the next tick (module notes of
    /// [`apply_player_pose`]). The default ignores it.
    fn set_player(&mut self, _pose: PlayerPose) {}
    /// BL2_MMO fork: pipelined ticks ([`WorldLink::tick`]): each tick is sent and the previous one's frame returned,
    /// so the world's tick runs while the host draws. The default ignores it (a test world ticks in place).
    fn set_pipelined(&mut self, _on: bool) {}
    /// Lane R6-DAMAGE hook: play's hits on world pawns, applied on the world VM before the next tick
    /// (`world::damage`). The default drops them (a test world has no VM).
    fn queue_hits(&mut self, _hits: Vec<damage::PawnHit>) {}
    /// BL2_MMO fork: the play side's ammo pools (resource path, `GetAmmoCount`), mirrored into the game's pools before
    /// the next tick ([`ammo_mirror::apply`]). The default ignores them.
    fn set_ammo(&mut self, _ammo: Vec<(String, i32)>) {}
}

/// What builds the world on its thread: the world with its map loaded, and the load's summary.
pub type Builder = Box<dyn FnOnce() -> Result<(World, LoadSummary), String> + Send>;

enum Request {
    Tick(f32, Option<PlayerPose>, Vec<damage::PawnHit>, Vec<(String, i32)>), // Lane R6-DAMAGE: the hits; the fork: ammo
}

/// The world on its own thread (module notes).
pub struct WorldLink {
    /// The host player's pose for the next tick (the fork's bridge).
    pose: Option<PlayerPose>,
    /// BL2_MMO fork: the play side's ammo counts for the next tick (latest wins).
    ammo: Vec<(String, i32)>,
    /// Lane R6-DAMAGE hook: hits queued for the next tick.
    hits: Vec<damage::PawnHit>,
    requests: Option<Sender<Request>>,
    replies: Receiver<WorldFrame>,
    thread: Option<JoinHandle<()>>,
    last: WorldFrame,
    /// BL2_MMO fork: whether ticks are pipelined ([`WorldTick::set_pipelined`]), and whether a sent tick's frame has
    /// not been received yet.
    pipelined: bool,
    in_flight: bool,
}

impl std::fmt::Debug for WorldLink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WorldLink").field("last", &self.last).finish_non_exhaustive()
    }
}

impl WorldLink {
    /// Starts the world thread, builds the world on it with `build` and waits for the load. `Err` with the builder's
    /// error, or when the thread could not start or died.
    pub fn spawn(build: Builder) -> Result<(WorldLink, LoadSummary), String> {
        WorldLink::start(build)?.wait()
    }

    /// BL2_MMO fork (AI-assisted, Claude Code): [`WorldLink::spawn`]'s first half: starts the world thread building
    /// the world, and returns at once; [`PendingWorld::wait`] waits for the load. The caller reads its own level data
    /// meanwhile (the two builds share nothing but the files they read).
    pub fn start(build: Builder) -> Result<PendingWorld, String> {
        let (request_tx, request_rx) = mpsc::channel::<Request>();
        let (reply_tx, reply_rx) = mpsc::channel::<WorldFrame>();
        let (load_tx, load_rx) = mpsc::channel::<Result<LoadSummary, String>>();
        let thread = std::thread::Builder::new()
            .name("ow-world".into())
            .stack_size(ow_vm::interp::STACK_SIZE)
            .spawn(move || serve(build, &load_tx, &request_rx, &reply_tx))
            .map_err(|e| format!("cannot start the world thread: {e}"))?;
        Ok(PendingWorld { request_tx, reply_rx, load_rx, thread })
    }
}

/// BL2_MMO fork: a world thread started by [`WorldLink::start`], its map still loading.
pub struct PendingWorld {
    request_tx: mpsc::Sender<Request>,
    reply_rx: mpsc::Receiver<WorldFrame>,
    load_rx: mpsc::Receiver<Result<LoadSummary, String>>,
    thread: std::thread::JoinHandle<()>,
}

impl PendingWorld {
    /// Waits for the world's load: the link and its summary, or the builder's error, or why the thread stopped.
    pub fn wait(self) -> Result<(WorldLink, LoadSummary), String> {
        let PendingWorld { request_tx, reply_rx, load_rx, thread } = self;
        let summary = match load_rx.recv() {
            Ok(Ok(summary)) => summary,
            Ok(Err(e)) => {
                let _ = thread.join();
                return Err(e);
            }
            Err(_) => {
                return Err(match thread.join() {
                    Err(payload) => format!("the world thread panicked before loading the map: {}", panic_text(payload.as_ref())),
                    Ok(()) => "the world thread stopped before loading the map".into(),
                });
            }
        };
        let last = WorldFrame {
            pawns: summary.pawns.clone(),
            unplaced: summary.unplaced.clone(),
            ..WorldFrame::default()
        };
        Ok((
            WorldLink {
                pose: None,
                ammo: Vec::new(),
                hits: Vec::new(), // Lane R6-DAMAGE
                requests: Some(request_tx),
                replies: reply_rx,
                thread: Some(thread),
                last,
                pipelined: false,
                in_flight: false,
            },
            summary,
        ))
    }
}

impl WorldTick for WorldLink {
    fn set_player(&mut self, pose: PlayerPose) {
        self.pose = Some(pose);
    }

    fn set_pipelined(&mut self, on: bool) {
        self.pipelined = on;
    }

    fn queue_hits(&mut self, hits: Vec<damage::PawnHit>) {
        self.hits.extend(hits); // Lane R6-DAMAGE
    }

    fn set_ammo(&mut self, ammo: Vec<(String, i32)>) {
        self.ammo = ammo;
    }

    fn tick(&mut self, dt: f32) -> WorldFrame {
        if self.last.halted.is_some() {
            return self.last.clone();
        }
        // BL2_MMO fork: pipelined, the tick sent last time is received first (it has usually finished while the host
        // drew), then this one is sent and not waited for: the frame returned is one tick behind.
        if self.pipelined && self.in_flight {
            self.in_flight = false;
            match self.replies.recv() {
                Ok(frame) => self.last = frame,
                Err(_) => return self.stopped(),
            }
            if self.last.halted.is_some() {
                return self.last.clone();
            }
        }
        let pose = self.pose.take();
        let hits = std::mem::take(&mut self.hits); // Lane R6-DAMAGE
        let ammo = std::mem::take(&mut self.ammo);
        let sent = self.requests.as_ref().is_some_and(|tx| tx.send(Request::Tick(dt, pose, hits, ammo)).is_ok());
        if self.pipelined && sent {
            self.in_flight = true;
            return self.last.clone();
        }
        match sent.then(|| self.replies.recv().ok()).flatten() {
            Some(frame) => self.last = frame,
            None => return self.stopped(),
        }
        self.last.clone()
    }
}

impl WorldLink {
    /// The thread is gone: join it for its panic message, if it panicked, and halt.
    fn stopped(&mut self) -> WorldFrame {
        let why = match self.thread.take().map(JoinHandle::join) {
            Some(Err(payload)) => format!("the world thread panicked: {}", panic_text(payload.as_ref())),
            _ => "the world thread stopped".to_string(),
        };
        self.last.halted = Some(Halt { tick: self.last.ticks + 1, message: why, not_yet: false, partial_writes: true });
        self.last.clone()
    }
}

/// The text of a panic payload (`&str` or `String`), else a placeholder.
fn panic_text(payload: &(dyn std::any::Any + Send)) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|s| (*s).to_string())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "a payload that is not text".to_string())
}

impl Drop for WorldLink {
    fn drop(&mut self) {
        // Closing the request channel ends the thread's loop; it drops the world on its own thread.
        self.requests = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// BL2_MMO fork: how often (in ticks) the world thread rebuilds its report text (`WorldFrame::kismet`). 1 (every
/// tick) unless the interactive play window sets it higher ([`set_report_every`]): the text is only read for the run's
/// summary, and rebuilding it every tick cost the window frames. Headless runs keep 1 and stay byte-identical.
static REPORT_EVERY: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// BL2_MMO fork: whether tick `tick` rebuilds the report text (the first tick and every [`REPORT_EVERY`]th).
fn report_tick(tick: u64) -> bool {
    tick == 1 || tick % REPORT_EVERY.load(std::sync::atomic::Ordering::Relaxed) == 0
}

/// BL2_MMO fork: whether the world times Kismet op classes and actor classes ([`set_profile`]).
static PROFILE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// BL2_MMO fork: how often (in ticks) the class profile lines are made: 5 s at 60 ticks a second.
pub const PROFILE_EVERY: u64 = 300;

/// BL2_MMO fork: turns the class profile on (the play mode's profiler does).
pub fn set_profile(on: bool) {
    PROFILE.store(on, std::sync::atomic::Ordering::Relaxed);
}

fn profiling() -> bool {
    PROFILE.load(std::sync::atomic::Ordering::Relaxed)
}

/// BL2_MMO fork: the `n` largest entries of `times` as "name avg/tick ms (count)" over `ticks` ticks.
fn top_times(times: Vec<(String, Duration, u64)>, ticks: u64, n: usize) -> String {
    let mut times = times;
    times.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let ticks = ticks.max(1) as f64;
    times
        .iter()
        .take(n)
        .map(|(name, took, count)| {
            format!("{name} {:.2} ms/tick ({count})", took.as_secs_f64() * 1000.0 / ticks)
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// BL2_MMO fork: sets [`REPORT_EVERY`] (0 is taken as 1).
pub fn set_report_every(ticks: u64) {
    REPORT_EVERY.store(ticks.max(1), std::sync::atomic::Ordering::Relaxed);
}

/// The world thread: build, report the load, then one tick per request until the channel closes.
fn serve(
    build: Builder,
    load: &Sender<Result<LoadSummary, String>>,
    requests: &Receiver<Request>,
    replies: &Sender<WorldFrame>,
) {
    let (mut world, mut summary) = match build() {
        Ok(built) => built,
        Err(e) => {
            let _ = load.send(Err(e));
            return;
        }
    };
    let mut frame = WorldFrame::default();
    // Lane R7-ENEMY hook: the test enemy is spawned before the load summary when the player's pawn already exists, so
    // the summary's pawns hold it with its archetype and the play drawer loads its look with the placed pawns'.
    // Lane R12-POPULATION hook: the population's points spawn and its dens are planned before the summary.
    crate::population::world::start(&mut world.vm);
    summary.populated = crate::population::world::populated(&mut world.vm);
    summary.population = crate::population::world::report(&world.vm);
    crate::population::world::take_lines(&world.vm);
    let mut test_enemy = damage::TestEnemy::from_env(); // Lane R6-DAMAGE hook: `OW_SPAWN_ENEMY`
    let mut early_notes = test_enemy.step(&mut world.vm);
    match pawns(&mut world.vm) {
        Ok((p, unplaced)) => {
            summary.pawns = p.clone();
            // Lane R7-ENEMY hook: a test enemy not spawned yet (the player's pawn comes on the first tick) is listed
            // under its fixed path with its archetype, so the drawer loads its look; the world places it once it spawns.
            summary.pawns.extend(test_enemy.placeholder());
            summary.pawns.extend(crate::population::world::placeholders(&world.vm)); // Lane R12-POPULATION hook
            summary.unplaced = unplaced.clone();
            frame.pawns = p;
            frame.unplaced = unplaced;
        }
        Err(e) => {
            let _ = load.send(Err(format!("reading the placed pawns: {e}")));
            return;
        }
    }
    if load.send(Ok(summary)).is_err() {
        return;
    }
    let mut mover_reader = crate::draw::movers::MoverReader::default(); // Lane V2-MOVERS hook
    let mut emitter_reader = crate::particles::placed::EmitterReader::default(); // Lane V4-MAPFX hook
    let mut damage_world = damage::DamageWorld::default(); // Lane R6-DAMAGE hook
    while let Ok(Request::Tick(dt, pose, hits, ammo)) = requests.recv() {
        frame.timings.clear();
        frame.profile_lines.clear();
        if let Some(pose) = pose {
            apply_player_pose(&mut world.vm, pose);
        }
        if !ammo.is_empty() {
            ammo_mirror::apply(&mut world.vm, &ammo);
        }
        // Lane R6-DAMAGE hook: the test enemy, once the player's pawn exists (a halted world spawns none).
        frame.damage_notes = if frame.halted.is_none() { test_enemy.step(&mut world.vm) } else { Vec::new() };
        if !early_notes.is_empty() {
            early_notes.append(&mut frame.damage_notes); // Lane R7-ENEMY hook: the spawn before the summary
            frame.damage_notes = std::mem::take(&mut early_notes);
        }
        // Lane R7-ENEMY: only R6's copy outside the actor list needs the damage side's own list.
        if let Some(p) = test_enemy.pawn.filter(|p| !damage_world.extra.contains(p) && test_enemy.route == Some(damage::EnemyRoute::CombatCopy)) {
            damage_world.extra.push(p);
        }
        // Lane R6-DAMAGE hook: play's hits run the pawns' own TakeDamage before the tick (a halted world takes none).
        frame.hit_outcomes = if frame.halted.is_none() && !hits.is_empty() {
            let t = Instant::now();
            let out = damage_world.apply(&mut world.vm, hits);
            frame.timings.push(("world: play's hits (TakeDamage)", t.elapsed()));
            out
        } else {
            Vec::new()
        };
        step(&mut world, &mut frame, dt);
        // Lane R12-POPULATION hook: the dens' spawns (a halted world spawns none), their lines and the report.
        if frame.halted.is_none() {
            crate::population::world::tick(&mut world.vm);
            frame.damage_notes.extend(crate::population::world::take_lines(&world.vm));
            if report_tick(frame.ticks) {
                frame.kismet.extend(crate::population::world::report(&world.vm));
            }
        }
        damage_world.append_extra_pawns(&world.vm, &mut frame.pawns); // Lane R6-DAMAGE hook: the test enemy
        let t = Instant::now();
        frame.movers = mover_reader.read(&world.vm); // Lane V2-MOVERS hook
        frame.movers_changed = mover_reader.changed(&frame.movers);
        frame.timings.push(("world: movers read back", t.elapsed()));
        let t = Instant::now();
        frame.emitters = emitter_reader.read(&world.vm); // Lane V4-MAPFX hook
        frame.timings.push(("world: emitters read back", t.elapsed()));
        // BL2_MMO fork: the player's pawn's touches (world/touch.rs, a host stand-in).
        let t = Instant::now();
        let touch_pawn = player_pawn(&world.vm).map(|(_, p)| p);
        if let Err(e) = touch::step(&mut world.vm, touch_pawn)
            && report_tick(frame.ticks)
        {
            frame.kismet.push(format!("touch (host stand-in) step stopped: {e}"));
        }
        frame.timings.push(("world: touch step (host)", t.elapsed()));
        if frame.travel.is_none() {
            frame.travel = travel::pending(&world.vm);
        }
        frame.player = read_player_pose(&world.vm);
        frame.player_archetype = player_pawn(&world.vm).and_then(|(pc, _)| {
            let vm = &world.vm;
            let class = vm.space.heap.get(pc).ok()?.class;
            let p = vm.space.prop(class, "PlayerClass")?;
            match vm.space.read(pc, ow_object::ids::PropAddr::scalar(p)).ok()? {
                Value::Object(Some(o)) => ow_vm::path_name::path_name(vm, *o).ok(),
                _ => None,
            }
        });
        // Lane V5-SCREENFX hook: what the screen overlays read.
        frame.vitals = player_pawn(&world.vm)
            .map(|(_, pawn)| crate::post::screen::read_vitals(&world.vm, pawn, frame.player_archetype.clone()));
        frame.cinematic = cinematic::read(&world.vm); // BL2_MMO fork (decision 2026-12-12-14)
        if std::env::var_os("OW_CINEMATIC_TRACE").is_some() {
            static LAST: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
            let now = format!("{:?}", frame.cinematic.map(|c| (c.on, c.no_move, c.no_look, c.no_buttons, c.hide_player, c.hide_hud, c.fade.map(|(a, rgb)| ((a * 100.0) as i32, rgb)))));
            if let Ok(mut last) = LAST.lock()
                && last.as_deref() != Some(now.as_str())
            {
                let hud = player_pawn(&world.vm).and_then(|(pc, _)| {
                    let vm = &world.vm;
                    let p = vm.space.prop(vm.space.heap.get(pc).ok()?.class, "myHUD")?;
                    match vm.space.read(pc, ow_object::ids::PropAddr::scalar(p)).ok()? {
                        Value::Object(Some(h)) => Some(*h),
                        _ => None,
                    }
                });
                let fields: Vec<String> = hud
                    .map(|h| {
                        ["ScreenFadeStartOpacity", "ScreenFadeOpacity", "ScreenFadeDuration", "ScreenFadeStartTime"]
                            .iter()
                            .map(|n| {
                                let vm = &world.vm;
                                let v = vm.space.heap.get(h).ok().and_then(|x| vm.space.prop(x.class, n)).and_then(|p| vm.space.read(h, ow_object::ids::PropAddr::scalar(p)).ok().cloned());
                                format!("{n}={v:?}")
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                eprintln!("cinematic: tick {} {now} hud {fields:?}", frame.ticks);
                *last = Some(now);
            }
        }
        let t = Instant::now();
        let reply = frame.clone();
        let clone_time = t.elapsed();
        let mut reply = reply;
        reply.timings.push(("world: frame copy", clone_time));
        if replies.send(reply).is_err() {
            return;
        }
    }
}

/// BL2_MMO fork: the local player's pawn (the first local controller's `Pawn`), if any.
pub(crate) fn player_pawn(vm: &ow_vm::api::Vm) -> Option<(ObjRef, ObjRef)> {
    let pc = vm.service::<ow_world::actors::Actors>()?.try_borrow().ok()?.local_players().first().copied()?;
    let class = vm.space.heap.get(pc).ok()?.class;
    let p = vm.space.prop(class, "Pawn")?;
    match vm.space.read(pc, ow_object::ids::PropAddr::scalar(p)).ok()? {
        Value::Object(Some(pawn)) if !ow_world::actors::is_destroyed(&vm.space, *pawn).unwrap_or(true) => Some((pc, *pawn)),
        _ => None,
    }
}

/// BL2_MMO fork: the host drives the game's player pawn. The host's mover (`ow_assets::movement`, the recorded
/// movement rules over the host's collision) moves the player; before each world tick its result is written into the
/// game's pawn: `Location` (the cylinder's centre), `Rotation` (the view's yaw, pitch 0, as a walking pawn turns) and
/// the controller's `Rotation` (the view's pitch and yaw). So the game's scripts see the player where the host has
/// them (the use key's search, triggers by distance, AI awareness). The game's own walking step is not run for this
/// pawn. A stand-in for the engine's player movement, UNVERIFIED.
pub fn apply_player_pose(vm: &mut ow_vm::api::Vm, pose: PlayerPose) {
    let Some((pc, pawn)) = player_pawn(vm) else { return };
    let field = |vm: &ow_vm::api::Vm, o: ObjRef, n: &str| -> Option<(ow_object::ids::PropId, Value)> {
        let class = vm.space.heap.get(o).ok()?.class;
        let p = vm.space.prop(class, n)?;
        Some((p, vm.space.read(o, ow_object::ids::PropAddr::scalar(p)).ok()?.clone()))
    };
    use ow_world::fork_pose::{with_rotation, with_vector};
    if let Some((p, old)) = field(vm, pawn, "Location") {
        let _ = vm.space.write(pawn, ow_object::ids::PropAddr::scalar(p), with_vector(&old, pose.location));
    }
    if let Some((p, old)) = field(vm, pawn, "Rotation") {
        let _ = vm.space.write(pawn, ow_object::ids::PropAddr::scalar(p), with_rotation(&old, (0, pose.yaw, 0)));
    }
    if let Some((p, old)) = field(vm, pc, "Rotation") {
        let _ = vm.space.write(pc, ow_object::ids::PropAddr::scalar(p), with_rotation(&old, (pose.pitch, pose.yaw, 0)));
    }
}

/// BL2_MMO fork: the local player's pawn's pose, read after a tick.
fn read_player_pose(vm: &ow_vm::api::Vm) -> Option<PlayerPose> {
    let (_, pawn) = player_pawn(vm)?;
    let class = vm.space.heap.get(pawn).ok()?.class;
    let read = |n: &str| -> Option<Value> {
        let p = vm.space.prop(class, n)?;
        vm.space.read(pawn, ow_object::ids::PropAddr::scalar(p)).ok().cloned()
    };
    let location = ow_world::fork_pose::vector(&read("Location")?)?;
    let (pitch, yaw, _) = ow_world::fork_pose::rotation(&read("Rotation")?)?;
    Some(PlayerPose { location, yaw, pitch })
}

/// How many distinct VM log texts the per-frame tally keeps apart (`step`).
const LOG_KINDS: usize = 200;

/// One tick and the read-back (module notes); on a halted frame, nothing: a halt is terminal. The read-back runs after
/// a failed tick too: the world advances its clock and writes the `WorldInfo` time fields before its actor pass, so
/// they show how far the failed tick got (its partial writes, kept as they are).
fn step(world: &mut World, frame: &mut WorldFrame, dt: f32) {
    if frame.halted.is_some() {
        return;
    }
    let tick = frame.ticks + 1;
    // The clock's advance is the tick's first write (`ow_world::World::tick`): what fails before it wrote nothing. The
    // time dilation it sets first is the WorldInfo's own value, not a world write.
    if let Some(slot) = world.vm.service::<kismet::KismetSlot>() {
        // The tick's dilated delta, as the world clock will compute it (UNVERIFIED: where the game runs its
        // sequences relative to the actor pass; module notes of `kismet`).
        let dilation = world
            .actors()
            .try_borrow()
            .ok()
            .and_then(|a| a.world_info())
            .and_then(|wi| float(&world.vm.space, wi, "TimeDilation"))
            .unwrap_or(1.0);
        let dt_dilated = if dt.is_finite() && dilation.is_finite() { dt * dilation } else { 0.0 };
        let taken = slot.try_borrow_mut().ok().and_then(|mut s| s.0.take());
        if let Some(mut k) = taken {
            let t = Instant::now();
            k.time_ops = profiling();
            k.run(&mut world.vm, dt_dilated);
            frame.timings.push(("world: kismet", t.elapsed()));
            // BL2_MMO fork: each slow activation as it happens.
            for line in std::mem::take(&mut k.report.slow_ops) {
                frame.profile_lines.push(format!("world profile, slow kismet op (tick {tick}): {line}"));
            }
            // BL2_MMO fork: the Kismet op classes by time, on the first tick and every PROFILE_EVERY ticks.
            if k.time_ops && (tick == 1 || tick % PROFILE_EVERY == 0) {
                let ticks = if tick == 1 { 1 } else { PROFILE_EVERY };
                let times = std::mem::take(&mut k.report.op_times)
                    .into_iter()
                    .map(|(name, (took, n))| (name, took, n))
                    .collect();
                frame.profile_lines.push(format!(
                    "world profile, kismet op classes (tick {tick}, avg over {ticks}): {}",
                    top_times(times, ticks, 12)
                ));
            }
            let t = Instant::now();
            // BL2_MMO fork: the report text only every REPORT_EVERY ticks (the counts behind it keep accumulating).
            let report_now = report_tick(tick);
            if report_now {
                frame.kismet = k.report.lines();
            }
            frame.level_requests.clone_from(&k.level_requests); // Lane V2-STREAMING hook
            // The fork's pending class switch (`controller::apply_pending_class_switch`).
            let switched = controller::apply_pending_class_switch(&mut world.vm);
            if !matches!(switched, Ok(0)) {
                let key = match switched {
                    Ok(_) => "class switch applied".to_string(),
                    Err(e) => format!("class switch stopped: {}", e.to_string().lines().next().unwrap_or_default()),
                };
                if let Some(n) = world.vm.service::<host_noops::HostNoops>() {
                    if let Ok(mut n) = n.try_borrow_mut() {
                        *n.calls.entry(key).or_default() += 1;
                    }
                }
            }
            // The fork's WillowPauseTicker timers, on the real (undilated) delta (`pause_ticker`).
            if let Err(e) = pause_ticker::tick(&mut world.vm, if dt.is_finite() { dt } else { 0.0 }) {
                if let Some(n) = world.vm.service::<host_noops::HostNoops>() {
                    if let Ok(mut n) = n.try_borrow_mut() {
                        *n.calls.entry(format!("pause ticker stopped: {}", e.to_string().lines().next().unwrap_or_default())).or_default() += 1;
                    }
                }
            }
            // BL2_MMO fork (decision 2026-12-12-04): the pawns' shield pools refill (`shield_regen`, a host stand-in).
            if dt.is_finite() && dt > 0.0 {
                let wi = world.actors().try_borrow().ok().and_then(|a| a.world_info());
                let now = wi.and_then(|wi| float(&world.vm.space, wi, "TimeSeconds")).unwrap_or(0.0);
                let pawn_class = world.vm.find_class(PAWN_CLASS).ok();
                let list: Vec<ObjRef> = match (ow_world::actors::actors_of(&mut world.vm), pawn_class) {
                    (Ok(actors), Some(pc)) => actors.try_borrow().map(|a| a.list().to_vec()).unwrap_or_default().into_iter().filter(|&o| {
                        world.vm.space.heap.get(o).is_ok_and(|x| !x.destroyed && world.vm.space.classes.is_child_of(x.class, pc))
                    }).collect(),
                    _ => Vec::new(),
                };
                shield_regen::tick(&mut world.vm, &list, dt, now);
                cinematic::tick_fade(&mut world.vm, dt); // BL2_MMO fork: the camera fade (decision 2026-12-12-14)
                dialog::tick(&world.vm, dt); // BL2_MMO fork: the dialog clock and line ends (decision 2026-12-12-15)
            }
            // The VM's log (harness lines, script `log` statements) tallied by text and cleared, so a long session does
            // not grow it; past `LOG_KINDS` distinct texts the rest are counted together.
            let drained = std::mem::take(&mut world.vm.log);
            if let Some(n) = world.vm.service::<host_noops::HostNoops>() {
                if let Ok(mut n) = n.try_borrow_mut() {
                    for line in drained {
                        let text: String = line.lines().next().unwrap_or_default().chars().take(160).collect();
                        let key = format!("log: {text}");
                        let key = if n.calls.contains_key(&key) || n.log_kinds < LOG_KINDS {
                            if !n.calls.contains_key(&key) {
                                n.log_kinds += 1;
                            }
                            key
                        } else {
                            "log: other lines".to_string()
                        };
                        *n.calls.entry(key).or_default() += 1;
                    }
                }
            }
            if let Some(n) = world.vm.service::<host_noops::HostNoops>() {
                if let Ok(n) = n.try_borrow() {
                    if report_now {
                        frame.kismet.extend(n.lines());
                    }
                }
            }
            if report_now {
                frame.kismet.extend(world.isolation_lines());
            }
            // Lane R3-MENUBG hook: the menu camera's view while the front end's Matinee plays (crate::menu::scene).
            crate::menu::scene::world_tick(&mut world.vm, if dt_dilated.is_finite() { dt_dilated } else { 0.0 }); // R4-MENUFIX: dt
            if report_now && let Some(m) = world.vm.service::<crate::menu::scene::MenuScene>() && let Ok(m) = m.try_borrow() {
                frame.kismet.extend(m.lines());
            }
            // Lane V7-HUD hook: play's values to the game's HUD movie (crate::hud), before the movies advance.
            let t_hud = Instant::now();
            let pc = world.vm.service::<ow_world::actors::Actors>().and_then(|a| a.try_borrow().ok()?.local_players().first().copied());
            let pawn = player_pawn(&world.vm).map(|(_, p)| p);
            let vitals = pawn.map(|p| crate::post::screen::read_vitals(&world.vm, p, None));
            crate::hud::tick(&mut world.vm, pc, pawn, vitals.as_ref());
            if report_now && let Some(h) = world.vm.service::<crate::hud::HudDriver>() && let Ok(h) = h.try_borrow() {
                frame.kismet.extend(h.lines());
            }
            frame.timings.push(("world: hud (V7-HUD)", t_hud.elapsed()));
            // Lane R8-UPINV hook: the inventory's open requests run the game's script; the open StatusMenu is fed.
            crate::inventory::status_menu::tick(&mut world.vm, pc);
            if report_now && let Some(s) = world.vm.service::<crate::inventory::status_menu::StatusMenu>() && let Ok(s) = s.try_borrow() {
                frame.kismet.extend(s.lines());
            }
            // BL2_MMO fork (decisions 2026-12-13-07, -08): the script sounds posted and the cinematic path's void no-ops.
            if report_now {
                if let Some(n) = world.vm.service::<cinematic::VoidNoops>() && let Ok(n) = n.try_borrow() {
                    frame.kismet.extend(n.0.iter().map(|(k, c)| format!("cinematic native {k} (not read; counted no-op) x{c}")));
                }
                if let Some(n) = world.vm.service::<sound::SoundCount>() && let Ok(n) = n.try_borrow() && n.0 > 0 {
                    frame.kismet.push(format!("script sounds posted: {}", n.0));
                }
            }
            if let Err(e) = deferred::run(&mut world.vm)
                && report_now
            {
                frame.kismet.push(format!("deferred completion stopped: {}", e.to_string().lines().next().unwrap_or_default()));
            }
            let t_movies = Instant::now();
            // The fork's UI movies: advanced on the real delta, then their report.
            if let Err(e) = movies::tick(&mut world.vm, if dt.is_finite() { f64::from(dt) } else { 0.0 }) {
                if report_now {
                    frame.kismet.push(format!("movies tick stopped: {}", e.to_string().lines().next().unwrap_or_default()));
                }
            }
            frame.timings.push(("world: ui movies tick (V7-HUD timing)", t_movies.elapsed()));
            frame.timings.push(("world: ui movies rasterise, in the tick (V7-HUD)", movies::take_raster_time()));
            if let Some(m) = world.vm.service::<movies::Movies>()
                && let Ok(m) = m.try_borrow()
            {
                if report_now {
                    frame.kismet.extend(m.lines());
                }
            }
            if let Some(sv) = world.vm.service::<saves::Saves>()
                && let Ok(sv) = sv.try_borrow()
            {
                if report_now {
                    frame.kismet.extend(sv.lines());
                }
            }
            if let Some(line) = saves::local_player_line(&world.vm) {
                if report_now {
                    frame.kismet.push(line);
                }
            }
            if let Some(ch) = world.vm.service::<challenges::Challenges>()
                && let Ok(ch) = ch.try_borrow()
            {
                if report_now {
                    frame.kismet.extend(ch.lines());
                }
            }
            // Lane V7-OPTIONS: the options menu's natives' report.
            if report_now
                && let Some(o) = world.vm.service::<crate::menu::options::Options>()
                && let Ok(o) = o.try_borrow()
            {
                frame.kismet.extend(o.lines());
            }
            if let Some(st) = world.vm.service::<stand_in::StandIns>()
                && let Ok(st) = st.try_borrow()
            {
                if report_now {
                    frame.kismet.extend(st.lines());
                }
            }
            if let Some(f) = world.vm.service::<ow_world::fork_spawn::SpawnFallbacks>() {
                if let Ok(f) = f.try_borrow() {
                    if report_now {
                        frame.kismet.extend(f.lines());
                    }
                }
            }
            if let Some(f) = world.vm.service::<ow_world::world::anim_tree_copy::InheritedFixUps>()
                && let Ok(f) = f.try_borrow()
            {
                if report_now {
                    frame.kismet.extend(f.lines());
                }
            }
            if let Some(t) = world.vm.service::<touch::Touches>()
                && let Ok(t) = t.try_borrow()
            {
                if report_now {
                    frame.kismet.extend(t.lines());
                }
            }
            if let Some(t) = world.vm.service::<ow_behavior::kernel::natives::DefinitionEvents>()
                && let Ok(t) = t.try_borrow()
            {
                if report_now {
                    frame.kismet.extend(t.0.iter().map(|(k, n)| format!("definition event {k} x{n}")));
                }
            }
            if let Some(t) = world.vm.service::<ow_behavior::kernel::ScriptBehaviors>()
                && let Ok(t) = t.try_borrow()
            {
                if report_now {
                    frame.kismet.extend(t.0.iter().map(|(k, n)| format!("script behavior (fork) {k} x{n}")));
                }
            }
            frame.timings.push(("world: report text", t.elapsed()));
            if let Ok(mut s) = slot.try_borrow_mut() {
                s.0 = Some(k);
            }
        }
    }
    let clock_before = world.vm.clock.tick();
    let t = Instant::now();
    if profiling() {
        world.time_actor_classes();
    }
    let ticked = world.tick(dt);
    frame.timings.push(("world: actors tick (VM)", t.elapsed()));
    // BL2_MMO fork: the actor classes by tick time, on the first tick and every PROFILE_EVERY ticks.
    if profiling() && (tick == 1 || tick % PROFILE_EVERY == 0)
        && let Some(times) = world.take_class_times()
    {
        let ticks = times.ticks;
        let mut list: Vec<(String, Duration, u64)> = times
            .classes
            .into_iter()
            .map(|(class, (took, n))| {
                let name = world
                    .vm
                    .space
                    .classes
                    .get_layout(class)
                    .map_or_else(|| format!("{class:?}"), |l| l.path().as_str().to_string());
                (name, took, n)
            })
            .collect();
        list.push(("(tick hooks)".to_string(), times.hooks, ticks));
        frame.profile_lines.push(format!(
            "world profile, actor classes (tick {tick}, avg over {ticks}): {}",
            top_times(list, ticks, 12)
        ));
    }
    match ticked {
        Ok(_) => frame.ticks = tick,
        Err(e) => {
            let not_yet = matches!(e, WorldError::Vm(VmError::NotYet(_)));
            let partial_writes = world.vm.clock.tick() != clock_before;
            frame.halted = Some(Halt { tick, message: e.to_string(), not_yet, partial_writes });
        }
    }
    let t = Instant::now();
    type ReadBack = (Option<f32>, Option<f32>, (Vec<PawnActor>, Vec<String>));
    let mut read = || -> Result<ReadBack, VmError> {
        let wi = world.actors().try_borrow().map_err(|_| VmError::ServiceBorrowed("Actors"))?.world_info();
        let (t, d) = match wi {
            Some(wi) => (float(&world.vm.space, wi, "TimeSeconds"), float(&world.vm.space, wi, "DeltaSeconds")),
            None => (None, None),
        };
        Ok((t, d, pawns(&mut world.vm)?))
    };
    match read() {
        Ok((t, d, (p, unplaced))) => {
            frame.time_seconds = t;
            frame.delta_seconds = d;
            frame.pawns = p;
            frame.unplaced = unplaced;
        }
        Err(e) if frame.halted.is_none() => {
            frame.halted = Some(Halt {
                tick,
                message: format!("reading the world back: {e}"),
                not_yet: false,
                partial_writes: false,
            });
        }
        Err(_) => {}
    }
    frame.timings.push(("world: pawns read back", t.elapsed()));
}

/// Property `name` of `o` when the class declares it.
fn read(space: &ObjectSpace, o: ObjRef, name: &str) -> Option<Value> {
    let class = space.heap.get(o).ok()?.class;
    let p = space.prop(class, name)?;
    space.read(o, PropAddr::scalar(p)).ok().cloned()
}

fn float(space: &ObjectSpace, o: ObjRef, name: &str) -> Option<f32> {
    match read(space, o, name) {
        Some(Value::Float(f)) => Some(f),
        _ => None,
    }
}

pub(crate) fn field<'v>(space: &ObjectSpace, v: &'v Value, name: &str) -> Option<&'v Value> {
    let s = v.as_struct()?;
    let layout = space.classes.struct_layout(s.ty)?;
    let (entry, _) = layout.field(space.names.find(name)?)?;
    s.fields.get(usize::try_from(entry).ok()?)
}

/// `X`, `Y`, `Z` of a vector value: `None` unless all three are floats.
fn vector_of(space: &ObjectSpace, v: &Value) -> Option<[f32; 3]> {
    let mut out = [0.0f32; 3];
    for (i, axis) in ["X", "Y", "Z"].iter().enumerate() {
        match field(space, v, axis) {
            Some(Value::Float(f)) => out[i] = *f,
            _ => return None,
        }
    }
    Some(out)
}

/// `Pitch`, `Yaw`, `Roll` of a rotator value: `None` unless all three are ints.
fn rotator_of(space: &ObjectSpace, v: &Value) -> Option<Rotator> {
    let mut r = [0i32; 3];
    for (i, axis) in ["Pitch", "Yaw", "Roll"].iter().enumerate() {
        match field(space, v, axis) {
            Some(Value::Int(n)) => r[i] = *n,
            _ => return None,
        }
    }
    Some(Rotator::new(r[0], r[1], r[2]))
}

/// `Location` and `Rotation` of `o`, or why there is none: a pawn whose transform cannot be read is reported and left
/// out, never placed at a made-up origin (rule R3).
fn transform(space: &ObjectSpace, o: ObjRef) -> Result<([f32; 3], Rotator), &'static str> {
    let location = read(space, o, "Location").ok_or("no Location")?;
    let location = vector_of(space, &location).ok_or("its Location is not a vector")?;
    let rotation = read(space, o, "Rotation").ok_or("no Rotation")?;
    let rotation = rotator_of(space, &rotation).ok_or("its Rotation is not a rotator")?;
    Ok((location, rotation))
}

/// The listed actors whose class derives from [`PAWN_CLASS`] and that are not destroyed, in list order; and, apart,
/// those whose transform cannot be read (path and reason), which are left out.
fn pawns(vm: &mut Vm) -> Result<(Vec<PawnActor>, Vec<String>), VmError> {
    let Ok(pawn_class) = vm.find_class(PAWN_CLASS) else {
        return Ok((Vec::new(), Vec::new()));
    };
    let list = {
        let actors = ow_world::actors::actors_of(vm)?;
        let list = actors.try_borrow().map_err(|_| VmError::ServiceBorrowed("Actors"))?.list().to_vec();
        list
    };
    // BL2_MMO fork (decision 2026-12-13-02): a skeletal mesh actor a Matinee drives is listed too, so the drawer
    // follows its track's transform and clip (it has no collision or health: hits and aim pass it by).
    let skeletal_class = vm.find_class("Engine.SkeletalMeshActor").ok();
    let mut out = Vec::new();
    let mut unplaced = Vec::new();
    for o in list {
        let object = vm.space.heap.get(o)?;
        let driven_skeletal = || skeletal_class.is_some_and(|c| vm.space.classes.is_child_of(object.class, c)) && kismet::matinee_driven(o);
        if object.destroyed || !(vm.space.classes.is_child_of(object.class, pawn_class) || driven_skeletal()) {
            continue;
        }
        let (path, archetype) = match object.origin {
            Origin::Export { package, index } | Origin::Resource { package, index } => {
                let pkg = vm.defs.packages().get(package);
                let path = format!("{}.{}", pkg.name, pkg.path_of(index).unwrap_or_default());
                let archetype = pkg
                    .object(index)
                    .ok()
                    .map(|e| e.archetype)
                    .filter(|&a| a != 0)
                    .and_then(|a| pkg.path_of(a).ok());
                (path, archetype)
            }
            // Lane R6-DAMAGE hook: a spawned actor by its object path, so play can name it in a hit. Lane R7-ENEMY: and
            // the template it was spawned from (the heap's archetype field), so the drawer can load its look.
            _ => (
                damage::actor_path(vm, o).unwrap_or_default(),
                // Not the player's pawn: the play mode draws its own first-person view, not that body.
                object
                    .archetype
                    .filter(|_| !ow_attr::eval::class_path(&vm.space, o).ends_with("WillowPlayerPawn"))
                    .and_then(|a| vm.defs.handle_path(a).or_else(|| ow_vm::path_name::path_name(vm, a).ok())),
            ),
        };
        let (location, rotation) = match transform(&vm.space, o) {
            Ok(t) => t,
            Err(why) => {
                unplaced.push(format!("{path}: {why}"));
                continue;
            }
        };
        out.push(PawnActor {
            path,
            class: ow_attr::eval::class_path(&vm.space, o),
            archetype,
            location,
            rotation,
            vitals: damage::pawn_vitals(vm, o), // Lane R6-DAMAGE hook
            matinee_anim: kismet::matinee_anim(o), // decision 2026-12-13-01
            hidden: matches!(read(&vm.space, o, "bHidden"), Some(Value::Bool(true))), // decision 2026-12-13-02
        });
    }
    Ok((out, unplaced))
}

/// The Matinee op class (NATIVE_KISMET_MATINEE.md: the op binds its group actors through object-variable links).
pub const MATINEE_OP_CLASS: &str = "Engine.SeqAct_Interp";

/// The actors a Matinee op in the placed actors' map files names through an object-variable link: every
/// `SeqAct_Interp` (or subclass) export of those files is loaded, and each linked variable is read
/// ([`read_op_variables`]). Any link counts, not only the one whose description is a group name, so the bound set errs
/// towards "may be driven". Whatever the scan cannot read is counted ([`MatineeBindings::complete`] is then false and
/// every interpolating actor is `Unknown`): an export whose class does not resolve or whose class reference cannot be
/// read (it might be a Matinee op), an op
/// whose `VariableLinks` is not an array of links, and a linked variable that may hold an actor the scan cannot see.
/// Loads the ops and their variables into the world's object space.
pub fn matinee_bound(vm: &mut Vm, packages: &ow_core::DetSet<ow_package::PackageId>) -> Result<MatineeBindings, String> {
    let mut out = MatineeBindings::default();
    let Ok(op_class) = vm.find_class(MATINEE_OP_CLASS) else {
        return Ok(out);
    };
    let mut is_op: ow_core::DetMap<String, Option<bool>> = ow_core::DetMap::new();
    for &package in packages {
        let mut exports = Vec::new();
        {
            let pkg = vm.defs.packages().get(package);
            for (i, entry) in pkg.exports.iter().enumerate() {
                if entry.class == 0 {
                    continue;
                }
                // A class reference whose path cannot be read is counted as unresolved (review r2 of #420), not an
                // error that fails the map load.
                let index = i32::try_from(i + 1).map_err(|e| e.to_string())?;
                match pkg.path_of(entry.class) {
                    Ok(class) => exports.push((index, class)),
                    Err(e) => {
                        *out.unresolved_classes.entry(format!("class reference {} ({e})", entry.class)).or_insert(0) += 1;
                    }
                }
            }
        }
        for (index, class) in exports {
            let op = match is_op.get(&class) {
                Some(&known) => known,
                None => {
                    let known = vm.find_class(&class).ok().map(|c| vm.space.classes.is_child_of(c, op_class));
                    is_op.insert(class.clone(), known);
                    known
                }
            };
            match op {
                Some(true) => {}
                Some(false) => continue,
                None if NOT_OP_CLASSES.contains(&class.as_str()) => continue,
                None => {
                    *out.unresolved_classes.entry(class).or_insert(0) += 1;
                    continue;
                }
            }
            let Some(o) = vm.defs.resolve_ref(&mut vm.space, package, index).map_err(|e| e.to_string())? else {
                continue;
            };
            out.ops += 1;
            read_op_variables(vm, o, &mut out)?;
        }
    }
    Ok(out)
}

/// Export classes the VM's class table does not resolve that are known not to be Kismet ops: the package objects
/// (groups) of a map file, its BSP polygons, its baked shadow and light maps, and Gearbox's wiring mesh (seen in
/// Sanctuary's level files; each is engine data with no UnrealScript class, while every Kismet op derives from the
/// script class `Engine.SequenceOp`). Any other unresolved class makes the scan incomplete.
pub const NOT_OP_CLASSES: [&str; 5] = [
    "Core.Package",
    "Engine.Polys",
    "Engine.LightMapTexture2D",
    "Engine.ShadowMap1D",
    "GearboxFramework.WiringMesh",
];

/// The variable classes known to hold no actor: the Matinee data, the scalar variables, and BL2's two day/night
/// variables (seen linked to Sanctuary's ops; by name, they hold a rate and a time of day).
pub const NO_ACTOR_VARIABLES: [&str; 11] = [
    "Engine.InterpData",
    "Engine.SeqVar_Bool",
    "Engine.SeqVar_Float",
    "Engine.SeqVar_Int",
    "Engine.SeqVar_String",
    "Engine.SeqVar_Vector",
    "Engine.SeqVar_Name",
    "Engine.SeqVar_RandomFloat",
    "Engine.SeqVar_RandomInt",
    "WillowGame.WillowSeqVar_DayNightCycleRate",
    "WillowGame.WillowSeqVar_TimeOfDay",
];

/// Reads Matinee op `op`'s linked variables into `out` (module notes of [`matinee_bound`]):
/// - exactly `Engine.SeqVar_Object`: its `ObjValue` is bound, or it counts as empty;
/// - any other class with an `ObjValue` (a subclass: object lists, groups, players): its value is bound if it has one,
///   and it counts as unreadable, since a subclass can name actors another way;
/// - no `ObjValue`: a class in [`NO_ACTOR_VARIABLES`] is counted in `unresolved` only; any other (a named variable, an
///   external one) also counts as unreadable.
pub fn read_op_variables(vm: &mut Vm, op: ObjRef, out: &mut MatineeBindings) -> Result<(), String> {
    let Some(Value::Array(links)) = read(&vm.space, op, "VariableLinks") else {
        out.unreadable_ops += 1;
        return Ok(());
    };
    let mut variables = Vec::new();
    for link in links.iter() {
        match field(&vm.space, link, "LinkedVariables") {
            Some(Value::Array(vars)) => variables.extend(vars.iter().filter_map(|v| match v {
                Value::Object(Some(r)) => Some(*r),
                _ => None,
            })),
            _ => {
                out.unreadable_ops += 1;
                return Ok(());
            }
        }
    }
    for var in variables {
        vm.defs.ensure_loaded(&mut vm.space, var).map_err(|e| e.to_string())?;
        let class = ow_attr::eval::class_path(&vm.space, var);
        let plain = class == OBJECT_VARIABLE_CLASS;
        match read(&vm.space, var, "ObjValue") {
            Some(Value::Object(value)) => {
                if let Some(actor) = value {
                    out.bound.insert(actor);
                    out.by_actor.entry(actor).or_default().insert(op);
                } else if plain {
                    out.empty += 1;
                }
                if !plain {
                    out.unreadable += 1;
                    *out.unresolved.entry(class).or_insert(0) += 1;
                }
            }
            _ => {
                if !NO_ACTOR_VARIABLES.contains(&class.as_str()) {
                    out.unreadable += 1;
                }
                *out.unresolved.entry(class).or_insert(0) += 1;
            }
        }
    }
    Ok(())
}

/// [`matinee_bound`], then each op's start from the Kismet graph ([`matinee::start_of`]; lane H-MATINEE).
pub fn scan_matinee(vm: &mut Vm, packages: &ow_core::DetSet<ow_package::PackageId>) -> Result<MatineeBindings, String> {
    scan_matinee_graph(vm, packages).map(|(b, _)| b)
}

/// [`scan_matinee`], also returning the Kismet graph it read (the fork's runtime, `kismet`, runs over it).
pub fn scan_matinee_graph(
    vm: &mut Vm,
    packages: &ow_core::DetSet<ow_package::PackageId>,
) -> Result<(MatineeBindings, matinee::KismetGraph), String> {
    let mut bindings = matinee_bound(vm, packages).map_err(|e| format!("reading the Matinee bindings: {e}"))?;
    let graph = matinee::read_graph(vm, packages).map_err(|e| format!("reading the Kismet graph: {e}"))?;
    for &op in &graph.matinee {
        bindings.starts.insert(op, matinee::start_of(&graph, op));
    }
    Ok((bindings, graph))
}

/// The packages of the levels the map load placed (review r1 of #436): the loader's own level list
/// (`MapReport::levels`, the summary's `levels`), so a streaming level with no placed actor is scanned too. Each is
/// already loaded; the store returns its id.
pub fn level_packages(vm: &mut Vm, summary: &LoadSummary) -> Result<ow_core::DetSet<ow_package::PackageId>, String> {
    let mut out = ow_core::DetSet::new();
    for (level, ..) in &summary.levels {
        let name = PackageName::parse(level).map_err(|e| format!("{level}: {e}"))?;
        out.insert(vm.defs.code_mut().1.load(&name).map_err(|e| format!("{level}: {e}"))?);
    }
    Ok(out)
}

/// What [`matinee_bound`] found.
#[non_exhaustive]
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MatineeBindings {
    /// Matinee ops read.
    pub ops: usize,
    /// The actors their variables hold.
    pub bound: ow_core::DetSet<ObjRef>,
    /// Plain object variables holding nothing.
    pub empty: usize,
    /// Linked variables that are not plain object variables, by class.
    pub unresolved: ow_core::DetMap<String, usize>,
    /// Linked variables that may hold an actor the scan cannot see: a subclass of the object variable, or a class with
    /// no `ObjValue` that is not in [`NO_ACTOR_VARIABLES`].
    pub unreadable: usize,
    /// Ops whose `VariableLinks` (or a link's `LinkedVariables`) is not an array.
    pub unreadable_ops: usize,
    /// Export classes in the map files that do not resolve, so whether they are Matinee ops is not known.
    pub unresolved_classes: ow_core::DetMap<String, usize>,
    /// For each bound actor, the ops that hold it (lane H-MATINEE).
    pub by_actor: ow_core::DetMap<ObjRef, ow_core::DetSet<ObjRef>>,
    /// How each op can start ([`matinee::start_of`]); filled after the scan from the Kismet graph ([`scan_matinee`]).
    pub starts: ow_core::DetMap<ObjRef, matinee::Start>,
}

impl MatineeBindings {
    /// The scan read everything that could bind an actor: no unreadable variable or op, no unresolved export class.
    pub fn complete(&self) -> bool {
        self.unreadable == 0 && self.unreadable_ops == 0 && self.unresolved_classes.is_empty()
    }
}

/// The object variable class whose `ObjValue` the scan reads.
pub const OBJECT_VARIABLE_CLASS: &str = "Engine.SeqVar_Object";

/// The record the host's physics step names.
pub const PHYSICS_RECORD: &str = "NATIVE_PLAYER_MOVEMENT.md";

/// The name of `o`'s `Physics` value in the property's enum, else its number.
fn physics_name(space: &ObjectSpace, o: ObjRef) -> String {
    let value = match read(space, o, "Physics") {
        Some(Value::Byte(b)) => b,
        _ => return "no Physics".into(),
    };
    let name = space
        .heap
        .get(o)
        .ok()
        .and_then(|object| space.prop(object.class, "Physics"))
        .and_then(|p| match space.classes.decl(p).map(|d| &d.kind) {
            Some(ow_object::layout::PropKind::Byte { enum_: Some(e) }) => space.classes.enum_layout(*e),
            _ => None,
        })
        .and_then(|layout| layout.values().get(usize::from(value)).map(|n| space.names.text(*n).into_owned()));
    name.unwrap_or_else(|| format!("Physics {value}"))
}

/// What the Matinee scan says about one interpolating actor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Driver {
    /// A loaded Matinee op names it, and how that op starts was not worked out.
    Bound,
    /// No loaded Matinee op names it, and the scan was complete ([`MatineeBindings::complete`]).
    Unbound,
    /// The scan was not complete, so whether an op names it is not known.
    Unknown,
    /// Ops name it, and through the graph only a touch, a console command or nothing reaches any of them
    /// ([`matinee::Start::StartupUnknown`]; lane H-MATINEE); `touch` when a touch reaches one. The startup paths
    /// outside the graph are not ruled out, so its start is not known and it answers `NotYet` ([`physics_rule`]).
    StartupUnknown { touch: bool },
    /// The Kismet graph is incomplete (its reasons), so how the ops that name it start is not known.
    Incomplete(String),
    /// An op that names it starts from these level-load events ([`matinee::Start::AtLoad`]).
    AtLoad(String),
    /// An op that names it starts from these events, fired from outside the graph ([`matinee::Start::Outside`]).
    Outside(String),
}

impl Driver {
    /// The driver of `actor` from the scan. Over the ops that name it: one that starts at load wins, then one started
    /// from outside the graph, then one whose start was not worked out, then ops whose start is unknown.
    pub fn of(bindings: &MatineeBindings, actor: ObjRef) -> Driver {
        if !bindings.complete() {
            return Driver::Unknown;
        }
        if !bindings.bound.contains(&actor) {
            return Driver::Unbound;
        }
        let Some(ops) = bindings.by_actor.get(&actor).filter(|ops| !ops.is_empty()) else {
            return Driver::Bound;
        };
        let (mut load, mut outside, mut unknown, mut touch) = (Vec::new(), Vec::new(), false, false);
        for op in ops {
            match bindings.starts.get(op) {
                Some(matinee::Start::Incomplete(why)) => return Driver::Incomplete(why.clone()),
                Some(matinee::Start::AtLoad(e)) => load.extend(e.iter().cloned()),
                Some(matinee::Start::Outside(e)) => outside.extend(e.iter().cloned()),
                Some(matinee::Start::StartupUnknown { touch: t }) => touch |= *t,
                None => unknown = true,
            }
        }
        let joined = |mut v: Vec<String>| {
            v.sort();
            v.dedup();
            v.join(", ")
        };
        if !load.is_empty() {
            Driver::AtLoad(joined(load))
        } else if !outside.is_empty() {
            Driver::Outside(joined(outside))
        } else if unknown {
            Driver::Bound
        } else {
            Driver::StartupUnknown { touch }
        }
    }
}

/// The record of the Matinee playback.
pub const KISMET_RECORD: &str = "NATIVE_KISMET_MATINEE.md";
/// The record of the actor tick and the modes it hands to physics.
pub const ENGINE_RECORD: &str = "NATIVE_ENGINE_CORE.md";

/// The host's physics for one placed actor of class `class` in physics mode `mode` (lane H-PHYSICS-MODES, decision
/// 2026-11-19-22). `Ok` is a step that moves nothing; every other answer is a `NotYet` naming its question.
/// - `PHYS_None`: nothing (the world does not call physics for it; answered for completeness).
/// - `PHYS_Interpolating`: in `ParityMode::Off`, an actor no loaded Matinee op names moves nothing. Stock UE3's
///   interpolating mode is the one Matinee drives, and the world runs no other driver: it runs no Kismet, so the
///   object variables empty at load stay empty. UNVERIFIED in the running game, and so is that the game's
///   interpolating step does nothing else for such an actor. In `ParityMode::Reference` it answers `NotYet`: the C++
///   reference has no host physics to stand in (rule R3). An actor a Matinee op names answers `NotYet` in every case
///   (lane H-MATINEE, `matinee`): an op a level-load event starts, for that event and the playback (layer absent: the
///   world runs no Kismet); one events from outside the graph can start, naming them (not read); one the graph does
///   not start at load, for the startup paths outside the graph that are not ruled out (a script calling the op's
///   `SetPosition`, and a touch from a spawn overlap when a touch reaches the op; not read); an incomplete graph, for
///   its reasons (not read); an op whose start was not worked out, for the playback; an actor the scan cannot judge,
///   `NotYet` (not read).
/// - `PHYS_Walking` and `PHYS_Falling`: `NotYet`. The H4 mover is the player pawn's and is not applied to other pawns:
///   the walking step itself is not read (NATIVE_PLAYER_MOVEMENT.md, "Not read yet"), a placed pawn's movement values
///   are not read, its acceleration comes from a controller that does not exist before begin play, and the collision
///   the mover uses lives on the host side, not with the world.
/// - `PHYS_NavMeshWalking` (Gearbox's), `PHYS_Rotating` and every other mode: `NotYet` (not read).
pub fn physics_rule(mode: &str, class: &str, driver: &Driver, parity: ParityMode) -> Result<(), ow_core::NotYet> {
    use ow_core::NotYet;
    match mode {
        "PHYS_None" => Ok(()),
        // The fork: in Off the Kismet runtime (`kismet`) plays the Matinee ops and places the actors they bind, so
        // the interpolating step itself moves nothing, whatever drives the actor.
        "PHYS_Interpolating" if parity == ParityMode::Off => Ok(()),
        "PHYS_Interpolating" => match driver {
            Driver::Unbound if parity == ParityMode::Off => Ok(()),
            Driver::Unbound => Err(NotYet::not_ported(
                format!("the host's interpolating physics for an unbound {class} in Reference (the C++ has no host)"),
                KISMET_RECORD,
            )),
            Driver::StartupUnknown { touch } => Err(NotYet::not_read(
                format!(
                    "the startup of the Matinee op binding an interpolating {class}, which the Kismet graph does not \
                     start at load: whether a startup path outside the graph starts it, a script calling its \
                     SetPosition{}",
                    if *touch { ", or a touch from an actor spawned overlapping its trigger" } else { "" }
                ),
                KISMET_RECORD,
            )),
            Driver::Incomplete(why) => Err(NotYet::not_read(
                format!("how the Matinee op binding an interpolating {class} starts: the Kismet graph is incomplete ({why})"),
                KISMET_RECORD,
            )),
            Driver::AtLoad(events) => Err(NotYet::layer_absent(
                format!(
                    "the level-load event ({events}) that starts a Matinee op binding an interpolating {class}, and that \
                     op's playback"
                ),
                "Kismet in the world (its level-load events and Matinee playback)",
                KISMET_RECORD,
            )),
            Driver::Outside(events) => Err(NotYet::not_read(
                format!(
                    "whether {events}, fired from outside the Kismet graph, fires while the map loads and starts a \
                     Matinee op binding an interpolating {class}"
                ),
                KISMET_RECORD,
            )),
            Driver::Bound => Err(NotYet::layer_absent(
                format!("the Matinee playback that moves a bound interpolating {class}"),
                "Kismet and Matinee playback in the world",
                KISMET_RECORD,
            )),
            Driver::Unknown => Err(NotYet::not_read(
                format!(
                    "whether a Matinee op names an interpolating {class} (an op links a variable the scan cannot read)"
                ),
                KISMET_RECORD,
            )),
        },
        "PHYS_Walking" | "PHYS_Falling" => Err(NotYet::not_read(
            format!(
                "the {mode} physics of a placed {class}: the walking and falling step of a pawn that is not the \
                 player's, its movement values and its controller's acceleration"
            ),
            PHYSICS_RECORD,
        )),
        "PHYS_NavMeshWalking" => Err(NotYet::not_read(
            format!("the nav-mesh walking physics (a Gearbox mode) of a placed {class}"),
            ENGINE_RECORD,
        )),
        "PHYS_Rotating" => Err(NotYet::not_read(
            format!(
                "the rotating physics of a placed {class}: how RotationRate x DeltaTime becomes rotator units, \
                 DesiredRotation, and a turn that collision blocks"
            ),
            ENGINE_RECORD,
        )),
        other => Err(NotYet::not_read(format!("the {other} physics of a placed {class}"), ENGINE_RECORD)),
    }
}

/// `Velocity` and `Acceleration` both read and are both zero.
fn at_rest(space: &ObjectSpace, actor: ObjRef) -> bool {
    let zero = |name| read(space, actor, name).and_then(|v| vector_of(space, &v)).is_some_and(|v| v == [0.0; 3]);
    zero("Velocity") && zero("Acceleration")
}

/// The fork's rotating physics (`PHYS_Rotating`), from the documented UE3 behaviour, UNVERIFIED in game: the actor
/// turns by `RotationRate` x the delta (each axis truncated to whole rotator units); with `bRotateToDesired` each axis
/// turns towards `DesiredRotation` the short way round and stops there. Collision does not block the turn (not read).
pub fn rotating_step(vm: &mut Vm, actor: ObjRef, dt: f32) -> Result<(), VmError> {
    let space = &vm.space;
    let (Some(rot), Some(rate)) = (
        read(space, actor, "Rotation").and_then(|v| rotator_of(space, &v)),
        read(space, actor, "RotationRate").and_then(|v| rotator_of(space, &v)),
    ) else {
        return Ok(());
    };
    let to_desired = matches!(read(space, actor, "bRotateToDesired"), Some(Value::Bool(true)));
    let desired = read(space, actor, "DesiredRotation").and_then(|v| rotator_of(space, &v));
    let step = |r: i32| ow_core::num::trunc_i32_f64(f64::from(r) * f64::from(dt));
    let turn = |cur: i32, rate: i32, goal: Option<i32>| -> i32 {
        let d = step(rate);
        match goal {
            Some(goal) if to_desired => {
                // The short way round, in 16-bit rotator space.
                let diff = i32::from((goal.wrapping_sub(cur) & 0xFFFF) as u16 as i16);
                let d = d.abs();
                if diff.abs() <= d { goal } else { cur + d * diff.signum() }
            }
            _ => cur.wrapping_add(d),
        }
    };
    let new = Rotator::new(
        turn(rot.pitch, rate.pitch, desired.map(|r| r.pitch)),
        turn(rot.yaw, rate.yaw, desired.map(|r| r.yaw)),
        turn(rot.roll, rate.roll, desired.map(|r| r.roll)),
    );
    if new != rot
        && let Some(cur) = read(&vm.space, actor, "Rotation")
        && let Some(s) = cur.as_struct()
        && let Some(layout) = vm.space.classes.struct_layout(s.ty)
    {
        let mut out = s.clone();
        for (axis, v) in [("Pitch", new.pitch), ("Yaw", new.yaw), ("Roll", new.roll)] {
            if let Some((entry, _)) = vm.space.names.find(axis).and_then(|n| layout.field(n))
                && let Some(slot) = out.fields.get_mut(entry as usize)
            {
                *slot = Value::Int(v);
            }
        }
        let class = vm.space.heap.get(actor)?.class;
        if let Some(p) = vm.space.prop(class, "Rotation") {
            vm.space.write(actor, PropAddr::scalar(p), Value::Struct(Rc::new(out)))?;
        }
    }
    Ok(())
}

/// Installs the host's physics step on `world` (`World::set_physics_step`): [`physics_rule`] for each actor, with
/// `bindings` from [`matinee_bound`] over the loaded map, in the world VM's parity mode. While the scan is not
/// complete ([`MatineeBindings::complete`]), every interpolating actor is [`Driver::Unknown`].
pub fn install_physics(world: &mut World, bindings: MatineeBindings) -> Result<(), String> {
    let bindings = Rc::new(bindings);
    world
        .set_physics_step(Rc::new(move |vm: &mut Vm, actor: ObjRef, dt: f32| {
            let mode = physics_name(&vm.space, actor);
            if mode == "PHYS_Rotating" && vm.parity == ParityMode::Off {
                return rotating_step(vm, actor, dt);
            }
            if matches!(mode.as_str(), "PHYS_Walking" | "PHYS_NavMeshWalking") && vm.parity == ParityMode::Off && at_rest(&vm.space, actor) {
                // The fork: a walking pawn with no velocity and no acceleration stays where it stands (stock UE3's
                // walking step moves nothing then). The floor check is not made: a pawn placed off the floor stays.
                return Ok(());
            }
            let driver = Driver::of(&bindings, actor);
            let class = ow_attr::eval::class_path(&vm.space, actor);
            physics_rule(&mode, &class, &driver, vm.parity).map_err(VmError::NotYet)
        }))
        .map_err(|e| e.to_string())
}

/// The balance inputs of the play world: a host choice (normal playthrough, one player, level 1, no overpower), as
/// `ow-cli`'s combat run uses. The game reads them from the save; the play mode has no save yet.
pub fn play_balance() -> Result<BalanceState, String> {
    let snapshot = BalanceSnapshot::new(
        Playthrough::NORMAL,
        OpLevel::NONE,
        PlayerCount::SINGLE,
        ExpLevel::new(1),
        GameStage(1),
        AwesomeLevel::new(0),
        LevelCapUpgrades::NONE,
    )
    .map_err(|e| e.to_string())?;
    Ok(BalanceState::new(snapshot))
}

/// The package store over `cooked` and, in Off (BL2_MMO fork), each of the install's DLC folders
/// (`<game>/DLC/<name>`, in name order), listed after the base game's packages so the base game's scan order is
/// unchanged. The game mounts its DLC through each DLC's own `WillowDlc` config file; this host lists every installed DLC's packages, so a
/// DLC class or map (a Mechromancer save's class definition) is found by name (UNVERIFIED: licensing is not read; the
/// DLC natives answer "licensed").
fn installed_packages(cooked: &std::path::Path, mode: ParityMode) -> Result<ow_package::PackageStore, String> {
    if mode == ParityMode::Off {
        // BL2_MMO fork (decision 2026-12-14-05): one rule with the scene's store.
        return ow_assets::movement::sanctuary::installed_store(cooked);
    }
    ow_package::PackageStore::open(cooked.to_path_buf()).map_err(|e| e.to_string())
}

/// A world over the store at `cooked` in `mode` with `map` loaded: the Core natives, the behavior handlers, and in
/// Off the INT localization roots of the install (as `ow-cli --slice-run` builds its VM). Runs on the world thread.
pub fn build_installed(cooked: PathBuf, map: String, mode: ParityMode) -> Result<(World, LoadSummary), String> {
    let started = Instant::now();
    // BL2_MMO fork: each step's end time, printed once the map is in (load-time diagnosis).
    let mut phases: Vec<(&str, std::time::Duration)> = Vec::new();
    let mut defs = DefStore::new(installed_packages(&cooked, mode)?, IdentityPolicy::FirstInScanOrder, mode);
    phases.push(("store", started.elapsed()));
    if mode == ParityMode::Off {
        // BL2_MMO fork: the install's class index (the travel station lookup reads it on the first ticks) is read
        // in the background while the map loads (`DefStore::start_class_index`).
        defs.start_class_index();
    }
    let attrs = AttributeSystem::standard().map_err(|e| e.to_string())?;
    let mut vm = Vm::new(ObjectSpace::new(), defs, Rc::new(attrs), mode);
    // BL2_MMO fork: the fork's delegate operand reading (decision 2026-12-04-35), a service since the 2026-12-06 merge.
    vm.add_service(ow_vm::interp::ForkDelegateReading).map_err(|e| e.to_string())?;
    ow_vm::natives_core::register(&mut vm).map_err(|e| e.to_string())?;
    ow_behavior::handlers::Pack.register(&mut vm).map_err(|e| e.to_string())?;
    if mode != ParityMode::Reference {
        // Each root in its own case and install layout (`ow_core::install`, review r1 of #675).
        let roots = ow_core::install::localization_roots(&cooked).map_err(|e| format!("localization: {e}"))?;
        let backend = ow_world::world::localize::Localization::ready(roots, "INT", false).map_err(|e| e.to_string())?;
        vm.add_service(backend).map_err(|e| e.to_string())?;
    }
    let mut world = World::new(vm, play_balance()?, &[]).map_err(|e| e.to_string())?;
    phases.push(("vm and world", started.elapsed()));
    if mode == ParityMode::Off {
        // The fork's UI movies (`movies`), bound before the bring-up's packs so their natives win.
        let gpu = movies::run_gpu().unwrap_or_else(|e| {
            eprintln!("ow-host: no device for the UI movies: {e}");
            None
        });
        let game = cooked.parent().and_then(std::path::Path::parent).map(std::path::Path::to_path_buf).unwrap_or_else(|| cooked.clone());
        movies::install(&mut world.vm, gpu, &game).map_err(|e| e.to_string())?;
        phases.push(("movies", started.elapsed()));
        movies::register(&mut world.vm).map_err(|e| e.to_string())?;
        crate::hud::register(&mut world.vm).map_err(|e| e.to_string())?; // Lane V7-HUD
        // Lane V7-OPTIONS: the options menu's natives over the host's own settings (crate::menu::options).
        if let Err(e) = crate::menu::options::register(&mut world.vm) {
            eprintln!("ow-host: the options menu's natives not bound: {e}");
        }
        travel::register(&mut world.vm).map_err(|e| e.to_string())?;
        saves::register(&mut world.vm).map_err(|e| e.to_string())?;
        saves::set_game_dir(&mut world.vm, &game).map_err(|e| e.to_string())?;
        stand_in::register(&mut world.vm).map_err(|e| e.to_string())?;
        day_and_touch::register(&mut world.vm).map_err(|e| e.to_string())?;
        challenges::register(&mut world.vm).map_err(|e| e.to_string())?;
        text_list::register(&mut world.vm).map_err(|e| e.to_string())?;
        skill_tree_ui::register(&mut world.vm).map_err(|e| e.to_string())?;
        mission_rewards::register(&mut world.vm).map_err(|e| e.to_string())?;
        map_screen::register(&mut world.vm).map_err(|e| e.to_string())?;
        waypoint_slots::register(&mut world.vm).map_err(|e| e.to_string())?;
        director_icons::register(&mut world.vm).map_err(|e| e.to_string())?;
        skill_effects::register(&mut world.vm).map_err(|e| e.to_string())?;
        player_stats::register(&mut world.vm).map_err(|e| e.to_string())?;
        phases.push(("natives", started.elapsed()));
    }
    // The fork: the CLI map route's set-up before the load (Off only; `bringup`).
    let mut bring = bringup::BringUpReport::default();
    let player = if mode == ParityMode::Off { bringup::set_up_before_load(&mut world, &mut bring) } else { None };
    phases.push(("services and bring-up", started.elapsed()));
    let name = PackageName::parse(&map).map_err(|e| format!("{map}: {e}"))?;
    if mode == ParityMode::Off {
        let loaded = travel::LoadedMap(map.clone());
        match world.vm.service::<travel::LoadedMap>() {
            Some(cell) => *cell.borrow_mut() = loaded,
            None => {
                world.vm.add_service(loaded).map_err(|e| e.to_string())?;
            }
        }
    }
    let report = load_map(&mut world, &name).map_err(|e| format!("loading {map} into the world: {e}"))?;
    phases.push(("map load", started.elapsed()));
    if mode == ParityMode::Off {
        bringup::bring_up(&mut world, &cooked, &map, player, &report.levels, &mut bring);
    }
    phases.push(("bring-up", started.elapsed()));
    let actors = world.actors().borrow().list().len();
    let mut summary = LoadSummary::from_report(&map, mode, &report, actors);
    // BL2_MMO fork: a pending step the bring-up ran is not pending (its section of NATIVE_MAP_LOAD.md).
    summary.pending.retain(|p| !bring.done_sections.iter().any(|n| p.contains(&format!("NATIVE_MAP_LOAD.md section {n})"))));
    summary.bringup = bring.lines;
    let packages = level_packages(&mut world.vm, &summary)?;
    let (bindings, graph) = scan_matinee_graph(&mut world.vm, &packages).map_err(|e| format!("{map}: {e}"))?;
    phases.push(("matinee scan", started.elapsed()));
    if mode == ParityMode::Off {
        // The fork's Kismet runtime (`kismet`): the level-load events, the links, the Matinee playback.
        let k = kismet::Kismet::new(&mut world.vm, &graph, &packages, bindings.bound.clone());
        world.vm.add_service(kismet::KismetSlot(Some(k))).map_err(|e| e.to_string())?;
    }
    if mode == ParityMode::Off {
        host_noops::install_state_step(&mut world)?;
        // The fork's policy: one actor's failing tick stops that actor, counted, not the world.
        world.isolate_actor_failures();
        // The fork's tick fast path: a bare-return script Tick is not called (`ow_world::World::skip_bare_ticks`).
        world.skip_bare_ticks();
    }
    phases.push(("kismet", started.elapsed()));
    install_physics(&mut world, bindings)?;
    phases.push(("kismet and physics", started.elapsed()));
    println!(
        "world {map} phases (ms, end times): {}",
        phases.iter().map(|(n, t)| format!("{n} {}", t.as_millis())).collect::<Vec<_>>().join(", ")
    );
    summary.load_time = started.elapsed();
    Ok((world, summary))
}

pub mod bringup;
pub mod character;
pub mod controller;
pub mod damage; // Lane R6-DAMAGE: play's hits on the world's pawns
pub mod fov;
pub mod host_noops;
pub mod kismet;
pub mod pause_ticker;
pub mod cinematic; // BL2_MMO fork: cinematic mode and the camera fade (decision 2026-12-12-14)
pub mod dialog; // BL2_MMO fork: dialog line audio and the Kismet dialog action (decision 2026-12-12-15)
pub mod scripted_walk;
pub mod sound; // BL2_MMO fork: the script sounds through the Wwise bridge (decision 2026-12-13-07)
pub mod shield_regen; // BL2_MMO fork: shield pools refill (decision 2026-12-12-04)
pub mod skeleton;
pub mod matinee;
pub mod movies;
pub mod travel;
pub mod saves;
pub mod steam_online;
pub mod steam_sessions;
pub mod steam_misc; // BL2_MMO fork: the signed-in online subsystem (decision 2026-12-14-08)
pub mod serials; // BL2_MMO fork: a save's packed weapons resolved (decision 2026-12-14-07)
pub mod stand_in;
pub mod day_and_touch;
pub mod deferred; // BL2_MMO fork: completions delivered on the next frame (decision 2026-12-14-24) // BL2_MMO fork: IsDaytime and TouchDenied (decision 2026-12-14-20)
pub mod challenges;
pub mod text_list; // BL2_MMO fork: GFxTextListContainer and the mission log's list (decision 2026-12-15-12)
pub mod map_screen; // BL2_MMO fork (decision 2026-12-16-03): the map page's natives
pub mod waypoint_slots; // BL2_MMO fork (decision 2026-12-17-01): the tracked mission's waypoint slots
pub mod mission_rewards; // BL2_MMO fork (decision 2026-12-16-02): mission reward natives for the mission log
pub mod skill_tree_ui; // BL2_MMO fork (decision 2026-12-15-14): the skills page natives
pub mod skill_effects;
pub mod player_stats;
pub mod region_stage;
pub mod actor_natives;
pub mod ammo_mirror; // BL2_MMO fork: play's ammo into the game's pools (decision 2026-12-12-08)
pub mod intrinsic_props;
pub mod touch;
pub mod interaction_icon; // BL2_MMO fork (decision 2026-12-18-01): the HUD use prompt
pub mod director_icons; // BL2_MMO fork (decision 2026-12-18-04): the tracker's mission director icons

#[cfg(test)]
mod tests;
