//! Lane R7-ENEMY (BL2_MMO fork, AI-assisted, Claude Code). The test enemy (`OW_SPAWN_ENEMY`) in the drawer: its death
//! animation in play, and the enemy itself in `--capture`. Decision: [`RECORD`].
//!
//! **Play.** The world spawns the test enemy before its load summary (`crate::world::damage`), so the summary lists it
//! with its archetype and the drawer loads its look with the placed pawns' (it idles on its own AnimTree, as they do).
//! When a world pawn's death has begun and its script chose a death special move (`WillowPawn.CurrentDeathAnimation`,
//! written by `PlayDeathAnim`; `crate::world::damage::DeathMove`), [`DeathAnimator`] plays that move's clip once on the
//! pawn's own tree, on the move's node (its special-move node when it names none). Ragdoll and tear-off are not ported,
//! so the move is held on its last frame whatever its `EndingCondition` says (a host choice, UNVERIFIED): the body stays
//! where the clip leaves it.
//!
//! **Capture.** The capture runs no world, so nothing spawns: `OW_CAPTURE_ENEMY=<kind or package:archetype>@X,Y,Z,YAW`
//! (uu and degrees, a host input) places the enemy's archetype in the capture's pawns, idling, and an optional
//! `,dead=<special move definition path>` plays that death move from the capture's start, held on its last frame. The
//! death move a gun kill chose is the one play's log names (the `play damage` lines report the state; the world's
//! report names the move), so a capture can show the same pose. A host input, not a game event.

use crate::anim::tree::{Ending, Play};
use crate::world::damage::DeathMove;

/// The decision this module answers to.
pub const RECORD: &str = "docs/decisions/2026-12/2026-12-09-07-the-test-enemy-lives-in-the-world-and-a-gun-kills-it.md";

/// The capture's input (module documentation).
pub const CAPTURE_ENEMY_ENV: &str = "OW_CAPTURE_ENEMY";

/// The capture's world path for the placed test enemy (not an actor path: the capture runs no world).
pub const CAPTURE_PATH: &str = "capture.TestEnemy";

/// The `Play` of a death move: once, at its rate, blended in by its `BlendInTime`, held on its last frame (module
/// documentation).
pub fn death_play(m: &DeathMove) -> Play {
    let mut p = Play::once(m.clip.clone(), m.blend_in.max(0.0), 0.0).with_ending(Ending::Hold);
    p.rate = if m.rate.is_finite() && m.rate > 0.0 { m.rate } else { 1.0 };
    p
}

/// Plays each world pawn's death move once, as its death begins (module documentation).
#[derive(Debug, Default)]
pub struct DeathAnimator {
    /// The world paths whose death move was asked (played or refused), so it is asked once.
    started: Vec<String>,
    pub lines: Vec<String>,
}

impl DeathAnimator {
    /// Follows the world's pawns after a tick.
    pub fn update(&mut self, actors: &[crate::world::PawnActor], layer: &mut super::PawnLayer) {
        for a in actors {
            let Some(m) = &a.vitals.death_move else { continue };
            if self.started.iter().any(|p| p == &a.path) {
                continue;
            }
            self.started.push(a.path.clone());
            if m.clip.is_empty() || m.clip == "None" {
                self.lines.push(format!("death anim {}: {} names no clip (not loaded or empty); the pose is kept", a.path, m.path));
                continue;
            }
            match layer.play_world(&a.path, &m.node, death_play(m)) {
                Ok(node) => self.lines.push(format!(
                    "death anim {}: {} ({}) on {node}, rate {}, held on its last frame (no ragdoll; its ending {})",
                    a.path,
                    m.clip,
                    m.path,
                    ow_core::fmt::fmt_f(f64::from(m.rate), 2),
                    m.ending.as_deref().unwrap_or("not read")
                )),
                Err(e) => self.lines.push(format!("death anim {}: {} not played ({e})", a.path, m.clip)),
            }
        }
    }
}

/// `OW_CAPTURE_ENEMY`, parsed: the archetype path, the placement and the death move's path.
#[derive(Debug, Clone, PartialEq)]
pub struct CaptureEnemy {
    pub archetype: String,
    pub location: [f32; 3],
    pub yaw_degrees: f64,
    pub dead: Option<String>,
}

/// Parses `spec` (module documentation). A kind is one of `ow_combat::run::KINDS`.
pub fn parse_capture(spec: &str) -> Result<CaptureEnemy, String> {
    let bad = || format!("{CAPTURE_ENEMY_ENV}={spec}: expected <kind or package:archetype>@X,Y,Z,YAW[,dead=<move>]");
    let (what, rest) = spec.split_once('@').ok_or_else(bad)?;
    let archetype = match ow_combat::run::KINDS.iter().find(|k| k.0 == what) {
        Some(k) => k.2.to_string(),
        None => what.split_once(':').map(|(_, a)| a.to_string()).ok_or_else(bad)?,
    };
    let mut numbers = Vec::new();
    let mut dead = None;
    for part in rest.split(',') {
        let part = part.trim();
        if let Some(m) = part.strip_prefix("dead=") {
            dead = Some(m.to_string());
        } else {
            numbers.push(part.parse::<f64>().map_err(|_| bad())?);
        }
    }
    let [x, y, z, yaw] = numbers[..] else { return Err(bad()) };
    #[allow(clippy::cast_possible_truncation)]
    Ok(CaptureEnemy { archetype, location: [x as f32, y as f32, z as f32], yaw_degrees: yaw, dead })
}

/// The capture's test enemy, loaded into `loaded` when `OW_CAPTURE_ENEMY` is set; the report lines. Its death move,
/// when asked, is read here and returned to be played once the layer exists ([`play_capture_death`]).
pub fn load_capture(
    defs: &mut ow_defs::DefStore,
    space: &mut ow_object::heap::ObjectSpace,
    scene: &mut crate::scene::Scene,
    loaded: &mut Vec<super::Pawn>,
) -> (Option<DeathMove>, Vec<String>) {
    let Ok(spec) = std::env::var(CAPTURE_ENEMY_ENV) else { return (None, Vec::new()) };
    let e = match parse_capture(&spec) {
        Ok(e) => e,
        Err(why) => return (None, vec![format!("capture test enemy: {why}")]),
    };
    let Some(at) = super::actor_placement(e.location, e.yaw_degrees) else {
        return (None, vec![format!("capture test enemy: {spec}: the placement is not finite")]);
    };
    let mut lines = Vec::new();
    match super::load_archetype(defs, space, scene, CAPTURE_PATH, &e.archetype, &[], at) {
        Ok(p) => {
            lines.push(format!("capture test enemy: {} at {:?} yaw {} ({CAPTURE_ENEMY_ENV}, a host input; no world runs)", e.archetype, e.location, e.yaw_degrees));
            loaded.push(p);
        }
        Err(why) => return (None, vec![format!("capture test enemy: {} not drawn: {why}", e.archetype)]),
    }
    let death = e.dead.as_deref().map(|path| read_move(defs, space, path));
    match &death {
        Some(m) if m.clip.is_empty() => lines.push(format!("capture test enemy: the death move {} did not read", m.path)),
        Some(m) => lines.push(format!("capture test enemy: death move {} clip {}", m.path, m.clip)),
        None => {}
    }
    (death, lines)
}

/// Reads a special move definition's [`DeathMove`] fields through the store (a field that does not read keeps its
/// default; an unknown path gives the path alone).
fn read_move(defs: &mut ow_defs::DefStore, space: &mut ow_object::heap::ObjectSpace, path: &str) -> DeathMove {
    use ow_object::ids::PropAddr;
    use ow_object::value::Value;
    let mut m = DeathMove { path: path.to_string(), rate: 1.0, ..DeathMove::default() };
    let Ok(parsed) = ow_core::ObjectPath::parse(path) else { return m };
    let Ok(Some(o)) = defs.find(space, &parsed) else { return m };
    if defs.ensure_loaded(space, o).is_err() {
        return m;
    }
    // A `SpecialMoveRandom`: the drawer's stand-in pick (`crate::world::damage::random_pick`).
    let o = match crate::world::damage::random_pick(space, o) {
        Some(p) if defs.ensure_loaded(space, p).is_ok() => {
            m.path = format!("{path} -> {}", defs.handle_path(p).filter(|x| !x.is_empty()).unwrap_or_else(|| "its first weighted entry".into()));
            p
        }
        _ => o,
    };
    let read = |n: &str| -> Option<Value> {
        let class = space.heap.get(o).ok()?.class;
        let p = space.prop(class, n)?;
        space.read(o, PropAddr::scalar(p)).ok().cloned()
    };
    if let Some(Value::Name(n)) = read("AnimName") {
        m.clip = space.names.text(n).into_owned();
    }
    if let Some(Value::Name(n)) = read("AnimNodeName") {
        let t = space.names.text(n).into_owned();
        m.node = if t == "None" { String::new() } else { t };
    }
    if let Some(Value::Float(r)) = read("PlayRate") {
        m.rate = r;
    }
    if let Some(Value::Float(b)) = read("BlendInTime") {
        m.blend_in = b;
    }
    m
}

/// Plays the capture enemy's death move on `layer` (once, after each clock reset); the line.
pub fn play_capture_death(layer: &mut super::PawnLayer, death: &DeathMove) -> String {
    match layer.play_world(CAPTURE_PATH, &death.node, death_play(death)) {
        Ok(node) => format!("capture test enemy: {} on {node}, held on its last frame", death.clip),
        Err(e) => format!("capture test enemy: {} not played ({e})", death.clip),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_spec_reads_a_kind_a_placement_and_a_death_move() {
        let e = parse_capture("adult@10,-20.5,30,90,dead=Pkg.Moves.Death_Front").unwrap();
        assert_eq!(e.location, [10.0, -20.5, 30.0]);
        assert_eq!(e.yaw_degrees, 90.0);
        assert_eq!(e.dead.as_deref(), Some("Pkg.Moves.Death_Front"));
        assert!(!e.archetype.is_empty());
        let e = parse_capture("Pkg_Dynamic:Pkg.Character.Pawn_Toy@1,2,3,0").unwrap();
        assert_eq!(e.archetype, "Pkg.Character.Pawn_Toy");
        assert_eq!(e.dead, None);
        assert!(parse_capture("adult@1,2,3").is_err());
        assert!(parse_capture("adult").is_err());
        assert!(parse_capture("nokind@1,2,3,4").is_err());
    }

    #[test]
    fn a_death_move_is_held_on_its_last_frame() {
        let m = DeathMove { path: "P.M".into(), clip: "Death_A".into(), node: String::new(), rate: 0.0, blend_in: 0.2, ending: Some("SMEC_OnBlendOut".into()) };
        let p = death_play(&m);
        assert_eq!(p.ending, Ending::Hold);
        assert_eq!(p.rate, 1.0);
        assert_eq!(p.clip, "Death_A");
        assert!((p.blend_in - 0.2).abs() < 1e-6);
    }
}
