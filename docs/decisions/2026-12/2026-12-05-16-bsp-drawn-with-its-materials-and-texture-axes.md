## 2026-12-05: BSP drawn with its materials and texture axes

AI-assisted (Claude Code). BL2_MMO fork (not upstream ReBased). Extends decision 2026-12-05-12.

**What changed.**
- `ow_assets::bsp` keeps each polygon's texture base point and U and V axes. They are surface ints 2, 4 and 5 into
  the point and vector pools, the roles `docs/verification/BSP_TEXTURE_AXES.md` established. Each must index its pool,
  or the model is refused, as `tools/bsp_decode.py` refuses it.
- The scene resolves each polygon's material reference with its existing material reader
  (`BspModel::material_paths`).
- `draw.rs` `bsp_mesh` makes one section per material, in first-use order. UVs are
  `((P - Base) . TextureU / 128, (P - Base) . TextureV / 128)` (`tools/prepare_bsp.py` policy
  `bsp_surface_axes_v1`). The draw plan gives each section its material slot.

**UNVERIFIED:** the texel scale (the tool's policy value, not a read texture size) and the light maps (not applied).

**Seen headless:** every root model still reads (Sanctuary_P 10, 571 triangles) and the H4 walk passes unchanged. Not
checked visually: this workspace lacks the texture caches.

**Test:** `draw::tests::a_bsp_mesh_reverses_each_fan_triangle` now checks the UVs and the sections per material.
