## 2026-12-06: Ink outlines: BL2's edge-detection post-process read from the packages and drawn over the scene depth

AI-assisted (Claude Code). BL2_MMO fork.

Lane V5-OUTLINE of the visual parity plan (`docs/fork/VISUAL_PARITY_PLAN.md`). Borderlands 2's black ink lines are
a post-process entry of the engine's post-process chain. This lane reads that entry from the packages and draws it
in the Rust host as its own pass over the scene depth (`crates/ow-host/src/post/outline.rs`, module root
`crates/ow-host/src/post.rs`).

Tools: bl-sdk and REA were not available on this machine, so nothing here was read from the running game or decoded
with REA. The evidence is the installed packages, read with the repo's own `ow-package` (`--names`, `--exports`,
`--properties`, `--payload`, `--properties-batch`) and, at run time, the definition store.

What the packages say (each object read consumed its bytes exactly, no trailing bytes):

- `Startup.upk` holds `WillowEngineMaterials.WillowScenePostProcess` (`Engine.PostProcessChain`). Its `Effects` array
  names four entries, in order: `AmbientOcclusionEffect_0`, `EdgeDetectionPostProcessEffect_0`, `FXAAEffect_0`,
  `UberPostProcessEffect_0`. `RyanScenePostProcess` and `WillowScenePostProcess_Cinematic` hold no edge-detection
  entry.
- `Engine.EdgeDetectionPostProcessEffect` declares `HFilterAxisCoeff`, `HFilterDiagCoeff`, `VFilterAxisCoeff`,
  `VFilterDiagCoeff`, `TexelOffset`, `SobelPower`, `NearDist`, `FarDist` (floats). Its default object sets 2, 1, 2,
  1, 1, 1, `FarDist` 65000 (`NearDist` unset, 0) and `SceneDPG` = `SDPG_WorldPreAlphaPostProcess`. The chain's entry
  sets `HFilterDiagCoeff` 5, `VFilterAxisCoeff` 1.2, `VFilterDiagCoeff` 1.2, `TexelOffset` 2. The host reads them
  at run time through the definition store (class defaults applied); its capture log prints them, and they agree.
- `Engine.Material` declares `bDisableEdgeDetection`. In the Sanctuary packages (`Sanctuary_P`, `_Outer`,
  `_Dynamic`, `_FX`) 41 base materials set it, most of them translucent or additive effects; the masked ones include
  foliage. Of Sanctuary_P's 391 scene materials the host reads 13 as opting out (0 unread), and draws 13 batches
  into the opt-out mask.

What the host does (`post/outline.rs` has the full note):

- The pass runs where `SDPG_WorldPreAlphaPostProcess` puts it: `SceneRenderer::encode_with`'s scene pass now ends
  after the opaque and masked batches and the caller's world objects; then the opt-out mask, then the ink, then a
  second pass with the blended instances (colour and depth loaded, depth read only). The world callback still runs
  inside the scene pass, so pawns are outlined and still sit under translucency.
- Depth only. The depth texture gains `TEXTURE_BINDING` and is stored instead of discarded. No normal target was
  added: creases are found from the depth's second differences, which are zero on any plane because reverse-Z depth
  (`near / z`) is affine in screen space. This keeps every scene pipeline, and the pipelines other lanes draw into
  the scene pass, at one colour target.
- Samples on a 3x3 grid `TexelOffset` pixels apart. Per row (and per column) a scale-free crease measure
  `|(b - c) - (c - a)| / (|b - c| + |c - a| + eps)`. The horizontal sum weighs the centre row by `HFilterAxisCoeff`
  and the outer rows by `HFilterDiagCoeff`, the vertical sum the columns by the V pair, each divided by its own
  weights; magnitude `sqrt(h^2 + v^2)`, a host threshold, `pow(.., SobelPower)`, and a linear fade from `NearDist`
  to `FarDist` by the nearest sample. No ink where any sample shows an opted-out material.
- The near plane comes from the view-projection itself (its third row is `(0, 0, 0, near)`), so no caller passes it.
- Inputs flow through existing plumbing: `MaterialLibrary::read` reads them (`MaterialLibrary::outline`), and
  `DrawPlan::build_lit` copies them into `DrawPlan::outline`, which `SceneRenderer::new` reads. A plan built with
  no library (the tests' plans) draws with `EdgeSettings::RECORDED`, the values above as recorded today.

UNVERIFIED (named constants in the code, each with what was looked for):

- The edge shader itself is native and compiled into the shader cache; it was not read (no bl-sdk read, no REA, and
  the shader cache was not disassembled). So the meaning of the coefficients (row and column weights of a
  Sobel-shaped kernel), the division by their sums, the crease measure standing in for whatever the game filters,
  the linear fade, the ink colour (`INK`, black) and the blend are the host's reading.
- `EDGE_THRESHOLD` 0.3, `EDGE_SOFTNESS` 0.3 and `DEPTH_EPSILON` 4e-3 were picked on the host's own Sanctuary
  captures: taken as raw gains the packages' coefficients (12 against 3.6) dropped nearly every horizontal line,
  and an epsilon of 1e-3 inked overlapping coplanar floor meshes as dotted seams.
- That `WillowScenePostProcess` is the chain the game draws gameplay with is taken from its name and contents: the
  engine's default chain is named in an ini file the installed overlay does not hold, and Sanctuary's `WorldInfo`
  names none.
- How the game honours `bDisableEdgeDetection` (here: no ink anywhere in the 3x3 neighbourhood of an opted-out
  pixel).
- Nothing is claimed to look like the game: "the host drew this" until a real-game reference capture (lane V0) is
  compared.

What is verified, and how:

- Unit tests on invented values (`post/outline/tests.rs`): the crease measure is zero on flat and sloped planes near
  and far and high at creases and silhouettes; settings follow their source (read, not read, failed, no entry,
  `bShowInGame` false); spacing; the near plane read back from a `FlyCamera` view-projection; the uniform's layout;
  opt-outs by path. Drawn tests (ignored in the ordinary run, run here on llvmpipe): a square before a wall gets ink
  on its silhouette and none on the flat wall; the same square opted out gets none; no chain entry draws none. The
  renderer's drawn tests and `pawns_are_depth_tested_inside_the_scene_pass` still pass with the split encode.
- Headless captures of the 10 Sanctuary views before and after, under `local/visual/v5-outline/` (ignored).
- Headless Sanctuary_P bring-up: see the lane's report for the count of "world bring-up failure" lines.

Shared files touched, each by a marked hook: `render.rs` (the `fs_mask` shader entry, a `mask` flag on the pipeline
closure, three fields, the split encode and `encode_outline_mask`, `outline_counts`, the depth texture's usage),
`material.rs` (the library field and its read), `draw.rs` (the plan field), `capture.rs` (one log line), `lib.rs`
(the module line), and the `DrawPlan` literals in `render/tests.rs` and `anim/pawns/tests.rs` (`outline:
Default::default()`). No new dependency.
