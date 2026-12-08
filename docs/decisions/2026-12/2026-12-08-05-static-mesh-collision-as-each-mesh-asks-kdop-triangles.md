## 2026-12-08: Static mesh collision as each mesh asks: kDOP triangles, simple shapes and trace flags

AI-assisted (Claude Code). BL2_MMO fork.

Lane V6-MESHCOLL of the visual parity plan (`docs/fork/VISUAL_PARITY_PLAN.md`). Code:
`crates/ow-assets/src/collision/static_mesh.rs` (new, with `static_mesh/tests.rs`), and marked hooks in
`collision.rs` (spheres and capsules become hulls; the module line), `collision/tests.rs` (the sphere case now fails
for its missing `TM`, not as an unsupported shape), `movement/collide.rs` (per-brush trace bits:
`CollisionWorld::with_masks`, `BLOCKS_LINE`, `BLOCKS_EXTENT`), `movement/level.rs` (blocking placements go through
`static_mesh::MeshColliders::place`; census field `mesh`) and `movement/sanctuary.rs` (the census lines and a
`walk timing:` line). No sensitive file (`crates/ow-package/`, `crates/ow-container/`, `Cargo.toml`) was touched, no
dependency was added, and no bounds check changed.

Tools: bl-sdk and REA are not installed on this lane's machine, so nothing here was read from the running game or
decoded with REA. The evidence is the installed packages, read with the repository's readers, and the existing
own-words native notes named below. Everything this file calls UNVERIFIED stays so until a real-game session.

### What the packages say (Sanctuary_P and its streamed levels, the installed copy on this machine)

- **The kDOP data has no new offset.** `ow_assets::mesh::read_mesh` already skips, after a static mesh's tags,
  28 bytes, the body reference, 24 bytes and two bulk arrays; `read_kdop` reads those same bytes. The fit, over the
  430 decoded meshes of the scene:
  - node element 6 bytes and triangle element 8 bytes on 430 of 430 meshes;
  - the 24 bytes as six floats equal the bounds of the vertices the triangles use, within 0.01 uu, on 326 of 326
    meshes that have triangles;
  - the triangles' first three 16-bit words, as a multiset of index triples, equal LOD 0's triangles of the sections
    whose first skipped word (of the 12 bytes `read_lod` skips after a section's material) is 1, on 430 of 430 meshes.
    So those words are read as the collision triangles and the section's collision switch. The fourth word equals the
    section ordinal on 429 meshes and not on one; it is not used and its meaning is UNVERIFIED.
  - In the collision build: 409 distinct meshes of blocking placements read their kDOP data, 409 of 409 meet the
    section oracle, 95 have no triangle (every section's switch off). None was refused.
- **Mesh flags.** `UseSimpleBoxCollision` is tagged on 45 scene meshes and `UseSimpleLineCollision` on 24, always
  `false`. The store has no script class for `Engine.StaticMesh` ("class not found"), so an untagged flag is taken as
  `true` (tags are written where a value differs from its default): UNVERIFIED.
- **Component flags.** Of the 3,855 blocking placements (`CollideActors` and `BlockActors`), 1,158 block line traces
  only (`BlockNonZeroExtent` false), 29 extent traces only (`BlockZeroExtent` false), none neither. One owner sets
  `bCollideComplex`.
- No body on Sanctuary has a sphere or capsule element (no body was refused, before or after).

### What the host now does

- **Each blocking placement's two kinds of trace** (a line: weapons, light visibility, nav probes; an extent: the
  pawn's sweep) use the body's hulls when the mesh has a body and its `UseSimpleLineCollision` (line) or
  `UseSimpleBoxCollision` (extent) is true and the owner does not set `bCollideComplex`; otherwise the mesh's kDOP
  triangles, each a thin two-sided brush (`Brush::from_triangle`) placed by the placement's world transform. A body
  with no element under a simple choice gives nothing (as before for those 50 placements). Public UE3 behaviour,
  UNVERIFIED for static meshes in BL2; `NATIVE_LINK7_LINE_CHECK.md` section 4 describes the same choice by the same
  flags for the skeletal mesh's line test (by fit).
- **A kind is blocked only if the component blocks it**: `BlockZeroExtent` for lines, `BlockNonZeroExtent` for
  extents, the rule `NATIVE_SPAWN_PLACEMENT.md` ("Which blocking flag a primitive needs") reads for the game's box and
  point sweeps. Applied here to the host's pawn sweep and line traces; not observed in the running game. The 1,158
  line-only placements (building pillars, roofs, windows, trim, bottles, wall lights, some catwalks) no longer block
  the pawn. That is the biggest behaviour change of this lane and the first thing a real-game walk should check.
- A `bCollideComplex` owner of a mesh with no collision triangle uses the simple shapes (`NATIVE_SPAWN_PLACEMENT.md`,
  "Complex collision").
- **Spheres and capsules** of a body (and of a volume's `BrushAggGeom`) are convex hulls of 42 points on the sphere
  (a once-subdivided icosahedron), or of two such sets at the capsule's hemisphere centres. The hull lies inside the
  true shape (a host stand-in). The capsule's axis is the frame's Z row and `Length` the distance between the centres,
  as `collision_geometry.py` reads it: UNVERIFIED (decision 2026-10-21-02).
- **Broad phase**: the existing 512 uu grid; each brush carries trace bits and a trace skips a brush that does not
  block its kind. No new structure.

### Counts, before and after (`ow-host --walk`, this machine)

| | before | after |
|---|---|---|
| blocking placements whose mesh has no body | 681, no collision | per polygon (no census line left) |
| placements whose per-polygon choice finds no triangle (every section's switch off) | - | 315, nothing placed |
| extent traces use (placements) | hulls 3,124 | hulls 2,017, triangles 634, empty body 46, line-only 1,158 |
| line traces use (placements) | hulls 3,124 | hulls 3,112, triangles 668, empty body 46, extent-only 29 |
| triangle brushes | 0 | 126,733 (one degenerate triangle refused) |
| brushes in the world | 15,183 | 141,877 |
| collision built in | 0.1 s | 0.2 s |
| `walk timing:` (20 repeats of the H4 walk) | 0.44 us per tick | 2.60 us per tick |
| peak resident memory of `--walk` | 2,154,300 kB | 2,190,004 kB |

The before row's timing came from the base commit with only the timing line added; the walk path and digest are the
base's (`e7600ff5ee1af259`).

### The walk (evidence under `local/visual/v6-meshcoll/`, `walk.txt` and `play_script.txt` before and after)

Same script and spawn. After: in segment 3 the pawn steps up 3.7 uu onto
`Prop_SanctuaryRoad.Mesh.SanctuarySidewalk_ParkingLot_Low` (a mesh with no body, 82 kDOP triangles) and stands on it
(z 2803.73 against the street's 2800.03; before, it walked through at 2800.03), then stalls against the same mesh's
triangles in segments 4 and 5 (normal 0.79, -0.60, 0.10). The walk still passes (no fall-through, not stuck). The
headless `--play-script` run gives the same segment digests as `--walk`, before and after.

### Open

- Whether BL2's pawn really passes the 1,158 line-only meshes, and whether level blocking stands in for them (43
  volume-owned BSP models are still not read; that is a separate item, unchanged here).
- The untagged mesh flags' default, the fourth kDOP word, the capsule axis: UNVERIFIED as above.
- Per-poly collision costs about 2.2 us more per tick on the walk; a finer broad phase is possible if it matters.
