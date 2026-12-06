## 2026-12-05: Turret attachments, mission dependencies, waypoint hooks and empty multi-conditions

AI-assisted (Claude Code). BL2_MMO fork.

**Why.** This round fixes the remaining bring-up refusals on the open maps:
- Boundary turrets: `WorldBodyAttachComponent`, 9 on Grass_P.
- Moving navigation meshes: `RebuildDynamicEdges`.
- Mission pickups gated on dependencies: `MissionDependenciesMet`.
- Missions not loaded when `CanBeFailed` read them.
- The pass 2 waypoint test.
- Multi-conditions with no members.

**What.** Every rule is `ParityMode::Off` only and UNVERIFIED in the running game. Where a shared crate changes, the
change applies only in a fork host (its spawn-fallback service installed).

1. **`ActorComponent.WorldBodyAttachComponent`** (host, `actor_natives.rs`) answers true.
   - The attached component gets the receiver's `Owner` when its own `Owner` is None.
   - With an owner, the pair goes into the attach record.
   - Not computed: the bone or socket placement. The callers attach particle effects, which the host does not draw.
2. **`DynamicPylon.RebuildDynamicEdges`** does nothing. The host's AI does not path over engine navigation meshes yet.
3. **`MissionTracker.MissionDependenciesMet(InMission)`** decides as follows:
   - The mission is loaded first if the store has not loaded it.
   - True when every `Dependencies` mission is Complete by the mission-condition answers and `ObjectiveDependency`
     names no objective.
   - An objective dependency counts as not met.
   - With no answers installed, any dependency counts as not met.
4. **`MissionDefinition.CanBeFailed`** (decision 56) now loads a mission the store has not loaded before it reads
   `bCanBeFailed`.
5. **The pass 2 waypoint test** (`ow-behavior` `pass2.rs`) is skipped in a fork host, so no waypoint is made.
   NATIVE_BEHAVIOR_POPULATION.md section B reads the hooks as adding or removing a HUD waypoint, with no veto. The host
   has no mission HUD.
6. **A multi-condition with an empty `EnableConditions`** is now allowed (decision 62 refused it).
   - It names no mission, so its sequence is only linked.
   - Nested inside another multi-condition, its verdict is the operator's identity: "and" gives true, "or" gives false.
7. **`Actor.SetCollision`'s fork path** (decision 63) now runs only for an actor whose slots are all present. A short
   stand-in keeps the refusal.

**Checks.**
- `cargo test --workspace`: 4516 passed, plus the 4 known numeric-oracle failures.
- Headless bring-up failures:

  | Map | Before | After |
  |---|---|---|
  | Grass_P | 11 | 0 |
  | Frost_P | 7 | 0 |
  | Interlude_P | 45 | 5 |
  | SouthernShelf_P | 6 | 2 |
  | Ice_P | 5 | 4 |
  | Sanctuary_P (save) | 13 | 12 |
  | Dam_P | 0 | 0 |
  | Glacial_P | 1 | 1 |

**Not yet.**
- Objective dependencies.
- The turret laser placement.
- Ice_P's two `DynamicBlockingVolume`s fail in `PostBeginPlay` on a heap read ("has no slot 120"). Not investigated.
