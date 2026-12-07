## 2026-12-06: V1-TRANSLUCENT: blended materials with no diffuse drawn from package evidence, sorted by section centre

AI-assisted (Claude Code). BL2_MMO fork.

Lane V1-TRANSLUCENT of `docs/fork/VISUAL_PARITY_PLAN.md`. New module `crates/ow-host/src/render/translucent.rs`
(with its tests), small marked hooks in `render.rs` (module declaration, one material-uniform `vec4` after lane
V1-EMISSIVE's, the shader's `translucent_base` call, the upload's alpha check, the sort point, the
`SceneRenderer::translucent_skipped` field), `draw.rs` (the `MaterialSlot::translucent` field and the per-slot count
of section instances the plan leaves out), `material.rs` (the `MaterialLibrary::translucent` field and its read),
`capture.rs` (the census), and the `MaterialSlot { .. }` literals in tests.

Tools: bl-sdk live reads and REA are not installed on this machine, and no real-game session was asked for; the
evidence is the installed Sanctuary packages read with this repository's readers, and the host's own tests.

### What the packages say (Sanctuary, `ow-host --capture tools/visual/views_sanctuary.toml`)

- Base materials by `BlendMode` (each base once): opaque 85, masked 20, translucent 14, additive 2, modulate 3. No
  other mode name occurs (no `BLEND_AlphaComposite` or similar), so none is mapped.
- Library materials that are blended: 32 (translucent 23, additive 6, modulate 3). Of these, 18 are plan slots
  (placed and visible at start); the rest are not drawn by any placement.
- The base's own `DiffuseColor`, `EmissiveColor`, `Opacity` and `OpacityMask` tags are read as lane V1-EMISSIVE reads
  `EmissiveColor`: absent, unconnected (with a constant), an explicit null (connected to a stripped expression, a
  structural reading, **UNVERIFIED**), or a surviving parameter expression. Every translucent base on Sanctuary has
  its `Opacity` connected (stripped, or to a static switch whose inputs are stripped); no opacity constant draws.

### The rules

Blend modes keep lane H8-MATERIALS's passes: translucent alpha over, additive one/one, modulate destination
colour/zero; drawn after the opaque pass and after lane V5-OUTLINE's ink, depth test on, no depth write. UE3's public
definitions, **UNVERIFIED** for BL2.

1. **Sort point:** each blended instance is sorted, farthest first, by the distance from the eye to the centre of its
   section's bounds in world space (was: its origin), re-sorted every frame; a mover's update moves it too.
2. **Mask and colour** (translucent, no diffuse): a chain texture parameter named `Mask`, `p_Opacity` or
   `OpacityMask`, and a colour: the `EmissiveColor` input's vector parameter, else a vector named `Color`,
   `p_WaterColorB` or `p_WaterColor`. Drawn in that colour with the mask's R channel as alpha. On Sanctuary the town's
   two water materials (45 section instances). **Name-based, UNVERIFIED**; the graphs' cube-map reflection and
   depth-biased fade are not drawn, and the mask's R is read after its package's colour space.
3. **Sole cooked texture** (any blend, no diffuse): the base's cooked list holds exactly one non-stub `Texture2D`; it
   is drawn as the colour (translucent: its alpha is opacity). On Sanctuary one modulate decal (5 instances).
   **UNVERIFIED** as the stripped graph's use of it.
4. **Opacity scalar:** a translucent material whose `Opacity` input is connected and whose chain has a scalar named
   `Opacity` multiplies its alpha by it (clamped 0..1). Name-based, **UNVERIFIED**.
5. Otherwise skipped, with a reason: unlit with no emissive and no diffuse input (emits nothing); no texture at all
   with the opacity through stripped expressions (the fog sheets: drawn, a sheet would be one solid colour where the
   game fades it; their `DepthBias` scalars suggest a depth-biased alpha, not ported); several cooked textures and
   no parameter naming one. Translucent materials whose texture has no alpha below 255 stay skipped at upload, as
   before (their opacity is the stripped graph's).

### Counts (Sanctuary capture)

- Before: 65 section instances of 8 blended materials left out of the plan for having no diffuse.
- After, by plan slot: drawn 10 slots / 86 section instances (diffuse 7 / 36, mask and colour 2 / 45, sole cooked
  texture 1 / 5); not drawn 8 slots / 23 instances (no texture, opacity stripped 2 / 10; several cooked textures
  2 / 3; translucent texture with no alpha 3 / 8; emits nothing 1 / 2). By mode, instances drawn / not drawn:
  additive 5 / 0, modulate 6 / 0, translucent 75 / 23.
- Captures: 5 of the 10 views change (water puddles in `start_street`, `town_square`, `overview`, `skyline`; the
  modulate decal in `rooftops`). "The host drew this"; no real-game reference was compared.

### Verified and not

- Verified: the reads and rules run on the installed Sanctuary packages with the counts above; synthetic tests cover
  the input reading, each rule and reason, the opacity scalar and the sort point.
- **UNVERIFIED:** every look; the name lists; the explicit-null reading; UE3's blend definitions for BL2; additive and
  modulate ignore opacity here.
