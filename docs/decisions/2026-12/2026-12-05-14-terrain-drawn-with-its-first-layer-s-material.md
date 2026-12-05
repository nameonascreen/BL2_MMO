## 2026-12-05: Terrain drawn with its first layer's material

AI-assisted (Claude Code). BL2_MMO fork (not upstream ReBased).

**What changed.** `tools/prepare_terrain.py` draws terrain as "one labeled single-layer approximation"; the Rust host
now does the same instead of drawing it untextured (decision 2026-12-05-11).
- The scene (`TerrainActor::layer_material`) follows the actor's `Layers[i].Setup` (a `TerrainLayerSetup`), its
  `Materials[j].Material` (a `TerrainMaterial`), and that material's `Material`, read as an ordinary scene material.
  The first one that reads is kept, with the terrain material's mapping scale when `LocalToMapping` is a pure
  axis-aligned scale (`prepare_terrain.py` `mapping_scale`); otherwise the UVs are unscaled, as the tool leaves them.
- The draw plan gives each terrain mesh that material's slot. Its UVs are `(x * su, y * sv)` per sample.

**UNVERIFIED:** layer blending (only one layer is drawn), the weight maps, the UV semantics and the light maps, all as
in the tool's records.

**Seen headless (PandoraPark_P):** all 16 terrains resolve `Prop_Terrain.Materials.Mat_DesertSandRock`, none with a
pure mapping (unscaled UVs). This workspace lacks the texture caches the material's textures live in, so its software
render draws the material grey; on an install with the caches the texture should show. Not checked visually.
