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
