## 2026-12-07: Per-master material rules: permutation texture lists, snow on top, mask colour

AI-assisted (Claude Code). BL2_MMO fork.

Lane V1-MASTERS of `docs/fork/VISUAL_PARITY_PLAN.md`. Changed: a new `crates/ow-host/src/material/masters.rs` (tests in
`material/masters/tests.rs`), and small hooks marked "Lane V1-MASTERS" in `material.rs` (`MaterialLibrary::masters`,
read after the parameters), `draw.rs` (`MaterialSlot::master`, filled once the diffuse candidates are final;
`PlanStats::masters_normal_gated`; the permutation gate after `PlanNormals::build`; `is_stub` made `pub(crate)`),
`render.rs` (five `vec4`s after lane V1-VCOLOR's paint, at 208..288, so `MATERIAL_BYTES` grows by 80; bindings 9 and
10; `fs_main` samples the diffuse through `master_uv` and applies `master_rule` to the tinted diffuse before vertex
paint; `fs_mask` samples through `master_uv` too), `capture.rs` (the rule census; `capture_pawns` made `pub(crate)`),
`args.rs` and `main.rs` (`--masters-census`), and a `master: Default::default()` line in six test `MaterialSlot`
literals. No sensitive file (`crates/ow-package/`, `crates/ow-container/`, `Cargo.toml`, `rust-toolchain.toml`) was
touched, and no dependency was added. Tools line: bl-sdk live reads first, REA for decoding; neither is installed on
this machine, so nothing here was read from the running game.

### Census (the host's reading of the installed packages; draw-plan slots, instances and triangles)

| Map | Slots | Masters | Master_World | Master_Rocks |
|---|---|---|---|---|
| Sanctuary_P | 366 | 109 | 196 slots, 69.6% of instances, 70.2% of triangles | 12 slots, 4.9%, 6.3% |
| Glacial_P | 206 | 69 | 98 slots, 36.6%, 37.7% | 10 slots, 7.3%, 11.3% |
| Frost_P | 301 | 92 | 167 slots, 51.7%, 48.5% | 11 slots, 14.6%, 20.8% |

Next on Sanctuary: Mat_SancBuild_Colorized (11 slots, 3.5% of instances), Master_WorldMasked (11, 3.0%); on Glacial
Master_IglooWalls (14.6%) and Mat_GlacierNoEmissive (9.8%), both single base materials with no static switch; on Frost
Master_WorldMultiTexture (8.6%). Master_WorldTranslucent draws one slot on Glacial and none in the top of the others.
The placed pawns' materials (drawn by the skin shader) end in Master_Creature, Master_NPC and Mat_MasterPCBody on
Sanctuary. Pixel shares were not captured (instances and triangles stand in for them).

Master_World's static switches across the three maps' slot chains (on / off): `sw_Specular` 143/318, `sw_Colorize`
41/420, `sw_Normal` 31/430, `sw_Emissive` 29/432, `sw_EnableSnowOnTop` 37/424, and `sw_Glow`, `sw_SimpleReflect`,
`sw_UV2`, `sw_VertexPaint` never on. Surviving expressions are the parameter nodes and the switches; of the switches'
inputs only `sw_VertexPaint`'s B (the `p_Diffuse` and `p_Normal` samples), `sw_Colorize`'s B (`sw_SimpleReflect`) and
`sw_EnableSnowOnTop`'s B (`sw_Colorize`) survive: every A branch is stripped. Scalar and vector ranges are printed by
the census (for example `p_SnowUVScale` 1 to 6 and `p_SnowAmount.z` 0.68 to 1 on Frost, `p_Diff_UVMod` up to (2, 4)).

### What the permutation data shows (structural; verified as the packages' bytes)

- Each instance with a static permutation holds its own compiled resource; the layout of
  `tools/material_static_parameters.py` (resource, then static parameter set) consumes the trailing bytes exactly on
  every chain the census read (no refusal on the three maps). Its texture list holds the base defaults of the texture
  parameters the permutation samples, then the holder's own texture values (example chains printed with
  `OW_MASTERS_EXAMPLES`).
- On all three maps, for every Master_World slot chain: `p_Normal`'s texture is in the list exactly when `sw_Normal` is
  on, `p_emissive`'s exactly when `sw_Emissive` is on, `p_Masks`'s exactly when `sw_Colorize` is on, and `p_SnowDiffuse`
  and `p_VertexPaintNoise` exactly when `sw_EnableSnowOnTop` is on. Master_Rocks behaves the same for snow, and its
  `sw_VertexPaint` permutation adds the noise and `p_DiffuseVertexPaint`. `sw_Specular` adds no texture.
- The static parameter set's component masks give `p_VertexPaintNoiseChan` (channel B on Master_World chains, RGB on
  Master_Rocks') and Mat_SancBuild_Colorized's `mask_Channel` (G or B per instance).
- The resource's lookups hold constant coordinate scales: Master_WorldMultiTexture (1, 3) on its three diffuses,
  Mat_SancBuild_Colorized (4, 1) on its `Building1_Mask` (list index 1) and (1, 1) on its diffuse. Master_World and
  Master_Rocks record none, so their `p_Diff_UVMod` scale (if it is one) is parameter-driven and not in the lookups.
- The shader cache holds 126 copies of Master_World's name and 33 of Master_Rocks'; their uniform expression sets were
  not read (no reader in the tree). No shader bytecode was read or counted.

### Rules (own words; the code's module documentation has them in full)

1. Permutation gate, every master: a normal map none of whose parameters the drawn permutation samples is not drawn.
   On Sanctuary it dropped 200 slots' normal maps, all of them `Common_Textures.Stub` flats, so no pixel changes there.
   On Glacial it dropped 95 (2 not stubs) and on Frost 158 (2 not stubs): the four are corpse-head and boat-hull
   instances that set `p_Normal` themselves while their own permutation has `sw_Normal` off, so their compiled list
   holds no normal map. Drawing them without it follows the list; that the game does not sample them is UNVERIFIED.
2. Diffuse lookup scale, every master: the drawn diffuse is sampled at its lookup's constant scale when the lookups at
   its list index agree (2 slots per map: Master_WorldMultiTexture). That the lookup's index is the list index fits
   the one case that can tell (the `_Mask` at index 1) and is UNVERIFIED beyond it.
3. Snow on top, where the switch is on and its two textures are sampled (Sanctuary 14 slots, Glacial 23, Frost 17):
   the snow texture and the noise come from the packages; the blend is a host choice, **UNVERIFIED**:
   `w = saturate(max(N.z, 0) x p_SnowAmount.z x noise x p_VertexPaintNoiseMod.x + p_VertexPaintNoiseMod.y)` over the
   geometric world normal, mixing `snow x p_SnowColor` over the tinted diffuse.
4. Mask colour, a base whose surviving switch takes a component mask on its A input, with `Base_Color` and
   `mask_color` and one non-parameter cooked texture (Mat_SancBuild_Colorized, 11 slots on Sanctuary): the diffuse
   times `Base_Color` blended to `mask_color` by the mask channel, taken as is with the switch on (its surviving A
   input) and as `1 - channel` with it off. **UNVERIFIED**: the blend is by names, the off branch is stripped, and the
   switch's name (`invert_mask`) reads the other way round from the wiring.

Not applied, counted: `sw_Colorize` and its parameters (the formula is in the stripped branch; Master_Gun's compiled
model belongs to another master), `p_Diff_UVMod`, Mat_Glacier's `P_TexScalar_RGMain_BASnow`, `COLOR_ADJUSTMENT`.
Masters with no such evidence keep the generic rule. The skin shader (pawns) and the terrain pass are unchanged.

### Checks

- Tests: four new synthetic tests (permutation tail decodes exactly and is refused with bytes left over or
  truncated; the sampled test by holder depth; the uniform's offset and defaults). Workspace results are in the lane's
  report.
- Host captures before and after (`local/visual/v1-masters/`): snow on up-facing rock and mountain faces in the
  overview, gate and skyline views, darker mask-coloured building walls in the town square. The host drew this; no
  real-game reference capture was compared.
