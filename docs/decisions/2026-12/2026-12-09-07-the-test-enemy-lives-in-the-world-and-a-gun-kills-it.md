## 2026-12-09: The test enemy lives in the world and a gun kills it

AI-assisted (Claude Code). BL2_MMO fork. Lane R7-ENEMY.

**Tools.** bl-sdk live reads and REA are not installed on this machine, and neither is the executable or Ghidra:
nothing here was read from the running game, decoded with REA or read from native code, and nothing stands in for
them. The script was read with `research/script_disasm.py` (listings under ignored `local/analysis/r7-enemy/`, none
reproduced), the natives from the existing own-words notes, declarations and archetype fields from the installed
packages (`ow-package --exports`, `--object-dump`). **Every rule is UNVERIFIED in the running game.**

**Why.** Decision 2026-12-09-04 left the enemy half open: the test enemy (`OW_SPAWN_ENEMY`) was a copy outside the
world's actor list (its begin play stopped at `WillowPawn.InitializeRBPhysics` on a `BulletListenerComponent`), so the
world did not tick it, its components were the archetype's shared templates, the gun could not hit it, and the gun's
chain stopped at `WillowDamagePipeline.ConvertDamageToHealing` on the placed (friendly) pawns. Nothing drew it.

**What.**
1. **The world's own `Spawn`** (`crates/ow-host/src/world/damage.rs`, `spawn_by_world`): the archetype the store
   holds is the `ActorTemplate`, the `WorldInfo` spawns it 250 uu ahead of the player facing them, with no collision
   placement asked (as the slice gate's target dummy and the bridge's player pawn). The spawn copies its components
   (instancing plan and component attach) and, play having begun, runs its begin play. That begin play is the stock
   route: `WillowPawn.PostBeginPlay` -> `SpawnDefaultController` -> `WillowMind.Possess` -> `InitializeCharacterClass`,
   `InitializeBehaviorProviders`, `PostSpawn` (read from the script). Then what the combat run's adopt adds around a
   possessed pawn (`ow_combat::hit::settle_possessed`, new: the experience multiplier, the death preparation, the
   targetable registration), the archetype record and the pawn balance pick.
   The enemy is named `OW_SPAWN_ENEMY.TestEnemy` (a host label: a spawned actor has no name); while the player's
   pawn does not exist yet (it comes on the first tick), the world's load summary lists the enemy under that path
   with its archetype, far below the map, so the play drawer loads its look with the placed pawns' and the world
   places it once it spawns. Its feet are put on the player's floor by the two cylinders' half heights where the
   archetype's cylinder reads (it did not on Sanctuary: the enemy's centre is the player's). R6's copy stays only as
   the route taken when the world's spawn refuses before the actor is made, and the report line says so.
2. **What the begin play met, each ported as far as this needs:**
   - `InitializeRBPhysics` on `WillowGame.BulletListenerComponent` (`crates/ow-world/src/world/player_pawn_tail.rs`,
     `SET_UP_AS_CYLINDER`): the class extends `CylinderComponent` and declares one delegate (`OnBulletTouch`) and no
     shape (read from `WillowGame.upk`'s exports), so it takes its parent's row of NATIVE_LINK1_RIGID_BODY_LAYER.md 3.1:
     nothing. UNVERIFIED.
   - `WillowAIPawn.InitializeBehaviorProviders` met `GD_PrimalBeastShared.Death.BodyDeath_PrimalBeastShared`'s provider
     definition twice (the body lists it as a hit region's `OverrideDeathDef` and as `DeathDef`). The kernel rule
     refuses a repeat (NATIVE_BEHAVIOR_POPULATION.md section C, not read). In a fork host (Off with
     `SpawnFallbacks`, the gate of decision 2026-12-05-66) the repeat is registered once, at its first place, and
     logged (`pawn_providers::REPEAT_DROPPED`); elsewhere it is refused as before, and the refusal now names the
     definition. UNVERIFIED.
3. **The gun's chain on the enemy:**
   - `WillowDamagePipeline.ConvertDamageToHealing` (native, not read; NATIVE_DAMAGE_DEATH.md lists it). The script
     shows its only caller, `WillowCoopGameInfo.ConvertDamageToHealing`, reached from `Pawn.TakeDamage`'s friendly-fire
     branch (friendly fire the pipeline may not inflict, or a healing damage type); `Pawn.TakeDamage` heals by the
     pipeline's summary when it answers true and applies no damage on that branch otherwise. A hit on an enemy never
     reaches it. Bound (Off, keep-existing) as `false`, nothing written, unless the pipeline's `DamageTypeDef` is a
     healing type (`NotRead`: the amount is the native's). A healing skill of the instigator (Restoration) is not read.
     So the default with no healing source leaves damage unchanged. UNVERIFIED.
   - `AdjustDamage` stage 7, the region's per-impact modifier (`crates/ow-combat/src/damage.rs`,
     `impact_table_modifier`), from NATIVE_DAMAGE_DEATH.md stage 7 ("the entry of the region's physical-material
     impact response table that matches the pipeline's impact definition, else `DefaultImpactResponse`"): the region's
     `PhysicalMaterial` -> `PhysicalMaterialProperty` -> `ImpactResponses` entries (`ImpactType`,
     `ResponseEffect.DamageModifierPercent`), field names from the packages' declarations; the first entry whose
     `ImpactType` is the pipeline's impact definition. It replaces Off's refusal. The walk and the identity match are
     UNVERIFIED.
   - `Actor.GetBoundingCylinder` on a skeletal mesh whose owner is turned or which is rotated or translated
     (`crates/ow-world/src/world/skeletal_bounds.rs`, `turned_owner_transform`, fork switch only): the stored box
     through the host's placement composition (component first, then actor; the one composition the project confirmed
     against the running engine's `_LocalToWorld` for 4209 static placements, BLCMM_DUMP_CROSSCHECK.md), the extent as
     the transformed box's axis-aligned extent. That it holds for a pawn's skeletal component is UNVERIFIED.
   - `Actor.GetInstigator` (native, not read): the actor's own `Instigator`. The world's copy of the play weapon is
     given the local player's pawn as `Instigator` (a held weapon's instigator is its holder, public UE3). UNVERIFIED.
   - The awareness reads (`NotifyAttackedBy`) need the AI component's `TargetingDef`; the stock begin play leaves it
     unset (the native that binds it when the AI starts is not read), so `settle_possessed` binds it from
     `AIClass.AIDef.TargetingDef` and links the component's `MyWillowMind`, as the combat run's adopt does
     (harness input, UNVERIFIED).
4. **Drawing** (`crates/ow-host/src/anim/pawns/enemy.rs`): in play the summary's entry loads the enemy's look with the
   placed pawns' (it idles on its own AnimTree). When a world pawn's death begins, the world reads the death special
   move the script chose (`WillowPawn.CurrentDeathAnimation`, written by `PlayDeathAnim`; `PawnVitals::death_move`).
   The bullymong's is a `SpecialMoveRandom` (`RandomList` of weighted `SMD`s): the game draws one at random in a native
   that is not read, so the drawer takes the first entry with a positive weight (a host choice, UNVERIFIED), loading it
   when the store has not. The drawer plays its clip once on the pawn's tree with a new host ending, `Ending::Hold`
   (`anim/tree/eval.rs`: held on the last frame, no blend-out; not one of the game's four `EndingCondition` values),
   because ragdoll and tear-off are not ported. In `--capture`, which runs no world,
   `OW_CAPTURE_ENEMY=<kind>@X,Y,Z,YAW[,dead=<move>]` places the archetype (a host input), and `dead=` plays that death
   move from the view's start with the pose clock past the clip's end.
5. **The AI step is not reachable.** The enemy is ticked (it is in the actor list, with its mind), but nothing in the
   port runs an AI's thinking: there is no world tick of the AI component's decision tree, its actions or its
   movement (`ow_ai` holds the awareness reads only), and the behaviour graph's `Behavior_AIHold` stops at
   `WillowAIComponent.Hold` / `Release` (NATIVE_AI_HOLDS.md: the replacement hold kind is not read). So it does not
   turn to face or approach the player.

**Checks** (headless `--play-script` on Sanctuary_P, the world on; numbers in `GATES.md`'s R7-ENEMY row): the adult
bullymong made by the world's spawn, possessed by its own mind; three gun shots 26.53 each, 303.00 -> 223.41, each
chain to `NotifyAttackedBy`; a gun kill at the 12th shot, `Dying` through `PlayDeathAnim`, its death move read; three
low-health shots stopped at `WillowAIPawn.CheckInjured` (not read) after `SetHealth`; bring-up failures 0. Captures
of `start_street`: unchanged without the input, the enemy standing and dead with it. The play window's drawing of the
death move was not seen here (headless runs draw nothing; the play window was not run).

**Not yet.** The physics asset's posed bodies (the gun still tests the cylinder stand-in, so no crits); the spawned
enemy's level (its begin play runs `InitializeCharacterClass` before any level is given, so `ExpLevel` reads 0 and the
asked level is not applied: the population factory's order is not run); ragdoll and tear-off after the death move;
the AI step (item 5); `WillowAIPawn.CheckInjured` (low-health hits stop after `SetHealth`); the random death move's
real draw; Restoration's healing conversion.
