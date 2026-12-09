//! Lane R5-MELEE-GRENADE (BL2_MMO fork, AI-assisted, Claude Code). The geometry of the player's melee hit and of a
//! thrown grenade's contact, as pure functions the host's play mode calls (`ow-host` `melee.rs`, `grenade.rs`).
//!
//! **Tools.** bl-sdk live reads and REA are not installed on this machine: nothing here was read from the running
//! game or decoded with REA, and nothing stands in for them. Each rule names the record it is written from.
//!
//! - [`cone_target`]: the **cone trace** of `MeleeDefinition.MeleeAttack`, own-words note
//!   `docs/verification/NATIVE_AI_MELEE.md` ("MeleeDefinition.MeleeAttack", "Cone trace", **low confidence** in the
//!   note; the bullymong definitions use the radius volume, not this path). The player's melee definition sets
//!   `bUseTargetCone` and not `bUseDamageRadius`, so this is the path a player's swing takes. UNVERIFIED in the game.
//! - [`melee_origin`]: the trace source shifted by `HitStartOffset` in the attacker's rotated frame (the note's
//!   "Radius volume", first point, which the cone trace shares: "from the offset origin"). UNVERIFIED.
//! - [`knockback_momentum`]: the note's "Hit application": the horizontal unit direction from the attacker to the
//!   victim times `Knockback` times 100000 (medium-low in the note; the direction and the factor were confirmed live
//!   for an adult bullymong's radius melee, lane L8, not for a player's cone melee). UNVERIFIED for the player.
//! - [`bounce`]: `ProjectileBehavior_Bounce` (native, not read): the velocity reflected about the hit normal, then
//!   scaled by the behaviour's elasticity. The live frag throws of `docs/verification/WEAPON_PROJECTILES.md` section
//!   14 saw the speed fall to about the elasticity's share at each contact (x 0.2 off a target, x about 0.4 off the
//!   terrain); the reflection itself is the host's reading, UNVERIFIED.

/// A world-frame vector in uu (Z up).
pub type V3 = [f64; 3];

/// The record of the cone trace and the hit application.
pub const RECORD: &str = "docs/verification/NATIVE_AI_MELEE.md";

/// The knockback factor of the note's hit application (momentum = direction x `Knockback` x this).
pub const KNOCKBACK_SCALE: f64 = 100_000.0;

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn length(a: V3) -> f64 {
    ow_core::num::sqrt_f64(dot(a, a))
}

fn unit(a: V3) -> Option<V3> {
    let l = length(a);
    (l > 1e-9 && l.is_finite()).then(|| [a[0] / l, a[1] / l, a[2] / l])
}

/// The melee trace's origin: `source` plus `offset` (`HitStartOffset`: X forward, Y right, Z up) along the
/// attacker's `axes` (forward, right, up; unit vectors).
pub fn melee_origin(source: V3, axes: [V3; 3], offset: V3) -> V3 {
    let mut o = source;
    for (axis, k) in axes.iter().zip(offset) {
        for i in 0..3 {
            o[i] += axis[i] * k;
        }
    }
    o
}

/// One candidate of the cone trace: its index in the caller's list and its location.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Candidate {
    pub index: usize,
    pub location: V3,
}

/// Why a candidate was not chosen, for the caller's report.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rejected {
    /// Farther than `TraceDistance` from the origin (3D distance, UNVERIFIED: the note says "within TraceDistance").
    TooFar,
    /// Its direction's dot with the forward vector is below cos(`ConeAngle`).
    OutsideCone,
    /// The line from the origin to it is blocked (the caller's test).
    Blocked,
}

/// The cone trace's choice (module documentation): among `candidates` within `trace_distance` of `origin` whose
/// direction from it has a dot with `forward` (unit) of at least cos(`cone_angle_deg`) — the angle used as it is,
/// not halved, as the note reads the cone path — and whose line is clear (`clear(index)`), the one with the greatest
/// dot; on equal dots the first in the list. Returns the choice and each rejection.
pub fn cone_target(
    origin: V3,
    forward: V3,
    candidates: &[Candidate],
    trace_distance: f64,
    cone_angle_deg: f64,
    mut clear: impl FnMut(usize) -> bool,
) -> (Option<usize>, Vec<(usize, Rejected)>) {
    let min_dot = ow_core::num::cos_f64(cone_angle_deg.to_radians());
    let mut best: Option<(usize, f64)> = None;
    let mut rejected = Vec::new();
    for c in candidates {
        let to = sub(c.location, origin);
        if length(to) > trace_distance {
            rejected.push((c.index, Rejected::TooFar));
            continue;
        }
        let d = unit(to).map_or(1.0, |u| dot(u, forward));
        if d < min_dot {
            rejected.push((c.index, Rejected::OutsideCone));
            continue;
        }
        if !clear(c.index) {
            rejected.push((c.index, Rejected::Blocked));
            continue;
        }
        if best.is_none_or(|(_, b)| d > b) {
            best = Some((c.index, d));
        }
    }
    (best.map(|(i, _)| i), rejected)
}

/// The note's knockback momentum: the horizontal unit direction from `attacker` to `victim` (height zero) times
/// `knockback` times [`KNOCKBACK_SCALE`]; zero when the two stand on one vertical line.
pub fn knockback_momentum(attacker: V3, victim: V3, knockback: f64) -> V3 {
    let flat = [victim[0] - attacker[0], victim[1] - attacker[1], 0.0];
    match unit(flat) {
        Some(u) => [u[0] * knockback * KNOCKBACK_SCALE, u[1] * knockback * KNOCKBACK_SCALE, 0.0],
        None => [0.0; 3],
    }
}

/// A contact's new velocity (module documentation): `velocity` reflected about `normal` (unit), times `elasticity`.
pub fn bounce(velocity: V3, normal: V3, elasticity: f64) -> V3 {
    let n = unit(normal).unwrap_or([0.0, 0.0, 1.0]);
    let k = 2.0 * dot(velocity, n);
    [
        (velocity[0] - k * n[0]) * elasticity,
        (velocity[1] - k * n[1]) * elasticity,
        (velocity[2] - k * n[2]) * elasticity,
    ]
}

/// The speed of `v`, uu/s.
pub fn speed(v: V3) -> f64 {
    length(v)
}

#[cfg(test)]
#[path = "melee_cone_tests.rs"]
mod tests;
