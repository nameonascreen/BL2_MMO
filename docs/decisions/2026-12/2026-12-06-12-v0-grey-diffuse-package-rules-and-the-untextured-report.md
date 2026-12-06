## 2026-12-06: V0-GREY diffuse package rules and the untextured report

AI-assisted (Claude Code). BL2_MMO fork.

Lane V0-GREY of `docs/fork/VISUAL_PARITY_PLAN.md`. Changed: a new `crates/ow-host/src/material/diffuse_rules.rs`
(with its tests), and small marked hooks in `crates/ow-host/src/material.rs` (two calls, two `DiffuseSource`
variants, the module documentation) and `crates/ow-host/src/capture.rs` (the report printed). No sensitive file
(`crates/ow-package/`, `crates/ow-container/`, `Cargo.toml`, `rust-toolchain.toml`) was touched, and no dependency was
added.

Tools: bl-sdk live reads and REA are not installed on this machine, and no real-game session was asked for. The
evidence is the installed packages, read with this repository's readers, the host's own captures, and the choices
recorded in `tools/prepare_level.py`'s inspected tables. No layout was read or fitted (rule 4): the cooked texture
list is the existing reader's.

### Why surfaces drew flat white although the capture said "0 materials grey"

The capture's grey count only counts materials whose diffuse candidates all failed to decode. A material with no
candidate at all draws the plain grey texture without being counted. Each white surface in the Sanctuary captures was
traced to its batch (a temporary per-batch dump and captures with batches left out; not committed):

- **The town square floor is terrain** (`Terrain_3`, layer material `Prop_Terrain.Materials.Mat_InterludeSandTracks`).
  Layer blending is lane V2-TERRAINLAYERS'. Its material had no diffuse because its cooked list holds two `_Dif`
  textures; rule 2 below now gives it its sand texture, so the single-layer stand-in draws textured. The blend itself
  is not touched.
- **The big wall on the left of `town_square`, and most of the white slabs in `rooftops`, are
  `InterpActor_29`'s `Prop_Skybox.Meshes.SanctuarySky`**, drawn with the masked
  `FX_ENV_Sanctuary.Materials.Mat_Sanctuary_*_Teleported` materials (scalars `Phased` 0, `DomeAlpha` 5). With these
  batches left out, the town behind is drawn whole. It is a mover whose visibility (Matinee or Kismet) or opacity mask
  (the stripped graph) presumably hides it in the game: UNVERIFIED, and not this lane's (movers, material graph). It
  is left untextured with a reason (rule 2 is opaque only, below).
- **The tall white spire in `rooftops`** is `Prop_SancBuildings.Meshes.SancPillarArticulated*` with
  `Mati_SancSpire_Base` / `_Tile`, colour/luminosity masters with no same-named sibling (rule 1).
- **BSP surfaces** are not among them: all 12 BSP section instances on Sanctuary have a material and a diffuse.

### The rules (`diffuse_rules.rs`)

They run only after the existing rules (named parameter, sole unnamed `_Dif` sample, sole cooked `_Dif`, sole cooked
texture) found nothing, and they name no material or texture.

1. **Colour/luminosity masters.** A chain naming both a `Color` and a `Luminosity` texture parameter combines a
   hue/saturation atlas and a luminosity atlas. Neither is a base colour, and the sole-cooked-texture rule had picked
   the luminosity atlas (`SancBuilding_Roofs_L`) for `Prop_SancBuildings.Optimization.Mati_SancBuild4a`: the neon
   walkways the tool's `REGULAR_DIFFUSE_FALLBACKS` comment describes. Such a material now takes the diffuse of the one
   other scene material of the same package with the same object name (the tool's
   `same_package_regular_diffuse_fallback_v1`, without its table); with none, it stays untextured. On Sanctuary the
   rule gives `Optimization.Mati_SancBuild4a` the texture the tool chose (`SancBuild4a_Dif`, through
   `Prop_SancBuildings.Material.Mati_SancBuild4a`), and finds no sibling for the two spire materials.
2. **First unclaimed cooked `_Dif`.** An opaque material whose cooked list holds several distinct `_Dif` textures
   takes the first in list order, leaving out any its chain binds under a named non-diffuse parameter. On Sanctuary it
   gives every material in the tool's `INSPECTED_COLOR_FALLBACKS` the texture the tool's inspector chose (moon base,
   chemical tank, glacier, ice road, icicles through the claimed `p_InternalGlowTexture`, distant mountains, distant
   and terrain snow, sand tracks, cold grass), plus `Mati_Glacier2x`, `Mat_IceRoad` and `Mati_DryGrassRocks`, which the
   table did not list. Why the compiled resource's texture order puts the base colour first is not known: this is
   fitted to the inspected choices (UNVERIFIED). It disagrees with one: for `Prop_Skybox.MoveMe.Mat_SolidSnow` (a
   terrain layer, read only with lane V2-TERRAINLAYERS' layer materials) it takes `DirtySnow_Dif`, where the
   inspector chose `SnowDrift_01_Dif`. The tool applied its table to opaque materials only. On Sanctuary's
   masked materials the rule would pick a lens flare for two eye lenses and a smoke overlay for a rock, so it is
   limited to opaque ones.

Not ported, because they are colour calibrations or channel recipes and not diffuse inferences: the tool's
`INSPECTED_SCENE_MATERIAL_RECIPES` (emissive layers, the world map's mask palette), tints and emissive scales.

### Counts on Sanctuary_P (this machine, resident mips only)

`--capture` now prints an `untextured` report: section instances drawn with a texture by kind, and the untextured
ones by kind and reason with their materials.

- Before (same report, rules switched off): 165 untextured section instances, 29 materials (constants left out),
  plus 1 material on a wrong texture (the luminosity atlas above).
- After: 90 section instances, 17 materials; textured 4302 static mesh, 8 terrain and 12 BSP section instances.
  Upload: 459 textures (was 451), 0 failed.
- What stays untextured, with its reason:
  - 9 instances, no material on the section (null reference): `ResistanceBanner_03` section 1, `VendingIcon`.
  - 6 instances, 2 colour/luminosity masters with no sibling (the spire).
  - 1 instance, `Mat_WorldMap`: its cooked list holds only a packed mask (`_Comp`) and a cube.
  - 8 instances, 5 masked materials with several cooked `_Dif` (rule 2 is opaque only): the three `SanctuarySky`
    teleport materials, `Master_HyperionEye_INST`, `Mati_ClapTrapLensTeal`.
  - 66 instances, 8 blended materials with no diffuse, not drawn (as before; fog sheets, water, transitions).
  - Left out of the totals: 53 instances of `Common_Materials.Environment.Master_Black`, drawn as its unconnected
    `DiffuseColor` constant (black), as the graph says.

### With lane V2-TERRAINLAYERS

The coordinator reported that 11 of the 31 terrain layer materials of V2-TERRAINLAYERS' blend got no diffuse
(`Mat_InterludeSandTracks`, `Mat_PatchySnow`, `Mat_DirtySnow`, `Mat_ColdGrass`, `Mat_SolidSnow` among them). That
branch was merged into this one without a commit, built and captured, then the merge was aborted (this commit does not
contain it). With rule 2 its capture printed "layers 31 textured, 0 grey". The layer materials named above took
`InterludeSandTracks_Dif`, `DirtySnow_Dif`, `DirtySnow_Dif`, `LichenTerrian_Dif` and `DirtySnow_Dif` (the last one
differs from the tool's inspector, above). The coordinator resolves the merge.

### Verification

- Unit tests on invented values: `material::diffuse_rules::tests` (5 tests).
- Host captures before and after: `local/visual/v0-grey/before/` and `after/` (not committed).
- Not compared with the game. Every rule is UNVERIFIED as the game's look; rule 2's list-order reading is fitted to
  the tool's inspected choices, which were themselves checked against host screenshots, not the game.
