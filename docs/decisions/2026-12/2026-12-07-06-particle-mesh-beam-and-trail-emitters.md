## 2026-12-07: Particle mesh, beam and trail emitters

AI-assisted (Claude Code). BL2_MMO fork.

Lane V4-PSYSTYPES of the visual parity plan (`docs/fork/VISUAL_PARITY_PLAN.md`). Code:
`crates/ow-host/src/particles/types.rs` (new; submodules `types/census.rs`, `types/tests.rs`) and marked hooks in
`particles/sim.rs`, `particles/render.rs`, `particles/mod.rs`, `particles/tests.rs` (one expectation) and
`particle_census.rs`. It builds on lane V4-PSYSREAD's reader (decision `2026-12-06-32`) and lane V4-PSYSSIM's
simulator and sprite pass (decision `2026-12-07-01`). No shared file outside `particles/` changed.

Tools: bl-sdk and REA were not available on this machine (neither is installed), so nothing here was read from the
running game or decoded with REA. The evidence is the installed packages, read with the project's readers (the
particle reader and `ow_assets::mesh::read_mesh`), and UE3's public particle behaviour as this lane understands it.
No listing, decompiler output or third-party code was used. **Every rule below is UNVERIFIED against the running
game**; the captures show what the host drew.

**Census** (`ow-host --particles MAP` now ends with `particle types` lines; LOD 0 of the distinct placed templates;
this machine's install, 2026-12-07):

| | Sanctuary_P | Glacial_P | Frost_P |
|---|---|---|---|
| placed templates | 54 | 33 | 45 |
| sprite emitters | 215 | 125 | 117 |
| `TypeDataMesh` emitters (templates) | 38 (24) | 39 (13) | 30 (16) |
| `TypeDataBeam2` emitters (templates) | 6 (2) | 0 | 5 (3) |
| trail, ribbon, anim trail, PhysX | 0 | 0 | 0 |

Trail, ribbon, anim-trail and PhysX type data occur in other systems of the level packages (the reader's census) but
in no placed template of the three maps. Of Sanctuary's systems spawned at start (37 instances of 12 templates),
17 instances of 3 `TypeDataMesh` emitters (2 templates) are typed; none is a beam. Mesh key properties seen:
`bOverrideMaterial` on 25 of 38 (Sanctuary), 17 of 39, 29 of 30; `bCameraFacing` on 2 and 5 (Frost with
`CameraFacingOption` `XAxisFacing_ZUp` and `AxisLockOption` `EPAL_ROTATE_Z`); `CastShadows` on 1 (Frost);
`ScreenAlignment` `PSA_Velocity` 2 and `PSA_Rectangle` 6; `MeshRotation` 28 / 33 / 17, `MeshRotationRate` 16 / 18 / 4,
`MeshRotationRateOverLife` 5 / 4 / 0. Beams: every one `PEB2M_Target`, `TaperMethod` `PEBTM_Full` on 10 of 11;
Sanctuary's ends are user-set (4 with an absolute target) with `InterpolationPoints` 5 to 22 and `TextureTileDistance`
350 to 5000; Frost's four noise beams have actor ends (`PEB2STM_Actor`, instance parameters not read here).

**What is implemented** (`types.rs` module documentation has the rules in full):
- Type data compiled from LOD 0 into `EmitterProgram::types` instead of the emitter being skipped. `TypeDataMeshPhysX`
  runs as a mesh emitter and `TypeDataPhysX` as a sprite emitter, without physics, counted. `TypeDataAnimTrail` is
  skipped (laid by an animation notify; no placed emitter has an animated owner), counted.
- **Mesh emitters**: each particle draws the type data's mesh (LOD 0) scaled by its 3D size and the component scale,
  at its location, in its colour; orientation by `bCameraFacing`, `PSA_Velocity`, `PSA_TypeSpecific` with
  `MeshAlignment`, an axis lock, else the mesh rotation modules' Euler angles (turns; X roll, Y pitch, Z yaw), the
  component's rotation applied in local space. Materials: the emitter's with `bOverrideMaterial`, else a
  `MeshMaterial` module's, else the section's. Drawn in the particle pass, **unlit**, with the sprites' look rules
  under typed keys and a repeating sampler; alpha-tested looks write depth. `CastShadows` and `DoCollisions` read,
  not acted on.
- **Beams**: per particle, source (emitter or user-set) to target (distance along X, or user-set), a Hermite curve
  with the end tangents when `InterpolationPoints` > 0, low-frequency noise points (range times `NoiseRangeScale`,
  locked for `NoiseLockTime`, straight or Catmull-Rom tessellation), `Speed`, full taper, sheets, tiling, max beam
  count. Actor, emitter and particle ends are not resolved (drawn to the default, counted); branch beams drawn as
  distance beams, counted. `NoiseScale`, `NoiseSpeed`, `NoiseTension` and noise tangents are read, not applied.
- **Trails and ribbons**: a camera-facing strip (or world-up for ribbon `Trails_WorldUp`) through a trail's points,
  oldest first; points from another emitter's particles (`PET2SRCM_Particle`, one trail per source particle) or the
  emitter's own particles; `MaxTrailCount`, `MaxParticleInTrailCount`, sheets, tiling, `TrailTaper`. No tessellation.
- Determinism: typed emitters draw a per-particle seed from their own stream; sprite emitters' random streams are
  unchanged. Captures keep the 8 s warm-up.
- Memory: the typed meshes and looks are read by `types::prepare` through a package store, object space and scene of
  its own, dropped before the map's scene opens (read through the scene's store they added about 0.4 GB to the
  capture's peak and the Sanctuary capture was killed for memory); the capture's peak is 5.83 GB against 5.80 GB
  before.

**Counts on the Sanctuary captures**: 25 meshes read (5,462 LOD 0 triangles), 0 refused; 20 typed looks, 0 materials
not found; per view 44 mesh particles drawn as 44 instances (4,384 triangles; no frustum cull), 3 particles of the
crumpled-paper emitter not drawn ("several cooked textures, none named"); no beam or trail spawned at start.

**Verified:** the compile, simulation and strip and mesh builders on synthetic templates (`particles/types/tests.rs`,
6 tests). The census is a count of what the reader gives; nothing checks it against the game. **UNVERIFIED:** every rule
above as BL2's, including the Euler order and units, which material an overridden mesh draws, mesh particles being
unlit, the beam tangent and noise readings, and the trail point rule.
