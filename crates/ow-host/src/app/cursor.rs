//! Owner: lane R2-UPSTREAM (BL2_MMO fork). The mouse-look fallback for remote and virtual desktops, ported from
//! upstream BL2_ReBased commit 82a2c6ab (AI-assisted there; ported here AI-assisted, Claude Code): absolute
//! `CursorMoved` positions become relative turns when the platform sends no raw `DeviceEvent::MouseMotion`, with the
//! cursor warped back to the centre when it nears an edge. Thresholds are upstream's host choices (UNVERIFIED in game:
//! the game reads raw input).
//!
//! Lane R8-UPRENDER adds upstream a985dee6 (AI-assisted there, Antigravity / Gemini 4 Neon): `winit` 0.30.13 on
//! Windows forwards `MOUSE_MOVE_ABSOLUTE` raw packets (`0..=65535` desktop coordinates, sent by Virtual Desktop, RDP
//! and Parsec) as relative `DeviceEvent::MouseMotion`, which pinned the view straight down.
//! [`CursorFallback::on_raw_motion`] latches such a device and ignores it (the `CursorMoved` fallback takes over),
//! rejects single raw spikes, and the coalesced warp-back test only fires near the recentre target. Thresholds are
//! upstream's host choices, UNVERIFIED.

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
/// Lane R8-UPRENDER (upstream a985dee6): the largest distance from the recentre target at which a `CursorMoved` can
/// count as a coalesced warp-back rather than a real move.
const MAX_COALESCED_WARP_RADIUS_PX: f64 = 128.0;
/// Lane R8-UPRENDER: the largest single raw packet taken as relative motion; larger spikes are dropped.
const MAX_RAW_MOUSE_DELTA_PX: f64 = 400.0;
/// Lane R8-UPRENDER: a non-negative raw packet this large on either axis is the `MOUSE_MOVE_ABSOLUTE` signature.
const ABSOLUTE_RAW_DETECT_PX: f64 = 1000.0;
/// Lane R8-UPRENDER: at most this many absolute-pointer devices are remembered.
const MAX_IGNORED_RAW_DEVICES: usize = 32;

/// Pure state machine converting absolute `WindowEvent::CursorMoved` positions into relative mouse-look deltas when
/// the platform emits no raw `DeviceEvent::MouseMotion` (e.g. RDP, Virtual Desktop, Parsec, Sunshine/Moonlight).
#[derive(Debug)]
pub(crate) struct CursorFallback<D = winit::event::DeviceId> {
    last_raw_motion: Option<Instant>,
    last_cursor: Option<(f64, f64)>,
    pending_recenter: Option<((f64, f64), Instant)>,
    /// Lane R8-UPRENDER: raw devices latched as absolute pointers, and whether that was printed.
    ignored_raw_devices: Vec<D>,
    absolute_raw_logged: bool,
}

impl<D> Default for CursorFallback<D> {
    fn default() -> Self {
        Self {
            last_raw_motion: None,
            last_cursor: None,
            pending_recenter: None,
            ignored_raw_devices: Vec::new(),
            absolute_raw_logged: false,
        }
    }
}

impl<D: PartialEq> CursorFallback<D> {
    /// Lane R8-UPRENDER (upstream a985dee6): filters a raw `DeviceEvent::MouseMotion` packet from `device`: `None` for
    /// a zero or non-finite packet, a packet from a latched absolute-pointer device, a new `MOUSE_MOVE_ABSOLUTE`
    /// packet (latching its device and ending the raw-motion suppression), or a spike; else notes raw motion and
    /// gives the delta back.
    pub(crate) fn on_raw_motion(&mut self, device: D, now: Instant, delta: (f64, f64)) -> Option<(f64, f64)> {
        if !delta.0.is_finite() || !delta.1.is_finite() || (delta.0 == 0.0 && delta.1 == 0.0) {
            return None;
        }
        if self.ignored_raw_devices.iter().any(|d| d == &device) {
            return None;
        }
        if delta.0 >= 0.0 && delta.1 >= 0.0 && (delta.0 >= ABSOLUTE_RAW_DETECT_PX || delta.1 >= ABSOLUTE_RAW_DETECT_PX)
        {
            if self.ignored_raw_devices.len() < MAX_IGNORED_RAW_DEVICES {
                self.ignored_raw_devices.push(device);
            }
            self.last_raw_motion = None;
            return None;
        }
        if delta.0.abs() > MAX_RAW_MOUSE_DELTA_PX || delta.1.abs() > MAX_RAW_MOUSE_DELTA_PX {
            return None;
        }
        self.note_raw_motion(now);
        Some(delta)
    }

    /// Lane R8-UPRENDER: `true` once, the first time a device is latched as an absolute pointer.
    pub(crate) fn take_absolute_raw_log(&mut self) -> bool {
        if !self.ignored_raw_devices.is_empty() && !self.absolute_raw_logged {
            self.absolute_raw_logged = true;
            true
        } else {
            false
        }
    }
}

impl<D> CursorFallback<D> {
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
                // Lane R8-UPRENDER (upstream a985dee6): only near the target.
                d_target_sq <= MAX_COALESCED_WARP_RADIUS_PX * MAX_COALESCED_WARP_RADIUS_PX && d_target_sq < d_prev_sq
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
        let mut fb = CursorFallback::<u32>::default();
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
        let mut fb = CursorFallback::<u32>::default();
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
        let mut fb = CursorFallback::<u32>::default();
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
        let mut drag = CursorFallback::<u32>::default();
        assert_eq!(drag.on_cursor_moved(t0, (1000.0, 360.0), win, true, false), (None, None));
        assert_eq!(drag.on_cursor_moved(t0, (1012.0, 356.0), win, true, false), (Some((12.0, -4.0)), None));

        // Tiny window (< 64 px) never requests recentering.
        let mut small = CursorFallback::<u32>::default();
        assert_eq!(small.on_cursor_moved(t0, (10.0, 10.0), (32, 32), true, true), (None, None));
        assert_eq!(small.on_cursor_moved(t0, (30.0, 10.0), (32, 32), true, true), (Some((20.0, 0.0)), None));
    }

    #[test]
    fn cursor_fallback_handles_ignored_recenter_and_timeout_without_eating_moves() {
        let mut fb = CursorFallback::<u32>::default();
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
        let mut fb = CursorFallback::<u32>::default();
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

    // Lane R8-UPRENDER: upstream a985dee6's tests.
    #[test]
    fn absolute_raw_mouse_motion_is_ignored_and_allows_cursor_fallback() {
        let mut fb = CursorFallback::<u32>::default();
        let t0 = Instant::now();
        let win = (1280, 720);

        // Win32 MOUSE_MOVE_ABSOLUTE (0..=65535) packet is rejected and latches device 1.
        assert_eq!(fb.on_raw_motion(1, t0, (32768.0, 32768.0)), None);
        assert!(fb.take_absolute_raw_log());
        assert!(!fb.take_absolute_raw_log());

        // Subsequent small packets from the latched device stay rejected without suppressing fallback.
        assert_eq!(fb.on_raw_motion(1, t0, (15.0, 20.0)), None);

        // CursorMoved fallback immediately emits accurate deltas with zero suppression.
        assert_eq!(fb.on_cursor_moved(t0, (640.0, 360.0), win, true, true), (None, None));
        assert_eq!(fb.on_cursor_moved(t0, (658.0, 351.0), win, true, true), (Some((18.0, -9.0)), None));

        // Even if a prior small packet armed raw-motion suppression, latching clears last_raw_motion immediately.
        let mut fb2 = CursorFallback::<u32>::default();
        assert_eq!(fb2.on_raw_motion(1, t0, (5.0, 5.0)), Some((5.0, 5.0)));
        assert_eq!(fb2.on_raw_motion(1, t0, (32768.0, 32768.0)), None);
        assert_eq!(fb2.on_cursor_moved(t0, (640.0, 360.0), win, true, true), (None, None));
        assert_eq!(fb2.on_cursor_moved(t0, (650.0, 364.0), win, true, true), (Some((10.0, 4.0)), None));
    }

    #[test]
    fn physical_mouse_device_still_works_alongside_ignored_absolute_device() {
        let mut fb = CursorFallback::<u32>::default();
        let t0 = Instant::now();
        let win = (1280, 720);

        // Latch device 1 as an absolute pointer.
        assert_eq!(fb.on_raw_motion(1, t0, (32768.0, 32768.0)), None);
        // Physical mouse (device 2) still passes through and suppresses CursorMoved for 100 ms.
        assert_eq!(fb.on_raw_motion(2, t0, (-8.0, 5.0)), Some((-8.0, 5.0)));
        // Further packets from ignored device 1 do not clear device 2's suppression.
        assert_eq!(fb.on_raw_motion(1, t0 + Duration::from_millis(5), (32770.0, 32770.0)), None);
        assert_eq!(fb.on_cursor_moved(t0 + Duration::from_millis(10), (640.0, 360.0), win, true, true), (None, None));
        assert_eq!(fb.on_cursor_moved(t0 + Duration::from_millis(100), (660.0, 360.0), win, true, true), (None, None));
    }

    #[test]
    fn raw_mouse_spike_above_cap_is_rejected_without_suppressing_fallback() {
        let mut fb = CursorFallback::<u32>::default();
        let t0 = Instant::now();
        let win = (1280, 720);

        // Non-finite and zero packets are rejected cleanly.
        assert_eq!(fb.on_raw_motion(1, t0, (f64::NAN, 1.0)), None);
        assert_eq!(fb.on_raw_motion(1, t0, (0.0, 0.0)), None);
        // Negative-signed large spike > 400 px is rejected without latching device 1 or suppressing fallback.
        assert_eq!(fb.on_raw_motion(1, t0, (-600.0, 600.0)), None);
        assert!(!fb.take_absolute_raw_log());
        assert_eq!(fb.on_cursor_moved(t0, (640.0, 360.0), win, true, true), (None, None));
        assert_eq!(fb.on_cursor_moved(t0, (652.0, 354.0), win, true, true), (Some((12.0, -6.0)), None));
        // Device 1 was not latched, so subsequent normal relative motion still succeeds.
        assert_eq!(fb.on_raw_motion(1, t0, (10.0, -6.0)), Some((10.0, -6.0)));
    }

    #[test]
    fn coalesced_warp_ignores_far_real_move_when_recenter_ignored() {
        let mut fb = CursorFallback::<u32>::default();
        let t0 = Instant::now();
        let win = (1280, 720); // center (640, 360)

        assert_eq!(fb.on_cursor_moved(t0, (960.0, 360.0), win, true, true), (None, None));
        assert_eq!(fb.on_cursor_moved(t0, (975.0, 360.0), win, true, true), (Some((15.0, 0.0)), Some((640.0, 360.0))));
        // Remote desktop ignored SetCursorPos; moving left from (975, 360) to (780, 360) is 140 px from center
        // (> 128 px MAX_COALESCED_WARP_RADIUS_PX), so it must emit real delta (-195, 0), NOT inverted (+140, 0).
        let t1 = t0 + Duration::from_millis(16);
        assert_eq!(fb.on_cursor_moved(t1, (780.0, 360.0), win, true, true), (Some((-195.0, 0.0)), None));
    }
}
