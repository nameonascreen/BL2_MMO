//! Owner: lane R2-UPSTREAM (BL2_MMO fork). The mouse-look fallback for remote and virtual desktops, ported from
//! upstream BL2_ReBased commit 82a2c6ab (AI-assisted there; ported here AI-assisted, Claude Code): absolute
//! `CursorMoved` positions become relative turns when the platform sends no raw `DeviceEvent::MouseMotion`, with the
//! cursor warped back to the centre when it nears an edge. Thresholds are upstream's host choices (UNVERIFIED in game:
//! the game reads raw input).

use std::time::{Duration, Instant};

/// How long after a raw `DeviceEvent::MouseMotion` event absolute `CursorMoved` deltas stay suppressed so local
/// hardware mice using Raw Input never double-count.
const RAW_MOTION_SUPPRESS: Duration = Duration::from_millis(100);
/// Maximum pixel distance from the requested recenter target that counts as the synthetic warp-back event.
const RECENTER_TOLERANCE_PX: f64 = 2.0;
/// Maximum single-event cursor delta accepted by [`CursorFallback`], guarding against stale jumps.
const MAX_CURSOR_JUMP_PX: f64 = 500.0;
/// Minimum drawable width and height (physical pixels) required before edge-recentering activates.
const MIN_RECENTER_WINDOW_PX: u32 = 64;

/// How long a pending `set_cursor_position` recenter stays armed before expiring (in case a remote desktop ignores it).
const RECENTER_TIMEOUT: Duration = Duration::from_millis(150);

/// Pure state machine converting absolute `WindowEvent::CursorMoved` positions into relative mouse-look deltas when
/// the platform emits no raw `DeviceEvent::MouseMotion` (e.g. RDP, Virtual Desktop, Parsec, Sunshine/Moonlight).
#[derive(Debug, Default)]
pub(crate) struct CursorFallback {
    last_raw_motion: Option<Instant>,
    last_cursor: Option<(f64, f64)>,
    pending_recenter: Option<((f64, f64), Instant)>,
}

impl CursorFallback {
    /// Notes that a non-zero raw `DeviceEvent::MouseMotion` arrived at `now`, suppressing cursor fallback deltas so
    /// physical mice never double-count.
    pub(crate) fn note_raw_motion(&mut self, now: Instant) {
        self.last_raw_motion = Some(now);
        self.last_cursor = None;
        self.pending_recenter = None;
    }

    /// Clears cursor history and any pending recenter target (on ungrab, focus loss, resize, or grab transition) so
    /// re-grabbing never snaps the view.
    pub(crate) fn reset(&mut self) {
        self.last_cursor = None;
        self.pending_recenter = None;
    }

    /// Clears only a pending recenter target (e.g. if `window.set_cursor_position` returned `Err`).
    pub(crate) fn clear_recenter(&mut self) {
        self.pending_recenter = None;
    }

    /// Consumes a `WindowEvent::CursorMoved` position in physical pixels and returns `(delta_opt, recenter_pos_opt)`.
    ///
    /// `allow_recenter` is true when the cursor is grabbed/hidden and false during visible ungrabbed RMB drag-look.
    pub(crate) fn on_cursor_moved(
        &mut self,
        now: Instant,
        pos: (f64, f64),
        window_size: (u32, u32),
        look_active: bool,
        allow_recenter: bool,
    ) -> (Option<(f64, f64)>, Option<(f64, f64)>) {
        if !look_active || !pos.0.is_finite() || !pos.1.is_finite() {
            self.reset();
            return (None, None);
        }
        if self
            .last_raw_motion
            .is_some_and(|last| now.saturating_duration_since(last) <= RAW_MOTION_SUPPRESS)
        {
            self.last_cursor = None;
            self.pending_recenter = None;
            return (None, None);
        }
        // Expire stale pending recenter if the remote desktop ignored set_cursor_position.
        if let Some((_, issued)) = self.pending_recenter
            && now.saturating_duration_since(issued) > RECENTER_TIMEOUT
        {
            self.pending_recenter = None;
        }
        // Detect both exact synthetic warp-back (<= 2 px) and Windows-coalesced WM_MOUSEMOVE warps (closer to the
        // recenter target than to the pre-warp edge position), preventing a ~320-480 px reverse camera snap.
        if let Some((target, _)) = self.pending_recenter {
            let dt_x = pos.0 - target.0;
            let dt_y = pos.1 - target.1;
            let exact_hit = dt_x.abs() <= RECENTER_TOLERANCE_PX && dt_y.abs() <= RECENTER_TOLERANCE_PX;
            let coalesced_warp = self.last_cursor.is_some_and(|prev| {
                let d_target_sq = dt_x * dt_x + dt_y * dt_y;
                let dp_x = pos.0 - prev.0;
                let dp_y = pos.1 - prev.1;
                let d_prev_sq = dp_x * dp_x + dp_y * dp_y;
                d_target_sq < d_prev_sq
            });
            if exact_hit || coalesced_warp {
                self.pending_recenter = None;
                self.last_cursor = Some(pos);
                let residual = if !exact_hit
                    && dt_x.is_finite()
                    && dt_y.is_finite()
                    && dt_x.abs() <= MAX_CURSOR_JUMP_PX
                    && dt_y.abs() <= MAX_CURSOR_JUMP_PX
                {
                    Some((dt_x, dt_y))
                } else {
                    None
                };
                return (residual, None);
            }
        }
        let delta = self.last_cursor.and_then(|prev| {
            let dx = pos.0 - prev.0;
            let dy = pos.1 - prev.1;
            if dx.is_finite()
                && dy.is_finite()
                && (dx != 0.0 || dy != 0.0)
                && dx.abs() <= MAX_CURSOR_JUMP_PX
                && dy.abs() <= MAX_CURSOR_JUMP_PX
            {
                Some((dx, dy))
            } else {
                None
            }
        });
        self.last_cursor = Some(pos);
        let recenter = if allow_recenter
            && window_size.0 >= MIN_RECENTER_WINDOW_PX
            && window_size.1 >= MIN_RECENTER_WINDOW_PX
            && (delta.is_some() || self.pending_recenter.is_none())
        {
            let w = f64::from(window_size.0);
            let h = f64::from(window_size.1);
            let cx = w * 0.5;
            let cy = h * 0.5;
            if (pos.0 - cx).abs() > w * 0.25 || (pos.1 - cy).abs() > h * 0.25 {
                let target = (cx, cy);
                self.pending_recenter = Some((target, now));
                Some(target)
            } else {
                None
            }
        } else {
            None
        };
        (delta, recenter)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_fallback_emits_deltas_without_raw_motion() {
        let mut fb = CursorFallback::default();
        let t0 = Instant::now();
        let win = (1280, 720);

        // Ungrabbed cursor moves are ignored.
        assert_eq!(fb.on_cursor_moved(t0, (640.0, 360.0), win, false, false), (None, None));
        assert_eq!(fb.on_cursor_moved(t0, (650.0, 365.0), win, false, false), (None, None));

        // First grabbed move establishes baseline with no delta.
        assert_eq!(fb.on_cursor_moved(t0, (640.0, 360.0), win, true, true), (None, None));
        // Subsequent moves inside the central 50% box emit exact deltas without recentering.
        assert_eq!(fb.on_cursor_moved(t0, (652.5, 355.0), win, true, true), (Some((12.5, -5.0)), None));
        // Duplicate position emits no delta.
        assert_eq!(fb.on_cursor_moved(t0, (652.5, 355.0), win, true, true), (None, None));
        // Bogus jump > 500 px in a single event is rejected as stale.
        assert_eq!(fb.on_cursor_moved(t0, (1200.0, 355.0), win, true, true), (None, Some((640.0, 360.0))));
        // Non-finite position resets cleanly.
        assert_eq!(fb.on_cursor_moved(t0, (f64::NAN, 360.0), win, true, true), (None, None));
        assert_eq!(fb.on_cursor_moved(t0, (600.0, 360.0), win, true, true), (None, None));
        assert_eq!(fb.on_cursor_moved(t0, (605.0, 362.0), win, true, true), (Some((5.0, 2.0)), None));
    }

    #[test]
    fn cursor_fallback_suppresses_deltas_during_raw_motion() {
        let mut fb = CursorFallback::default();
        let t0 = Instant::now();
        let win = (1280, 720);

        fb.note_raw_motion(t0);
        // Raw input is active within 100 ms: CursorMoved must never double-count or recenter.
        assert_eq!(fb.on_cursor_moved(t0 + Duration::from_millis(10), (640.0, 360.0), win, true, true), (None, None));
        assert_eq!(fb.on_cursor_moved(t0 + Duration::from_millis(50), (980.0, 360.0), win, true, true), (None, None));
        assert_eq!(fb.on_cursor_moved(t0 + Duration::from_millis(100), (990.0, 360.0), win, true, true), (None, None));

        // Once raw motion has been silent for > 100 ms, first CursorMoved re-seeds cleanly (zero double-count),
        // then subsequent moves emit deltas.
        let t_after = t0 + Duration::from_millis(150);
        assert_eq!(fb.on_cursor_moved(t_after, (1000.0, 360.0), win, true, true), (None, Some((640.0, 360.0))));
        fb.clear_recenter();
        assert_eq!(fb.on_cursor_moved(t_after, (1010.0, 360.0), win, true, true), (Some((10.0, 0.0)), Some((640.0, 360.0))));
    }

    #[test]
    fn cursor_fallback_recenters_outside_central_box_and_handles_coalesced_warp() {
        let mut fb = CursorFallback::default();
        let t0 = Instant::now();
        let win = (1280, 720); // central 50% box: x in [320, 960], y in [180, 540], center (640, 360)

        assert_eq!(fb.on_cursor_moved(t0, (950.0, 360.0), win, true, true), (None, None));
        // Still on the boundary (|960 - 640| == 320 == w * 0.25): no recenter yet.
        assert_eq!(fb.on_cursor_moved(t0, (960.0, 360.0), win, true, true), (Some((10.0, 0.0)), None));
        // Crossing outside central 50% box emits delta and requests recenter to (640, 360).
        assert_eq!(fb.on_cursor_moved(t0, (975.0, 360.0), win, true, true), (Some((15.0, 0.0)), Some((640.0, 360.0))));
        // Synthetic warp-back event within 2 px of center is ignored with zero reverse snap.
        assert_eq!(fb.on_cursor_moved(t0, (641.0, 359.5), win, true, true), (None, None));
        // Next real move from center produces clean forward delta.
        assert_eq!(fb.on_cursor_moved(t0, (656.0, 359.5), win, true, true), (Some((15.0, 0.0)), None));

        // Coalesced WM_MOUSEMOVE landing +8 px past center after warp must emit +8 px (NOT -327 px snap!).
        assert_eq!(fb.on_cursor_moved(t0, (975.0, 360.0), win, true, true), (Some((319.0, 0.5)), Some((640.0, 360.0))));
        assert_eq!(fb.on_cursor_moved(t0, (648.0, 362.0), win, true, true), (Some((8.0, 2.0)), None));

        // Visible ungrabbed RMB drag-look emits deltas without warping the visible cursor.
        let mut drag = CursorFallback::default();
        assert_eq!(drag.on_cursor_moved(t0, (1000.0, 360.0), win, true, false), (None, None));
        assert_eq!(drag.on_cursor_moved(t0, (1012.0, 356.0), win, true, false), (Some((12.0, -4.0)), None));

        // Tiny window (< 64 px) never requests recentering.
        let mut small = CursorFallback::default();
        assert_eq!(small.on_cursor_moved(t0, (10.0, 10.0), (32, 32), true, true), (None, None));
        assert_eq!(small.on_cursor_moved(t0, (30.0, 10.0), (32, 32), true, true), (Some((20.0, 0.0)), None));
    }

    #[test]
    fn cursor_fallback_handles_ignored_recenter_and_timeout_without_eating_moves() {
        let mut fb = CursorFallback::default();
        let t0 = Instant::now();
        let win = (1280, 720);

        assert_eq!(fb.on_cursor_moved(t0, (955.0, 360.0), win, true, true), (None, None));
        assert_eq!(fb.on_cursor_moved(t0, (970.0, 360.0), win, true, true), (Some((15.0, 0.0)), Some((640.0, 360.0))));
        // Remote desktop ignored set_cursor_position; next real move continues from 970 -> 985.
        assert_eq!(fb.on_cursor_moved(t0, (985.0, 360.0), win, true, true), (Some((15.0, 0.0)), Some((640.0, 360.0))));
        // After timeout expires, moving back through center emits its real delta cleanly.
        let t_late = t0 + Duration::from_millis(200);
        assert_eq!(fb.on_cursor_moved(t_late, (640.0, 360.0), win, true, true), (Some((-345.0, 0.0)), None));
    }

    #[test]
    fn cursor_fallback_reset_prevents_snap_after_focus_loss_or_ungrab() {
        let mut fb = CursorFallback::default();
        let t0 = Instant::now();
        let win = (1280, 720);

        assert_eq!(fb.on_cursor_moved(t0, (500.0, 300.0), win, true, true), (None, None));
        assert_eq!(fb.on_cursor_moved(t0, (520.0, 310.0), win, true, true), (Some((20.0, 10.0)), None));
        // Focus loss or ungrab resets cursor history.
        fb.reset();
        // Re-grabbing at a distant cursor position does not snap the camera.
        assert_eq!(fb.on_cursor_moved(t0, (800.0, 400.0), win, true, true), (None, None));
        assert_eq!(fb.on_cursor_moved(t0, (812.0, 396.0), win, true, true), (Some((12.0, -4.0)), None));
    }
}
