## 2026-12-05: Blocking volumes in Rust: the brush aggregate at the volume's location

AI-assisted (Claude Code). BL2_MMO fork (not upstream ReBased).

**What changed.** A port of `tools/collision_volumes.py` into the host's collision build:
- `Scene::blocking_volumes`: every placed actor whose class name ends in `BlockingVolume` (the tool's
  `is_blocking_family`).
- `ow_assets::collision::read_brush_aggregate`: a brush component's tagged `BrushAggGeom`, the same `KAggregateGeom`
  layout as a body's `AggGeom`, read with the existing aggregate reader (component prefix 8). Spheres and capsules
  refuse it, as for a body.
- `movement/level.rs`: a volume whose `bCollideActors` and `bBlockActors` are both true (untagged flags from the class
  defaults, through the definition store) has its hulls placed at its tagged `Location`. A volume that tags
  `Rotation`, `DrawScale`, `DrawScale3D` or `PrePivot` is refused, as the tool refuses it. A `DynamicBlockingVolume` is
  left out and counted: Kismet may switch it, and its live state is not observed (the tool waits for a live capture
  too). The census prints the counts; the old "blocking volumes not ported" line becomes one for the dynamic volumes'
  live state.

**Checked against the tool's record:** Sanctuary gives 3 blocking volumes (3 hulls), 4 not blocking and 4 dynamic, the
same counts `docs/verification/SANCTUARY_SCENE_IMPORT_GAPS.md` records for the Python tool. The H4 walk still passes:
3,562.2 uu, the same two named stalls, no start-solid tick (brushes 15,183). PandoraPark_P: 12 blocking (12 hulls),
8 not blocking, 0 dynamic, none refused.

**UNVERIFIED:** the dynamic volumes' state in the running game, and the collision filter itself (the tool's reading).
