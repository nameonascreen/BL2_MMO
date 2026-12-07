## 2026-12-06: Draw distances and static mesh LODs for every placement

AI-assisted (Claude Code). BL2_MMO fork.

Lane V2-CULL of `docs/fork/VISUAL_PARITY_PLAN.md`. Changed: a new `crates/ow-host/src/draw/cull.rs` (with its tests in
`draw/cull/tests.rs`), and small hooks marked "Lane V2-CULL" in `draw.rs` (`MeshData::lod`, `DrawPlan::cull`, the LOD
meshes, the LOD 0 section record and the per-placement registration in `DrawPlan::build_visible`), `render.rs`
(`SceneRenderer::cull` in place of lane V2-FOLIAGE's `foliage` cull list, built at upload, updated per frame in
`encode_with` from the eye and the view-projection, and kept through `write_instance`), `foliage.rs` (its
`FoliageGpu` moved into `cull.rs`, its test with it), `lightmap.rs` (`ComponentLight::lods`: the tail's LODs past 0
read by LOD 0's rules, through `lod_light`, moved out of `component` unchanged), `material/normal.rs` and
`draw/vertex_colour.rs` (each mesh's tangents and colours from the LOD it was read from), `material.rs`
(`MaterialLibrary::cull`), `capture.rs` (the report lines), `bsp_light.rs` (`lod: 0`), and `lod: 0` /
`cull: Default::default()` lines in the test `MeshData`, `ComponentLight` and `DrawPlan` literals. No sensitive file
(`crates/ow-package/`, `crates/ow-container/`, `Cargo.toml`, `rust-toolchain.toml`) was touched, `crates/ow-assets/src/mesh.rs`
was not changed (it already decodes every LOD), and no dependency was added.

Tools: bl-sdk live reads and REA are not installed on this machine, and no real-game session was asked for. The
evidence is the installed packages, read with this repository's readers (`props::read_tagged`, `ow-assets` mesh and
collision readers) and the host's own captures. No layout was read or fitted (rule 4): every value is a tagged
property, and the component tail's per-LOD light maps are the layout lane H9 already checked (`lightmap.rs`).

### What the test maps hold

Counted by `CullInputs::read` over every placement and level each scene loads (`capture cull read`, `volumes`,
`meshes` lines):

| Map | Components | `CachedMaxDrawDistance` | `MaxDrawDistance` | `LD`/`MinDrawDistance` | `bAllowCullDistanceVolume` false | `CullDistanceVolume`s (pairs) | Decoded meshes by LOD count |
|---|---|---|---|---|---|---|---|
| Sanctuary_P | 4446 | 3765 | 218 | 0 / 0 | 447 | 3 (15) | 430 with 1 |
| Glacial_P | 2128 | 1995 | 10 | 0 / 0 | 65 | 1 (5) | 245 with 1, 1 with 3 |
| Frost_P | 4424 | 4009 | 1054 | 0 / 0 | 1275 | 1 (10) | 344 with 1, 1 with 3 |

Every component that tags `MaxDrawDistance` also tags `CachedMaxDrawDistance`, never smaller. `ForcedLodModel` is
tagged by none. The one multi-LOD mesh (`Prop_IcePack.Mesh.IcePack`, on Glacial_P and Frost_P) tags
`LODDistanceRatio` 10 and `StreamingDistanceMultiplier`, no `LODMaxRange` or screen sizes.

### Which distance hides a placement

Public UE3 (UNVERIFIED for BL2): a cull distance volume applies to a component whose bounds origin it encompasses,
unless the component tags `bAllowCullDistanceVolume` false, and gives the `CullDistance` of the pair whose `Size` is
closest to the component's bounds diameter; the editor bakes the smallest non-zero of that and the component's own
distance into `CachedMaxDrawDistance`. The packages bear this out, as an oracle on the host's reading of the volumes
(brush hulls placed by the actor's transform, the bounds sphere about the LOD 0 vertex box's centre):

| Map | Inside a volume, refusing it | Allowing it, baked value equal to the rule's | Differing | No baked value |
|---|---|---|---|---|
| Sanctuary_P | 361 | 3313 | 140 | 7 |
| Glacial_P | 53 | 1857 | 55 | 1 |
| Frost_P | 1085 | 2632 | 123 | 4 |

On Frost_P, over all 3,633 components inside the volume with a baked value (refusing or not), the closest-size rule
gives the baked value for 2,633; the other rules tried (the first pair at or above the diameter, the last at or
below, the closest at half or double the diameter) give it for at most 1,627. Components refusing the volume carry their own
`MaxDrawDistance` as the baked value. The differing ones are unexplained (a bounds the host does not compute the
game's way, or a bake older than the volume's pairs); UNVERIFIED.

So the host takes `CachedMaxDrawDistance` where it is tagged (the game's bake), and only for a component without one
the smallest positive of `MaxDrawDistance`, `LDMaxDrawDistance`, the volume rule (where allowed) and lane
V2-FOLIAGE's distance. A placement is hidden while the eye is farther than that from the centre of its world bounds
(public UE3 compares the bounds origin with the view origin; no `MaxDrawDistanceScale` or field-of-view factor is
applied; UNVERIFIED). `MinDrawDistance` is tagged by none and not applied. Movers (lane V2-MOVERS) are never culled.

### Which LOD is drawn

`ow-assets` already decodes every LOD; each LOD past 0 is now uploaded as its own mesh (its own tangents and colours).
Each frame a placement's LOD is picked by its projected screen size, `radius * P11 / distance` (bounds sphere radius,
the projection's vertical scale over the view distance's, read from the view-projection matrix): LOD `l` while the
size is below `LOD_SCREEN_SIZES[l - 1]` = 0.3, 0.15, 0.075, each divided by the mesh's `LODDistanceRatio` where it
tags one. These thresholds and that reading of the ratio are host choices: the game's selection is native and not
read (UNVERIFIED). `ForcedLodModel` above 0 forces LOD `ForcedLodModel - 1` (public UE3).

A LOD past 0 is used only where it draws as LOD 0 did: each of its sections' materials (the component's override at
that section index, else the LOD's own section material matched by reference to a LOD 0 section's) is one LOD 0 drew
in a batch of this placement, and it carries every kind of baked lighting LOD 0 drew with, from the component's own
per-LOD tail data (light map with the LOD's light-map UVs or vertex count, the sun's shadow map, override colours).
Otherwise the placement keeps LOD 0 from that LOD on, counted by reason; a placement with a blended section keeps LOD
0 (its back-to-front sort origins are the upload's). On Frost_P 25 placements use the multi-LOD mesh: 4 can show LODs
1 and 2 (lit by their own per-vertex samples, each LOD in its own lighting slot), 21 keep LOD 0 because LOD 0 draws
the sun's shadow map and the LODs carry none; on Glacial_P all 6 keep LOD 0 for the same reason. Sanctuary_P has no
multi-LOD mesh, so its captures draw LOD 0 throughout.

### GPU path

A LOD past 0's section instances are uploaded with a zero world matrix (drawn as nothing, the movers' convention).
`CullGpu` (lane V2-FOLIAGE's foliage-only cull list, generalised to every placement and to LODs) holds one group per
placement with a distance or a LOD choice, and each frame writes the placement's world matrix into the slots of the
LOD it shows and zeros into the others, only where that changed. Lane V2-STREAMING's level show and hide, and lane
V2-MOVERS' rewrites, pass through `CullGpu::rewritten`, which keeps the new matrix and rewrites every slot of the
group at the next update. Captures stay deterministic: the pick depends only on the view's eye and matrix.

### Counts and checks

Sanctuary_P capture (`capture cull plan`): 4,115 drawn placements, 70 of them movers (neither culled nor LODed); 3,679 with a distance, 3,672 set by `CachedMaxDrawDistance` and 7 by a volume (components with no baked value); 3,679 groups uploaded, 2 section instances in batches the upload skipped. Per view (`capture cull view`), groups culled of 3,679:
overview 3,396, start_street 2,159, town_square 1,054, moxxi_bar 1,379, gate 3,501, bridge 3,422, rooftops 1,930, skyline 2,992, raiders_hq 1,290, zed_clinic 1,717; every view picks LOD 0 for all it draws (no multi-LOD mesh). The foliage section instances culled per view are the same as before this lane at every view (83, 57, 104, ... of 174). Against the before captures, 3 views are byte-identical (gate, moxxi_bar, raiders_hq) and town_square differs in a few hundred bytes; overview, skyline, rooftops and bridge lose distant placements the most (the aerial overview loses most of the town's props and buildings beyond their baked distances). A second capture of skyline gave the same bytes. The foliage lines keep their meaning (foliage section instances culled per view, now from the groups).

Automated: `cargo test --workspace --release --no-fail-fast` at the baseline: 5,088 passed, 4 failed (the known numeric-oracle failures: `ow-core` `num::tests` x3, `ow-attr` `pow_forms_differ_next_to_a_midpoint`), 74 ignored, over 48 test binaries; the 10 new `draw::cull` tests pass. Visual: before and after captures in
`local/visual/v2-cull/` (the host drew this; no real-game reference). Bring-up: Sanctuary_P play with `idle20.script`: 0 "world bring-up failure" lines (the process was killed for memory after bring-up, exit 137, the known limit here).

### UNVERIFIED

- That BL2 culls by `CachedMaxDrawDistance` from the bounds centre with no scale; the volume rule beyond the oracle
  above; the differing components.
- The LOD screen-size thresholds and the reading of `LODDistanceRatio`.
- That a LOD lacking the sun's shadow map is not drawn by the game at that distance (the host keeps LOD 0 there).
