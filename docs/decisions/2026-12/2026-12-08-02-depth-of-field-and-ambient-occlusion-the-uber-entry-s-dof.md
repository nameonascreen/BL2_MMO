## 2026-12-08: Depth of field and ambient occlusion: the Uber entry's DOF and the AO entry, drawn when the settings ask

AI-assisted (Claude Code). BL2_MMO fork.

Lane V5-DOF of the visual parity plan (`docs/fork/VISUAL_PARITY_PLAN.md`). Code: `crates/ow-host/src/post/dof.rs`
(new, with `dof/tests.rs`), and marked hooks in `post.rs` (module), `post/chain.rs` (a world-group stage, a pass may
skip a frame, the view model's depth in the frame, the system settings in `PostInputs`, census labels),
`post/chain/tests.rs` and `post/bloom/tests.rs` (the new stage and frame field), `render.rs` (the two passes
installed; the world group run before the view model; `SceneRenderer::dof`, the census handle), `weapon/view.rs`
(the view model's depth kept and readable), `play.rs` and `capture.rs` (that depth handed to the chain; `capture dof`
and `capture ao` lines).

Tools: bl-sdk and REA are not installed on this lane's machine, so nothing here was read from the running game or
decoded with REA. The evidence is the installed packages (through lane V5-CHAIN's chain and resolved settings), the
installed script read locally with `research/script_disasm.py` for the names it uses (no listing leaves `local/`),
and UE3's public "Post Process Effect Reference" (UDK) for what each property means. Every rule below taken from
that reference is UNVERIFIED for BL2, whose post-process shaders are native.

What the packages and script say:

- The chain's `AmbientOcclusionEffect` is shown in game, does not take the world settings, runs in `SDPG_World`, and
  declares `OcclusionColor` black, power 4, scale 20, bias 0.2, `MinOcclusion` 0.1, radius 40, attenuation 0,
  `AO_High`, fade 0 to 6000 uu, halo threshold 40 (+0.1 per uu) and occlusion 0.04, `FilterSize` 0,
  `HistoryConvergenceTime` 0, `HistoryWeightConvergenceTime` 0.07, `SSAO2` and `bAngleBasedSSAO` false.
- The Uber entry is `DOFType_SimpleDOF` at `DOFQuality_Low`, `bOverrideDOFSettings` false. Sanctuary's world
  settings set `bEnableDOF` true, `bAllowAmbientOcclusion` true, focus `FOCUS_Distance` 32000 uu, inner radius 2000,
  falloff exponent 4, kernel 16, near maximum 0, far maximum 0.7 (`bOverride_DOF_MinBlurAmount` false: the Uber
  entry's minimum, 0). One `Sanctuary_Light` volume sets focus 15000 and inner radius 0; the other volumes keep the
  struct default `bEnableDOF` false, so no blur is drawn inside them (a volume replaces the settings whole).
- Script (names only): the video options and `WillowSystemSettings.UpdateSystemOption` use the `[SystemSettings]`
  keys `DepthOfField` and `AmbientOcclusion`; the third-person menus set the Uber entry's `bOverrideDOFSettings` and
  `FocusDistanceOverride`; an action skill pushes a DOF modifier chain. No script function found by name touches DOF
  on weapon zoom, so iron-sight DOF is either native or absent: not drawn, UNVERIFIED.

What the host does:

- **Switches**: `SystemSettings` holds `DepthOfField` and `AmbientOcclusion`; one set to false turns its effect off,
  an unset one leaves it to the packages. The host does not read the game's or the player's config files to fill
  them: `ow-cli`'s config-reader census (`off_url_and_config_have_no_readers_in_source`) keeps every crate from naming
  config files unless a ruling exempts the reader, as decision 2026-11-19-148 did for the shipped default-game file.
  A first version of this lane read the player's engine config and the install's engine defaults; the census failed
  on it, and the reader was taken out rather than exempted. Both switches are therefore unset and the packages decide
  (the shipped engine defaults were recorded with ambient occlusion on, `docs/BL2_REMASTER_ANALYSIS.md`). Open item
  for the maintainer: whether the host may read the player's `[SystemSettings]`. An effect that does not draw is
  skipped by the chain: no pass, no target swap, no cost.
- **Depth of field** (Uber slot, before bloom): unfocused fraction `clamp(min(|z - F| / R, 1) ^ E, Min, near or far
  maximum)`, from the reference's "falls off to full blurryness at the edge of the focus radius depending on the
  FalloffExponent"; `z` is the view depth (`near / depth`; the empty sky infinitely far); the first-person view model's
  own depth where it drew. A quarter-resolution copy premultiplied by that fraction, a separable Gaussian of radius
  `BlurKernelSize` (pixels of a 1280-wide view, capped at 64, scaled by width, divided by 4: lane V5-BLOOM's published
  conventions), and each pixel mixed from sharp toward the blurred image by its fraction. The mix, the
  premultiplication and sigma = radius / 3 are host choices. With `bOverrideDOFSettings` true the Uber entry's
  `*Override` values are used (nothing in the host sets it yet).
- **Ambient occlusion** (its own slot, now run after the world group and before the view model, as `SDPG_World`
  reads): per full-resolution pixel, 16 hemisphere samples of radius 40 around the depth-reconstructed position and
  normal, rotated by a fixed 4x4 pattern; occluded where the scene is in front; halo samples occlude
  `1 / (1 + HaloOcclusion * excess^2)`; occlusion `saturate(Scale * o ^ Power - Bias)`, visibility
  `max(1 - that, MinOcclusion)`, faded out by distance, the colour moved toward `OcclusionColor`. The order of power,
  scale and bias, the sample pattern and count, and the halo curve are host readings. No filter (`FilterSize` 0) and
  no history are drawn; the census names the history time 0.07 as not drawn.

Census (`capture dof` / `capture ao` lines, 1280x720, `--view` runs on this machine's overlay; two runs gave the same
numbers):

| View | DOF | pixels blurred >= 1/255 | AO pixels darkened >= 1/255 | AO peak |
|---|---|---|---|---|
| skyline | draws | 458,571 (49.76%) | 326 (0.04%) | 0.068 |
| town_square | draws | 11,653 (1.26%) | 28,964 (3.14%) | 0.863 |
| rooftops | draws | 195,695 (21.23%) | 15,449 (1.68%) | 0.688 |
| raiders_hq | skipped (volume: `bEnableDOF` false) | 0 | 76,858 (8.34%) | 0.873 |

Visually (before/after in `local/visual/v5-dof/`): the far mountain and terrain past about 33000 uu are softened in
skyline; contact shadows appear under the table, between sacks and under the bunks in raiders_hq, with the fixed
pattern's fine grain visible (no filter, as `FilterSize` 0 asks). The host drew this; nothing is claimed to look like
the game until a real-game reference capture is compared.
