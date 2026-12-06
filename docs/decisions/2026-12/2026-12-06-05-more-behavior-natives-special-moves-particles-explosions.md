## 2026-12-06: More behavior natives: special moves, particles, explosions guard, draw scale, vector turns

AI-assisted (Claude Code). BL2_MMO fork.

**Why.** The script-behavior runs on SouthernShelf_P, Frost_P and Dam_P listed behaviors that stopped on unbound
natives:
- `Behavior_SpecialMove`;
- `Behavior_AssignObjectVariable`;
- `Behavior_SpawnParticleSystem`;
- `PlayerBehavior_RegisterFastTravelStation`;
- `Behavior_Explode` (597 times on Frost).

**What.** All of it is `ParityMode::Off` and UNVERIFIED in the running game. Only the two operators have a stock UE3
meaning; nothing else here has a record.

1. **Two Core operators** (`ow-vm` `natives_core.rs`), stock UE3: `vector >> rotator` turns a local vector into world
   space by the rotator's axes, and `vector << rotator` turns it back. Both use the same matrix as `GetAxes`.
2. **Host natives** (`actor_natives.rs`):
   - `WillowInteractiveObject.GetSMComponent` answers its own `SMComponent`.
   - `Actor.GetWorldBodyAttachmentLocationAndRotation` answers the actor's `Location` and `Rotation`, and true.
   - `ExplosionDefinition.DidAnExplosionForThisInstigatorJustGoOff` answers true when the same context was already
     asked about at the same `TimeSeconds`, and false otherwise. It works as a once-per-moment guard.
   - `BehaviorKernel.PublishObjectOutputVariable` does nothing. The script-behavior fallback gives no running thread
     to publish to.
   - `MissionTracker.FastTravelStationRegistered`, `WillowPlayerStats.IncrementIntStat`,
     `FastTravelStationsLookup.AddStationToNameListInOrder`, and `DamagePipeline.SetBarrelSourceTime` and
     `SetPlantSourceTime` do nothing.
   - `Emitter.SetTemplate` writes the particle component's `Template` and the emitter's `bDestroyOnSystemFinish`. The
     host draws no particles.
   - `Actor.SetDrawScale` and `SetDrawScale3D` write their fields.
   - `Actor.WorldBodyAttachActor` moves the other actor to this one's `Location`. The bone and the base link are not
     made.

**Checks.**
- `cargo test --workspace`: the only failures are the 4 known numeric-oracle ones.
- A new test, `vector_by_rotator_operators`: (1, 0, 0) turned a quarter yaw gives (0, 1, 0), and `<<` turns it back.
- Headless bring-up stays at 0 failures on Sanctuary_P (save), Glacial_P, SouthernShelf_P, Frost_P and Dam_P.
- The script-behavior runs:
  - SouthernShelf_P has no stops.
  - Dam_P stops only at `GetInventoryPartListCollection`, which has no record.
  - Frost_P's `Behavior_Explode` now stops at `WillowInteractiveObject.GetControllerResponsibleForDamage`.

**Not yet.**
- Frost's explosion fires on every tick (597 runs in 20 seconds). This looks like a delay the run does not honour,
  not real explosions. Binding its damage natives before that is understood could hurt the player every tick, so the
  chain is left stopped there.
