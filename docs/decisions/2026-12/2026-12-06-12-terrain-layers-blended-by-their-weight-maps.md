## 2026-12-06: Terrain layers blended by their weight maps

AI-assisted (Claude Code). BL2_MMO fork.

Lane V2-TERRAINLAYERS of `docs/fork/VISUAL_PARITY_PLAN.md`. Changed: `crates/ow-assets/src/terrain.rs` (a new reader,
`read_weighted_maps`, appended; `read_terrain` is unchanged), `crates/ow-assets/src/scene.rs` (`TerrainActor` gains
`layers` and `weights`; the weight map textures are registered as scene textures), a new
`crates/ow-host/src/terrain.rs` module root and `crates/ow-host/src/terrain/layers.rs` (plan, upload, shader, tests),
and small marked hooks in `draw.rs` (a `DrawPlan::terrain_layers` field), `render.rs` (the vertex buffer layouts
shared, the terrain pass built at upload and bound for a blended terrain's batch), `capture.rs` (survey lines and
counts) and `lib.rs`. No sensitive file (`crates/ow-package/`, `crates/ow-container/`, `Cargo.toml`) was touched; no
dependency was added.

Tools: bl-sdk live reads and REA are not installed on this machine, and no real-game session was asked for. The
evidence is the installed packages read with this repository's readers, `tools/terrain_decode.py` /
`tools/prepare_terrain.py` (our own tools, whose layout and pairing this ports), and the host's own runs.

### Is Sanctuary's ground terrain?

Yes. Sanctuary_P and Sanctuary_Land hold 8 `Terrain` actors, all with weights that read. The white floor of the
`town_square` capture is `Sanctuary_P` `Terrain_3` (world bounds about x 5,656 to 12,056, y -3,473 to 3,567, z 3,499
to 3,869), next to `Terrain_6` and `Terrain_10` (the streets east and north of it) and `Terrain_7` (west). `Terrain_2`
is the slope under the town's west side, `Terrain_0` and `Sanctuary_Land` `Terrain_8` the far landscape, and
`Sanctuary_Land` `Terrain_3` the snow field by the bridge. So no other map was needed for this lane; no views file for
Glacial_P or Frost_P was added.

### The layout (the tool's, ported; UNVERIFIED beyond the installed Sanctuary terrains)

After the height and flag arrays `read_terrain` reads: optionally a `u32` equal to the layer count and that many
alpha maps (`u32` count equal to the weight grid, then the bytes); then a `u32` entry count (1 to 64), each entry a
`u32` count equal to the weight grid, the weight bytes, then `i32` SizeX, SizeY (the grid), the owner (this export)
and a non-zero `TerrainMaterial` reference; then a `u32` equal to the entry count and that many positive
`TerrainWeightMapTexture` references, entry `i` pairing with weight `i`. The weight grid is
`NumPatches x WeightmapTesselationLevel + 1` per axis. Any other shape is refused. Structural oracles on the installed
data: all 8 terrains read with every count, size and owner check passing; all 31 weighted materials pair by path with
a terrain material of their terrain's `Layers`; and all 31 weight map textures, decoded through the renderer's path
(linear, lane V0-COLOUR), equal their cooked bytes over the weight grid (`capture terrain upload: ... 31 from the
texture`).

### The rule (host's, UNVERIFIED against the game)

- One blended layer per weighted material, in cooked order, up to 16; its colour is its layer material's `Material`
  as an ordinary plan slot (its diffuse picked as every slot's is).
- Weights are filtered bilinearly with sample `(i, j)` at patch `(i, j) / tessellation` (the tool's mapping).
- Colour = sum(weight x texel) / sum(weight), the first layer's texel where the sum is 0. On the installed terrains
  the weights sum to 255 at 15,639 of 15,643 samples (254 or 256 at the other 4), so the division is a guard, not a
  claimed game rule.
- Mapping: a layer texel is sampled at `(x, y, z, 1) . U`, `. V` of the actor's local position in patch units. `U`,
  `V` come from the cooked `LocalToMapping` when it holds a non-zero entry. On all 31 installed layers it is all zero
  (not cooked), so they come from the terrain material's `MappingType` / `MappingScale` / `MappingRotation` /
  `MappingPanU` / `MappingPanV`, read as: the named plane, divided by the scale, turned by the rotation (degrees),
  then panned. All 31 layers are `TMT_Auto`, drawn as the XY plane, with scales from 1 to 7 and no rotation or pan.
  The old single-layer path tiled once per patch, because its scale came from the zero matrix; layers now tile once
  per `MappingScale` patches. Both readings are **UNVERIFIED** against the game.
- The lighting is the scene shader's, copied into the terrain shader (same baked-lighting inputs, so the terrain
  light-map lane's data reaches it).

Not done here: slope or height filters, noise, decoration layers, holes (lane V2-TERRAINHOLES), terrain light maps
(lane V2-TERRAINLIGHT), more than 16 layers per terrain (none on Sanctuary).

### Counts on Sanctuary_P (headless capture, this machine)

`capture terrain layers: 8 terrains blended, 0 single-layer; 31 layers (0 without a material); 31 weighted materials
read, 31 blended, 0 unpaired, 0 past the limit`. Upload: 20 layers textured, 11 grey, 0 resampled. The 11 grey
layers have materials whose scene and library readings give no diffuse candidate (for example
`Prop_Terrain.Materials.Mat_InterludeSandTracks`, `Env_Ice.Materials.Mat_PatchySnow`, `Mat_DirtySnow`,
`Mat_ColdGrass`, `Prop_Skybox.MoveMe.Mat_SolidSnow`), although their base's cooked texture list names `_Dif`
textures. That is the diffuse-inference gap of lane V0-GREY; the blend takes whatever slot diffuse that lane gives.
The SandTracks layer is one of them, so `town_square` still shows grey where it dominates.

"Looks like the game" is not claimed: there is no real-game reference capture at these views yet.
