## 2026-12-08: Light shafts drawn from the levels' LightShafts actor; no lens flare objects in Sanctuary

AI-assisted (Claude Code). BL2_MMO fork.

Lane V4-FLARES of the visual parity plan (`docs/fork/VISUAL_PARITY_PLAN.md`). The host now reads every lens flare
and light shaft object the scene's levels place, prints a census of them, and draws the light shafts as a pass of
the post-process chain's Uber slot, before bloom (`crates/ow-host/src/flares.rs`, tests in `flares/tests.rs`, with
marked hooks in `render.rs`, `capture.rs`, `play.rs`, `main.rs`, `lib.rs`).

Tools: bl-sdk and REA are not installed on this machine, so nothing here was read from the running game or decoded
with REA. The evidence is the installed packages (`ow-package --census`, `--exports`, `--imports`, `--names`,
`--properties`, and the definition store with class defaults at run time).

What the packages hold:

- **No lens flare object.** No `Sanctuary*` package has an `Engine.LensFlare` asset, `LensFlareComponent` or
  `LensFlareSource`, as export or import. The flare-named objects are materials and textures (for example
  `Mat_Lens_Flare_PD`, `Mati_LensFlare02`, `Round_Flare_Sun_Dif`), which draw through the meshes and particle systems
  that use them. UE3 lens flares are therefore not drawn: there is nothing to read their element layout from or to
  check a drawing against. The census counts them on any map that has them.
- **One light shaft source**: `Engine.LightShafts` `LightShafts_0` and its `Engine.LightShaftComponent` in
  `Sanctuary_Light` (also one each in `Sanctuary_Hole_Light` and `SanctuaryAir_Light`, and four
  `LightShaftComponent`s in `SanctuaryAir_P`, not part of the Sanctuary_P scene). Serialized: `OcclusionDepthRange`
  10000, `BloomScale` 1.2, `BloomTint` (255, 143, 117), `RadialBlurPercent` 90 (and `TraceDistance`, `Radius`,
  GUIDs). Class defaults read through the store: `bEnabled` true, `bRenderLightShafts` true,
  `OcclusionMaskDarkness` 0.3, `BloomThreshold` 0, `BloomScreenBlendThreshold` 1, `LightShaftType` 0. The actor's
  rotation (pitch -6474, yaw 24809) puts the source 16.0 degrees from the dominant directional light's direction.
- The day-night Matinee drives the component's `BloomScale` and `BloomTint` (one float and one colour property track,
  14 keys each); lane V3-DYNLIGHTS resolves them and leaves them unapplied; this lane applies them each frame at the
  renderer's clock.
- The dominant directional light's component serializes shaft values (`BloomScale` 5, `RadialBlurPercent` 80,
  `OcclusionMaskDarkness` 1, a tint) but its class default `bRenderLightShafts` is false and the component does not
  serialize it, so it draws no shafts. Reported, not drawn.

What is drawn (the host's reading of the public UE3/Unreal descriptions of these properties; **every step
UNVERIFIED for BL2**, whose light shaft shaders are native and were not read):

1. The source's screen point is the projection of the direction toward it (the negative of the actor's forward
   axis); behind the camera nothing is drawn; the effect fades with `max(cos a, 0)` of the angle to the view axis
   (host curve).
2. At half resolution, pixels deeper than `OcclusionDepthRange` (or empty) are unoccluded; the bloom source is their
   colour above `BloomThreshold` by luminance, hue kept.
3. Three radial blur passes of eight taps toward the source, the length `RadialBlurPercent / 100` of the distance to
   it.
4. Within a host screen falloff (`FALLOFF_RADIUS` = 1 screen height, a host constant) times the fade, the scene is
   darkened toward `OcclusionMaskDarkness` where the blurred occlusion is low, and the blurred bloom times `BloomScale`
   and `BloomTint` is added, screen-blended against `BloomScreenBlendThreshold` as the bloom lane does it.

Where in the frame (before bloom and the grade, as UE3 draws shafts in the scene renderer before post-processing),
the scale of the values against the host's exposure, the falloff, the fade curve and the blur shape are host choices
and UNVERIFIED. The host's capture shows the shafts as an orange glow and radial streaks around the sky disk the
source projects onto (`local/visual/v4-flares/`); this is "the host drew this", not a comparison with the game.
