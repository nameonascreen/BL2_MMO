## 2026-12-05: Touch, use, and walking out through a level exit

AI-assisted (Claude Code). BL2_MMO fork.

**Why.** Nothing in a map could be touched or used. The port has no collision hash to raise `Touch`, and nothing
picks the controller's usable object, so the level exits (and every switch, chest and station) were inert. Seen
headless on Glacial_P: walking to the exit to Southern Shelf and pressing use now asks for the travel to
SouthernShelf_P, through the game's own scripts and behaviors.

**What.** All in `ParityMode::Off`; every rule is UNVERIFIED in the running game.

1. **Touch** (`crates/ow-host/src/world/touch.rs`, a host stand-in after each world step). The player pawn's cylinder
   is tested against:
   - every actor with `bCollideActors` and a non-blocking `Engine.CylinderComponent` (its `CylinderComponent`, else
     `CollisionComponent`, else one in `Components`, as the level-travel stations hold theirs), by UE3's
     cylinder-cylinder test;
   - every non-blocking volume, by the pawn's centre inside a convex hull of its brush (read with
     `ow_assets::collision::read_brush_aggregate`, the blocking volumes' reader), each face pushed out by the pawn's
     radius. A rotated or scaled volume is skipped.

   A pair that starts overlapping is added to both `Touching` lists and gets `Touch` both ways; one that stops gets
   `UnTouch`. An event's error is counted by class and the step goes on. Also `Actor.IsOverlapping`.
2. **Use** (the same file; E in the window, `OW_USE_AFTER_TICKS` headless). The nearest touched actor that implements
   `WillowGame.IUsable` becomes `CurrentUsableObject` (the engine's own per-tick pick is not read), then the game's
   `WillowPlayerController.Use` runs. E also still moves up while flying (F1).
3. **The natives the use and the exit reach** (no records, each beside fields that name it):
   - `TravelStation.TouchDenied` lets through only a pawn a local player controls;
   - `DoesObjectCostToUse` / `CanAffordToUseUsableObject` / `PayForUsedObject` read the object's `bCostsToUse`,
     `CostsToUseType` and `CostsToUseAmount`; a paid object is `NotYet` (the currency check);
   - `WillowInteractiveObject.IsComponentUsable` reads the instance-data entry that holds the component
     (`bIsUsable` / `bIsSecondaryUsable`);
   - `WillowGameInfo.TravelCountdownInProcess` answers false (no co-op countdown runs);
   - `WillowGameInfo.TravelToStation` asks for a travel to the station definition's `StationLevelName` through the
     host's travel path.
4. **Definition events** (`ow-behavior` `kernel/natives.rs` `definition_event`):
   - `InteractiveObjectDefinition.OnUsedBy`, `OnSecondaryUsedBy`, `OnTouch` and `OnUnTouch`;
   - `BehaviorVolumeDefinition.OnEntry` and `OnExit`.

   Each fires the event of its own name on the definition's own provider, the rule of the AI definitions' `OnSpawned`
   (NATIVE_BEHAVIOR_POPULATION.md section F). The names were checked against the data: providers hold `OnUsedBy`,
   `OnTouch`, `OnUnTouch`, `OnEntry` and `OnExit`, counted at run time by `DefinitionEvents`.
5. **`GetBehaviorConsumerHandle`** on the other consumer classes (interactive objects, volumes, perches, items,
   weapons, projectiles, vehicles, the managers, skills) uses the pawn's rule: the object's own `ConsumerHandle`.
6. **`ChangeBehaviorSequenceActivationStatus`** (`ow-behavior`):
   - a **None provider** (what `Behavior_ChangeAnyBehaviorSequenceState` passes) changes that sequence on every
     provider of the consumer that has one;
   - a change aimed at a provider whose behavior is **running** (lent out of its slot, as when a sequence's own
     enabled event changes a sibling) is **deferred** and applied once the provider is back in its slot, after `lend`
     and after pass 1, instead of the re-entrancy refusal.

   The level-travel machine's `Open` sequence enables its `Active` sequence this way.
7. **Script behaviors** (`ow-behavior` `kernel.rs` `script_behavior_fallback`, only with the host's
   `ScriptBehaviors` switch). A behavior class no handler covers runs its own script `ApplyBehaviorToContext` once per
   context (`ContextObject`, `SelfObject` the consumer, the rest zero), as the project's director-chain and skill
   handlers already do, generalised. A native class, or a script that fails, stops its branch with the error recorded,
   as an unsupported class did, and is counted. Partial writes of a failed script stay.
8. **A fix in `has_replayer`** (`ow-world` `body_composition.rs`). Only a `WillowPawn` owner takes the pawn's
   `PostInitBodyComposition` replay. The read-only interface lookup used before answered by whether
   `IBodyCompositionInstance`'s code happened to be loaded, so the script behaviors above (which load it earlier)
   made 87 Sanctuary objects take the pawn's rules and fail on "has no Controller". The answer no longer depends on
   load order.

**Checks.**
- `cargo test --workspace --no-fail-fast`: the 4 known numeric-oracle failures only.
- `what_section_c_does_not_read_is_not_yet` now checks the None-provider change: `Side` toggled on.
- Headless:
  - Glacial_P with the player at the Southern Shelf exit and one use: the touch fires, `Active` is enabled, and
    `OnUsedBy` → `Behavior_CheckMapChangeConditions` → `InitiateTravel` → `TravelToStation` asks for SouthernShelf_P.
  - Bring-up failures unchanged: Sanctuary_P 31, Glacial_P 3.

**Not yet:**
- the currency check and debit for paid objects;
- the instigator and kernel information a script behavior may read;
- the station's own deny conditions (mission dependencies);
- the many natives the newly running script behaviors reach (`SetUsabilityForComponent`, `ChangeInstanceDataSwitch`,
  `SetInteractionIcon`, `ResolveBehaviorProviderDefinitionReference`, the sound manager's), which they count.
