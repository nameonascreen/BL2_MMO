## 2026-12-06: Post-process chain and volumes: HDR scene target, ordered passes, blended settings

AI-assisted (Claude Code). BL2_MMO fork.

Lane V5-CHAIN of the visual parity plan (`docs/fork/VISUAL_PARITY_PLAN.md`): the post-process framework the other
post lanes (bloom, colour grading, depth of field, anti-aliasing, screen effects) plug into. Code:
`crates/ow-host/src/post/chain.rs` (new), with marked hooks in `render.rs`, `capture.rs`, `play.rs`, `colour.rs`,
`material.rs`, `draw.rs` and the `DrawPlan` literals of the tests.

Tools: bl-sdk and REA were not available on this machine, so nothing here was read from the running game or decoded
with REA. The evidence is the installed packages, read at run time through the definition store (class defaults
applied), and public UE3 behaviour, named below and UNVERIFIED for BL2.

What the packages say (census printed by `ow-host --capture` as `capture post` lines, and for three maps by the
ignored test `post::chain::tests::installed_census`):

- `WillowEngineMaterials.WillowScenePostProcess` holds 4 effects in order: `AmbientOcclusionEffect` (`SceneDPG`
  `SDPG_World`), `EdgeDetectionPostProcessEffect` (`SDPG_WorldPreAlphaPostProcess`), `FXAAEffect` (`SDPG_PostProcess`,
  no properties of its own) and `UberPostProcessEffect` (`SDPG_PostProcess`). All show in game; only the Uber entry
  has `bUseWorldSettings` set.
- `Engine.PostProcessVolume` declares `Settings`, `Priority` and `bEnabled`, and no `bUnbound`, `BlendInTime` or
  `BlendOutTime`. The settings struct has 86 fields, 42 of them `bOverride_*` flags, and per-category durations
  `Bloom_`, `DOF_`, `MotionBlur_`, `Scene_` and `RimShader_InterpolationDuration`.
- Every level has one WorldInfo (`DefaultPostProcessSettings`); its `bOverride_*` flags are mixed true and false.
- Volumes: Sanctuary 4 (2 in `Sanctuary_P`, 2 in `Sanctuary_Light`; priorities 1 and 5), Glacial 2 (one each in
  `Glacial_P` and `Glacial_Light`), Frost 2 (both in `Frost_P`). Each brush reads as one hull; none is rotated,
  scaled or pre-pivoted. They set bloom scale and tint, scene tint (highlights, midtones, shadows, desaturation,
  colorize), tone-mapper scale and depth of field; no level sets a colour grading lookup table.

What the host does:

- **Blending** (public UE3, UNVERIFIED): the volume in effect is the highest-priority enabled volume containing the
  camera (earlier volume on a tie), else the WorldInfo defaults; a volume's settings replace the defaults whole.
  When the volume changes, floats (and floats inside structs) move toward the target by UE3's `CalcBlendFactor`
  with the target's `<Category>_InterpolationDuration`; bools, bytes and references switch at once. The renderer's
  clock drives it; the first frame and a clock that goes back snap, so captures are deterministic and show the
  settled settings of their position. Of the 10 Sanctuary views, `raiders_hq` is inside a priority-5 volume and
  `zed_clinic` inside a priority-1 volume; the other 8 see the world defaults.
- **Effective values**: an entry that takes the world settings draws a field's resolved value where its
  `bOverride_` flag is set, else its own property (`chain::effective`; UE3's use of the flags read from the names,
  UNVERIFIED). Typed views for the post lanes: `PostChain::scene_colour` and `PostChain::bloom`.
- **Passes**: the scene now draws into an offscreen `Rgba16Float` target (linear, values above 1 kept). The chain's
  slots follow the packages' order and their `SceneDPG`: the edge detection (lane V5-OUTLINE's pass, unchanged) runs
  before translucency; AO, FXAA and Uber are slots that pass the image through, labelled not ported. A post lane
  implements `PostPass` and installs it in its slot (`PostChain::install`); the chain alternates two HDR targets. A
  final pass writes the swapchain or capture target with lane V0-COLOUR's output transform (sRGB encode in the
  shader on a plain target, by the hardware on an sRGB one). Arms and overlay still draw after it on the output.
- `colour::encodes_in_shader` now returns false for float formats (they hold linear values). Pipelines drawn into
  the scene pass by `encode_with`'s callback (pawns) are built for `SceneRenderer::scene_format()`.

Visual effect: the 10 Sanctuary captures match the earlier ones except at a few thousand pixels per view (mean
absolute difference 0.015 to 0.09 per channel), around emissive light bulbs where ink and translucency now blend
over values above 1 instead of over a value already clamped to 1. The host drew this; nothing is claimed to look
like the game until a real-game reference capture is compared.

UNVERIFIED: the selection, replacement and blend rules; the override-flag rule; which stage each depth priority
group maps to (a `SDPG_PostProcess` entry is put after the whole scene, before the first-person arms, which UE3
draws in the foreground group); the brush transform for rotated or scaled volumes (none occur on these maps).

Joined with lane V5-GRADE on 2026-12-06: the Uber slot holds the colour grade, and a slot may hold several ordered
passes; see `docs/decisions/2026-12/2026-12-06-30-colour-grade-joined-to-the-post-process-chain.md`.
