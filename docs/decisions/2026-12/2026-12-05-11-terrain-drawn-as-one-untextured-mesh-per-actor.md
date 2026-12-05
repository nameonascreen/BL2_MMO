## 2026-12-05: Terrain drawn as one untextured mesh per actor

AI-assisted (Claude Code). BL2_MMO fork (not upstream ReBased).

**What changed.**
- The scene loader reads each terrain actor's height field once (`ow_assets::terrain::read_terrain`, decision
  2026-12-05-10) and keeps it on `TerrainActor::field`, or the reason it did not read. The collision build uses that
  field instead of reading the package again.
- `crates/ow-host/src/draw.rs` `terrain_mesh`: one mesh per terrain in the actor's local space. It has one vertex per
  sample and normals from the neighbouring samples (central differences, one-sided at the edges, as
  `tools/prepare_terrain.py` writes them). Each existing cell gets two triangles, split along its diagonal and wound to
  face +Z (`prepare_terrain.py` `cell_faces`). The actor's pose is the instance transform.
- The draw plan adds each such mesh with no material slot (untextured, opaque, lit), two-sided, and counts it in
  `PlanStats::terrain_meshes`.

**A stand-in visual:** grey ground. The game's layer blending, the terrain UVs and the light maps are not read (the
tools' records keep them UNVERIFIED), so nothing is guessed for them.

**Seen** (software Vulkan, PandoraPark_P from its player start, 480x270): before, the ground in front of the start is
missing and the sky shows below the horizon; after, the terrain is drawn as grey ground with its hills (the
before-and-after image went to the maintainer; not in the repository).

**Test:** `draw::tests::a_terrain_mesh_has_a_vertex_per_sample_and_two_triangles_per_cell` (invented values): vertex
positions, the index order of an unflipped and a flipped cell, and no mesh for a field with no cell.
