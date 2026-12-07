## 2026-12-06: BSP baked lighting from model component elements

AI-assisted (Claude Code). BL2_MMO fork.

Lane V2-BSPLIGHT of `docs/fork/VISUAL_PARITY_PLAN.md`. Changed: a new `crates/ow-host/src/bsp_light.rs` (with
`bsp_light/tests.rs`), and small marked hooks in `crates/ow-assets/src/bsp.rs` (each polygon keeps its vertices'
light-map UVs and its node's component back references), `crates/ow-host/src/lightmap.rs` (`SceneLighting::bsp`,
read after the static mesh components; `texture`, `class_of` and `vector2_of` made crate-visible), `draw.rs`
(`bsp_mesh` now wraps `bsp_light::mesh`; the BSP loop gives each section its element's lighting slot;
`PlanStats::bsp_light`), `capture.rs` (census lines) and `lib.rs`. No sensitive file (`crates/ow-package/`,
`crates/ow-container/`, `Cargo.toml`, `rust-toolchain.toml`) was touched; no dependency was added.

Tools: bl-sdk live reads and REA are not installed on this machine, and no real-game session was asked for. The
evidence is the installed packages read with this repository's readers, `tools/bsp_decode.py` (our own tool, whose
component framing and membership checks this ports), lane H9's static mesh light-map layout, and the host's own runs.
No listing was read.

### Where BSP lighting lives (fitted; UNVERIFIED as the game's meaning)

Each `Engine.ModelComponent` of a level's root model holds, after its tags: the model reference, a word that is 1, and
its elements. An element is a light map type word (0 or 2), for type 2 an array of 16-byte GUIDs and the 64-byte block
the tool left opaque, then the component's own reference, the material reference, its node indices (16-bit), an array
of references and an array of 16-byte GUIDs; the component ends with its ordinal and node indices. The 64-byte block
is read with lane H9's static mesh texture light map shape: three slots of a texture reference and a scale of three
floats, then a UV scale and a UV bias. The element's reference array is read as shadow maps, and each one is checked to
be a `ShadowMap2D` export; its `LightGuid` picks the dominant light's, as for static meshes.

The light-map UV of a polygon vertex is the first float pair after the two ints of the model's 24-byte vertex record,
mapped by the element's rectangle (`uv * scale + bias`) and by the shadow map's `CoordinateScale` / `CoordinateBias`,
exactly as a static mesh's light-map UV is. No padding term was added: the UVs are stored per vertex, unlike terrain's.

### Oracles (Sanctuary_P, all levels)

- 10 root models, 228 nodes; 24 model components, all 24 tails consumed exactly to their exports' ends, 0 refused.
- Every element's self reference names its component; every node's polygon material is its element's; the component's
  nodes are its elements' union with no duplicate; every node's component ordinal and position back reference (node
  int 3, the tool's `n[7]`) match. A first run that read node int 7 instead refused all 24 components on this check,
  which is how the right int was found.
- The components cover all 228 nodes exactly once (0 uncovered, 0 covered twice).
- 105 elements: 77 with a texture light map (every slot 0 and 1 reference a `LightMapTexture2D`; 0 third
  coefficients), 28 with none; 22 shadowed by the dominant light, 0 shadow maps of other lights.
- Light-map UVs of lit polygons: 1,922 coordinates inside [0, 1], 0 outside; after the light-map and shadow-map
  rectangles, 2,430 inside the atlas, 0 outside.

Glacial_P: 8 root models with 0 nodes, no components. Frost_P: 4 root models with 0 nodes, and one (`0:4307`) that the
existing geometry reader refuses ("a non-convex or reversed polygon"), so it is neither drawn nor lit; that refusal
predates this lane and is not changed here.

### Drawing

A lit BSP model is one mesh with one section per (material, element). Each section's instance takes the element's
light map rectangle and coefficient scales and the shadow map's rectangle and mode, and its lighting slot is shared
with the static meshes' by its (coefficient 0, coefficient 1, shadow) textures, so `fs_main`'s existing light-map path
draws it; no shader change. On Sanctuary 105 BSP section instances are drawn (12 before): 77 lit by a texture light
map, 22 shadowed, 28 on the sky term because their element carries no light map (0 for lack of model lighting, 0
uncovered). One new lighting slot (586 to 587): the BSP elements share atlases with the static meshes. Four of the ten
capture views change (overview, start_street, rooftops, skyline), mainly the BSP storefront wall by the start street,
which went from near black to lit. That is what the host drew; no real-game reference was compared.

### UNVERIFIED

The meaning of every field beyond its shape; that the first vertex float pair (not the second, the tool's back-face
pair by position) is the light-map UV; how the game combines the coefficients (lane H9's fit); the header word of 1;
the 28 elements without a light map being meant to be unlit by baked light.
