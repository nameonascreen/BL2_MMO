## 2026-12-05: Short collision components and spawned interactive objects

AI-assisted (Claude Code). BL2_MMO fork.

**Why.** Ice_P had three bring-up failures. Two came from its two `DynamicBlockingVolume`s, which failed in
`PostBeginPlay` with "heap: object … has no slot 120". The volume objects themselves are whole (177 of 177 slots). The
error came from inside `SetCollision`'s event, `Volume.CollisionChanged`, which calls
`CollisionComponent.SetBlockRigidBody`. That component was a store handle not yet loaded, and the setter read its
first field straight off the short stand-in. The third failure was a spawned interactive object's encroachment check.

**What.** `ParityMode::Off`, fork hosts only (their spawn-fallback service installed). UNVERIFIED in the running game.

1. **The collision setters' receiver** (`ow-world` `collision_setters.rs`, shared by `SetRBChannel`,
   `SetBlockRigidBody`, `SetActorCollision`, `SetTraceBlocking` and `SetNotifyRigidBodyCollision`).
   - A component the store has not loaded is loaded first; this is data coming in.
   - A component still short of its class's slots is a typed `NotRead` in every host, never a heap error.
2. **`WillowGame.WillowInteractiveObject` takes the counted spawn fallback** (`fork_spawn`). This covers the spot
   search, the base precheck, the encroachment check and the base search. A chest, switch or machine made by a spawner
   or a body composition is placed at its designer-placed spot. Whether it would encroach is not checked.

**Checks.**
- `cargo test --workspace`: 4516 passed, plus the 4 known numeric-oracle failures.
- Ice_P bring-up went from 3 failures to 1.
- Sanctuary_P (with the save), Glacial_P and Grass_P stay at 0.

**Not yet.** Ice_P's last failure is an interactive object whose body composition is rebuilt over entries holding an
object or a deletable component. The teardown of old entries is not read.
