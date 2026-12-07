## 2026-12-07: Animated materials: the day-night Matinee's material tracks applied from its start position

AI-assisted (Claude Code). BL2_MMO fork.

**Why.** Lane V1-ANIM of the visual parity plan: find what animates materials in the packages and apply it per frame
from the renderer's clock. Lane V2-SKY had read the day-night Matinee's sky tracks but left them unapplied, because the
Matinee's position at map start was not read. No bl-sdk live read and no REA decode were available (neither is
installed here); the evidence is the packages, read with `ow-package --exports` / `--properties` and an array schema,
and the script disassembler's reading of two functions (own words only below).

**What the packages say.**

- **Graph expressions.** An export census of all 563 base-game `CookedPCConsole` packages finds no instance of
  `MaterialExpressionPanner`, `Rotator`, `Time`, `Sine` or `Cosine` in any cooked material: they appear only as class
  definitions in `Engine.u`. The cooked materials keep parameter expressions only. On Sanctuary the host counts 418
  materials and 12640 surviving expressions, none of an animating class.
- **Motion-named parameters** survive (Sanctuary: 9 names, such as `PanningSpeed`, `Speed`, `p_WaveSpeed`,
  `p_DecalRotate`, `p_WindSpeed`). With the graph stripped, a name gives neither the axis nor what the value scales,
  so none is applied and no speed is invented.
- **`MaterialInstanceTimeVarying`.** 672 in 100 packages; none in a Sanctuary scene material's chain (Sanctuary's 18
  are weapon-impact decals spawned in play).
- **Matinee material tracks.** `Sanctuary_Light`'s `WillowSeqAct_DayNightCycle_0` (class defaults `bLooping` and
  `bForceStartPos` true) plays `InterpData_2` (length 200). Its `ForceStartPosition` variable link names a
  `WillowSeqVar_TimeOfDay` and its `PlayRate` link a `WillowSeqVar_DayNightCycleRate`. A level-load event plays it at
  "Loaded and Visible" ("Play if Barge has been completed"); another reaches it through `SeqAct_SetFloat_0` ("not
  completed"; value 1.49, empty `Target`), both gated by mission enable conditions on `GD_Episode02.M_Ep2a_MoreGuns`.
  `WillowGameReplicationInfo.TimeOfDay` has no serialized default, so it is 0, and no decoded script function of
  `WillowGame.u`, `GearboxFramework.u` or `Engine.u` writes it. The replication info's `PostBeginPlay` sets its day-night
  rate base value from `GlobalsDefinition.DayNightCycleRate`, which `GD_Globals.General.Globals` keeps at 0.1 (a 2000 s
  cycle). The globals also set `DawnTime` 103 and `DuskTime` 21. The Matinee's event track fires `LightsOn` at 7.6 and
  `LightsOff` at 106, so position 0 is day by both readings.
- `LightsOn` / `LightsOff` play or pause four building-light Matinees (`SeqAct_Interp_2`..`_5`, one-key `BuildingLights`
  vectors). The level's `IO_TimeOfDayQuerry` custom events `ItIsDayTime` / `ItIsNightTime` link the same ops the same
  way, which corroborates the gate reading.

**What changed** (`crates/ow-host/src/material/animated.rs`, new; marked hooks in `material.rs`, `draw.rs`,
`render.rs`, `capture.rs`, `sky.rs` and the `DrawPlan` test literals):

1. Every level's Matinee ops, level-load events, event tracks and material tracks are read. The start position, rate,
   length and looping come from the rules above. Ops whose state follows a started op's event keys are "gated": the
   last key at or before the master's position, wrapping round its loop, decides whether they play.
2. Time-varying instances are read and evaluated (offset, cycle, loop, normalize, auto-activate) where a chain has
   one.
3. Each frame the renderer writes the driven values into the slots' existing uniform fields: the sky dome's
   `Time_of_Day`, `sky_brightness`, `p_CouldBrightness`, `cloud_cap_opacity`. It also writes a sky layer's
   `p_EnableAurara`, a tint parameter (as a ratio to its static value) and an emissive colour or strength parameter
   (the same way). Material uniform buffers gain `COPY_DST`; no pipeline or bind group is rebuilt.
4. `--capture` prints the census: animating expressions, motion names, time-varying entries, each Matinee op that
   drives a material track with its start and gate, the refused tracks, each slot's driven fields and the drivers with
   no host field, and the values at each view.

**Sanctuary counts.** 6 driven scene materials (26 Matinee drivers); 1 slot written (the dome: `Time_of_Day` 75,
`sky_brightness` 10, `p_CouldBrightness` 0.2, `cloud_cap_opacity` 1 at the captures' clock, where the static instance
draws 170, 1, 1, 1). Drivers with no host field: `BuildingLights` (4 slots), the moon's and moon base's parameters, the
water's fog parameters and `Sun_spot_brightness`. Tracks of ops not started at load (the shield, Episode 4 and 8
emissives, the Episode 8 teleport) are refused with their reason. Captures stay deterministic (the same bytes twice);
5 of the 10 views changed, the ones that show the sky.

**What is UNVERIFIED.**

- That the native time of day starts at 0 in a fresh session. Native code may set it, and a joined session takes the
  host's value.
- That the native day-night op advances by `PlayRate` per second and loops as stock UE3's Matinee does.
- That a material track drives only placements whose material is its `TargetMaterial`.
- That a paused, never-played gated op applies nothing, and that gated ops play from the map's start.
- The time-varying evaluation (public UE3 behaviour; no BL2 scene uses it here).
- That the sky's look at day start matches the game. No real-game reference capture was compared: the host drew this.

**Not changed.** No UV motion is drawn (no source gives one). The renderer's light, fog and colour tracks of the same
Matinee (`InterpTrackFloatProp`, `ColorProp`) are not applied, so the sun and fog keep their static values while the
sky follows the clock.

**Checks.** `cargo test --workspace --release --no-fail-fast`: 5109 passed, 4 failed (the known numeric-oracle
failures). Sanctuary bring-up 0 failures (the process was killed for memory after bring-up, exit 137, the known limit).
Before and after captures under `local/visual/v1-anim/`.
