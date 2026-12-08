//! BL2_MMO fork (AI-assisted, Claude Code; decision 2026-12-07 "play-mode frame profiler"): where a play-mode frame's
//! time goes.
//!
//! Named CPU scopes ([`scope`]) add their wall time to a per-stage total for the current frame; [`count`] records
//! per-frame quantities (simulation steps, lights, particles); [`gpu_frame`] records the GPU's own frame time from
//! timestamp queries (`crate::gpu`, where the adapter supports them). [`frame_end`] closes a frame and, every
//! [`WINDOW`], prints one summary line: frames per second, average and worst frame, the GPU frame, and the stages
//! that took most of the window's time. [`report`] prints the whole run's table once at the end.
//!
//! Scopes nest (a stage inside another counts in both), so the table shows totals, not exclusive time; the frame line
//! is wall time between [`frame_begin`] calls. It is off unless [`enable`] is called (the play mode does), and costs
//! two `Instant::now()` calls and a short linear lookup per scope when on. Host tooling: nothing here is the game's.
//!
//! All state is thread-local: the play loop runs on one thread.

use std::cell::RefCell;
use std::time::{Duration, Instant};

/// How often a summary line is printed.
pub const WINDOW: Duration = Duration::from_secs(5);

#[derive(Default, Clone)]
struct Stage {
    name: &'static str,
    /// This frame's time so far.
    frame: Duration,
    /// Summed over the window and the run; frames the stage ran in.
    window: Duration,
    window_worst: Duration,
    window_frames: u64,
    run: Duration,
    run_worst: Duration,
    run_frames: u64,
}

#[derive(Default, Clone)]
struct Count {
    name: &'static str,
    frame: u64,
    window: u64,
    window_max: u64,
    run: u64,
    run_max: u64,
}

#[derive(Default)]
struct Profiler {
    enabled: bool,
    stages: Vec<Stage>,
    counts: Vec<Count>,
    frame_start: Option<Instant>,
    window_start: Option<Instant>,
    window_frames: u64,
    window_total: Duration,
    window_worst: Duration,
    run_frames: u64,
    run_total: Duration,
    run_worst: Duration,
    gpu_window: Vec<f64>,
    gpu_run_total: f64,
    gpu_run_worst: f64,
    gpu_run_samples: u64,
    gpu_note: Option<String>,
}

thread_local! {
    static PROFILER: RefCell<Profiler> = RefCell::new(Profiler::default());
}

/// Turns the profiler on for this thread.
pub fn enable() {
    PROFILER.with(|p| p.borrow_mut().enabled = true);
}

/// Whether it is on.
pub fn enabled() -> bool {
    PROFILER.with(|p| p.borrow().enabled)
}

/// Why GPU frame times are missing (printed with the summaries).
pub fn gpu_note(note: impl Into<String>) {
    let note = note.into();
    PROFILER.with(|p| p.borrow_mut().gpu_note = Some(note));
}

/// A timed scope: its wall time is added to `name` when it drops.
pub struct Scope {
    name: &'static str,
    start: Option<Instant>,
}

impl Drop for Scope {
    fn drop(&mut self) {
        if let Some(start) = self.start {
            let took = start.elapsed();
            PROFILER.with(|p| {
                let mut p = p.borrow_mut();
                let i = stage_index(&mut p, self.name);
                p.stages[i].frame += took;
            });
        }
    }
}

/// Starts a scope named `name` (a no-op when the profiler is off).
pub fn scope(name: &'static str) -> Scope {
    let start = enabled().then(Instant::now);
    Scope { name, start }
}

/// Adds `took` to this frame's `name` stage (time measured elsewhere, such as the world thread's).
pub fn add(name: &'static str, took: Duration) {
    PROFILER.with(|p| {
        let mut p = p.borrow_mut();
        if p.enabled {
            let i = stage_index(&mut p, name);
            p.stages[i].frame += took;
        }
    });
}

/// Adds `n` to this frame's `name` count.
pub fn count(name: &'static str, n: u64) {
    PROFILER.with(|p| {
        let mut p = p.borrow_mut();
        if !p.enabled {
            return;
        }
        let i = match p.counts.iter().position(|c| c.name == name) {
            Some(i) => i,
            None => {
                p.counts.push(Count { name, ..Count::default() });
                p.counts.len() - 1
            }
        };
        p.counts[i].frame += n;
    });
}

/// One GPU frame time in milliseconds (from timestamp queries, a frame or two late).
pub fn gpu_frame(ms: f64) {
    PROFILER.with(|p| {
        let mut p = p.borrow_mut();
        if p.enabled && ms.is_finite() && ms >= 0.0 {
            p.gpu_window.push(ms);
            p.gpu_run_total += ms;
            p.gpu_run_worst = p.gpu_run_worst.max(ms);
            p.gpu_run_samples += 1;
        }
    });
}

fn stage_index(p: &mut Profiler, name: &'static str) -> usize {
    match p.stages.iter().position(|s| s.name == name) {
        Some(i) => i,
        None => {
            p.stages.push(Stage { name, ..Stage::default() });
            p.stages.len() - 1
        }
    }
}

/// Marks the start of a frame; the previous frame (if any) ends here.
pub fn frame_begin() {
    let line = PROFILER.with(|p| {
        let mut p = p.borrow_mut();
        if !p.enabled {
            return None;
        }
        let now = Instant::now();
        let mut line = None;
        if let Some(start) = p.frame_start {
            let frame = now.duration_since(start);
            close_frame(&mut p, frame);
            let window_start = *p.window_start.get_or_insert(start);
            if now.duration_since(window_start) >= WINDOW {
                line = Some(summary(&p, now.duration_since(window_start)));
                reset_window(&mut p, now);
            }
        }
        p.frame_start = Some(now);
        p.window_start.get_or_insert(now);
        line
    });
    if let Some(line) = line {
        println!("{line}");
    }
}

fn close_frame(p: &mut Profiler, frame: Duration) {
    p.window_frames += 1;
    p.window_total += frame;
    p.window_worst = p.window_worst.max(frame);
    p.run_frames += 1;
    p.run_total += frame;
    p.run_worst = p.run_worst.max(frame);
    for s in &mut p.stages {
        if s.frame > Duration::ZERO {
            s.window += s.frame;
            s.window_worst = s.window_worst.max(s.frame);
            s.window_frames += 1;
            s.run += s.frame;
            s.run_worst = s.run_worst.max(s.frame);
            s.run_frames += 1;
        }
        s.frame = Duration::ZERO;
    }
    for c in &mut p.counts {
        c.window += c.frame;
        c.window_max = c.window_max.max(c.frame);
        c.run += c.frame;
        c.run_max = c.run_max.max(c.frame);
        c.frame = 0;
    }
}

fn reset_window(p: &mut Profiler, now: Instant) {
    p.window_start = Some(now);
    p.window_frames = 0;
    p.window_total = Duration::ZERO;
    p.window_worst = Duration::ZERO;
    p.gpu_window.clear();
    for s in &mut p.stages {
        s.window = Duration::ZERO;
        s.window_worst = Duration::ZERO;
        s.window_frames = 0;
    }
    for c in &mut p.counts {
        c.window = 0;
        c.window_max = 0;
    }
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

fn summary(p: &Profiler, span: Duration) -> String {
    let frames = p.window_frames.max(1);
    let fps = p.window_frames as f64 / span.as_secs_f64().max(1e-9);
    let avg = ms(p.window_total) / frames as f64;
    let gpu = if p.gpu_window.is_empty() {
        format!("gpu n/a ({})", p.gpu_note.as_deref().unwrap_or("no samples yet"))
    } else {
        let n = p.gpu_window.len() as f64;
        let worst = p.gpu_window.iter().copied().fold(0.0, f64::max);
        format!("gpu avg {:.2} ms worst {:.2} ms", p.gpu_window.iter().sum::<f64>() / n, worst)
    };
    let mut stages: Vec<&Stage> = p.stages.iter().filter(|s| s.window > Duration::ZERO).collect();
    stages.sort_by(|a, b| b.window.cmp(&a.window));
    let top: Vec<String> = stages
        .iter()
        .take(8)
        .map(|s| format!("{} {:.2}/{:.2}", s.name, ms(s.window) / frames as f64, ms(s.window_worst)))
        .collect();
    let counts: Vec<String> = p
        .counts
        .iter()
        .map(|c| format!("{} {:.1}/{}", c.name, c.window as f64 / frames as f64, c.window_max))
        .collect();
    format!(
        "profile: {fps:.1} fps, frame avg {avg:.2} ms worst {:.2} ms, {gpu}; cpu ms per frame avg/worst: {}; counts \
         avg/max: {}",
        ms(p.window_worst),
        top.join(", "),
        counts.join(", ")
    )
}

/// The whole run's table, one line per stage and count (nothing when off or no frame was timed).
pub fn report() -> Vec<String> {
    PROFILER.with(|p| {
        let p = p.borrow();
        if !p.enabled || p.run_frames == 0 {
            return Vec::new();
        }
        let frames = p.run_frames as f64;
        let mut out = vec![format!(
            "profile run: {} frames, frame avg {:.2} ms ({:.1} fps) worst {:.2} ms; gpu {}",
            p.run_frames,
            ms(p.run_total) / frames,
            frames / p.run_total.as_secs_f64().max(1e-9),
            ms(p.run_worst),
            if p.gpu_run_samples == 0 {
                format!("n/a ({})", p.gpu_note.as_deref().unwrap_or("no samples"))
            } else {
                format!(
                    "avg {:.2} ms worst {:.2} ms over {} samples",
                    p.gpu_run_total / p.gpu_run_samples as f64,
                    p.gpu_run_worst,
                    p.gpu_run_samples
                )
            }
        )];
        let mut stages: Vec<&Stage> = p.stages.iter().filter(|s| s.run > Duration::ZERO).collect();
        stages.sort_by(|a, b| b.run.cmp(&a.run));
        for s in stages {
            out.push(format!(
                "profile stage {}: avg {:.3} ms per frame (over all frames), worst {:.3} ms, ran in {} frames",
                s.name,
                ms(s.run) / frames,
                ms(s.run_worst),
                s.run_frames
            ));
        }
        for c in &p.counts {
            out.push(format!("profile count {}: avg {:.2} per frame, max {}", c.name, c.run as f64 / frames, c.run_max));
        }
        out
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scopes_and_counts_add_up_per_frame() {
        enable();
        frame_begin();
        {
            let _a = scope("a");
            std::thread::sleep(Duration::from_millis(2));
        }
        count("n", 3);
        count("n", 2);
        frame_begin();
        let lines = report();
        assert!(lines[0].starts_with("profile run: 1 frames"), "{lines:?}");
        assert!(lines.iter().any(|l| l.starts_with("profile stage a: avg")), "{lines:?}");
        assert!(lines.iter().any(|l| l.contains("profile count n: avg 5.00 per frame, max 5")), "{lines:?}");
    }

    #[test]
    fn a_scope_does_nothing_when_off() {
        // A fresh thread starts disabled.
        std::thread::spawn(|| {
            {
                let _a = scope("x");
            }
            frame_begin();
            frame_begin();
            assert!(report().is_empty());
        })
        .join()
        .unwrap();
    }
}
