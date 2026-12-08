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
- 2026-12-07 (later): three cost cuts, each keeping what the world computes the same:
  1. `ow_world::World::skip_bare_ticks` (fork, on in the play mode's Off world): an actor whose resolved script `Tick` is exactly a bare return (`Vm::script_is_bare_return`) is not called; the resolution is cached per class and state. Calling it would write nothing and return nothing; only VM traces and call censuses could tell. Measured on the maintainer's PC: the actor VM tick fell by about 35%. Which actors the real game ticks at all (whether `bStatic` actors are in its tick list) is not in the record and is not changed here.
  2. `Vm::invoke` builds the function path string only when a trace, census or the new `call_times` (fork, host profiling, off by default) uses it, not on every call.
  3. The install class index behind `DefStore::exports_of_class` (read by the travel station lookup, `WillowGlobals.GetFastTravelStationsLookup`, on tick 7 of Sanctuary) reads its files on up to 8 threads and merges them in scan order (same index), and the Off world starts it on a background thread while the map loads (`DefStore::start_class_index`). Measured: that native took 26.4 s on one thread (the freeze after start), 10.7 s on 8; the background start is not yet measured.
- 2026-12-07 (night): `ObjectSpace::prop` (ow-object, fork) caches its found answers by class and name text, with a cheaper first lookup by the text's address and length, verified against the stored text. Only found answers are cached: a defined class's properties never change (`ClassTable::define` refuses a redefinition and needs a defined super), so the answer is the one the uncached lookup gives. Measured with an invented fixture (`fork_tick_cost_of_many_plain_actors`, ignored, 2000 plain actors, callgrind): 14.0 G instructions before, 4.75 G after, for the same 300 ticks; most of the rest is the read's own bounds check (`ClassTable::resolve`), unchanged. The host touch step looks up `Engine.CylinderComponent` once per step instead of once per actor and reads `OW_USE_AFTER_TICKS` once per run.
- 2026-12-08: (1) the window's world ticks pipelined (`WorldTick::set_pipelined`, `WorldLink`): each play step sends its tick and takes the previous tick's frame, so the world thread's tick overlaps the host's drawing; what the window shows of the world is one tick (1/60 s) behind. Headless runs keep the strict request/reply (their digests unchanged). (2) The scene pass's opaque and masked draws are recorded once into a render bundle and replayed each frame (`SceneRenderer::record_opaque_bundle`): their list never changes (culling and LODs rewrite the instance buffer), the resources they bind are built once at upload, and a draw with water's per-frame group refuses the bundle (then the pass draws as before). The perf test bat runs with `--no-vsync`. Measured on the maintainer's PC (RX 9070 XT, Vulkan, Sanctuary perf route, no vsync): 64 fps (vsync on) before, 120 fps after; GPU about 1.3 ms a frame, the host thread's encode about 4 ms, submit about 2.6 ms.
- 2026-12-08 (later): pawn re-skins skip an unchanged palette and placement (the skinned buffer already holds that result); a pawn's pose is not re-evaluated on a frame with no animation step (cached, dropped with the tree state); mesh particles place each mesh vertex once per particle instead of once per triangle corner; the particle upload buffer is reused. Without vsync the surface takes a concrete present mode (Immediate, else Mailbox, else Fifo) and the run report prints it. Each of these leaves what is drawn the same.
- 2026-12-08 (later): on Windows the window opens on DX12 first when `WGPU_BACKEND` is not set (every backend, as before, when DX12 finds no adapter; the variable still decides when set). Measured on the maintainer's PC, same route, no vsync: Vulkan median frame 8.19 ms (the swapchain acquire about 1.5 ms of it), DX12 5.85 ms with no acquire wait in the profile.
