AI-assisted (Claude Code). BL2_MMO fork.

# Region game stage bound live; interactive object collision natives and three host no-ops

Date: 2026-12-05

## Context

Loading Glacial_P as a new game (the menu's New Game destination) left 37 bring-up failures. The first stops on
fast travel stations, interactive objects (chests, switches), behavior volumes and destructibles were unbound
natives. Each fix below moved those actors' `PostBeginPlay` further on.

## Decision

- **`RegionDefinition.GetRegionGameStage(out GameStage, out AwesomeLevel, optional bool)`** is bound in the live
  world (`crates/ow-host/src/world/region_stage.rs`) over upstream's port of the routine
  (`ow_balance::stage::region_game_stage`, NATIVE_PROGRESSION.md section 2), which only the offline balance world
  called before. Inputs read from the live world:
  - the playthrough: the local replication info's `CurrentPlaythrough`;
  - the player level: its `ExpLevel`, only when the local controller has a pawn;
  - the completed missions: the controller's `MissionPlaythroughs[playthrough].MissionList` with `Status` 4;
  - the definition: the world's globals object's `TheGlobalsDefinition`.

  The stored stages are a per-run host service, so they are not saved. The answer is written to the out
  parameters. The return value has no record: true for a bool, the stage for an int (UNVERIFIED). UVHM and DLC
  regions stay the routine's `NotYet`.
- **`Actor.SetCollisionAndCollisionType(byte)`** (`actor_collision.rs`) sets the actor's `CollisionType` and
  applies that value's row of the collision table recorded for body composition (NATIVE_INITIALIZE_BODY_COMPOSITION.md
  section 4.1, step 5). The row goes to the actor's `CollisionComponent` when it is a primitive, and the owner flags
  to the actor. That the actor-level native uses the same table is a stand-in (UNVERIFIED). The table's function
  in `ow-world` (`body_composition::collision_flags`) is made `pub` for this; it is otherwise unchanged.
- **`BehaviorVolume.IsWaterVolume()`** answers the volume's `bWaterVolume` (the inherited stock `PhysicsVolume`
  field), going by the name (UNVERIFIED). A class without the field keeps the gap.
- **Host no-ops** (counted, `host_noops.rs`), each because the host keeps no layer for it:
  - `ApexDestructibleActor.CacheFractureEffects`: no APEX destruction, no fracture effects.
  - `TravelStation.UpdateCollideAsEncroacher` and `WillowInteractiveObject.UpdateCollideAsEncroacher`: the
    collision is built from placements at load, with no encroacher list.
  - `WillowInteractiveObject.InitializeRBPhys`: no rigid-body layer. Its pair `TerminateRBPhys`, and the Perch and
    PopulationPoint versions, were already no-ops here.

## Checks

- `cargo build` on Linux and the Windows cross-build.
- `cargo test -p ow-host -p ow-world`: 200 and 902 passed.
- Glacial_P loaded as a new game (no save, Maya) with a window: 33 failures, against 37 before. The stops left on
  these actors are later in their scripts.
- Sanctuary_P with Save0006, no window: loads and restores as before (43 missions applied, level 19).

UNVERIFIED in the running game: every rule above.

## Not done (the next stops)

- `WillowInteractiveObject.InitializeFromDefinition` reads `Engine.StaticMesh.BodySetup`. `StaticMesh` is an
  intrinsic class with no script declaration, so the VM cannot resolve the import: 67 failures on Sanctuary, 4 on
  Glacial_P. The asset layer knows whether a mesh has a body, so a VM answer for intrinsic-class properties could
  give it.
- `InteractiveObjectDefinition.OnSpawn(handle)` (the behavior kernel).
- Body-composition rebuilds whose old entries hold a component.
- `CustomEnableCondition` loads in pass 2 of `IntializeBehaviorProviderForConsumer`.
- Terrain draws with its first layer's texture but without light maps (terrain light maps are not read), so snow
  fields read darker than the baked meshes around them.
