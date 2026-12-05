## 2026-12-05: BSP collision and drawing for each level's root model

AI-assisted (Claude Code). BL2_MMO fork (not upstream ReBased). A new package reader in `ow-assets` (parsing behaviour).

**What changed.**
- `crates/ow-assets/src/bsp.rs` (new): a port of `tools/bsp_decode.py` `read_arrays`, `decode_model` and
  `polygon_triangles`, with every check the tool makes. A root model's tags start at the 4-byte object prefix; after
  the `None` tag come 28 zero bytes, then the vector, point and node pools, the model's own index, the surfaces and the
  vertex pool. Each node is one convex polygon, triangulated as a fan; a polygon or plane that breaks a check refuses
  the whole model. No offset is new: the tool's reading of the installed packages.
- The scene (`Scene::bsp`) reads each level's root model: an `Engine.Model` whose outer is `TheWorld.PersistentLevel`
  (an `Engine.Level`), as the tool's `require_root` asks. Volume-owned models are not read (a census line).
- Collision (`movement/level.rs`): each fan triangle becomes a convex prism reaching `BSP_DEPTH` (16 uu, the host's
  value) behind its plane, into the solid side. The census prints the models read and the triangles placed; the old
  BSP `NotYet` line is replaced by one for the volume-owned models.
- Drawing (`draw.rs` `bsp_mesh`): each root model is one untextured, lit, two-sided mesh in world space, its triangles
  reversed to the host's index convention (as the tool reverses them for its OBJ). Materials, texture axes and light
  maps are not applied.

**UNVERIFIED:** the layout beyond the installed packages the tool read, the prism shape (the game's BSP collision is
not read), and which side is solid where a polygon is a two-sided sheet.

**Seen headless:** Sanctuary_P, 10 root models, 571 triangles; PandoraPark_P, 7 root models, 160 triangles; none
refused. The H4 walk (`ow-host --game <install> --walk`, Sanctuary) still passes with the same 3,562.2 uu, the same
two named wall stalls and no start-solid tick. Its brush count is now 15,180 = 4,219 (the baseline's meshes)
+ 2 x 5,195 terrain cells + 571 BSP triangles. A software render of Sanctuary's start view shows no visible change
from the BSP in that view.

**Tests:** `bsp::tests` (ow-assets: the fan of a convex quad; reversed, off-plane and zero-area polygons refused) and
`draw::tests::a_bsp_mesh_reverses_each_fan_triangle` (ow-host), all invented values.
