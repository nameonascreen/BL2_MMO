## 2026-12-11: Item pickups drawn with their own mesh

AI-assisted (Claude Code).

Dropped items that are not weapons were listed but not drawn. That covered cash, mission items and Echo recorders. They
are now drawn in play with the item's own static mesh. This is host presentation; nothing in the world simulation
changes. The placement is UNVERIFIED against the running game.

**What changed.**

- **More data per pickup.** The pickup census (`inventory::pickups`) now records three more things for each item that
  is not a weapon:
  - its definition (`DefinitionData.ItemDefinition`);
  - its own mesh: `WillowItem.Mesh`, which `InitMeshes` sets from the definition's `NonCompositeStaticMesh` or
    `NonCompositeSkeletalMesh`;
  - the pickup actor's `bHidden`.
- **The new drawer, `inventory::item_draw`.**
  - **Reading a mesh.** The first time a static mesh path is seen, the drawer reads it through a package store of its
    own, opened on the install's cooked folder. The level load's store is not touched after the load. The mesh and its
    materials are read as a spawned static mesh's are (`Scene::add_spawned_static`), and its sections' looks are picked
    as a pawn's are (`anim::pawns::look::choose`). Blended sections are not drawn, because the pass is opaque.
  - **Drawing it.** The mesh is uploaded as a one-bone skinned mesh, with every vertex on the bone at weight 1. It is
    drawn in the scene's world-object pass beside the pawns and the dropped guns. Each pickup gets its own upload.
- **Placement.** The mesh's origin goes to the pickup's `Location` and `Rotation`, as `AttachMeshToPickup` attaches the
  item mesh to the pickup.
  - A placed pickup at rest stays where the level put it.
  - A tossed one is where the host's fall stand-in (R11-INVENTORY) landed it.

  The game's falling and rigid-body settle are not read.
- **Not drawn (counted):** hidden pickups, skeletal item meshes, and items without a mesh.

**What was seen (windowed host under xvfb on a software adapter, Sanctuary).**

- Six meshes read and drew: the Echo recorder, the Eridium nugget, the security camera lens, Moxxi's pizza box, the
  fuel cell, and the strongbox's cash.
- In total 19 pickups were drawn at the start and 20 after the strongbox opened.
- Moxxi's pizza box lies on its table, textured.
- The Echo recorder's second section is blended and is not drawn.
- The Eridium nugget has no diffuse candidate, so it is drawn in the flat grey.

**Open.**

- The population spawns these mission pickups whatever their mission state. Whether the game shows them all at this
  point is the population's question.
- The first sighting reads the meshes inside a frame; on this machine that frame took 1.7 s.
