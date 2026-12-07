## 2026-12-06: Terrain baked lighting: component light maps and shadow maps in the terrain pass

AI-assisted (Claude Code). BL2_MMO fork.

Lane V2-TERRAINLIGHT of `docs/fork/VISUAL_PARITY_PLAN.md`. Changed: a new `crates/ow-host/src/terrain/light.rs` (reader,
plan, table, shader, tests) and small marked hooks in `lightmap.rs` (the light map body moved into `parse_light_map`,
the shadow map read moved into `sun_shadow_map`, both unchanged in behaviour; `texture` made `pub(crate)`; a
`SceneLighting::terrains` field filled at the end of `read`), `terrain/layers.rs` (a `PlanLayers::light` field, group 3
binding 5, the table's WGSL and two hooks in `fs_terrain`), `draw.rs` (a blended terrain's batch binds its atlases'
lighting slot), `render.rs` (the slots' decode results passed to the terrain pass) and `capture.rs` (census lines). No
sensitive file was touched; no dependency was added.

**Where terrain lighting lives.** Fitted with the repo's readers on the 15 `TerrainComponent`s of Sanctuary's eight
terrains (no listing read). The tagged `ShadowMaps` array names one `ShadowMap2D` per component, each of the dominant
directional light (read as lane H9 reads a static mesh's). The untagged tail, after the bounds tree (a count, 37 bytes
per node), holds the same light map structure as a static mesh component's LOD: type word, light GUID array, three
coefficient slots, atlas UV scale and bias. Oracles, all 15 passing: the light map parses, is followed by `(1, the
component's own export index)` and then the vertex array header `(8, (SectionSizeX + 1) x (SectionSizeY + 1))` that
`tools/terrain_decode.py` already checks against the height grid. That tool's "u16 array with a 14-byte opaque stride"
and "opaque 72-byte block" are this GUID array (16 bytes each) and the slots; its own walk is unchanged.

**How atlas rectangles map over the patches (UNVERIFIED).** Every light-map and shadow-map rectangle is `S x r + 9`
texels per axis against its atlas's `SizeX` / `SizeY` (`S` patches, `r` = `StaticLightingResolution`, taken as 4 where
not serialized: only Terrain_10 omits it, and only its rectangles fit 4). Light-map biases fall on whole texels, shadow
biases half a texel in. Neighbouring components' atlas rows agree across their shared edge over texels `2 .. S x r + 6`
and not over the outer two each side, a band symmetric about `4 .. 4 + S x r`. The host reads: patch vertex `k` at
texel `4 + k x r`, sampled at the texel centre; atlas U along local X, V along local Y. The orientation was checked
only by eye (shadows meet their casters' bases in the `gate` view).

**Drawing.** Blended terrains carry a table of up to 16 components (rectangle, the two affine maps, scales, modes);
`fs_terrain` takes the fragment's component and applies `fs_main`'s texture light map and shadow map rules. A
terrain's components must share the terrain's first atlases (all do on Sanctuary); per-vertex light maps and terrains
drawn by the scene pipeline are counted, not lit. Terrain keeps its own lighting rule otherwise (no specular or normal
maps added). Capture census: 8 terrains, 15 components, 15 texture light maps, 15 shadowed, 15/15 rectangles fit for
each; plan and upload 15 lit, 15 shadowed, 0 skipped.

**UNVERIFIED:** the padding and texel-centre reading, the atlas orientation, the default resolution, how the game
combines the coefficients and filters across component seams. Nothing here was checked against the running game.
