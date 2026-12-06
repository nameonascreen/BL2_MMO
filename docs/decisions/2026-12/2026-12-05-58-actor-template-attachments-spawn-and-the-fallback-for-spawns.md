## 2026-12-05: Actor template attachments spawn, and the fallback for spawns that block nothing

AI-assisted (Claude Code). BL2_MMO fork.

**Why.** Across seven story maps loaded headless, 307 bring-up failures were one refusal in `InitializeBodyComposition`:
"object and template attachments". Counted on Southern Shelf, all 111 were `IDT_ActorTemplate` (7) attachments:
- 106 whose template is a `WillowDamageArea` (the fire barrels' damage areas);
- 5 whose template is a `WillowInteractiveObject`.

The note says only that the template types spawn, and it did not read them further
(NATIVE_INITIALIZE_BODY_COMPOSITION.md section 4.4).

**What.** All in `ParityMode::Off`; every rule is UNVERIFIED in the running game.

1. **The actor template spawns** (`ow-world` `world/body_composition.rs`, `ACTOR_TEMPLATE_RULE`).
   - The plan records the attachment's `Object` as the template. That object must be resident: the script native
     loads it first, beside the component templates (decision 15's addendum).
   - The write spawns the template's class with the template as archetype, the body's owner as owner, at the owner's
     location and rotation, without `bNoCollisionFail`.
   - An entry is appended with `Name`, `Type`, `BodyCompositionIndex` and `ComponentData` copied, `Object` the spawned
     actor, and `DeleteByOwner` set (as the note gives `IDT_Object`'s entry).
   - No replay runs for it, and nothing may be based on it (refused as `ACTOR_TEMPLATE_CHILD`). An actor template
     based on a component is refused too (`ACTOR_TEMPLATE_ON_COMPONENT`: the actor's attach to it is not read).
   - `IDT_Object` (4) and `IDT_PickupTemplate` (10) keep the old refusal.
2. **The fork's spawn fallback** (`ow-world` `fork_spawn.rs` `take_for`, used by `actors.rs` at the encroachment
   check and the base search). The host installs no world collision service, so the ported encroachment check cannot
   run, and non-pawn spawns stopped there. For those two steps (after the actor exists), the counted fallback now also
   applies to an actor that blocks nothing and moves through nothing: `bBlockActors` and `bCollideWorld` both clear.
   That is the same reasoning the fallback already gives the interaction proxy. Every template counted here (the 106
   damage areas and the 5 interactive objects) touches but does not block. It is counted as `... (blocks nothing)`.

**Checks.**
- `cargo test --workspace --no-fail-fast`: 4512 passed, 4 failed (the known numeric-oracle tests).
- Two fork-era tests that used the actor template as their refused attachment now use the pickup template, which is
  still refused with the same text. New: `an_actor_template_based_on_a_component_is_refused_write_free`. The fixture
  has no world to spawn into, so the spawn itself is checked headless only.
- Headless bring-up failures, before → after:

  | Map | Before | After |
  |---|---|---|
  | SouthernShelf_P | 125 | 14 |
  | IceCanyon_P | 119 | 4 |
  | Ice_P | 54 | 20 |
  | Grass_P | 54 | 29 |
  | Frost_P | 39 | 19 |
  | Dam_P | 31 | 10 |
  | Glacial_P | 8 | 3 |
  | Sanctuary_P (save) | 31 | 31 |
