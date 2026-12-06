## 2026-12-06: Foliage drawn with cull distances and wind sway

AI-assisted (Claude Code). BL2_MMO fork.

Lane V2-FOLIAGE of `docs/fork/VISUAL_PARITY_PLAN.md`. Changed: a new `crates/ow-host/src/foliage.rs` (with its tests in
`foliage/tests.rs`), and small hooks marked "Lane V2-FOLIAGE" in `draw.rs` (`Instance::wind`, `DrawPlan::foliage`,
the counts and cull registration in `DrawPlan::build_visible`), `render.rs` (the shader's `wind` and `wind_dir`
material fields, `foliage_wind` in `vs_main`, the time in the globals' `params.y`, the normal columns' padding
written from `Instance::wind`, `write_instance` keeping that padding, the per-frame cull in `encode_with`,
`set_time` / `advance_time`, the viewer's clock), `material.rs` (`MaterialLibrary::foliage`, read last in
`MaterialLibrary::read`), `capture.rs` (the clock set per frame, the foliage report lines), `play.rs` (the clock
advanced per frame), `lib.rs` (the module), and a `foliage: Default::default()` line in six test `DrawPlan`
literals. No sensitive file (`crates/ow-package/`, `crates/ow-container/`, `Cargo.toml`, `rust-toolchain.toml`) was
touched, and no dependency was added.

Tools: bl-sdk live reads and REA are not installed on this machine, and no real-game session was asked for. The
evidence is the installed packages, read with this repository's readers (`ow-package --census`, `--names`,
`--exports`, `--properties`; `props::read_tagged` and the definition store in the host) and the host's own captures.
No layout was read or fitted (rule 4): every value is a tagged property.

### Which foliage kinds the test maps hold

Counted with `ow-package --census` and `--names` on every `Sanctuary_*`, `Glacial_*` and `Frost_*` package, and again at
run time over the levels each scene loads (`foliage::KindCensus`):

| Map (levels loaded) | StaticMeshComponent | StaticMeshActor | StaticMeshCollectionActor | Foliage / instanced classes | Terrains (with `DecoLayers`) |
|---|---|---|---|---|---|
| Sanctuary_P (10) | 4890 | 310 | 48 | none | 8 (0) |
| Glacial_P (8) | 2312 | 84 | 24 | none | 8 (0) |
| Frost_P (6) | 5111 | 101 | 45 | none | 7 (0) |

No package of the three maps exports an `InstancedFoliageActor`, an `InstancedStaticMeshComponent`, a foliage component
or a SpeedTree class, and `DecoLayers` is in none of their name tables. Their plants are plain static mesh components
in collections and on static mesh actors, which the scene loader already placed. The lane adds no placement source; a
level holding one of the absent kinds would be counted and reported as not read.

### What is foliage, culled and swayed (all UNVERIFIED as the game's look)

- **Foliage**: a placement whose effective section material has a base `Material` tagging `bUsedWithFoliage` true, or
  that moves with wind. The flag is wider than plants (rugs, rocks, signs, light cones on Glacial_P and Frost_P set it);
  those are counted with the plants. Masked leaves already discard under their material's `OpacityMaskClipValue`
  (lane H8); no change was needed there, only counting.
- **Cull distance**: the component's own `CachedMaxDrawDistance`. On the three maps static mesh components tag it and
  `MaxDrawDistance` (components over the levels loaded: Sanctuary_P 3902 and 233, Glacial_P 2046 and 13, Frost_P
  4111 and 1069), never `LDMaxDrawDistance` or `MinDrawDistance`. A drawn foliage instance is hidden while the eye is
  farther than that distance from its world bounds' centre (LOD 0 vertex box through its transform) and restored
  inside it, by rewriting its world matrix in the instance buffer only when its state changes. UE3's public rule;
  no `LODDistanceFactor` or field-of-view scale; `MaxDrawDistance` not applied. Movers are never culled here.
  Non-foliage distances are counted and left to lane V2-CULL.
- **Wind**: a base material tags `WorldPositionOffset` only where the input was connected (its expression is stripped
  and serialized null; inferred, UNVERIFIED as a rule). With `p_WindSpeed` / `p_WindWaveLength` / `p_WaveScale` (or
  `Wind_Speed` / `Wind_Scale`): a base-anchored travelling wave along one fixed world direction. With `BaseSwayPower` /
  `SecondarySinePower` / `TimeStep` / `swayDirection`: a swing about the mesh's top along `swayDirection`. Each
  parameter's unit is the stripped graph's, so the scales are host choices: 4 uu per `p_WaveScale`, 0.5 Hz per
  `p_WindSpeed`, 1024 uu per `p_WindWaveLength`, 0.4 Hz per `TimeStep`, `BaseSwayPower` as a fraction of the mesh's
  height; capped at 2 Hz and at a tenth of the mesh's height (Frost_P's flags set `p_WindSpeed` to 25 and
  `p_WaveScale` to 250). An offset with no known parameter (character materials, the aurora) and parameters with no
  offset (Frost_P's covered crates, water) are counted and not moved.
- **Time**: the scene renderer had no time input. It now has a clock (`SceneRenderer::set_time`, `advance_time`)
  written into the globals: the capture sets it to `capture::FRAME_SECONDS` per frame from 0 at each view (still
  deterministic), the play loop and the viewer advance it by their frame interval.

### Counts (headless captures on this machine's install copy)

| | Sanctuary_P | Glacial_P | Frost_P |
|---|---|---|---|
| Foliage placements read (collections / actors) | 149 (118 / 31) | 15 (14 / 1) | 141 (99 / 42) |
| Drawn / hidden / no mesh / bad transform | 149 / 0 / 0 / 0 | 15 / 0 / 0 / 0 | 141 / 0 / 0 / 0 |
| Drawn with a cull distance (movers, not culled) | 144 (0) | 15 (1) | 136 (13) |
| Drawn with wind | 38 | 1 | 50 |
| Section instances: masked / opaque / blended / skipped by the plan | 172 / 7 / 0 / 0 | 11 / 0 / 2 / 3 | 141 / 5 / 2 / 0 |
| Masked clip values | 0.3333 x172 | 0.3333 x9, 0.5 x1, 0.333 x1 | 0.3333 x136, 0.333 x4, 0.5 x1 |
| Cull entries uploaded (in batches not uploaded) | 174 (0) | 11 (0) | 127 (0) |
| Materials: used with foliage / wave / hanging / offset unknown / parameters without offset | 15 / 5 / 1 / 8 / 4 | 10 / 1 / 0 / 11 / 1 | 13 / 11 / 1 / 7 / 5 |
| Other drawn placements with a distance (V2-CULL's) | 3579 | 1947 | 3693 |

Culled by distance per view (of the cull entries): Sanctuary `overview` 174, `start_street` 83, `town_square` 57,
`moxxi_bar` 104, `gate` 174, `bridge` 174, `rooftops` 87, `skyline` 166, `raiders_hq` 91, `zed_clinic` 41; Glacial
`glacial_shrubs` 1, `glacial_race_flags` 2; Frost `frost_bandit_flags` 76, `frost_streamers` 67. The 3 skipped
Glacial sections are blended materials with nothing to draw (lane H8's rule). Before / after captures are under
`local/visual/v2-foliage/` (not committed); the Sanctuary views that changed show distance-culled cloth in `overview`
and the swaying `Mati_ResistanceBanners_Wind` banner in `raiders_hq`.

### Not verified

Every look claim waits for a real-game reference (lane V0-DIFF). The foliage flag as the game's notion of foliage, the
cull rule and its bounds, and the whole wind motion (direction, amplitude, frequency, shape) are UNVERIFIED; only
"which placements carry the flag", "which distance each component tags" and "which materials ask for wind" are read
from the packages.
