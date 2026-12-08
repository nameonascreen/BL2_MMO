## 2026-12-08: Walkable audit of Sanctuary (V6-AUDIT)

AI-assisted (Claude Code). BL2_MMO fork.

Lane V6-AUDIT of the visual parity plan (`docs/fork/VISUAL_PARITY_PLAN.md`). Code: `crates/ow-host/src/nav/audit.rs`
(new, tests in `nav/audit_tests.rs`) and `tools/visual/walk_audit.py` (new, tests in `walk_audit_test.py` beside it),
with marked hooks in `crates/ow-host/src/nav.rs` (`pub mod audit`), `args.rs` (`Command::WalkAudit`, parsed in the
module), `main.rs` (the dispatch) and `nav/tests.rs` (the invented-mesh helpers `Spec`, `squares` and `map` made
`pub(super)` for the audit's island test). Nothing in the collision world, the mover or the navigation query changed;
no sensitive file (`crates/ow-package/`, `crates/ow-container/`, `Cargo.toml`, `rust-toolchain.toml`) was touched and
no dependency was added.

Tools: bl-sdk and REA are not installed on this lane's machine, so nothing here was read from the running game or
decoded with REA. **Every finding below is "the host did this"**: the host's mover (H4, whose walking step is a
stand-in) on the host's collision world (H4, the fork's terrain, BSP and volume additions, and V6-MESHCOLL). None is
a statement about the game; each is a spot for the maintainer to check in the running game.

### What was built

`ow-host --game <install> --walk-audit [--map NAME] [--out DIR] [--routes N] [--probes N]` loads the map and its
collision as `--walk` does (`movement::sanctuary::load_at`) and walks the same mover (`Mover::tick`, the fixed 1/60 s
step), headless, two ways:

- **Routes on the game's navigation mesh.** Floor points are the centroids of each mesh's narrowest run (radius 22 on
  Sanctuary; the runs a 42 uu pawn fits, radius 40 and 65, cover 3,528 and 131 of the persistent mesh's 12,092
  triangles, so the narrowest run is the one with the coverage). One endpoint per 1,024 uu plan cell and 256 uu height
  band, grouped by mesh and island; a greedy nearest-neighbour tour picks, of the 32 nearest left, the nearest that
  `NavMap::find_path` joins. A follower turns the view to each waypoint and holds full forward. It records stalls
  (under a quarter of full-speed distance in one second, with the brush a 60 uu sweep along the heading meets), falls
  (over 2 s in one go, or 400 uu below the lowest waypoint) and pass-throughs (below).
- **Probes at every placement that blocks only line traces.** For each, up to four navigation floor points within
  1,500 uu of its plan bounds, between its bottom less the pawn's height and its top, nearest first and 300 uu apart,
  from which a standing pawn touches none of these placements; from each the pawn walks through the bounds' centre to
  100 uu past them until a walk touches it.

A **pass-through** is the pawn's cylinder (swept from the last tick or standing at the new location) touching a brush
of a placement none of whose brushes blocks extent traces: a component with `BlockNonZeroExtent` false under
V6-MESHCOLL's rule. It is **walked inside** when a cylinder of half the pawn's radius and height touches it too, and
**grazed** otherwise. Each brush is traced to its origin: mesh brushes carry their placement index
(`movement::level::build` tags them); the untagged rest are terrain, BSP and volumes in build order, the BSP and volume
counts being the census's triangles and hulls less its refusals of each kind (on Sanctuary: terrain 10,390 = 2 x 5,195
cells, BSP 571, volumes 3; the counts fit).

The run writes `findings.tsv`, `routes.tsv`, `probes.tsv` and `summary.txt`; `walk_audit.py --out DIR [--run ...]`
writes `report.md` and `counts.json` from them, adding a "looks solid" tag (a bounds shape bucket, or a word of a
fixed list in the mesh name: the host's own heuristic). The output names game objects and positions, so it stays
under ignored `local/` (it went to `local/visual/v6-audit/run/` here).

### What the host did on Sanctuary (this machine's installed copy, 2026-12-08)

Collision as built: 141,877 brushes (mesh 130,913, terrain 10,390, BSP 571, volume 3). The census counts 1,158
line-only placements; **1,052 of them placed brushes** (the other 106 placed none), with 21,813
brushes. The run takes about a minute; two runs of the same build wrote byte-identical tables.

- **Routes:** 4 navigation meshes, 8,796 floor points, 272 endpoints of which 142 are on a route, 96 routes: 60
  reached, 2 reached with stalls, 17 gave up, 17 had no free start (a 42 uu cylinder does not fit at a radius 22
  floor point). **No fall on any route** (0 fall-throughs). 25 stall spots: 18 against a drawn mesh, 6 against a
  ledge whose top is within the 35 uu step height above the feet (should be passable: a road, a building base, red
  carpets, a garbage bed), 1 stuck with nothing within 60 uu. **No stall against a blocking volume or a hidden mesh
  (0 invisible walls of either kind).** Stalls against drawn walls are expected where the radius 22 route passes a gap
  too narrow for the player; the table gives the wall normal and brush to tell.
- **Probes (1,052):** 40 walked inside, 106 grazed, 282 blocked before reaching (266 by a mesh, 15 BSP, 1 volume), 15
  fell before reaching (walked off a ledge on the straight line, not a fall-through), 2 not touched, 607 out of reach
  (no navigation floor within reach and height: 442 of them are in the "large solid" bucket).
- **Pass-throughs:** 147 distinct placements, all drawn, 40 walked inside; 117 of them look solid by shape or name.
  The walked-inside ones are mostly building pillars (21 of the `SancBuildPillar` meshes), small prison windows, door
  frames, ammo crates, a bookshelf, a chain-link pole, a sign, a tapestry and two movers (the bank vault and a door,
  `InterpActor`). These are the spots where V6-MESHCOLL's `BlockNonZeroExtent` rule, read from the native notes and
  not from the running game, lets the player through something drawn as solid; **they are the list for the
  maintainer to check in the real game.** If the game blocks the player there, the rule (or the class default of
  that flag) is wrong for these components.

Evidence: `local/visual/v6-audit/run/` (tables and report), `local/visual/v6-audit/after/audit_map.png` (top-down plot of
routes, probes and findings), and `before/` and `after/town_square.png` (a capture with and without this lane:
byte-identical, fnv1a64 `f8a22975be7f1821`, as expected for a lane that draws nothing).

### UNVERIFIED

- Every finding, as the game's behaviour (no real-game session was run; none was asked for).
- That the player can walk wherever the navigation mesh's narrowest run reaches (the mesh is built for the AI).
- The thresholds (stall window and share, fall time and drop, probe reach and spread, the half-size "deep" test, the
  shape buckets and name words): the host's own choices.
- The brush origin split for untagged brushes rests on the build order in `movement::level::build`; a change there
  needs `origins` changed with it.

### Not covered

- Volume-owned BSP (43 models) is still not read, so walls made of it are missing from the world and from this audit;
  dynamic blocking volumes are left out by the collision build.
- 130 endpoints are not on a route: `NavMap::find_path` joins only exact shared edges and skips obstacle triangles,
  so the mesh splits into more islands than its neighbour links suggest.
- Rooftops and interiors the navigation mesh does not reach are not walked, except where a probe walks there.
