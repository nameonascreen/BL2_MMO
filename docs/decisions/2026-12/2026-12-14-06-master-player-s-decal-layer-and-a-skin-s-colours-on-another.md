## 2026-12-14: Master_Player's decal layer and a skin's colours on another head
AI-assisted (Claude Code).

**What changed.** Player characters drawn with `Master_Player` now show a skin's decal (the purple skin's logo on the
chest of the menu figure). A skin's head colours also apply to a head that keeps its own textures (decision
2026-12-14-05).

**Evidence.** `Master_Player`'s graph is stripped in the packages: 126 of its 172 expressions are null, and
`DiffuseColor` has no expression. So its compiled pixel shader was read locally, as was done for Master_Gun
(2026-10-02) and Master_Creature (2026-11-08):

- The shader map of the skin's permutation was found in `RefShaderCache-PC-D3D-SM3.upk` by the permutation's id,
  which `tools/material_static_parameters.py` decodes.
- Its uniform expression list names the constants and samplers.
- The GPU-skin base-pass pixel shader was read with `research/d3d9_bytecode.py`.

The listing and the cache bytes stay under ignored `local/analysis/playershader/`. In our words:

- **Zones:** the light/dark map on the left half of `p_Masks`, the zone mask on the right, the light/dark scales
  `p_HighlightsIntensity` and `p_ShadowsIntensity` (master default 2.0), and the colour starting from white. This is
  the model the host's zone rule already draws (lane V1-CHARMAT), now confirmed for this master.
- **Pattern layer:** comes next and is off unless `p_PatternIntensity` is set (master default 0). It is not drawn.
- **Decal layer:**
  - Read at UV set 1, placed by `p_DecalScalePosition` as `(uv1 + P.zw) x P.xy + (1 - P.xy) / 2`.
  - Weight: `saturate(|zone mask x p_DecalChannelScale|^2 x p_DecalIntensity)` times the decal's alpha.
  - The colour mixes toward `p_DecalColor x decal`.
  - The decal texture read is `TA_Clamp`, so the host clamps the UV to the edge texels.
- **Result:** the coloured colour times the diffuse, times 0.5. The digistruct terms are off at their defaults
  (`p_DigistructToggle` 0, so `p_ColorStructEnable` changes nothing). The 0.5 is **not** applied: how the host's
  lighting scale compares with the game's is not known, and halving every player's albedo without a game reference
  would be a guess.

**Host changes.**

- `anim::materials`:
  - `DecalRule` and `decide_decal`: on only for `Master_Player` chains with zones drawn and a non-zero intensity,
    when the permutation does not leave `p_Decal` unsampled.
  - The character block grows from 52 to 68 floats.
  - `recolour` takes a section's zone values from another material's chain.
- `anim::gpu`:
  - The UV buffer holds UV set 0 then UV set 1 (set 0 again where a mesh has no set 1), with a stride of 16.
  - Binding 6 is the decal texture.
  - `char_zone_colour` draws the decal.
- `weapon::material` reads UV set 0 from the new stride.
- `ExtraMesh.colours_from`: the menu scene sets it for a head slot that keeps its own material, so the skin's head
  material gives its zone values.

**Verified.**

- Menumap capture on the maintainer's save (cloud install): the body draws its decal at intensity 1, and the
  Valentine's head takes `Mati_PurpleC_Head`'s colours.
- Unit tests with invented values: `the_decal_needs_an_intensity_and_its_three_vectors`, and the uniform-block test
  extended. ow-host lib tests: 723 passed.

**UNVERIFIED.**

- Everything above against the running game.
- That the skin's head colours apply to a DLC head as drawn: the native that applies customizations was not read.
- The pattern layer.
- The 0.5 factor.
- The light pass shaders: only the base pass was read; the zone and decal terms are assumed to be the same there.
