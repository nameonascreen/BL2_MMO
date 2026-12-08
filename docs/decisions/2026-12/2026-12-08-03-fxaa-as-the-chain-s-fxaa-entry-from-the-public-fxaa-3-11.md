## 2026-12-08: FXAA as the chain's FXAA entry, from the public FXAA 3.11 description

AI-assisted (Claude Code). BL2_MMO fork.

Lane V5-AA of the visual parity plan (`docs/fork/VISUAL_PARITY_PLAN.md`). The host now draws FXAA, the game's
"FXAA" option, as a pass in the post-process chain's own `FXAAEffect` slot (`crates/ow-host/src/post/aa.rs`, tests
in `post/aa/tests.rs`, with marked hooks in `post.rs`, `post/chain.rs`, `render.rs` and `capture.rs`).

Tools: bl-sdk and REA are not installed on this machine, so nothing here was read from the running game or decoded
with REA. The evidence is the installed packages (through lane V5-CHAIN's reader and the definition store, class
defaults applied) and the install's localisation text.

What the game says:

- **The option.** The menu text lists "FXAA" as an On/Off system option (described as smoothing jagged edges, off
  for better performance), separate from an "anti-aliasing" (multisample) entry. Its system-settings key and default
  live in the player's engine ini, which this machine's copy of the install does not carry (it has `DefaultGame.ini`
  only, with no FXAA key): UNVERIFIED.
- **The chain.** `WillowEngineMaterials.WillowScenePostProcess` holds `FXAAEffect_0` (class `Engine.FXAAEffect`)
  third of four entries, after the edge detection and before the Uber entry: `bShowInGame` true,
  `bUseWorldSettings` false, `SceneDPG` `SDPG_PostProcess`. The class declares no property of its own below
  `Engine.PostProcessEffect` (0 read), so no quality preset or threshold is carried in the packages.
- Neither the post-process settings struct (86 fields in the Sanctuary WorldInfo) nor the Uber entry declares any
  anti-aliasing field.

What is drawn:

- **Where:** in the FXAA slot, so after the whole scene and the first-person view model, before bloom and the colour
  grade, as the chain's order reads; the HUD and overlay are drawn after the chain and are not filtered. Whether
  BL2's renderer really runs it before tone mapping (FXAA is designed for display-range colour) is native and not
  read: UNVERIFIED.
- **The filter:** FXAA 3.11's quality path, implemented from NVIDIA's public description (Timothy Lottes' FXAA white
  paper and the public FXAA 3.11 header): the local-contrast early exit, the horizontal/vertical edge test, the
  sub-pixel term, the edge-end search and the final offset, at the header's documented default preset 12 (steps 1,
  1.5, 2, 4, 12) and default tuning (sub-pixel 0.75, edge threshold 0.166, minimum 0.0833). Which FXAA version,
  preset and tuning BL2 uses is not read: UNVERIFIED.
- **Luma on HDR:** the chain's image is linear half float with values above 1, so the host compresses Rec. 709
  luminance with `l / (1 + l)` before FXAA's gamma-2 approximation (square root). This keeps luma monotone and in
  0..1 and equals the usual FXAA luma for dark values. A host choice: UNVERIFIED.
- **The option in the host:** on unless `OW_FXAA` is `0`/`off`/`false`/`no`, or the entry has `bShowInGame` false.
  `SceneRenderer::aa` switches it while the host runs. The default "on" is a host choice: UNVERIFIED against the
  game's default. Off, the chain skips the pass completely through a new `PostPass::active` (default true), so the
  option costs nothing and the image is byte-identical to having no pass.
- **Cost:** one full-screen draw, at most 9 + 2 x 5 bilinear reads a pixel, early exit on flat areas; the pass's
  bind groups are cached per chain target (two at most), so no bind group or buffer is made per frame.

Seen in the host's capture: stair-stepped edges and the thin, aliased ink lines are softened (the ink lines visibly
lighter at a distance). A one-pixel line far brighter than 1 can spread into a small bright dot after the grade,
because the filter blends the HDR values before tone mapping; that follows from the chain-order placement above.

Verified: the host suite (synthetic images: a shallow staircase gets in-between values, flat images and the far
sides of a straight edge are unchanged, the bind group is reused) and the Sanctuary capture (`local/visual/v5-aa/`):
"the host drew this", not a comparison with the game.
