## 2026-12-10: Placed SkeletalMeshActors drawn through the pawn layer, with physics asset collision

AI-assisted (Claude Code). BL2_MMO fork. Lane R11-SKELPROPS.

**Tools.** bl-sdk live reads and REA are not installed on this machine, there is no Ghidra here and the maintainer's
PC was not reachable: nothing was read from the running game or from native code, and nothing stands in for them.
Everything below was read from the installed packages with the fork's own readers. **Every rule here is UNVERIFIED in
the running game.** UModel was not needed: the meshes and clips come from the fork's package readers.

**Why.** Lane R8-UPRENDER (decision 2026-12-09-09, "not ported: ee679ba8") found that the fork drew no
`SkeletalMeshActor`, so Sanctuary's plaza shaft was empty and the player could walk into it. Upstream's module handled
that one actor with a guessed material combine; it was not ported. This is the general path.

### What was built (`crates/ow-host/src/skelprops.rs`)

- **Selection.** Every export of each scene level at `TheWorld.PersistentLevel.<name>` whose class derives from
  `Engine.SkeletalMeshActor` (class hierarchy through the definition store), its mesh component being the actor's
  `SkeletalMeshComponent` property. The same selection `anim/pawns/placed.rs` makes for pawns.
- **Drawing.** Each actor becomes a pawn-layer entry (`anim::pawns::read_component` / `load_component`, kind
  `PROP_KIND`), so it gets the layer's LOD 0 package mesh, the material library's section looks (the static meshes'
  diffuse rule, V0-GREY's package rules), light environments, dynamic shadows and the GPU skinning. Placement: the
  actor's `Location`, `Rotation`, `DrawScale`, `DrawScale3D`, then the component's `Translation`, `Rotation`, `Scale`,
  `Scale3D`, by `component_to_world` (the composition checked for static components; for skeletal ones UNVERIFIED).
- **Pose.** The component's `AnimTreeTemplate` with its `AnimSets` as for pawns. Without a template, the component's
  own `Animations` node (UE3's single-node set-up, public; UNVERIFIED for BL2) is loaded as the tree's root; it lives
  in the level's file, so its path takes the file's name in front. Without clips the bind pose, with the reason. A
  `SkeletalMeshActorMAT`'s Matinee track is not read.
- **Hidden.** `bHidden` on the actor or `HiddenGame` on the component: not drawn, counted; collision kept (UE3 keeps a
  hidden actor's collision; UNVERIFIED).
- **Collision.** Where the component's `CollideActors` and `BlockActors` are both true (class defaults through the
  store; the rule `ow_assets::movement::level` uses for static mesh components; the actor's own flags only counted),
  each `RB_BodySetup` of the component's `PhysicsAsset.BodySetup` is read with `ow_assets::collision::read_body_setup`
  and each hull placed by its `BoneName` bone's bind-pose model matrix, then the mesh's world transform. That the hulls
  are in bone space and uu is public UE3 behaviour, UNVERIFIED for BL2; posed bones do not move them. Each hull becomes
  a brush blocking every trace (source `u32::MAX`, as terrain and BSP), added to the level's collision world in
  `level_load.rs` before the spawn is placed (`skelprops::with_brushes` keeps the existing masks and disabled sources).
- **Pawn attachments.** A placed actor that tags no `Components` shows its class's default list, whose mesh component
  is the class template (`Default__SkeletalMeshActor.SkeletalMeshComponent0`); `read_component` leaves `Default__`
  entries out instead of listing them as an undrawn attachment.
- **Census.** `ow-host --game DIR --skelprops-census MAP...` prints placed by class, drawn, skipped by reason, the
  meshes, materials, AnimSets and trees, skeletal mesh components on other placed actors, the collision counts and
  each brush's box. The capture prints the same lines (`capture skeletal props ...`), the play mode prints them at load.

### Evidence (this machine: llvmpipe; no `Textures.tfc`, so textures decode from lower mips)

- **Census** (`--skelprops-census`):
  - Sanctuary_P with its streamed levels: 29 placed (`SkeletalMeshActor` x29), 29 drawn, 0 skipped; 1 posed by its
    `Animations` node (the bar figure, `Anim_Generic_NPC.Moxxi_Bar`), 28 in the bind pose (no AnimSet gives a clip:
    cloth flags and tarps, a loot chest, the pillar). Meshes: 26 cloth flags/tarps, 1 loot chest, 1 generic male, and
    `Prop_SancBuildings_02.Meshes.Skel_SanctuaryCentralPillar` in `Sanctuary_Dynamic` at (8424, 632, 544), scale 0.67.
    Collision: 1 blocking (the pillar), 28 not blocking; 1 physics asset body read, 10 brushes, 0 refused. No skeletal
    mesh components on other placed actors.
  - SouthernShelf_P: 138 placed (137 `SkeletalMeshActor`, 1 `SkeletalMeshActorMAT`), 134 drawn, 4 hidden; 5 by their
    node, 129 bind pose; 4 blocking, 5 bodies, 5 brushes. Not drawn by anyone: 3 `WillowBoundaryTurret` skeletal
    components.
  - Ice_P: 67 placed, 66 drawn, 1 hidden; 12 posed, 54 bind pose; none blocking.
  - Grass_P: 100 placed, 98 drawn, 2 hidden; 9 posed, 89 bind pose; 10 blocking, 12 bodies, 12 brushes. Not drawn: 9
    `WillowBoundaryTurret` skeletal components.
- **Captures** (`local/visual/r11-skelprops/`, views files there): `plaza_pillar` before shows the empty shaft, after
  the pillar's top standing in it (30,869 pixels differ by more than 8); `shelf_flags` (Southern Shelf) differs on
  7,169 pixels (a cloth flag by the ship). The pillar's 4 sections draw the layer's flat colour: its spire materials
  are the colour/luminosity masters without a same-named sibling that V0-GREY already lists as untextured for the
  static spire (decision 2026-12-06-13), so no combine is guessed here.
- **Headless walk into the pillar** (`--map Sanctuary_P --play-script`, world loaded, `OW_SPAWN_AT=7930,632,4000`,
  turned to yaw 2, 2 s forward): after, the pawn stops at x 7970.6, z 3777.1 (the pillar's hull face is at x 8013,
  less the pawn's radius); before, it walks on to x 8508.4 and drops to z 3462.7 into the shaft. From 6900 and 7450 the
  plinth's own steps stop the pawn first (7209.6 and 7831.8, the same before and after). 0 `world bring-up failure`
  lines in each run.
- **Pose of the pillar.** The bind pose. Decision 2026-09-23-02 baked frame 0 of the mesh's `Open` animation as the
  pre-takeoff look and placed the actor at the Matinee's first key, which equals the actor's own `Location` read here.
  Whether the bind pose equals that frame is not checked (the Matinee track is not read): UNVERIFIED.

### Open items

- Matinee-driven skeletal actors (`SkeletalMeshActorMAT`, the Sanctuary takeoff) and Kismet toggling `bHidden`.
- Cloth (`*_Px` meshes) is drawn in its bind pose; APEX/PhysX cloth is not simulated.
- `WillowBoundaryTurret` skeletal components are neither pawns nor `SkeletalMeshActor`s, and stay undrawn.
- Collision follows the bind pose; an animated blocking prop's bodies do not move.
- The pillar's spire materials stay flat (cooked graph stripped below the parameters).
