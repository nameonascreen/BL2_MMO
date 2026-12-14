## 2026-12-13: Kismet sweep fixes: GetObjectVars, SetCollisionType, AkPostEvent completion, Delay variables, the bounding-cylinder subtrees and static mesh bounds

AI-assisted (Claude Code).

**Context.** A sweep that forces every director Matinee of a map (`OW_KISMET_ACTIVATE=@director`, 20 s headless)
left these ops unrun: on Frost_P `SeqAct_AttachToActor` ×2, `SeqAct_ChangeCollision` ×1 and a `SeqAct_Delay` with a
linked duration; on SouthernShelf_P `SeqAct_ChangeCollision` ×2 and `SeqAct_Teleport` ×1. `SeqAct_AkPostEvent`
ran but never fired its outputs. Each fix below took an op one stop further, to the next refusal, until none was left.

**What changed (BL2_MMO fork; every rule UNVERIFIED in the running game unless it says otherwise).**

1. `SequenceOp.GetObjectVars(out array<Object>, optional string)` is bound. It returns the objects of the op's
   variable links, only those whose `LinkDesc` matches when a description is given. Each link gives:
   - an object variable: its `ObjValue`;
   - an object list: its `ObjList`;
   - a player variable: the local controller;
   - a named variable: followed between ticks.

   Public UE3's documented meaning.
2. `Actor.SetCollisionType(byte)` takes `SetCollisionAndCollisionType`'s rule: the same parameter and table.
3. **Delay duration.** A `SeqAct_Delay` duration linked to a variable other than a plain `SeqVar_Float` is read:
   - `SeqVar_RandomFloat`: a draw between `Min` and `Max` on the engine-seeded stream;
   - any other number variable: its number.

   Anything else is a note and the op is not run, as before.
4. **`SeqAct_AkPostEvent`.**
   - Its `Event` is posted on each target, at the target's `Location` with the event's attenuation radius, or 2D when
     it has no target. The targets declare no handler.
   - "Out" fires at once. "Finished" fires when the longest of the posted sounds ends, as public UE3 AkAudio reads the
     two outputs.
   - The audio bridge reports the lengths through new tracked event ids, from `dialog::TRACKED_EVENT_BASE` up. Such
     an event plays at the effects volume. Out of earshot it still plays, silent, so the op waits the clip's length.
   - With no audio bridge (headless) "Finished" fires at once.
5. **The decoder's property-class stand-ins.** `ow-object` `native_class` now reuses a Core property class's stand-in
   (`Core.BoolProperty` and the like, decision 2026-12-05-07) when an earlier decode state defined it. Before, the
   second definition was refused (`AlreadyDefined`). That broke `SetForcedInitialReplicatedProperty(property'...')`
   inside `Actor.OnChangeCollision`. Test: `a_second_off_state_reuses_the_property_stand_in`, which fails without the
   fix.
6. **`WillowInteractiveObject` in two class lists.** It joins `SetBase`'s `READ_CLASSES` and `SetHardAttach`'s
   `HARD_ATTACH_CLASSES`, taken to keep Actor's body as the item classes were (decision 2026-12-05-63). Its table was
   not read.
7. **The bounding-cylinder subtrees** (`placement::extent` and `Actor.GetBoundingCylinder`).
   - The evidence: NATIVE_GET_BOUNDING_CYLINDER.md section 2 counted three implementations of the virtual (282 actor
     vtables with the actor default, 21 with the navigation point's, 19 with the pawn's). By the native
     registrations, the last two belong to the `NavigationPoint` and `Pawn` subtrees.
   - The rule: a class outside both subtrees takes the actor default; a class below `NavigationPoint` takes the
     navigation point's rule.
   - Still refused: an unlisted pawn class, and a class table without both roots.
   - The vtables were not mapped one by one.
8. **A turned cylinder entry.** A `CylinderComponent` entry whose owner or component is turned or scaled is boxed at
   the component's world position, under the fork's switch. Per NATIVE_COMPONENT_BOUNDS.md section 3, no rotation or
   scale enters the extent. The position uses the host placement's composition (decision 2026-12-09).
9. **Static mesh stored bounds.**
   - `ow-assets` `MeshAsset.header_floats` keeps the seven floats the StaticMesh reader skipped at the start of the
     native header. The reader's walk is unchanged.
   - **Structural oracle (census, recorded here):** over the 17 358 static meshes in the installed packages, origin ±
     extent from floats 0..6 matched LOD 0's vertex box in every mesh, worst error about 1e-6 of the mesh's size, with
     0 read failures. So floats 0..2 are the stored origin and 3..5 the box extent. Float 6 is taken as the sphere
     radius by position and is not used.
   - A new `ow_world::world::static_bounds` layer serves them, cached by mesh. The host installs it in
     `register_packs`.
   - A `StaticMeshComponent` entry then gets NATIVE_COMPONENT_BOUNDS.md section 3's rule:
     - with no mesh, the base rule's unbounded box;
     - otherwise the stored box through the component's world transform, 1 added to each extent, and the extents
       times `BoundsScale`.
   - The note's "second box" merge (an unnamed part of the mesh asset) is not made.

**Host results** (host runs only; nothing checked in the real game):
- Frost_P and SouthernShelf_P: no op left unrun, no halt.
- Sanctuary headless 20 s: unchanged (132 op runs, 69 145 property writes, no halt).
- Tests: ow-object 145, ow-assets 163, ow-host 720, ow-world 935 passed.

**Not verified.** Every rule above, in the running game. In particular:
- the timing of AkPostEvent's "Finished";
- the subtree mapping of the bounding-cylinder virtual;
- the cylinder and static mesh boxes under a turned transform;
- the omitted second-box merge.
