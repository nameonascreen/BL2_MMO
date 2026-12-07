## 2026-12-06: Material instance parameters read and a diffuse tint drawn

AI-assisted (Claude Code). BL2_MMO fork.

Lane V1-PARAMS of `docs/fork/VISUAL_PARITY_PLAN.md`. Changed: a new `crates/ow-host/src/material/params.rs` (with its
tests in `material/params/tests.rs`), and small hooks marked "Lane V1-PARAMS" in `material.rs`
(`MaterialLibrary::params`, read after the other inputs), `draw.rs` (`MaterialSlot::tint`), `render.rs` (the shader
`Material`'s `tint` vec4 after lane V2-FOLIAGE's wind, so `MATERIAL_BYTES` grows by 16; `fs_main` multiplies it into
the diffuse; `material_bytes` writes it), `terrain/layers.rs` (a layer's colour multiplier is its slot's tint, which
`fs_terrain` already multiplies in), `anim/pawns/look.rs` (a textured section's tint, which the skin shader already
multiplies in), `capture.rs` (the census lines), and a `tint: [1.0; 3]` line in five test `MaterialSlot` literals.
No sensitive file (`crates/ow-package/`, `crates/ow-container/`, `Cargo.toml`, `rust-toolchain.toml`) was touched, and
no dependency was added. Lane V1-NORMAL's form value and V2-FOLIAGE's wind fields are kept as they were.

Tools: bl-sdk live reads and REA are not installed on this machine, and no real-game session was asked for. The
evidence is the installed packages, read with this repository's readers, and the host's own captures.

### What is read

For each scene material, its chain up to the base `Material`: each instance's `ScalarParameterValues` and
`VectorParameterValues` (a nearer level replaces a farther one's entry of the same name, case folded), and the base's
parameter expressions' `DefaultValue`s for names no instance sets. All tagged properties. The drawn permutation's
static switches come from the nearest instance with `bHasStaticPermutationResource` (its trailing static parameter
set, the layout `tools/material_static_parameters.py` recovered, accepted only when the bytes are consumed exactly),
else the base's `StaticSwitchParameter` defaults. That the nearest permutation is the one drawn is public UE3
behaviour, UNVERIFIED for BL2. Finally the base's `DiffuseColor` input is walked through each expression's connected
inputs, as the evidence of which parameter feeds the diffuse.

### Sanctuary census (`--capture`, Sanctuary_P)

- 418 materials; 0 chains unread in part. Switches from an instance's static set 299, from base defaults 119, refused 0.
- `DiffuseColor`: 166 bases name no expression, 252 walked. The walks reach only `StaticSwitchParameter` (683 nodes)
  and `TextureSampleParameter2D` (10); every other node is stripped from the cooked graphs. The main environment
  master's walk is `sw_EnableSnowOnTop -> sw_Colorize -> sw_SimpleReflect` (215 chains) with nothing below. So **no
  tint is backed by the graph**: the graph rule (a `Multiply` chain over one sample and parameter or constant terms)
  is implemented and tested on synthetic graphs but applies to 0 Sanctuary chains.
- In 4 chains the walk shows `sw_Colorize -> sw_ScaleDiffuse -> (B) p_Diffuse sample`: the switch's off branch is the
  plain sample, its on branch is stripped. All 4 have `sw_ScaleDiffuse` off.
- Applied, by name (UNVERIFIED: no wiring backs it): `p_DiffMod` (223 chains, 31 set by an instance; applied in 219,
  not in 4 where `sw_ScaleDiffuse` is off; 197 of its values are white) and `Global_Tint` (6 chains, all applied).
  Result: 28 materials tinted, 25 of 359 plan slots drawn tinted.
- Not applied, with the reason printed per name: the colourize family (`p_[ABC]Color{Hilight,Midtone,Shadow}`,
  `p_HighlightsIntensity`, `p_ShadowsIntensity`, about 242 chains: `sw_Colorize` off in 203, on in 16 but its formula
  is in the stripped branch, absent in 23), and every other name (`p_EmissiveScale`, `p_NormalMod`, `p_SpecColor_SpecPow`,
  `p_Snow*`, `p_Glow*`, `p_ColorD`, `p_PatternColor` and others): no colour role known, because the walk does not reach
  them. Emissive belongs to lane V1-EMISSIVE.

### What is UNVERIFIED

- That `p_DiffMod` and `Global_Tint` multiply the diffuse in the game: names only. The `sw_ScaleDiffuse` pairing (wait
  for the switch where the chain has it) is also by name.
- That the nearest static permutation is the one drawn.
- The look as a whole: no real-game comparison was made. Before and after captures are under ignored
  `local/visual/v1-params/`.
