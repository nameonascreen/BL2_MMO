## 2026-12-07: Decals: placed decal census and screen-space projection

AI-assisted (Claude Code). BL2_MMO fork.

Lane V4-DECALS of `docs/fork/VISUAL_PARITY_PLAN.md`. New module `crates/ow-host/src/decals.rs` (with
`decals/tests.rs`), small marked hooks in `render.rs` (the `SceneRenderer::decals` field; the scene pass ends after
the opaque batches when there are decals, the decal pass runs, and the caller's world objects draw in a pass of their
own), `capture.rs` (read before the library, the census, attach, a per-view line, and the store, scene and library
dropped after the upload), `play.rs` and `main.rs` (`--play` draws them too), `args.rs`, `main.rs` and `lib.rs` (the
`--decal-census MAP...` mode).

Tools: bl-sdk live reads and REA are not installed on this machine, and no real-game session was asked for; the
evidence is the installed packages of Sanctuary_P, Glacial_P and Frost_P read with this repository's readers, and the
host's own tests and captures. **Everything below is UNVERIFIED against the running game** ("the host drew this").

### What the packages hold

- Decal-named exports by class: Sanctuary DecalActor 293, DecalComponent 293, DecalMaterial 32,
  ParticleModuleEventGeneratorDecal 8, Behavior_SpawnDecal 5; Glacial 19 / 19 / 12 / 9 / 0; Frost 103 / 103 / 24 /
  11 / 22. No `DecalActorMovable` occurs; every placed decal is `bStaticDecal`, none `bMovableDecal`.
- The cooked `DecalComponent` serializes `Width`, `Height`, `NearPlane`, `FarPlane`, `TileX/Y`, `OffsetX/Y`,
  `DecalRotation`, `BackfaceAngle` (0.001 on all), the `bProjectOn*` flags and `HitLocation` / `HitNormal` /
  `HitTangent` / `HitBinormal`. It declares no `Thickness`.
- **Frame.** On all 415 placed decals the serialized frame equals the owner actor's: `HitLocation` = `Location`,
  `HitNormal` = -X, `HitTangent` = -Y, `HitBinormal` = +Z of the actor's rotation (so binormal = normal x tangent).
  The host uses the serialized frame and falls back to the actor's when none is serialized (never on these maps).
- **Box.** A point is decaled when its offset `d` from `HitLocation` has `|d.T| <= Width/2`, `|d.B| <= Height/2` and
  `NearPlane <= -d.N <= FarPlane`. Oracle: the baked vertices of receivers in world space fill exactly the
  `Width` x `Height` rectangle around `HitLocation` (for example extents of exactly +-171.1 x +-184.4 on decals of
  342.19 x 368.75). The depth range is UDK's description; a 1 uu tolerance either side is a host choice.
- **Baked receivers** (after the tags): a count, then per receiver the receiver component's export index, vertices
  (element size 28, count, bytes; position first), indices (element size 2, count, bytes), the triangle count, a light
  map as `lightmap::parse_light_map` reads it, and three words not read. Oracles: element sizes 28 and 2, indices
  below the vertex count, three indices per triangle (or both buffers empty), per-vertex light samples equal to the
  vertex count, bytes consumed exactly. Fitted on 285 of 293 Sanctuary decals (the 8 others carry a per-vertex light
  map and leave 4 bytes, or misread an element size; refused and counted), 19 of 19 Glacial, 103 of 103 Frost.
  Receivers: Sanctuary 394 (364 static mesh, 18 terrain, 11 BSP model, 1 blocking mesh), Glacial 30, Frost 249.
  Only 126, 0 and 66 of them lie wholly inside their box: the rest are stored in their own component's space. The
  float pair after a vertex's packed tangents is not a decal coordinate (none of the eight axis-aligned mappings
  matched), so the renderer does not draw from this data; it is a census and the box's oracle. UNVERIFIED format.
- **Materials.** Sanctuary's 28 decal materials: 24 modulate unlit, 3 translucent Phong, 1 masked Phong; Glacial 4
  modulate, 1 masked; Frost 22 modulate, 2 translucent unlit, 4 masked.

### How they are drawn

- Screen-space projection over the opaque pass's depth, chosen over clipping receiver geometry because the same path
  draws spawned combat decals (which have no baked receivers) and needs no per-mesh clipping. Each decal draws its
  box's screen rectangle (the whole screen when the box reaches behind the eye); the fragment rebuilds the position
  from depth relative to the eye, keeps it if inside the box, and drops back-facing receivers (normal from screen
  derivatives against `BackfaceAngle`) unless `bProjectOnBackfaces`.
- Order: after the opaque and masked batches, before the pawns, the ink outlines and translucency. Pawns draw over
  decals, so skeletal receivers are never decaled (`bProjectOnSkeletalMeshes` is false on every placed decal). BSP,
  static mesh and terrain cannot be told apart on depth: a decal that leaves one out is drawn on all three (counted:
  Sanctuary 93, Glacial 2, Frost 29 of those drawn).
- Texture coordinate `(0.5 - u, 0.5 - v)` (u along the tangent in widths, v along the binormal in heights), turned by
  `DecalRotation`, times tile, plus offset. Nothing in the packages pins this; it was chosen so the graffiti's layout
  matches its texture (dark lettering top left, red lettering bottom right) in the host's capture.
- Looks are lane V4-PSYSSIM's `LookSet` rules (diffuse rules, tint, masks, emissive candidates). Blend: translucent
  alpha over, additive, modulate `lerp(1, colour, alpha)`, masked tested. Lit translucent and masked decals take the
  host's sun-and-sky rule at the receiver normal times exposure, with no shadow, light map or fog (a host limit).
- Left out on decals, with the reason counted: a texture from a channel-packed `_Comp` composite (the test maps' `_Comp`
  decal textures hold different masks in R, G and B, two materials sharing one; drawn whole they lay three masks in
  false colours, plausibly the "rainbow noise" the UE5 round 2 import reported; name-based, UNVERIFIED), and a translucent look
  whose only texture has no alpha (drawn, the dark tire marks showed as white streaks; lane V1-TRANSLUCENT leaves such
  meshes out).

### Census (`ow-host --decal-census`)

- Sanctuary: drawn 161 of 293 (modulate 153, translucent lit 7, masked lit 1); skipped 132 (no material 1, no
  drawable look 131: `_Comp` 7 materials, no alpha 2 materials).
- Glacial: drawn 3 of 19; skipped 16 (`_Comp` 3 materials).
- Frost: drawn 46 of 103; skipped 57 (`_Comp` 6 materials, no alpha 1, no texture candidate 1).

### Combat decals

`Decals::spawn(material, DecalFrame, DecalSize, lifetime)` adds a decal of a material whose look was prepared
(`DecalLayer::prepare`); `Decals::step` ages them out; at most 256 live (a host choice; the `DecalManager` pool size is
not read), oldest replaced. `DecalFrame::facing` builds a frame from a hit normal and a roll.

### Capture memory

One-view Sanctuary captures were killed at the machine's 6 GiB limit (before this lane's drawing existed) while
another lane's build ran beside them; alone they completed. `capture.rs` now drops the store, the scene and the
library once the upload is done (nothing reads them later), which can only lower the frames' footprint; the saving
was not measured and the pixels are unchanged.
