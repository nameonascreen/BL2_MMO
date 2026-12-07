## 2026-12-06: V1-EMISSIVE emissive light from the material chain

AI-assisted (Claude Code). BL2_MMO fork.

Lane V1-EMISSIVE of `docs/fork/VISUAL_PARITY_PLAN.md`. New module `crates/ow-host/src/material/emissive.rs` (with
its tests), small marked hooks in `render.rs` (shader term, material bind group binding 6, two uniform `vec4`s after
lane V2-FOLIAGE's wind), `draw.rs` (the `DrawPlan::emissive` field), `material.rs` (module declaration, the
`MaterialLibrary::emissive` field), `capture.rs` and `texture_census.rs` (one report each), and the `DrawPlan { .. }`
literals in tests. Lane V1-PARAMS adds material-uniform fields in parallel; the emissive fields are marked and placed
after the existing ones, and the integration lane orders the two.

Tools: bl-sdk live reads and REA are not installed on this machine, and no real-game session was asked for; the
evidence is the installed Sanctuary packages read with this repository's readers, and the host's own tests.

### What the packages say (Sanctuary, `ow-host --texture-census Sanctuary_P`)

- Library materials: 398. The base `Material`'s own `EmissiveColor` tag: absent on 94; present with no `Expression`
  field (unconnected) on 3, none with a non-black constant that draws; `Expression` naming a surviving parameter
  expression on 5 (vector parameters and static switches); `Expression` an explicit null object on 296.
- The explicit null is read as **connected to a stripped expression**: the surviving static switches' own `A`/`B`
  inputs carry the same null, and a switch is only authored with inputs. A structural reading, **UNVERIFIED**.
- Static parameter sets: 279 chains have a MIC with a static permutation resource, and all 279 decode with the layout
  of `tools/material_static_parameters.py` (recovered earlier from `Startup.upk`), consuming their bytes exactly (the
  oracle; anything else is refused and counted). 119 chains have none.
- Sanctuary's colour/luminosity (HLS) master serializes no `EmissiveColor`, so its luminosity atlas (lane V0-GREY's
  open question) feeds the base colour, not emission.

### The rules

1. **Unconnected:** the constant, if not black (none draws on Sanctuary). **Vector parameter on the input:** the
   chain's value of that parameter. **Static switch on the input:** skipped (both its inputs are stripped).
2. **Stripped input, named:** the chain's texture parameters mapping to the emissive channel by
   `tools/prepare_level.py`'s `CHANNELS`/`ALIASES`, picked by the tool's channel loop; gated by `sw_Emissive`
   resolved over the chain (nearest overriding static set, else the expression's default); one channel when an
   emissive component mask parameter selects one; times the colour of the vector parameters `p_EmissiveScale`,
   `EmissiveColor`, `Emissive_Color` and the scalars `p_EmissiveBrightness`, `p_Emissive`, `Emissive_Mult`. These name
   lists are readings of names, **UNVERIFIED** as the stripped graphs' wiring. A `Common_Textures.Stub` texture is not
   drawn.
3. **Stripped input, no emissive name anywhere in the chain** (no texture, colour or switch): the base's cooked
   texture list's sole `Texture2D` ending `_Emis` or `_Emissive` (optional `_<digits>`), drawn RGB times 1: lane
   V1-NORMAL's rule 3, for emissive. **UNVERIFIED** wiring, colour and channel. `_Mask`/`_Msk` textures are not taken.
4. **Not emissive:** unlit materials (their colour is already their output), the sky dome.
5. **Drawing:** the texture uploads in its own package's colour space (all 19 are sRGB here); `fs_main` adds
   `texture x colour` after the light maps and the sun, so neither dims it. No tone mapping or bloom: values above 1
   clip. `fs_terrain` binds no emissive (no terrain layer names one) and the pawn skin shader is not mirrored: the
   pawn materials on Sanctuary (Claptrap's body, the loader) name an emissive colour but no texture and are skipped.

### Counts

- Census, materials by source: named texture 16, sole cooked `_Emis` texture 8, `sw_Emissive` off 201, unlit 37,
  stripped with no named source 28, colour parameter but no texture 4, stub texture 2, colour or strength zero 2,
  switch with stripped inputs 2, sky 1, none 97.
- Capture (10 Sanctuary views): 24 slots drawn with an emissive texture, 0 with a constant, 0 whose texture failed;
  19 textures uploaded (19 sRGB, 18 from a lower mip: no `Textures.tfc` on this machine). Before/after in
  `local/visual/v1-emissive/`; lamps, wall lights and the signs named above now glow.

### What is not done or not verified

- Every rule above is the host's reading of the packages, **UNVERIFIED** against the running game ("the host drew
  this"). Signs whose glow comes from `_Mask` textures or from fully stripped graphs with no `_Emis` texture (for
  example Moxxi's and Claptrap's signs, the monitor screens) stay unlit and are counted.
- Bloom, tone mapping and emissive animation (blinking, panners) are not reproduced.
