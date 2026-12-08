# Visual parity plan (BL2_MMO fork)

AI-assisted (Claude Code). BL2_MMO fork. Written 2026-12-06.

The goal: the Rust host draws a map so it looks like the original game. Sanctuary comes first (ROADMAP Phase 1,
"visual and walkable parity"). Every lane's rule must also hold on the other test maps (Glacial, SouthernShelf, Dam,
Frost, Grass, Interlude, Ice).

## What the host draws today (2026-12-06, `kismet-runtime` bfa95fd8)

- **Static meshes:** LOD 0, diffuse only (`draw.rs`, `material.rs`). Opaque, masked and blended batches, two-sided
  materials, mirrored placements.
- **Baked light:** texture and per-vertex light maps and the dominant light's shadow map on static meshes
  (`lightmap.rs`). The dominant directional light and the sky light (`lighting.rs`).
- **Sky:** a dome from the sky record's approximation (`NATIVE_SKY_APPROXIMATION.md`).
- **BSP:** drawn with its materials and texture axes, no light maps.
- **Terrain:** drawn with its first layer's material only, no light maps.
- **Pawns:** skinned and animated (`anim/`), but only some of a map's pawns are drawn.
- **Not drawn at all:** normal, specular and emissive maps; material expression graphs; animated materials; foliage;
  particles; decals; fog; dynamic lights and shadows; water; post-processing, including BL2's ink outlines; lens
  flares; anti-aliasing.

## How every lane works

Read `AGENTS.md`, `docs/LANE_BRIEF.md` and `docs/verification/GATES.md` first.

- **Tools:** bl-sdk live reads first, REA for decoding.
- **Process safety (rule 10):** never kill a process by image name; stop only a PID your own run started, after
  checking its command line.
- **Evidence order:** the packages, read with `ow-package` / `ow-assets`; then UModel as an external reference for a
  format; then local executable analysis (output stays in `local/analysis/`, own-words notes only).
- **No invented offsets.** A fitted layout is checked with structural oracles and labelled UNVERIFIED.
- **Synthetic fixtures** for tests.
- **One decision file** per behaviour change.
- **Ownership:** each lane owns the new module(s) it names. Changes to the shared files (`render.rs`'s shader,
  `draw.rs`'s `DrawPlan`, `scene.rs`) stay as small, clearly marked hooks, so the integration lane can merge them.
- **Acceptance:** `cargo build --workspace` and `cargo test --workspace` stay at the baseline (4 known numeric-oracle
  failures on Linux). Headless Sanctuary has 0 bring-up failures. A headless screenshot of the lane's feature at a
  named viewpoint goes to `local/visual/<lane>/`, plus a count of what the feature reads, draws, skips and why.
- **Honesty:** "looks like the game" is only claimed against a real-game reference capture (lane V0). Until then,
  say "the host drew this".
- **Hand-back:** `docs/LANE_BRIEF.md`, "How to finish a lane". Put a branch named `visual/<lane-id>` with one commit
  in the fork's format, and report what is verified and what is UNVERIFIED.

## Lanes

### V0. Foundation

| ID | Task | Owns | Acceptance |
|---|---|---|---|
| V0-VIEWS | Named viewpoints and a headless capture mode: `ow-host --capture <views.toml>` renders each viewpoint of a map to PNG at a fixed resolution and frame | `crates/ow-host/src/capture.rs`, `tools/visual/views_sanctuary.toml` | 10 Sanctuary viewpoints render deterministically (same bytes twice) |
| V0-DIFF | Reference comparison: maintainer-captured real-game screenshots at the same viewpoints (kept in `local/visual/reference/`, never committed) compared per view with an edge- and colour-aware score | `tools/visual/compare.py` | Report per view; runs with no references and says so |
| V0-COLOUR | Colour pipeline: sRGB/linear handling of every texture class, light-map scale and bias, gamma and output transform | `crates/ow-host/src/colour.rs` | Test pins each texture class's decode space; the Sanctuary capture is no longer washed out or crushed |
| V0-TEXFMT | Texture coverage: every pixel format and the TFC top mips used by the test maps decode at full resolution | `crates/ow-assets/src/texture.rs` (formats), census tool | Census: textures by format, decoded at top mip / lower mip / failed, with zero unexplained failures |
| V0-GREY | Untextured materials to zero: port `prepare_level.py`'s remaining diffuse inferences (`REGULAR_DIFFUSE_FALLBACKS`, recipes) as package rules, not name lists | `crates/ow-host/src/material/diffuse_rules.rs` | `PlanStats` untextured count on Sanctuary goes down; each remaining one has a reason |

### V1. Materials

| ID | Task | Owns |
|---|---|---|
| V1-MASTERS | (replaces V1-GRAPH and V1-CODEGEN, 2026-12-07: the cooked graphs are stripped below their StaticSwitchParameter nodes, so there is little graph to translate) Per-master-material shader rules: for the master materials most of a map's slots use, a shader path driven by each instance's static switches and parameters | `crates/ow-host/src/material/masters.rs` |
| V1-GRAPH | Material expression graph reader: expressions, inputs and links of each base material, from the packages | `crates/ow-host/src/material/graph.rs` |
| V1-CODEGEN | Graph to WGSL: generate a fragment function per base material for the common node set (texture samples, multiply/add/lerp, constants, parameters, texcoord, vertex colour, fresnel, panner, time); unknown nodes counted | `crates/ow-host/src/material/codegen.rs` |
| V1-NORMAL | Normal maps: tangent basis from the mesh's packed tangents, normal texture decode, applied in lighting | `crates/ow-host/src/material/normal.rs` |
| V1-SPEC | Specular: specular map, colour and power from the chain, with the light model BL2's materials use | `crates/ow-host/src/material/specular.rs` |
| V1-EMISSIVE | Emissive: emissive textures and colours (signs, screens, lamps, glowing parts) | `crates/ow-host/src/material/emissive.rs` |
| V1-PARAMS | Material instance scalar and vector parameters (tints, colour swaps) passed to the shader per material | `crates/ow-host/src/material/params.rs` |
| V1-ANIM | Animated materials: panners, rotators, time-driven sine, and `MaterialInstanceTimeVarying` curves | `crates/ow-host/src/material/animated.rs` |
| V1-TRANSLUCENT | Translucency: additive, modulate and translucent blend modes, back-to-front sorting, depth write rules | `crates/ow-host/src/render/translucent.rs` |
| V1-VCOLOR | Static mesh vertex colours and per-instance override colours | `crates/ow-host/src/draw/vertex_colour.rs` |
| V1-CHARMAT | Character materials: skin and gear-likeness colour parameters on pawns (body composition) | `crates/ow-host/src/anim/materials.rs` |
| V1-WEAPMAT | Weapon materials: `BuildWeaponMaterial` part parameters on the drawn gun | `crates/ow-host/src/weapon/material.rs` |

### V2. World geometry

| ID | Task | Owns |
|---|---|---|
| V2-TERRAINLAYERS | Terrain layer blending: every layer's material, weighted by its weight maps | `crates/ow-host/src/terrain/layers.rs` |
| V2-TERRAINLIGHT | Terrain light maps and shadow maps | `crates/ow-host/src/terrain/light.rs` |
| V2-TERRAINHOLES | Terrain visibility (holes), decoration layers, patch LOD seams | `crates/ow-host/src/terrain/holes.rs` |
| V2-BSPLIGHT | BSP light maps (model surfaces' light-map atlases) | `crates/ow-host/src/bsp_light.rs` |
| V2-FOLIAGE | Foliage: instanced foliage and static mesh collections fully drawn, with their cull distances and wind sway where the material asks for it | `crates/ow-host/src/foliage.rs` |
| V2-STREAMING | Level streaming: which sublevels are visible where (streaming volumes and Kismet stream actions), loaded and unloaded as the player moves | `crates/ow-host/src/streaming.rs` |
| V2-CULL | LODs and cull distances: static mesh LOD selection by screen size, `CachedMaxDrawDistance`, cull distance volumes, hidden flags | `crates/ow-host/src/draw/cull.rs` |
| V2-MOVERS | Movers and InterpActors drawn at their Matinee-animated pose each frame (doors, lifts, fans) | `crates/ow-host/src/draw/movers.rs` |
| V2-SKY | Sky beyond the approximation: the sky meshes' real materials, cloud scroll, horizon geometry and distant backdrop meshes | `crates/ow-host/src/sky.rs` |
| V2-WATER | Water and fluid surfaces: their materials, reflection or refraction approximations, animation | `crates/ow-host/src/water.rs` |
| V2-PAWNS | Every placed and spawned pawn drawn (skeletal mesh, LOD, materials, attachments such as hats and weapons) | `crates/ow-host/src/anim/pawns.rs` (extends) |
| V2-ANIMSEQ | Animation clips from the packages: `AnimSequence` compressed tracks (key formats, rotation compression) decoded so pawns play their idle and AnimTree animations without UModel exports (added 2026-12-06 after V2-PAWNS) | `crates/ow-assets/src/anim_sequence.rs` |
| V2-ANIMPERTRACK | Per-track compressed animation clips (`AKF_PerTrackCompression`), refused today, so the first-person arms (59 of 63 clips) and other animations play (added 2026-12-07 after V2-VIEWMODEL) | `crates/ow-assets/src/anim_sequence.rs` |
| V2-VIEWMODEL | First-person arms and weapon: FOV, position, materials, sway | `crates/ow-host/src/weapon/view.rs` |

### V3. Lighting

| ID | Task | Owns |
|---|---|---|
| V3-DYNLIGHTS | Dynamic point and spot lights (movable and toggleable lights, fires, muzzle light), with attenuation, falloff and light channels | `crates/ow-host/src/lighting/dynamic.rs` |
| V3-SHADOWS | Dynamic shadows for movable things (pawns, pickups, movers) from the dominant light | `crates/ow-host/src/lighting/shadows.rs` |
| V3-LIGHTENV | Light environments for pawns and movables: light sampled from the baked scene so characters match their surroundings | `crates/ow-host/src/lighting/environment.rs` |
| V3-FOG | Height fog and distance fog from the levels' fog actors | `crates/ow-host/src/fog.rs` |

### V4. Effects

| ID | Task | Owns |
|---|---|---|
| V4-PSYSREAD | Particle system reader: emitters, LOD levels, modules and their distributions (spawn rate, lifetime, velocity, colour and size over life) | `crates/ow-host/src/particles/read.rs` |
| V4-PSYSSIM | Particle simulation and sprite renderer: CPU or GPU simulation of sprite emitters, sub-UV, facing modes | `crates/ow-host/src/particles/sim.rs` |
| V4-PSYSTYPES | Mesh, beam, trail and ribbon emitters | `crates/ow-host/src/particles/types.rs` |
| V4-MAPFX | Placed map effects: the levels' `Emitter` actors (smoke, sparks, steam, dust) started as the game starts them | `crates/ow-host/src/particles/placed.rs` |
| V4-COMBATFX | Combat effects: muzzle flash, tracers, impacts, elemental effects, shield break, driven by the combat crate's events | `crates/ow-host/src/particles/combat.rs` |
| V4-DECALS | Decals: placed decal actors, and bullet, blood and explosion decals spawned by combat | `crates/ow-host/src/decals.rs` |
| V4-FLARES | Lens flares and light shafts | `crates/ow-host/src/flares.rs` |

### V5. Post-processing (the BL2 look)

| ID | Task | Owns |
|---|---|---|
| V5-OUTLINE | BL2's ink outlines: the edge-detection post-process from depth and normals, with its thickness and distance fade read from the game's post-process material | `crates/ow-host/src/post/outline.rs` |
| V5-CHAIN | Post-process chain and volumes: the world's default post-process settings and `PostProcessVolume` blending as the camera moves | `crates/ow-host/src/post/chain.rs` |
| V5-BLOOM | Bloom | `crates/ow-host/src/post/bloom.rs` |
| V5-GRADE | Colour grading: scene tint, saturation, highlights, midtones, shadows, any colour lookup | `crates/ow-host/src/post/grade.rs` |
| V5-DOF | Depth of field (iron sights, cinematics), and ambient occlusion if the game's settings enable it | `crates/ow-host/src/post/dof.rs` |
| V5-AA | Anti-aliasing (FXAA, as the game's option) | `crates/ow-host/src/post/aa.rs` |
| V5-SCREENFX | Screen overlays: damage, low health, shield, elemental status, Fight For Your Life | `crates/ow-host/src/post/screen.rs` |

### V6. Collision (walkable parity)

| ID | Task | Owns |
|---|---|---|
| V6-MESHCOLL | Static mesh collision: simple hulls, boxes, spheres and per-poly collision as each mesh's collision setting says | `crates/ow-assets/src/collision/static_mesh.rs` |
| V6-AUDIT | Walkable audit: scripted walks along Sanctuary's routes counting invisible walls, fall-throughs and stuck spots, each traced to its missing collider | `tools/visual/walk_audit.py`, `crates/ow-host/src/nav/audit.rs` |

### V7. HUD

| ID | Task | Owns |
|---|---|---|
| V7-HUD | The in-play HUD (health, shield, ammo, compass, crosshair) drawn from the game's own HUD movie, as the menus are | `crates/ow-host/src/hud.rs` |
| V7-OPTIONS | The game's options menu, one to one with the original (every option, value, range, default and side effect), applied by the host and kept in the host's own settings file (never the game's; ruling 2026-12-08-07) | `crates/ow-host/src/settings.rs`, `crates/ow-host/src/menu/options.rs` |

### V8. Integration (kept by the coordinating session, not an agent)

Merge each `visual/<lane>` branch into `kismet-runtime`, resolve the shared-shader hooks, rerun all eight maps and
the workspace tests, build and deliver.
