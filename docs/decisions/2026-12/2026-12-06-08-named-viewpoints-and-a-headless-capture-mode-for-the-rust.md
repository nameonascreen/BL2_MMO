## 2026-12-06: Named viewpoints and a headless capture mode for the Rust host

AI-assisted (Claude Code). BL2_MMO fork.

Lane V0-VIEWS of the visual parity plan (`docs/fork/VISUAL_PARITY_PLAN.md`). The later visual lanes need to show
their feature at the same camera poses every time, without a window, and lane V0-DIFF needs fixed poses to compare
against real-game references.

What was added:

- `ow-host --game <install> --capture <views.toml> [--map NAME] [--out DIR] [--view NAME]...`
  (`crates/ow-host/src/capture.rs`). It loads the map as `--map NAME --frames N` does (ParityMode::Off, the
  packages' materials, lights and baked lighting, `DrawPlan::build_lit`), opens a wgpu device with no window (the
  preferred adapter, else the software fallback), and for each named view encodes `frames` frames into an offscreen
  sRGB RGBA target of the file's size and reads the last back through the existing `SceneRenderer::capture`. One PNG
  per view, `<out>/<name>.png` (default `local/visual/capture/`), and one line per view with the pose, the PNG's size
  and its FNV-1a 64 digest, so two runs compare line by line. Exit 1 on any device validation error.
- The views file is a small TOML subset parsed in the module (no new dependency, rule 6): top-level `map`, `width`,
  `height`, `frames`; `[[view]]` tables with `name`, `position` and either `look_at` or `yaw`/`pitch` in degrees.
- A survey printed on every run (placement translation percentiles, player starts, travel stations), and with
  `OW_CAPTURE_SURVEY=word,...` the matching placements with their world-space mesh bounds, to pick positions from the
  loaded geometry.
- `tools/visual/views_sanctuary.toml`: 10 Sanctuary viewpoints at 1280x720, 3 frames: overview (straight down),
  start_street (the co-op player start), town_square (by the fast-travel station), moxxi_bar (inside), gate (the
  corrugated gate at the outer end of the bridge road), bridge, rooftops, skyline (the town against the mountain),
  raiders_hq and zed_clinic (interiors). The interiors were placed inside the bounds of their `*Interior` meshes.
- Shared files touched only by marked hooks: `args.rs` (a `Command::Capture` variant and a three-line hand-off to
  `capture::parse_args`, plus the usage line), `main.rs` (the dispatch), `lib.rs` (the module line).

What is verified, and how:

- The host did this: two back-to-back runs of the Sanctuary file on llvmpipe (Mesa 25.2.8, Vulkan) wrote 10 of 10
  PNGs byte-identical (`cmp`, and identical digests). Not checked on any other adapter: determinism across drivers or
  GPUs is not claimed.
- Unit tests on invented files cover the parser's settings, defaults, refusals (each with its line), `look_at`
  angles, the argument parser and the digest against the published FNV-1a 64 values. A drawn test that captures an
  empty plan twice is `#[ignore]`d with the other adapter-needing tests.

What is not, and stays UNVERIFIED:

- Every pose is the host's: picked from its drawing of the packages' geometry, not from the running game. That a
  pose shows the same place in the real game at the same field of view is lane V0-DIFF's question; the host's
  vertical FOV (70 degrees) is a viewer choice, not the game's.
- The renderer takes no time input yet, so the frames before the last only warm it; a lane that adds anything
  animated should advance it by `capture::FRAME_SECONDS` per frame from each view's first frame, never by the wall
  clock.
- The capture draws the scene renderer only, not the play mode's arms or pawns.
