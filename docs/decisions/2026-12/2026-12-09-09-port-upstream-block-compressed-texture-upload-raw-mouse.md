## 2026-12-09: Port upstream block-compressed texture upload, raw mouse filter and poll loop

AI-assisted (Claude Code). BL2_MMO fork.

Lane R8-UPRENDER. The task was to port upstream BL2_ReBased's render performance and visual commits (`upstream/main`,
the same project under the same MIT licence) by the rules of
`2026-12-08-17-port-upstream-audio-door-and-level-collision-and-mouse-look.md`: no whole merge, port what the fork
lacks, keep the fork's implementation wherever both exist, credit each upstream commit by hash, keep upstream's
AI-assisted headers (upstream's code was AI-assisted with Antigravity / Gemini 4 Neon), and copy none of upstream's
decision files (read them with `git show <hash>`). Tools line: bl-sdk live reads and REA are not installed on this
machine, and there is no Ghidra here; none was used and nothing was substituted for them. Nothing here was checked
in the running game.

### Ported

- **Block-compressed texture upload, upstream `4ddaf5ef`: by hand, adapted.** PF_DXT1 and PF_DXT5 textures go to the
  GPU as their stored BC1 / BC3 blocks (`Bc1RgbaUnorm[Srgb]`, `Bc3RgbaUnorm[Srgb]`) instead of being decoded to RGBA8
  on the CPU and uploaded at four to eight times the size. Taken from upstream: the device feature request
  (`TEXTURE_COMPRESSION_BC` where the adapter offers it), the chain rule (the first mip that fits the device must be a
  whole number of 4x4 blocks, then each mip that halves it with exactly its block bytes; otherwise the RGBA8 path),
  the copy layout (a 2x2 or 1x1 mip copies as one whole block), and the block alpha tests
  `bc1_has_alpha_below_255` / `bc3_has_alpha_below_255` (so the translucent screening keeps working without a
  decode). Changed for the fork: upstream added a second texture type (`GpuTexture`, `CompressedTextureAsset`) and a
  second source; the fork's renderer has many more texture readers (normal maps, emissive, specular, masters, sky,
  light maps, terrain layers, water, the colour grade's LUTs), so instead `TextureAsset` gained `blocks` (which block
  format its mips hold, if any) and `TextureMip` gained `blocks` (the stored bytes), with
  `TextureAsset::decode_blocks` giving exactly what `read_texture` gives. New readers `read_texture_blocks` and
  `read_lighting_texture_blocks` run every check of the ordinary readers in the same order, and count the pixels the
  blocks stand for against the same decoded-size limit (rule 5: nothing is loosened). The renderer's sources (the
  level thread's `TextureData`, `--map`, the capture) now keep blocks; `SceneRenderer::new` hands them as they are
  only to the uploads that take blocks (the material textures, normal maps and emissive maps, `render/bc.rs`
  `upload_texture`) and decodes them for every other reader, so terrain, water and the grade are unchanged. The
  normal-map form test decodes the top mip only, as it reads pixels. On by default on a hardware adapter; off on a
  software adapter (llvmpipe decodes blocks on every sample, see the timings); `OW_TEXTURE_BC=0` turns it off
  everywhere and `OW_TEXTURE_BC=1` on everywhere. Not taken: block upload for terrain, water, pawns, the view model,
  decals and particles (they keep their RGBA8 path; upstream did not do these either).
- **Raw mouse filter, upstream `a985dee6`: fully, by hand.** The fork still had the bug: `winit` 0.30.13 on Windows
  forwards `MOUSE_MOVE_ABSOLUTE` raw packets (Virtual Desktop, RDP, Parsec) as relative motion, pinning the view
  down. `app/cursor.rs` `CursorFallback::on_raw_motion` latches such a device and ignores it (the `CursorMoved`
  fallback takes over), drops single raw spikes over 400 px, and the coalesced warp-back test fires only within
  128 px of the recentre target; `app.rs` routes raw motion through it. Upstream's four tests are kept. Thresholds are
  upstream's host choices, UNVERIFIED; no remote-desktop session was run here.
- **Poll loop, from upstream `8af98185`: the loop part only.** Without vsync and with no frame cap, retry or deadline,
  the window loop now uses `ControlFlow::Poll` instead of waiting for the low-priority redraw wake-up (upstream found
  Windows stalling between frames on it). The fork's frame cap (lane R2-OPTIONS) and `--frames` deadline keep their
  `WaitUntil`. Not taken: upstream's 60 Hz HUD cache, which is in `play/ui_layer.rs` (lane R8-UPINV's menu and HUD
  area, being ported in parallel) and caches upstream's own HUD compositing.

### Not ported, and why

- **Frustum culling and render-state batching, upstream `72d48f5b`.** The state part exists in the fork already: a
  `Bound` tracker sets only what changed between draws, and the opaque and masked draws are recorded once as a render
  bundle and replayed. Upstream's gain comes from not issuing the draws of off-screen batches; in the fork that means
  taking the opaque draws out of the bundle (re-recording or splitting it per frame), and zeroing off-screen
  instances in `draw/cull.rs` instead would save nothing (the hardware already clips them; the vertex work stays).
  Worth doing only after the frame time is measured on the maintainer's GPU with the bundle kept; left as an open item.
- **HDR, bloom, grading, SSAO, upstream `6c5697ca`.** The fork has all of them, read from the game's post-process
  chain: the Rgba16Float scene (V5-CHAIN), bloom (V5-BLOOM), colour grading with the game's LUTs (V5-GRADE), and
  ambient occlusion and depth of field from the chain's settings (V5-DOF).
- **Specular, rim, height fog and sky, upstream `32db6480`.** The fork reads specular (V1-SPEC), height fog (V3-FOG)
  and the sky dome (V2-SKY) from the packages. Upstream's rim term and fixed sky and fog colours are tuned by eye and
  would replace data the fork reads, which the task rules out.
- **Comic ink pass and view-model polish, upstream `732db4ad`.** The fork draws the game's own edge-detection outlines
  (V5-OUTLINE, from the post-process chain's settings and the materials' opt-outs) and its own view model
  (`weapon/view.rs`); upstream's normal-and-depth ink and its view-model specular are upstream's own looks.
- **Shadow crush fix and half-resolution SSAO, upstream `397637b1`.** The crush fix corrects upstream's own `6c5697ca`
  grade, which is not ported. Half-resolution AO would rebuild the fork's single-pass `AoPass` (`post/dof.rs`); not
  done without a measurement showing the AO pass matters on the maintainer's GPU.
- **Garage shadows, dynamic lights and HDR emissives, upstream `b81d4bdc`.** These retune upstream's own exposure,
  dynamic-light weights and emissive scales. The fork reads lights, light environments and emissive values from the
  packages (V3-DYNLIGHTS, V3-LIGHTENV, V1-EMISSIVE); a hand-tuned scale would replace them.
- **Ambient Emitter particles, upstream `14755eee`.** The fork draws the map's own `Emitter` actors with their real
  particle systems (V4-MAPFX, V4-PSYSSIM); upstream's are hand-made steam, smoke and dust.
- **Sanctuary pillar monolith and its collision, upstream `ee679ba8`.** The fork does lack it: neither drawer nor
  collision handles a `SkeletalMeshActor` placement, so the plinth shaft in the plaza is empty here too. Upstream's
  module is a special case for that one actor, with its material made by a guessed combine (the cooked graph is
  stripped) and baked textures, written against upstream's skeletal and animation readers, which the fork does not
  share. The fork-native fix is a general `SkeletalMeshActor` placement through its pawn layer, which already draws
  skeletal meshes with their package materials and animation clips; left as an open item.

### Evidence (this machine: llvmpipe, Mesa 25.2.8, Vulkan; no `Textures.tfc`, so textures decode from lower mips)

- `--capture` of Sanctuary views `start_street`, `town_square`, `moxxi_bar` (`local/visual/r8-uprender/`): with the
  default (llvmpipe is a software adapter, so RGBA8) the after images are bit-identical to before (max difference 0).
  With `OW_TEXTURE_BC=1`, 397 of the 461 uploaded material textures went up as blocks, texture bytes 136,868,460 ->
  42,214,668 (3.24x less), and the images differ from before by mean 0.06 to 0.11 of 255 per channel, on 0.008% to
  0.026% of pixels by more than 8 (the hardware decoder's palette rounding; no texture changed). Upload time in the
  capture: 685 ms RGBA8, 547 and 557 ms BC.
- `--map Sanctuary_P --frames 60 --no-vsync --size 1280x720` under xvfb: before, upload 875.6 ms, frame median
  499.6 ms; after with BC, upload 700.8 ms (136.9 MB -> 42.2 MB), frame median 579.3 ms; after with the default
  (RGBA8 on llvmpipe), upload 799.7 ms, frame median 528.2 ms. The machine was shared with another lane's compiler,
  so frame medians move by tens of ms between runs; the BC frame cost is llvmpipe's software block decode, which is
  why a software adapter keeps RGBA8.
- `--play --play-script idle20.script` (world bring-up): 0 `world bring-up failure` lines both with the default and
  with `OW_TEXTURE_BC=1` (the level thread's block path); upload 1,077.7 ms default, 833.2 ms with blocks, 473
  textures, 0 failed.
- `cargo test --workspace --release --no-fail-fast`: 5,455 passed, 4 failed, 85 ignored; the 4 are the known Linux
  numeric-oracle failures (`ow-core` `num::tests` x3, `ow-attr` `pow_forms_differ_next_to_a_midpoint`). Ignored GPU
  tests on llvmpipe: `render::bc` 1 passed, `render::tests` 6 passed.
- The maintainer's Windows travel (13.8 s in the `uploaded in` line of `level_load.rs`) was not measured here. There,
  the full-resolution mips come from the TFC files, so the CPU decode and the RGBA8 bytes this removes are a larger
  share; upstream measured 3.1 s -> 0.88 s and 2.25 GB -> 378 MB of textures for Sanctuary on its RTX 5070 Ti.
  The gain on the maintainer's AMD GPU is UNVERIFIED until a travel there prints the line again.
- Tests: synthetic BC1 / BC3 textures (rule 9) in `ow-assets` (kept blocks decode to what `read_texture` gives; block
  alpha tests agree with the decoder on partial blocks and both BC3 alpha modes; a wrong block size is refused as
  before) and in `ow-host` `render/bc/tests.rs` (the chain rule, the copy layout, the setting; an ignored GPU test
  uploads blocks and reads them back against the CPU decode).

### UNVERIFIED

- That BL2's D3D9 renderer samples these blocks as the host's GPU does (sRGB for colour textures by the fork's
  colour rule, linear for normal and lighting data); the host only matches its own earlier CPU decode, within the
  hardware's rounding.
- The raw mouse thresholds and the poll loop's effect on Windows frame pacing.
