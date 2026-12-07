## 2026-12-06: Height fog from the levels' fog components

AI-assisted (Claude Code). BL2_MMO fork.

Lane V3-FOG of the visual parity plan (`docs/fork/VISUAL_PARITY_PLAN.md`). The host now reads every fog actor and
component the levels place and draws the enabled height fog as a per-fragment term in the scene shader (`fs_main`,
every pass), the terrain shader (`fs_terrain`) and the pawn skin shader (`crates/ow-host/src/fog.rs`, with marked
hooks in `render.rs`, `terrain/layers.rs`, `anim/gpu.rs`, `capture.rs`, `main.rs`, `lib.rs`). It is a per-fragment
term, not a post pass over depth, so translucent passes fog by their own blend mode without a second depth read.

Tools: bl-sdk and REA were not available on this machine, so nothing here was read from the running game or decoded
with REA. The evidence is the installed packages, read at run time through the definition store (class defaults
applied), and the `Engine.u` script read with `research/script_disasm.py`.

What the packages hold (the census `ow-host --capture` prints, lines `capture fog ...`):

- Sanctuary_P (all levels): 1 `Engine.HeightFog` with its `HeightFogComponent` (in `Sanctuary_Light`): enabled,
  `Height` 8014.5 (the actor's Z), `Density` 7e-6, `LightBrightness` 0.5, `LightColor` (166, 200, 251),
  `StartDistance` 5000, `ExtinctionDistance` 1e7. No exponential fog, no fog volume.
- Glacial_P: 2 `HeightFog` (the one in `Glacial_P` disabled; the one in `Glacial_Light` enabled, `Density` 2e-5,
  `LightBrightness` 2, `StartDistance` 4000) and 1 `ExponentialHeightFog` (`Glacial_Light`, disabled).
- Frost_P: 1 `HeightFog` (`Frost_Light`, enabled, `Height` 53388, `Density` 5e-6, `StartDistance` 8000) and 1
  `ExponentialHeightFog` (disabled).
- Each `HeightFog` and `ExponentialHeightFog` actor reads `bEnabled` false. Their `PostBeginPlay` (script) copies
  the component's `bEnabled` into the actor's, so the serialized actor value is the pre-play default and the
  component's flag decides. The exponential component's class declares `FogHeight`, which equals its actor's Z.
- Every level's `WorldInfo` holds `bFogEnabled` false, `FogStart` 400, `FogEnd` 4000, `FogColor` (128, 128, 255,
  192) (10 on Sanctuary, 8 on Glacial, 6 on Frost); disabled everywhere, so not drawn. The chain
  `WillowEngineMaterials.WillowScenePostProcess` (AO, edge detection, FXAA, uber) has no fog-named property.

What the host draws (formulas in `fog.rs`; **UNVERIFIED for BL2**, from the UDK documentation's description of
UE3's constant-density height fog, not from the game's shaders):

- Up to four enabled height layers, in level then export order (one is drawn on each test map). The ray from the
  camera to the fragment is fogged where it lies below `Height` and past `StartDistance`; transmittance
  `exp(-Density * length)`, capped by `1 - length / ExtinctionDistance`; colour `rgb * t + inscatter * (1 - t)`.
- The inscattered colour is `LightColor` (linear, the 2.2 power of `crate::lighting`) times `LightBrightness`,
  **not** times the host's exposure. With the exposure, Sanctuary's haze (exposure 0.14) drew darker than the sky
  beside it; the host's unlit materials and sky dome do not take the exposure either. A host choice: Glacial's
  layer (brightness 2) is above 1 in blue and clips. Settling it needs a real-game reference capture (lane V0-DIFF).
- Opaque, masked, translucent and sky fragments take the full term; additive ones only the transmittance; modulate
  ones none (UDK: modulative translucency is not fogged by height fog). That BL2's sky material allows fog is not
  read.
- The exponential term is implemented after UE's public exponential height fog (density falling with height, capped
  at `FogMaxOpacity`, two colours by the view's angle to the dominant light) but drawn nowhere: both test maps'
  exponential components are disabled.
- Fog volumes (none on the test maps) are counted and listed as skipped: they draw through their own mesh and
  translucent material, which is not ported.

Visible effect in the host's Sanctuary captures: the views inside the fog plane looking far (`skyline`, `bridge`;
slightly `gate`) gain a pale blue haze on distant terrain, and the constant-density layer's flat top shows as a hard line
against mountains above it (UDK names that hard cutoff as this fog type's known look). Interior views closer than
the start distance are unchanged. The host drew this; it is not claimed to look like the game.

Tests: `crates/ow-host/src/fog/tests.rs` (synthetic values): the fogged length, the layer from component values, the
extinction cap, skip reasons, the four-layer limit, the uniform packing, the exponential height source.
