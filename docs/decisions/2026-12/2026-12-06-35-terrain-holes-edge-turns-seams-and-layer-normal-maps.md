## 2026-12-06: Terrain holes, edge turns, seams and layer normal maps

AI-assisted (Claude Code). BL2_MMO fork.

Lane V2-TERRAINHOLES of `docs/fork/VISUAL_PARITY_PLAN.md`. Changed: a new `crates/ow-host/src/terrain/holes.rs`
(census, component strip check, layer normal upload and WGSL, tests in `terrain/holes/tests.rs`), and small marked
hooks in `terrain.rs` (module), `terrain/layers.rs` (bindings 6 and 7, three flat varyings, the blended layer normal in
`fs_terrain`, a `TerrainLayersGpu::normals` count), `capture.rs` (census and upload lines), `args.rs` and `main.rs`
(`--terrain-census`). `crates/ow-assets/src/terrain.rs` is unchanged. No sensitive file (`crates/ow-package/`,
`crates/ow-container/`, `Cargo.toml`, `rust-toolchain.toml`) was touched; no dependency was added.

Tools: bl-sdk live reads and REA are not installed on this machine, and no real-game session was asked for. The
evidence is the installed packages read with this repository's readers, `tools/terrain_decode.py`
(`decode_component_geometry`, whose walk and checks are ported), and the host's own runs.

### Holes and edge turns were already drawn; now they are checked on every test map

`ow_assets::terrain::read_terrain` already read the per-sample flag bytes, `Heightfield::cells` already left out a
cell whose corner flag has bit 0 set and split a bit-1 cell along the other diagonal, and the one index buffer
(`draw::terrain_mesh_scaled`) feeds both the scene pass and the terrain layer pass. What was missing was evidence
beyond Sanctuary. `holes::check_component` walks each `TerrainComponent`'s tail (bounds tree, the light map lane
V2-TERRAINLIGHT parses, the `(1, own index)` words, the vertex array header `(8, (SectionSizeX + 1) x (SectionSizeY +
1))`), checks every cooked vertex against the height grid, then checks the cooked index strip cell by cell: every
bit-0 cell absent, every other cell two triangles on the bit-1 diagonal, no triangle outside one cell. Any
disagreement refuses the component.

`ow-host --terrain-census MAP` (on the installed copy, 2026-12-07):

| Map | Terrains | Cells | Hidden | Flipped | Components | Strip agrees | Refused | Terrain pairs meeting |
|---|---|---|---|---|---|---|---|---|
| Sanctuary_P | 8 | 9,206 | 4,011 | 167 | 15 | 15 | 0 | 1 |
| Glacial_P | 8 | 16,753 | 4,274 | 1,949 | 16 | 16 | 0 | 3 |
| Frost_P | 7 | 15,394 | 3,280 | 630 | 8 | 8 | 0 | 4 |
| SouthernShelf_P | 17 | 14,887 | 5,162 | 3,081 | 17 | 17 | 0 | 11 |
| Dam_P | 1 | 6,144 | 3,465 | 179 | 1 | 1 | 0 | 0 |
| Grass_P | 15 | 41,772 | 9,801 | 4,710 | 18 | 18 | 0 | 18 |
| Interlude_P | 8 | 55,879 | 5,536 | 572 | 13 | 13 | 0 | 8 |
| Ice_P | 12 | 31,860 | 6,807 | 964 | 14 | 14 | 0 | 13 |

So on all 102 components of 76 terrains the cooked strip agrees with the flag reading (bit 0 hole, bit 1 flipped
diagonal). No flag byte has a bit above bit 1 set on any map. The vertex element's two trailing `i16` words stay
UNVERIFIED (not used).

### Tessellation: one quad per patch is the cooked full detail

Every one of the 76 terrains tags `MaxTesselationLevel` 1 and tags none of `MinTessellationLevel`,
`TesselationDistanceScale`, `CollisionTesselationLevel`, `bMorphingEnabled` or `NormalMapLayer` (class defaults
apply; their values are not read). Each component's cooked vertex array is exactly its section's sample grid, so the
host's drawing (one vertex per height sample, one quad per patch, at every distance) is the data's highest detail. No
LOD switching was added. Whether the game would subdivide further above level 1 is public UE3 behaviour, UNVERIFIED and
moot here.

### Seams

Inside a terrain actor every component draws from one mesh with shared vertices, so no crack can open at a component
edge (33 shared component edges over the eight maps), and the strip check confirms each component's own edge vertices
carry the grid's heights. Between terrain actors the census counts boundary samples within 1 uu in XY: 58 pairs meet,
most with a 0.00 uu largest height gap (the actors were authored to abut). A few pairs (Frost_P Terrain_0/Terrain_4,
Grass_P Terrain_4 with 16 and 8, Ice_P around Terrain_3/7/8/11/16) show large gaps on 2 to 22 points: from the counts
these read as boundaries crossing in XY at different heights, not abutting edges; the census line says how many points
of each pair are apart in height. Nothing is welded or moved.

### Decoration layers

No terrain on any of the eight maps tags `DecoLayers`, so nothing is drawn and no reader for its struct array was
written.

### Layer normal maps (new drawing)

Layer materials naming a normal map by lane V1-NORMAL's rules: Sanctuary 4 of 12, Glacial 5 of 7, Frost 2 of 7,
SouthernShelf 3 of 6, Dam 0 of 4, Grass 0 of 10, Interlude 5 of 8, Ice 3 of 8 (mostly the "sole cooked `_Nrm`
texture" rule; one "named" each on Glacial and Interlude). Blended layers with a normal map: 10 of 31 on Sanctuary.
`fs_terrain` now samples each mapped layer's normal from a compact linear array (binding 6, per-layer form and slice in
binding 7), perturbs the surface normal with lane V1-NORMAL's `perturb_normal` using a tangent along the layer's `u`
mapping row and a binormal along its `v` row taken through the model's linear part (derived, a host choice), blends
the layer normals by the same weights as the colours, and lights the sun, sky and run-time lights with the result
(light-map coefficients as before, as `fs_main`). On the Sanctuary capture: 10 layers mapped, 0 undecoded, 21 without
a map. How the game combines layer normals and the green channel's direction are UNVERIFIED.

### Specular

No layer material on any of the eight maps has a specular term by lane V1-SPEC's rule (0 on each), so the terrain pass
still draws none.

### What is verified and what is not

- Verified against the cooked data (structural oracles, not the running game): the flag bits' meaning matches every
  component's index strip on the eight maps; the cooked vertex grid is one vertex per sample.
- UNVERIFIED: the look of the layer normal maps (the host drew this; no real-game reference), the tangent basis, the
  blend of layer normals, the class defaults of the untagged tessellation properties.
