## 2026-12-07: Play-mode frame profiler and a stepping time budget

AI-assisted (Claude Code). BL2_MMO fork.

The user reported play mode as far too slow after the visual-parity lanes landed (AMD RX 9070 XT, Vulkan). The
builds were already release builds, so the time is in per-frame work; nothing here could measure it.

What changed (host tooling and one host rule, nothing of the game's):

- `crates/ow-host/src/profile.rs`: named CPU scopes and per-frame counts, on in every play window, off elsewhere.
  Every 5 s a `profile:` line gives fps, average and worst frame, the GPU frame and the stages with the most time
  (average/worst ms per frame); the run's full table is printed with the play summary. Scopes nest, so totals are
  inclusive.
- `gpu.rs`: where the adapter offers `TIMESTAMP_QUERY` and `TIMESTAMP_QUERY_INSIDE_ENCODERS`, a timestamp at the start
  and end of each frame's encoder gives the GPU frame time, read back through a ring of 4 buffers by a
  non-blocking poll (a frame never waits for it). Acquire, CPU encode, submit and present are timed separately.
- Scopes cover the world tick and the player mover, the view model, particles and combat effects, level streaming,
  movers, pawn shadow casters, the frame lighting, pawn animation and light environments, and inside the scene
  encode the shadow map, animated materials, cull and LOD, water, decals, particles, view model and post chain.
- `play.rs`: an interactive run stops stepping the simulation once a frame has spent `STEP_BUDGET` (33 ms) on it,
  and drops the rest of the accumulated time (counted with the existing dropped-steps count), so a slow tick cannot
  slow every later frame. Headless runs keep the fixed 8-step rule and stay deterministic.

Verified: ow-host tests pass; the profiler's own tests. Not verified: anything on the user's machine yet; the next
build carries it and the log will say where the time goes. The budget's value is a host choice.

Edits: second build after the user's first profile (RX 9070 XT, Vulkan). It showed the GPU at about 2.4 ms a frame
and the CPU's draw at about 5 ms, but every world simulation step at about 14 ms (so 2-3 steps a frame held the window
near 19 fps), and the first world tick at about 26 s. So:
- the world thread now times its own stages (Kismet, report text, the actors' tick, pawns, movers and emitters read
  back, the host touch step, the frame copy) and sends them back with the frame for the profiler;
- in the interactive window the world thread rebuilds its report text (`WorldFrame::kismet`) on the first tick and
  every 30th, not every tick: it is only read for the run's summary, so at the end it can be up to half a second
  behind the counts. The functional steps between the text lines (the class switch, the pause ticker, the VM log
  tally, the UI movies tick) still run every tick. Headless runs rebuild it every tick, as before.
- 2026-12-07: the play mode also times each Kismet op class (`Kismet::time_ops`, `KismetReport::op_times`) and each actor class's tick (`ow_world::World::time_actor_classes`, a fork addition off by default), and prints the top twelve of each as a `world profile, ...` line on the first tick and every 300 ticks. Host profiling only: no game behaviour changes. First reading from the maintainer's PC (build 22): the first Kismet tick took 26.6 s (the freeze after start); in steady state a 1/60 s step costs about 12.5 ms in the actor VM tick, 3.2 ms in the touch step and 1.3 ms in Kismet.
