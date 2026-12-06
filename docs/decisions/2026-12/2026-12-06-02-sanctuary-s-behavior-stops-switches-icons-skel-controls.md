## 2026-12-06: Sanctuary's behavior stops: switches, icons, skel controls, materials, loot pools

AI-assisted (Claude Code). BL2_MMO fork.

**Why.** Glacial_P's script-behavior run was clear except `Behavior_GFxMovieRegister`. Sanctuary_P's run, with the
save, listed thirteen behavior classes that stopped, most of them on unbound natives.

**What.** Off only, all in the host except the loot pack. Every rule is UNVERIFIED in the running game, and none
has a record unless one is named below.

1. **Movie definitions kept from the garbage collector.** `Behavior_GFxMovieRegister.AddToRoot` and
   `RemoveFromroot` do nothing: the port collects no garbage.
2. **Pawns use the interactive-object rules** (decision 2026-12-05-68):
   - `WillowPawn.ChangeInstanceDataSwitch` writes the pawn's `InstanceDataState`;
   - `WillowAIPawn.SetInteractionIcon` writes the pawn's `InteractionIconOverride`.
3. **Fields of the same name** (the balance work around them is not read):
   - `WillowInteractiveObject.GetGameStage`, `SetGameStage` and `GetAwesomeLevel`;
   - `WillowInventory.Get` and `Set` of `GameStage`, `AwesomeLevel` and `ExpLevel`.
4. **Skeletal controls**, both stock UE3:
   - `SkelControlBase.SetSkelControlStrength` sets `StrengthTarget` and `BlendTimeToGo`, and sets `ControlStrength`
     at once when the time is not above 0.
   - `SetSkelControlActive` makes that call with 1 and `BlendInTime`, or with 0 and `BlendOutTime`.
5. **`MaterialInterface.GetVectorParameterValue`** walks the instance, then its `Parent` chain, for the first
   `VectorParameterValues` entry of that name. It answers true and the value if it finds one. A base material's
   expressions are not read, so a parameter only a base material holds answers false.
6. **Natives with no host counterpart:**
   - `BehaviorHelpers.IsBehaviorsV2` answers false. The second behavior system's marker is not read.
   - `WillowInteractiveObject.HasAnyMissionsForPlayer` answers false. This host offers no mission directives yet.
   - `Actor.GetWorldBodyLocation` answers the actor's `Location`. The host keeps no world bodies.
   - `WorldSoundManager.StaticPlayWorldAkEvent` answers None. The host has no audio yet.
7. **Interfaces loaded at bring-up.** `GearboxFramework.IRuleEngineOwner` and `IFlagProvider` are loaded with the
   other set-up classes, because the flag-expression evaluator tests them and may not load them itself.
8. **The loot natives** are bound in the host: `ow_combat::loot::enable`, i.e. `ItemPool.SpawnBalancedInventoryFromPool`
   and its set-up from NATIVE_LOOT.md. Upstream binds them for its combat run only. Item spawners and chests now roll
   their pools.

**Checks.**
- `cargo test --workspace`: the only failures are the 4 known numeric-oracle ones.
- Bring-up failures stay at 0 on Sanctuary_P (with the save), Glacial_P, Grass_P and Interlude_P.
- Sanctuary's behavior stops went from 13 classes to 5.
- Glacial's run has no stops.

**Not yet.**
- `WillowAIComponent.Hold` and `Release`, the base kind, which the records do not read for that class.
- `Behavior_CustomEvent` reaching a running provider.
- `WillowAnimNode_Simple.PlayingSimpleAnim`.
- `InventoryBalanceDefinition.GetInventoryDefinitionForManufacturerGrade`, the next step of a spawned item's set-up.
