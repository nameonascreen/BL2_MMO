//! Owner: lane R2-UPSTREAM (BL2_MMO fork). Door collision through the fork's movers: the part of upstream
//! BL2_ReBased's interactive doors (upstream commit ec355c99, lane I1) the fork lacked.
//!
//! AI-assisted (Claude Code, BL2_MMO fork), ported from upstream's lane I1 (AI-assisted there by Antigravity / Gemini
//! 4 Neon). Decision:
//! `docs/decisions/2026-12/2026-12-08-17-port-upstream-audio-door-and-level-collision-and-mouse-look.md`.
//!
//! **What the fork already had.** Upstream's I1 found doors by guessing from mesh names and bounds, animated them with
//! its own easing and drew an `[E]` prompt. The fork already opens doors the game's way: the window's E key runs the
//! game's own `WillowPlayerController.Use` on the touched usable object (`crate::world::touch`), its behaviors and
//! Kismet drive the Matinee, and `crate::draw::movers` draws each `Engine.InterpActor` (and the other
//! [`crate::draw::movers::MOVER_CLASSES`]) at the pose the world's read-back gives; the use prompt is
//! `crate::overlay::use_prompt`. None of upstream's door finding, easing or prompt is taken.
//!
//! **What this adds: the collision toggle.** The pawn's collision (`ow_assets::movement::level::build`) is built once
//! from the start poses, so a door the world opened still blocked the pawn where it stood closed. Here each mover
//! placement's brushes (tagged by their placement's ordinal in `Scene::placements`, `Brush::source`) are switched off
//! while the world's read-back puts its actor away from its first read pose (more than [`MOVED_UU`] away, or a
//! rotation component more than [`TURNED_UNITS`] off), and on again when it comes back. A switch off gives a
//! [`DoorAudioCue::Open`], a switch on a [`DoorAudioCue::Close`], for the audio router.
//!
//! **UNVERIFIED, a host stand-in.** The engine moves an InterpActor's collision with the actor; a toggle is the host's
//! simplification (upstream's too, at its own threshold). A moving platform loses its collision while away from its
//! start pose. The thresholds are the host's.

use ow_assets::movement::collide::CollisionWorld;
use ow_core::units::Rotator;
use ow_core::{DetMap, DetSet};

use crate::draw::movers::{MoverActor, actor_path, is_mover};
use crate::scene::Scene;

/// How far (uu) an actor must be from its first read location to count as away (the host's threshold).
pub const MOVED_UU: f32 = 1.0;
/// How far (rotator units, 65536 a turn) one rotation component must be from its first read to count as away (about
/// one degree; the host's threshold).
pub const TURNED_UNITS: i32 = 182;

/// One-shot cue when a door's collision switches (upstream's `DoorAudioCue`, kept for the audio router).
pub use crate::audio::cues::DoorAudioCue;

/// What the toggle did over a run.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DoorStats {
    /// Mover actors that own at least one placement with collision brushes.
    pub movers_with_collision: usize,
    /// Their collision sources (placements).
    pub sources: usize,
    /// Switches off and on so far.
    pub opened: u64,
    pub closed: u64,
    /// Actors whose collision is off now.
    pub open_now: usize,
}

/// The collision toggle (module documentation).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MoverCollision {
    /// Actor path (level package name, then its path in the file: [`MoverActor::path`]) to its placements' sources.
    sources: DetMap<String, Vec<u32>>,
    /// Each actor's first read pose.
    starts: DetMap<String, ([f32; 3], Rotator)>,
    open: DetSet<String>,
    stats: DoorStats,
}

impl MoverCollision {
    /// The mover placements of `scene` that have brushes in `world`, by their actor.
    pub fn from_scene(scene: &Scene, world: &CollisionWorld) -> MoverCollision {
        let with_brushes: DetSet<u32> = world.brushes().iter().map(|b| b.source).collect();
        let mut sources: DetMap<String, Vec<u32>> = DetMap::new();
        for (ordinal, (key, p)) in scene.placements.iter().enumerate() {
            let Ok(source) = u32::try_from(ordinal) else { break };
            if !is_mover(p) || !with_brushes.contains(&source) {
                continue;
            }
            let (Some(level), Some(actor)) = (scene.levels.get(key.level as usize), actor_path(p)) else { continue };
            sources.entry(format!("{}.{actor}", level.name)).or_default().push(source);
        }
        let stats = DoorStats {
            movers_with_collision: sources.len(),
            sources: sources.values().map(Vec::len).sum(),
            ..DoorStats::default()
        };
        MoverCollision { sources, starts: DetMap::new(), open: DetSet::new(), stats }
    }

    /// From an explicit actor-to-sources table (tests).
    pub fn from_sources(table: &[(&str, &[u32])]) -> MoverCollision {
        let sources: DetMap<String, Vec<u32>> = table.iter().map(|(a, s)| ((*a).to_string(), s.to_vec())).collect();
        let stats = DoorStats {
            movers_with_collision: sources.len(),
            sources: sources.values().map(Vec::len).sum(),
            ..DoorStats::default()
        };
        MoverCollision { sources, stats, ..MoverCollision::default() }
    }

    pub fn stats(&self) -> DoorStats {
        self.stats
    }

    /// Hears one world read-back: switches the collision of each actor that left or came back to its first read pose,
    /// and gives the cues in actor order.
    pub fn hear(&mut self, world: &mut CollisionWorld, movers: &[MoverActor]) -> Vec<DoorAudioCue> {
        let mut cues = Vec::new();
        for a in movers {
            let Some(sources) = self.sources.get(&a.path) else { continue };
            let start = *self.starts.entry(a.path.clone()).or_insert((a.location, a.rotation));
            let away = is_away(start, (a.location, a.rotation));
            let open = self.open.contains(&a.path);
            if away == open {
                continue;
            }
            for &s in sources {
                world.set_source_enabled(s, !away);
            }
            if away {
                self.open.insert(a.path.clone());
                self.stats.opened = self.stats.opened.saturating_add(1);
                cues.push(DoorAudioCue::Open);
            } else {
                self.open.remove(&a.path);
                self.stats.closed = self.stats.closed.saturating_add(1);
                cues.push(DoorAudioCue::Close);
            }
        }
        self.stats.open_now = self.open.len();
        cues
    }

    /// One line for the run's stats.
    pub fn summary(&self) -> String {
        let s = self.stats;
        format!(
            "doors (mover collision toggle, UNVERIFIED): {} mover actors with collision ({} placements); {} switched \
             off, {} back on, {} off now",
            s.movers_with_collision, s.sources, s.opened, s.closed, s.open_now
        )
    }
}

/// Whether `now` is away from `start` by the thresholds above.
pub fn is_away(start: ([f32; 3], Rotator), now: ([f32; 3], Rotator)) -> bool {
    let moved = (0..3).any(|i| !((now.0[i] - start.0[i]).abs() <= MOVED_UU));
    let turned = |a: i32, b: i32| (a.wrapping_sub(b) as i16).unsigned_abs() as i32 > TURNED_UNITS;
    moved || turned(now.1.pitch, start.1.pitch) || turned(now.1.yaw, start.1.yaw) || turned(now.1.roll, start.1.roll)
}

/// What the level collision toggle did over a run.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LevelStats {
    /// Levels hidden at start that have collision brushes, and their placements.
    pub levels_off_at_start: usize,
    pub sources_off_at_start: usize,
    /// Level collision switched on and off by streaming during play.
    pub shown: u64,
    pub hidden: u64,
}

/// Lane R2-UPSTREAM: the part of upstream e63c5147 (lane F1) the fork lacked. The fork already draws a level hidden
/// at start hidden (`crate::draw::movers`, `crate::streaming`: on Sanctuary, `Sanctuary_Outer`, the Episode 8 take-off
/// set), but its placements still blocked the pawn. Upstream excluded `Sanctuary_Outer` by name from play collision;
/// here every level hidden at start loses its placements' collision, and in play a dynamic level's collision follows
/// the same streaming decision the drawer makes (a [`crate::streaming::Streamer`] of the sim's own, fed the world's
/// Kismet level requests and the pawn's eye). The terrain and BSP brushes carry no placement tag
/// (`ow_assets::movement::level::build`) and are not switched. UNVERIFIED: the engine's collision of a hidden level is
/// not read; the host follows its drawing.
#[derive(Debug, Clone, Default)]
pub struct LevelCollision {
    by_level: DetMap<u32, Vec<u32>>,
    off: DetSet<u32>,
    streamer: Option<crate::streaming::Streamer>,
    stats: LevelStats,
}

impl LevelCollision {
    /// Switches off, in `world`, the placements of the levels `hidden_at_start` names (scene level index), and keeps a
    /// streamer for the dynamic levels of `streaming` when given.
    pub fn new(
        scene: &Scene,
        world: &mut CollisionWorld,
        hidden_at_start: &DetMap<u32, String>,
        streaming: Option<&crate::streaming::Streaming>,
    ) -> LevelCollision {
        let with_brushes: DetSet<u32> = world.brushes().iter().map(|b| b.source).collect();
        let mut by_level: DetMap<u32, Vec<u32>> = DetMap::new();
        for (ordinal, (key, _)) in scene.placements.iter().enumerate() {
            let Ok(source) = u32::try_from(ordinal) else { break };
            if with_brushes.contains(&source) {
                by_level.entry(key.level).or_default().push(source);
            }
        }
        let mut out = LevelCollision {
            by_level,
            off: DetSet::new(),
            streamer: streaming.map(crate::streaming::Streamer::new),
            stats: LevelStats::default(),
        };
        for &level in hidden_at_start.keys() {
            if out.set(world, level, false) {
                out.stats.levels_off_at_start += 1;
                out.stats.sources_off_at_start += out.by_level.get(&level).map_or(0, Vec::len);
            }
        }
        out
    }

    /// Level `level`'s placements on or off; whether it has any.
    fn set(&mut self, world: &mut CollisionWorld, level: u32, on: bool) -> bool {
        let Some(sources) = self.by_level.get(&level) else { return false };
        for &s in sources {
            world.set_source_enabled(s, on);
        }
        if on {
            self.off.remove(&level);
        } else {
            self.off.insert(level);
        }
        true
    }

    /// One play step: the streamer's changes, from the view at `eye` and the world's level requests so far.
    pub fn update(&mut self, world: &mut CollisionWorld, dt: f64, eye: [f64; 3], requests: &[crate::streaming::KismetAction]) {
        let Some(streamer) = self.streamer.as_mut() else { return };
        for (level, _, shown) in streamer.update(dt, eye, requests) {
            if self.set(world, level, shown) {
                if shown {
                    self.stats.shown += 1;
                } else {
                    self.stats.hidden += 1;
                }
            }
        }
    }

    pub fn stats(&self) -> LevelStats {
        self.stats
    }

    pub fn summary(&self) -> String {
        let s = self.stats;
        format!(
            "level collision (hidden levels, UNVERIFIED): {} levels hidden at start lost {} placements' collision; {} \
             switched on and {} off by streaming in play; {} levels off now",
            s.levels_off_at_start,
            s.sources_off_at_start,
            s.shown,
            s.hidden,
            self.off.len()
        )
    }
}

#[cfg(test)]
mod tests;
