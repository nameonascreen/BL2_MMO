## 2026-12-06: Bloom: the Uber entry's bright pass, Gaussian blur and screen blend

AI-assisted (Claude Code). BL2_MMO fork.

Lane V5-BLOOM of the visual parity plan (`docs/fork/VISUAL_PARITY_PLAN.md`). Code: `crates/ow-host/src/post/bloom.rs`
(new, with `bloom/tests.rs`), and marked hooks in `post.rs` (module), `post/chain.rs` (a slot holds several passes,
run in install order), `render.rs` (the pass installed in the Uber slot; `SceneRenderer::bloom`, the census handle)
and `capture.rs` (one `capture bloom view` line per view).

Tools: bl-sdk and REA were not available on this machine, so nothing here was read from the running game or decoded
with REA. The evidence is the installed packages, through lane V5-CHAIN's resolved settings, and UE3's public
documentation of its bloom (the UDK "Bloom" and "Post Process Effect Reference" pages); every rule taken from it is
UNVERIFIED for BL2, whose Uber shader is native and not read.

What the packages say (`capture post` lines): the chain's `UberPostProcessEffect` takes the world settings and
declares `BloomScale` 0.18, `BloomThreshold` 1, `BloomTint` white, `BloomScreenBlendThreshold` 10,
`BlurBloomKernelSize` 16, `SceneMultiplier` 0, and UE3's multi-Gaussian properties `BloomWeightSmall/Medium/Large`
0 / 1 / 0 and `BloomSizeScaleSmall/Medium/Large` 0.25 / 1 / 3. Sanctuary's world settings override them (all bloom
`bOverride_` flags set): `Bloom_Scale` 0.5, `Bloom_Threshold` 1, tint white, screen blend threshold 10,
`DOF_BlurBloomKernelSize` 200; its four volumes set bloom scale 1.2, 0.7 or 0.3 and two tints.

What the host does (each step a reading of UE3's public behaviour, UNVERIFIED):

- **Values**: `PostChain::bloom()`'s `BloomSettings` each frame, plus the kernel size (`DOF_BlurBloomKernelSize`
  against the Uber entry's `BlurBloomKernelSize`, by the same override rule) and the Uber entry's Gaussian weights
  and size scales. `SceneMultiplier` is reported and not applied (it scales every scene read of the Uber effect,
  grading's too; the entry's value is 0).
- **Bright pass**: "any component (R,G,B) ... must have [the threshold] to contribute", read as keeping the part of a
  pixel above the threshold by its largest component, hue kept: `c * max(m - T, 0) / m`. Done per full-resolution
  pixel, then averaged 4x4 into a quarter-resolution target (UE3's published bloom resolution).
- **Value scale of the threshold**: the HDR scene target's linear values as the scene pass writes them, before colour
  grading and its tone-mapper scale. The host's exposure maps the brightest sun-plus-sky sum to 1 (`render.rs`), so
  a sunlit white diffuse surface sits at or under Sanctuary's threshold of 1. Whether BL2's scene colour is on the
  same scale is not known: UNVERIFIED.
- **Blur**: for each Gaussian with a non-zero weight (here only the medium one), a separable Gaussian at quarter
  resolution, weighted and summed. Radius: the kernel size capped at 64 (published), times the size scale, in pixels
  of a 1280-wide view scaled by the view's width (published), divided by 4. Sigma is a third of the radius,
  truncated at the radius: a host choice; half the radius was tried first and drew square halos round the brightest
  bulbs (scene values near 50). UE3 draws the medium and large Gaussians at lower resolutions; the host draws all at
  quarter resolution.
- **Combine**: bloom times `Bloom_Scale` and the tint's RGB, bilinearly upsampled and added with the documented
  "Photoshop screen blend" against `Bloom_ScreenBlendThreshold`, taken as screen blend in units of the threshold:
  `s + b * clamp(1 - lum(s) / T, 0, 1)`, Rec. 709 luminance (host choice).
- **Order**: the pass is the Uber slot's first; lane V5-GRADE's grading, installed after it, runs on the bloomed
  image. The coordinator settles the order at merge.

Census (`capture bloom view` lines, 10 Sanctuary views at 1280x720, threshold 1 everywhere): radius 16 quarter-res
pixels (kernel 200 capped to 64), sigma 5.33. Pixels above the threshold per view: overview 85, start_street 2,277,
town_square 45, moxxi_bar 1,259, gate 6,361, bridge 5,836, rooftops 1,440, skyline 9,853, raiders_hq 2,816 (volume,
scale 0.3, peak 50), zed_clinic 283 (volume, scale 1.2). Pixels the bloom raised by at least 1/255 range from 0
(overview, town_square) to 5.3% (raiders_hq). Visually (before/after in `local/visual/v5-bloom/`): the bulbs in
raiders_hq, moxxi_bar's tube lights and a lit sign in rooftops bloom; the sunlit snow, ground and walls do not.
Some sunlit, upward-facing strips at the gate (scene values up to 2.02, where baked light stacks on the sun) do go
over and bloom faintly (at most 0.048 linear added); that is the host's lighting scale, left as it is.

The host drew this; nothing is claimed to look like the game until a real-game reference capture is compared.
