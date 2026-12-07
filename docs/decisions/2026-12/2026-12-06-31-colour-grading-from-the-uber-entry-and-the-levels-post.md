## 2026-12-06: Colour grading from the Uber entry and the levels' post-process settings

AI-assisted (Claude Code). BL2_MMO fork.

Lane V5-GRADE of the visual parity plan (`docs/fork/VISUAL_PARITY_PLAN.md`). The host now reads the scene-colour
settings of the game's post-process chain and of the levels, and draws them as a full-screen grade pass
(`crates/ow-host/src/post/grade.rs`, with marked hooks in `post.rs`, `render.rs` and `capture.rs`). With a grade
set, `SceneRenderer::encode_with` draws the scene, its ink outlines and its translucency into the grade's own target
(the renderer's format), then grades it into the caller's target; the grade's write is the output encode
(`crate::colour`). Without one (`set_grade(None)`, the default) nothing changes. Lane V5-CHAIN's chain framework is
to call the same hook at merge; `GradeSettings` is this lane's own small struct for that join.

Tools: bl-sdk and REA were not available on this machine, so nothing here was read from the running game or decoded
with REA. The evidence is the installed packages, read at run time through the definition store (class defaults
applied), and the public UDK pages `PostProcessEffectReference.html`, `ColorGrading.html` and
`PostProcessTechnicalGuide.html`. No engine source, shader dump or listing was read.

What the packages hold (the census `ow-host --capture` prints, lines `capture grade ...`):

- `WillowEngineMaterials.WillowScenePostProcess` ends with an `UberPostProcessEffect` (74 properties down from
  `PostProcessEffect`, all listed by the census). It serializes `bUseWorldSettings` True, `TonemapperType`
  `Tonemapper_Customizable`, `TonemapperRange` 14, `TonemapperToeFactor` 0, `TonemapperScale` 1.1, shadows (0,0,0),
  desaturation 0, and a vignette (colour (1.40, 0.57, 0.24), brightness 0.3, texture `Vignette_Gray`). Highlights
  0.8, midtones 1.3 and colorize 1 come from `Default__UberPostProcessEffect`. BL2's class declares no gamma
  property; no `ColorGrading_LookupTable` on the effect.
- `Engine.PostProcessSettings` declares `bEnableSceneEffect`, `Scene_Shadows`, `Scene_HighLights`, `Scene_MidTones`,
  `Scene_Desaturation`, `Scene_Colorize`, `Scene_TonemapperScale`, `ColorGrading_LookupTable`, `ColorGradingLUT`,
  each with its `bOverride_` flag. `Default__PostProcessVolume` sets the overrides of the enable flag, shadows,
  highlights, midtones and desaturation, not those of colorize, tonemapper scale and the table.
- Sanctuary_P: the persistent `WorldInfo` sets shadows 0.025, midtones (1.1, 1, 1), tonemapper scale 1.5; the
  other nine levels' `WorldInfo`s hold the engine defaults. 4 `PostProcessVolume`s: 2 in `Sanctuary_P` (priority 1
  at Zed's clinic, 5 at the north end), 2 in `Sanctuary_Light` (priorities 1 and 5 by the Raiders' HQ); each brush
  is one hull, read from the volume's `BrushAggGeom`; none tags a rotation, scale or pre-pivot.
- Glacial_P (read with `ow-package --properties`): 2 volumes (`Glacial_P` 1, `Glacial_Light` 1), midtone and
  desaturation tints; the persistent `WorldInfo` sets no scene field. Frost_P: 2 volumes, both in `Frost_P`, which
  override the lookup table to none (no table set); no scene field on its `WorldInfo`.
- No lookup table is named on any of the three maps.

Rules adopted (host readings, every one **UNVERIFIED for BL2**):

- Source of the settings: UDK documents that an effect with `bUseWorldSettings` True takes the volume's settings,
  else the `WorldInfo`'s. So the scene tone and the tonemapper scale come from the level settings; the tonemapper's
  type, range and toe factor (which `PostProcessSettings` does not declare) from the effect. With
  `bUseWorldSettings` False the effect's own tone and scale would be used.
- At a viewpoint: the persistent level's `WorldInfo` settings are the base; the enabled volume with the highest
  `Priority` whose brush holds the eye replaces each field it flags with `bOverride_`. No interpolation over
  `Scene_InterpolationDuration` (a capture is a still). `bEnableSceneEffect` False makes the tone neutral.
- The pass, per pixel: linear scene colour times the tonemapper scale; the tonemapper (Off: the plain sRGB encode;
  Filmic: UDK's documented `x / (x + 0.187) * 1.035`, gamma output; Customizable, which has no public formula: the
  host's `mix(L, S, mix(toe, 1, S))`, `S` the filmic curve divided by its value at the range, `L` the plain encode);
  then UDK's documented `((c - shadows) / highlights) ^ midtones` and `mix(c, luminance(c), desaturation)` in gamma
  space, with luminance weights (0.3, 0.59, 0.11), then colorize as a multiply; then a 16-cube table unwrapped to
  256x16 when one decodes (blue picks the slice, eight entries interpolated); back to linear for the output encode.

Exposure and the fog: the host has no HDR target. The scene shader writes its lit sum times the host's exposure (the
sun-and-sky peak normalised to 1) into an 8-bit target, so the tonemapper here runs on that normalised, clamped
value, and `TonemapperScale` multiplies it. The game's tonemapper takes HDR colour in the lights' units, which is what
lane V3-FOG's fog colour is in (it dropped the exposure because Sanctuary's haze drew too dark with it): in the
game's terms the fog's choice is the consistent one and the host exposure is the odd one. The grade treats both
alike and does not reconcile them; that needs an HDR scene target without the host exposure, its colour times
`TonemapperScale` fed to the curve (lane V5-CHAIN's framework).

Not drawn by this lane: the Uber entry's bloom, depth of field, motion blur and image grain (other lanes), and its
vignette, which is enabled but has no public formula (not ported; listed in the census). The window (`play.rs`)
does not call `set_grade` yet, so only captures grade; the coordinator joins it with the chain.

Visual check: before and after captures of the ten Sanctuary views (`local/visual/v5-grade/`). Eight views are in
no volume and draw the world settings (Customizable, scale 1.5, shadows 0.025, red midtone 1.1: slightly brighter,
a faint cyan cast); `zed_clinic` is in `Sanctuary_P`'s priority-1 volume (scale 2, red shadows 0.1, red highlights
0.8: a teal cast) and `raiders_hq` in `Sanctuary_Light`'s priority-5 volume (desaturation 0.2). The host drew this;
no real-game reference capture has been compared.

Joined with lane V5-CHAIN on 2026-12-06: the settings now come from the chain (its whole-replacement and override-flag
rule replaces the per-field rule above), and the grade is a pass on the chain's HDR image in the window as well as in
captures; see `docs/decisions/2026-12/2026-12-06-30-colour-grade-joined-to-the-post-process-chain.md`.
