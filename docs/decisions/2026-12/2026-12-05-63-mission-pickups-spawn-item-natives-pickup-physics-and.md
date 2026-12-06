## 2026-12-05: Mission pickups spawn: item natives, pickup physics and collision changes

AI-assisted (Claude Code). BL2_MMO fork.

**Why.** Sanctuary's `WillowMissionPickupSpawner`s (14 of them) stopped in `PostBeginPlay`. Each one makes a mission item
and its pickup, and the chain reached one unported native or refusal after another. Every rule below is UNVERIFIED in
the running game, and all of them apply in `ParityMode::Off` only.

**What.** These are host stand-ins. Where one is a change to a shared crate, it applies only in a fork host (the
spawn-fallback service installed), so upstream's tests and CLI are unchanged.

1. **Item natives** (`crates/ow-host/src/world/actor_natives.rs`):
   - `WillowItem.BuildItemMaterial` answers None. Its caller, `InitMeshes`, sets the answer as material 0, so the
     mesh keeps its own material.
   - `WillowItem.InitUIStats` does nothing (the host has no item card yet).
   - `Engine.WillowInventoryDefinition.GetLocalizedInventoryName` answers the definition's `ItemName` string, or an
     empty string.
   - `WillowItem.OnCreate`, `OnPickupAssociated` and `OnPickupDisassociated` each fire the event of its own name. The
     event fires with the item's `ConsumerHandle` on every definition the item's `DefinitionData` names, once each.
     This is decision 61's definition-event rule, now `ow_behavior::kernel::natives::fire_definition_event`.
2. **More definition events** (`ow-behavior`):
   - the item and part definitions' `OnCreate`, `OnPickupAssociated` and `OnPickupDisassociated`;
   - the equipable ones' `OnEquipped` and `OnUnequipped`.

   The consumer handle is now the first argument that names a kernel process, because these events pass the pickup
   first.
3. **`WillowGame.WillowPickup` takes the counted spawn fallback** (`ow-world` `fork_spawn`): the spot search, the base
   precheck, the encroachment check and the base search. A pickup is placed where its spawner puts it, and it blocks no
   one. For the same reason, `Actor.SetPhysics` gives a pickup the Actor layer only, in a fork host.
4. **`Actor.SetBase`** also takes `WillowGame.WillowItem` and `WillowGame.WillowMissionItem` as keeping their parent's
   body, as the table of `WillowWeapon` does. Their own tables were not read.
5. **`MeshComponent.GetMaterial` on a static mesh component**, in a fork host, answers the component's own
   `Materials` entry, or None. The mesh's own section materials are not resolved to objects.
6. **The class `Engine.MaterialInstanceConstant` and its class default are loaded at bring-up**, so that
   `GetInstancedMaterialInstanceConstant` finds them ready. This is a set-up load, like those of the player's classes.
7. **`Actor.SetCollision`** writes a change of `bCollideActors` in a fork host and does not refuse it. The host has no
   collision hash. Its touch step (decision 61) reads `bCollideActors` live, so touches and untouches follow on the
   next step, not at once.

**Checks.**
- `cargo test --workspace`: 4515 passed, plus the 4 known numeric-oracle failures. The two material-instance tests
  that use a static mesh component as "another class" keep their refusal, because the stand-in is gated on the fork
  host.
- No new unit test. The stand-ins are checked by headless bring-up only.
- Headless bring-up failures:

  | Map | Before | After |
  |---|---|---|
  | Sanctuary_P (save) | 27 | 13 |
  | SouthernShelf_P | 9 | 6 |
  | Frost_P | 10 | 7 |
  | Ice_P | 20 | 5 |
  | Grass_P | 29 | 11 |
  | Glacial_P | 1 | 1 |

  On Sanctuary, 14 pickups take the spawn fallback.

**Not yet.**
- The pickups' physics: they rest where they were spawned and do not fall.
- The item's material instance and its parameters.
- The item card's stat lines.
- A localized name.
- The pickup and the `Providers` argument as behavior variables.
