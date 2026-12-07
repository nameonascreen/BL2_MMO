## 2026-12-06: Static mesh vertex colours and a vertex paint layer by name

AI-assisted (Claude Code). BL2_MMO fork.

Lane V1-VCOLOR of `docs/fork/VISUAL_PARITY_PLAN.md`. Changed: a new `crates/ow-host/src/draw/vertex_colour.rs` (tests
in `draw/vertex_colour/tests.rs`), and small hooks marked "Lane V1-VCOLOR" in `lightmap.rs` (the override colours
lane H9's tail reader already parsed are now kept: `RawLod::override_data`, `ComponentLight::override_colours`),
`draw.rs` (`LightingSlot::colours`, `DrawPlan::vertex_colour`, a component with override colours gets its own
lighting slot), `material/normal.rs` (the tangent buffer carries each vertex's colour word after its tangent word),
`render.rs` (vertex attribute formats, the shader, the `Material`'s `paint` vec4 after the specular's, so
`MATERIAL_BYTES` grows by 16; group 1 binding 8 the paint texture), `capture.rs` (census lines), and a
`vertex_colour` / `colours` line in the test `DrawPlan`, `LightingSlot` and `ComponentLight` literals. No sensitive
file (`crates/ow-package/`, `crates/ow-container/`, `Cargo.toml`, `rust-toolchain.toml`) was touched, `ow-assets`
was not changed (its mesh reader already decodes the colour stream), and no dependency was added.

Tools: bl-sdk live reads and REA are not installed on this machine, and no real-game session was asked for. The
evidence is the installed packages, read with this repository's readers, and the host's own captures.

### What the packages hold (no new layout)

- A static mesh LOD's colour stream: already decoded by `ow_assets::mesh` (the C++ reader's layout). LOD 0's first
  vertex-count entries are used; which half of a doubled stream the game binds stays UNVERIFIED, as before.
- A `StaticMeshComponent`'s per-vertex override colours: the flag byte and 4-byte colours at the end of each LOD of
  the component's tail, lane H9's fitted layout (decision 2026-11-16-65), whose oracles already consume every
  Sanctuary tail exactly. Used only where the count equals the mesh's LOD 0 vertex count.

### Sanctuary census (`--capture`, Sanctuary_P)

- 430 decoded meshes, 53 with a colour stream (52 of the 420 plan meshes). Their section materials' `sw_VertexPaint`
  switch: absent 26, off 33. The stored values are mostly black-transparent, white-opaque and black-opaque.
- 12 components carry override colours, all 12 matching their mesh's vertex count; their materials' switch: absent
  8, off 4.
- **The graph:** 124 base materials walked (every input, every surviving expression), 0 unread: **0
  `MaterialExpressionVertexColor` expressions survive**, no input walk reaches one, no surviving expression takes one
  as an input. The cooked graphs keep parameter nodes only (lane V1-PARAMS). So no vertex colour use is backed by
  the graph, for diffuse, opacity or anything else.
- **The names:** `sw_VertexPaint` is in 230 chains, on in 1 (`Mati_GlacierRocks2XVertexPaint`, base
  `Master_Rocks`), off in 229. With it: `p_DiffuseVertexPaint` (texture, 15 chains), `p_VertexPaintDifMod` (vector,
  230), `p_VertexPaintNoise` (texture, 233), `p_VertexPaintNoiseMod` (vector, 232), `p_VertexNoiseUVMod` (scalar, 15).
  The one chain with the switch on names `Snow_Dif` as its paint texture and draws one placement, a glacier rock whose
  mesh has a colour stream (black or white at every vertex, R = G = B) and no override.

### What is drawn

- The colour reaches the scene shader at every vertex, with no new attribute location (all 16 are in use): vertex
  buffer 3 (lane V1-NORMAL's tangents) is now 8 bytes per vertex, location 10 read as two `u32`s, the tangent word
  (the same bytes, unpacked the same way) then the mesh's colour word (white where the mesh has none); vertex buffer
  2 (the per-vertex light map) is now 16 bytes per vertex, location 15 read as four `u32`s, the two samples, then the
  component's override colour and a flag. The vertex shader takes the override where the flag is set, else the
  mesh's colour, as R G B A.
- **Applied by name (UNVERIFIED):** where the drawn permutation has `sw_VertexPaint` on and the chain names a paint
  texture, `diffuse = mix(diffuse, paint x p_VertexPaintDifMod, vertex colour R)`. One slot on Sanctuary. The red
  channel and the direction (white paints) are host choices: the stripped graph would say. On the painted mesh all
  three channels are equal, so the channel choice draws the same there, and its white vertices sit higher (mean Z
  +15 uu against -53), which fits snow on the upper part, supporting, not proof. The noise texture and modulation
  are counted, not applied: no evidence gives their formula.
- Everywhere else the colour is carried and not used: no evidence says those materials read it.
- Colours are used as stored, each byte over 255, with no colour space conversion (UNVERIFIED). A mesh without a
  colour stream reads white (public UE3, UNVERIFIED for BL2).

### Checks

- `cargo test --workspace --release`: 5018 passed, 4 failed (the 4 known Linux numeric-oracle failures), 71
  ignored; 5 new tests in `draw/vertex_colour/tests.rs` and one more assertion in the light-map tail test.
- Headless bring-up: 0 "world bring-up failure" lines (killed for memory after bring-up, exit 137, the known limit).
- Captures before and after under ignored `local/visual/v1-vcolor/`: the ten named views differ by at most 8 levels
  per channel (the painted rock is not in them); two extra views of the painted rock (`views_vcolor.toml`, kept there)
  show snow over its upper part after, plain rock before. "The host drew this": no real-game comparison was made.

### What is UNVERIFIED

- That `sw_VertexPaint` and its parameters blend a second diffuse by the vertex colour, the channel, the direction,
  and the unapplied noise terms.
- That an override list replaces the mesh's colours for that component, and that a mesh with no stream reads white.
- The colours' colour space, and which half of a doubled colour stream the game binds.
