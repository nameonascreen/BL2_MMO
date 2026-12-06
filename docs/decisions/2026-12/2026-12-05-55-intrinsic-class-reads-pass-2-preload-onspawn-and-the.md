## 2026-12-05: Intrinsic class reads, pass 2 preload, OnSpawn and the interactive objects' remaining natives

AI-assisted (Claude Code). BL2_MMO fork.

**Why.** After decision 54, the interactive objects (chests, switches, vending machines, stations) still stopped in
`PostBeginPlay` on Sanctuary (67 at the first stop) and Glacial_P. Each step below moved them on, until 78 of them
finish it on Sanctuary.

**What.** All of it applies in `ParityMode::Off` only, and every rule is UNVERIFIED in the running game.

1. **Reads of an intrinsic class's property** (`crates/ow-vm/src/intrinsic.rs`). `Engine.StaticMesh` is declared
   only in native code, so the import `Engine.StaticMesh.BodySetup` has no script declaration and the read stopped the
   function. A host may now register a reader by the property's full path. An instance-variable read whose reference
   does not resolve asks that reader; with no answer, the read stops as before. Writes are not covered. The VM change
   is in `interp/eval.rs` `instance_place`.
2. **`Engine.StaticMesh.BodySetup`** (`crates/ow-host/src/world/intrinsic_props.rs`). The answer is the mesh's
   `RB_BodySetup` reference as `ow_assets::mesh::read_mesh` already reads it from the native data, resolved to the
   object and cached per mesh. Structural check: the reference must name an `RB_BodySetup` export, otherwise no answer.
   No new offset: this is the mesh reader's recovered layout.
3. **Pass 2 preload** (`ow-behavior` `kernel/natives/pass2.rs` `preload`). Before pass 2's plan in
   `IntializeBehaviorProviderForConsumer`, the definition is loaded through the definition store, then each sequence's
   `CustomEnableCondition` and the `LinkedMission` and `LinkedObjective` it names. The plan stays load-free as its
   record says; the loads come before it. Anything still not resident is left to the plan's refusal, as before. The
   pawn's provider path (`pawn_providers.rs`) is unchanged (it has read-only access there). Stand-in: the game has these
   objects in memory with the map.
4. **`InteractiveObjectDefinition.OnSpawn(handle)`** (`ow-behavior` `kernel/natives.rs`). By analogy with
   `WillowWeapon.OnCreate`'s record (NATIVE_WEAPON_ON_CREATE.md: a definition's native given the consumer handle,
   whose whole effect is the kernel's broadcast of one event to every provider), the event `OnSpawned` (the spawn event
   name in BEHAVIOR_DATA_DECODE.md section 2) is broadcast to every provider of a kernel-owned handle. Otherwise
   nothing fires.
5. **Actor and station natives** (`crates/ow-host/src/world/actor_natives.rs`, renamed from `actor_collision.rs`):
   - `Actor.SetTickGroup(byte)` writes `TickGroup` (the host keeps no per-group tick lists);
   - `PrimitiveComponent.GetRootBodyInstance()` answers None (the host makes no rigid bodies);
   - `TravelStation.GetTravelStationDefinition()` and its `FastTravelStation` and `LevelTravelStation` overrides answer
     the class's `TravelDefinition`, or None for a class without one.
6. **Host no-ops** (counted):
   - `WillowInteractiveObject.ApplyMaxDrawDistanceOverride` (no per-component cull distance);
   - `WillowInteractiveObject.InitializeRelevanceDistance` (standalone only: network relevance).

**Checks.**
- `cargo test --workspace --no-fail-fast`: 4509 passed, 4 failed (the 4 known numeric-oracle failures in `ow-attr`
  and `ow-core`, unchanged).
- New: `ow-vm` `intrinsic::tests::a_registered_reader_answers_its_path_only`. `ow-behavior` pass 2's refusal tests
  pass with the preload.
- Sanctuary_P with Save0006, no window: bring-up failures fell from 110 to 42, and the save restores as before.
  Glacial_P as a new game, with a window: 30.

**Next stops.** On Sanctuary:
- `WillowItem.RecomputeAttributeBaseValues` (14);
- `CopyAnimTree`'s link fix-up (11);
- body-composition rebuilds (10);
- `BehaviorSequenceEnableByMultipleConditions` in pass 2 (4);
- `MissionDefinition.CanBeFailed`;
- `MissionTracker.RegisterLevelTransition`.
