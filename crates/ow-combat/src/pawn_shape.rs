//! Lane R6-DAMAGE (BL2_MMO fork, AI-assisted, Claude Code). The line test of a pawn's collision cylinder, for the
//! play mode's hits on world pawns. Decision: `docs/decisions/2026-12/2026-12-09-*-play-hits-reach-the-world-pawns*`.
//!
//! **The shape.** A pawn's `CylinderComponent` is an upright cylinder around the pawn's `Location`: its
//! `CollisionRadius` across and its `CollisionHeight` above and below the centre (public UE3: the height is the half
//! height; the play mover's own cylinder reads it the same way). Which of a pawn's primitives a zero-extent line test
//! (a bullet) meets is decided by their `BlockZeroExtent` flags (`docs/verification/NATIVE_LINK7_LINE_CHECK.md`
//! section 4, `ow_world::trace_filter`); the caller reads them and says which shape it tests. This module is the
//! geometry only: pure, no VM.
//!
//! **What is not here.** The skeletal mesh's own line test (its physics asset's bodies, posed), which the line check
//! note outlines and does not read further: the caller labels a pawn whose flags select it.

/// A point or direction, uu (Z up).
pub type V3 = [f64; 3];

/// An upright cylinder: its centre, `CollisionRadius` and `CollisionHeight` (the half height), uu.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cylinder {
    pub centre: V3,
    pub radius: f64,
    pub half_height: f64,
}

/// Where a line enters a cylinder: the distance along the line from its start, and the point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Entry {
    pub distance: f64,
    pub point: V3,
}

/// Numeric margin of the tests (not a game value).
const EPS: f64 = 1e-9;

/// The first point where the line from `start` along the unit direction `dir`, no longer than `length`, meets `c`
/// (side or caps). A start inside the cylinder enters at distance 0. `None` for a miss, a degenerate cylinder (radius
/// or height not positive, or not finite) or a bad line.
pub fn line_entry(start: V3, dir: V3, length: f64, c: &Cylinder) -> Option<Entry> {
    if !(c.radius > 0.0 && c.half_height > 0.0 && c.radius.is_finite() && c.half_height.is_finite()) {
        return None;
    }
    if !(length >= 0.0 && length.is_finite()) || dir.iter().chain(start.iter()).any(|x| !x.is_finite()) {
        return None;
    }
    let (ox, oy, oz) = (start[0] - c.centre[0], start[1] - c.centre[1], start[2] - c.centre[2]);
    let r2 = c.radius * c.radius;
    // The interval of the line inside the infinite cylinder (XY), then inside the slab (Z).
    let (mut lo, mut hi) = (0.0_f64, length);
    let a = dir[0] * dir[0] + dir[1] * dir[1];
    if a < EPS {
        if ox * ox + oy * oy > r2 {
            return None;
        }
    } else {
        let b = ox * dir[0] + oy * dir[1];
        let k = ox * ox + oy * oy - r2;
        let disc = b * b - a * k;
        if disc < 0.0 {
            return None;
        }
        let root = ow_core::num::sqrt_f64(disc);
        lo = lo.max((-b - root) / a);
        hi = hi.min((-b + root) / a);
    }
    if dir[2].abs() < EPS {
        if oz.abs() > c.half_height {
            return None;
        }
    } else {
        let t1 = (-c.half_height - oz) / dir[2];
        let t2 = (c.half_height - oz) / dir[2];
        lo = lo.max(t1.min(t2));
        hi = hi.min(t1.max(t2));
    }
    if lo > hi + EPS {
        return None;
    }
    let t = lo.max(0.0);
    Some(Entry { distance: t, point: [start[0] + dir[0] * t, start[1] + dir[1] * t, start[2] + dir[2] * t] })
}

/// The nearest of `cylinders` (each with the caller's key) the line meets before `length`: its key and entry. Ties
/// keep the first in order.
pub fn nearest<K: Copy>(start: V3, dir: V3, length: f64, cylinders: &[(K, Cylinder)]) -> Option<(K, Entry)> {
    let mut best: Option<(K, Entry)> = None;
    for (k, c) in cylinders {
        if let Some(e) = line_entry(start, dir, length, c)
            && best.is_none_or(|(_, b)| e.distance < b.distance)
        {
            best = Some((*k, e));
        }
    }
    best
}

#[cfg(test)]
#[path = "pawn_shape_tests.rs"]
mod tests;
