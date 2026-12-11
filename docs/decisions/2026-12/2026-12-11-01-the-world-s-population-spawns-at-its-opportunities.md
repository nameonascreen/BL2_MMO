## 2026-12-11: The world's population spawns at its opportunities

AI-assisted (Claude Code). BL2_MMO fork. Lane R12-POPULATION.

**Tools.** bl-sdk live reads and REA are not installed on this machine, there is no Ghidra here and the maintainer's
PC was not reachable: nothing was read from the running game or from native code in this lane, and nothing stands in
for them. The script was read with `research/script_disasm.py` (listings under ignored `local/analysis/r12-population/`,
none reproduced here), the den's native rules from the existing own-words note `NATIVE_BEHAVIOR_POPULATION.md` (E2 to
E4), the data from the installed packages (`ow-package --exports`, `--properties`, `--behavior-dump`). **Every rule
here is UNVERIFIED in the running game.**

**Why.** Lane R8-UPINV found that Sanctuary has no vending machine and no loot chest: they are not placed actors but
spawned by population opportunities (`PopulationOpportunityPoint`, `WillowPopulationOpportunityPoint`,
`PopulationOpportunityDen`), which the fork's world did not run. Enemies outside Sanctuary come the same way.

### Census (package side, counts only)

Opportunities placed in each map's level packages (Audio, FX, Light, Px and Skybox packages left out), and what their
population definitions make (the factory class and its target):

| Map | Points | Dens | Vending machines | Loot containers | Ammo boxes | Other interactive | Pawn points | Dens making pawns |
|---|---|---|---|---|---|---|---|---|
| Sanctuary_P | 110 | 49 | 9 (incl. the Black Market) | 95 | 1 | 2 | 3 | 49 (generic NPCs, resistance fighters, target dummies) |
| SouthernShelf_P | 311 | 55 | 6 | 231 | 32 | 41 (barrels, fire vents) | 1 | 55 (marauders, psychos, bullymongs) |
| Ice_P (Three Horns Divide) | 263 | 52 | 5 | 163 | 53 | 39 | 2 | 52 (psychos, nomads, bullymongs, skags) |

The classes are the census's own reading of the factory class and the target's name (UNVERIFIED as a taxonomy); one
Ice point resolves no population. Many points name a population definition exported by a sibling level package (the census resolves it by path). The
full counts are in ignored `local/visual/r12-population/census.txt`.

### What the game's script does (own words)

- The interactive-object factory's `CreatePopulationActor` asks its definition (native `GetObjectDefinition`), makes
  the object through the master's `SpawnPopulationControlledActor` with the definition's class at the spawn
  location (`GetSpawnLocation`: with `bSpawnObjectOnGround`, a trace down from it), sets attribute starting values,
  game stage, awesome level, and from the object balance its grade (`SelectGradeIndex`), its experience level and
  `SetupInteractiveObjectLoot` (native); then the factory's behavior sets, a Willow point's mission bit, and the
  object's `InitializeFromDefinition` (which builds the body composition, sizes the trigger cylinder from the
  definition and registers the behavior providers).
- The vending-machine factory adds the shop fields and `GenerateInventory`; the Black Market factory its market.
- The balanced-AI-pawn factory spawns the balance's archetype (native `GetPawnArchetype`) raised by its cylinder's
  half height, then `SetupBalancedPopulationActor`.
- Dens and points spawn natively (`DoSpawning`); the den's gate is in the note (E3).

### What was built (`crates/ow-host/src/population.rs`, `population/`)

- **Driver** (`population/world.rs`, a world service): at the world's start, after begin play and before the load
  summary, every live opportunity in the actor list is read (its `PopulationDef`'s `ActorArchetypeList`: factory and
  weight, E3's product; an entry weight that names an attribute takes its constant part, counted). Each enabled
  **point** spawns one actor at its own location and rotation from the highest-weight candidate (host stand-in for
  the point's native `DoSpawning`). **Dens** are planned: their spawns' candidates are drawn by weight with a host
  stream (E3 leaves the pick open), nearest the player's start first, up to a host cap (`OW_POPULATION_PAWNS`, 24), so
  the summary can list each planned pawn's archetype for the drawer. Each world tick a den with a planned spawn left
  spawns one when E3's gate passes (enabled, a player pawn within `SpawnRadius` horizontally and `DenHeight`
  vertically, past `NextSpawnTime`, fewer than `MaxActiveActorsIsNormal` alive, `MaxTotalActors` not reached), at its
  spawn points in turn; `RespawnDelay` arms `NextSpawnTime`. The game stage is the region's (`GetRegionGameStage`,
  the fork's binding) clamped to the opportunity's range. The factory's own `CreatePopulationActor` runs in the VM.
  A spawned pawn then gets R7-ENEMY's `settle_possessed` (decision 2026-12-09-07). Spawned actors are named by host
  labels (`OW_POPULATION.<opportunity path>[#k]`).
- **Stand-ins** for the natives the script stops at (`population/natives.rs`, each counted in the report):
  `PopulationMaster.SpawnPopulationControlledActor` (the world's `Spawn` by the `WorldInfo`, template where given,
  `bPopulationControlled` set), `PopulationFactoryInteractiveObject.GetObjectDefinition` (the factory's
  `ObjectDefinition`, else the balance's `DefaultInteractiveObject`), `AIPawnBalanceDefinition.GetPawnArchetype`
  (`AIPawnArchetype`), `BaseBalanceDefinition.SelectGradeIndex` (the first grade whose game-stage range holds the
  stage), `InteractiveObjectBalanceDefinition.SetupInteractiveObjectLoot` (`DefaultLoot` copied into the object's
  `Loot`), `WillowVendingMachine.GenerateInventory` (nothing: the shelf stays empty), the `SetAwesomeLevel` /
  `SetExpLevel` / `GetExpLevel` field setters of interactive objects and `WillowAIPawn.SetAwesomeLevel`, and
  `WillowAnimNode_Simple.PlaySimpleAnim` / `PlayingSimpleAnim` / `StopSimpleAnim` (recorded; "not playing", so a
  behaviour's chain does not wait for the clip).
- **Trigger cylinder** (stand-in): the body composition makes the definition's `TouchCylinder` attachment, but the
  port writes the `CylinderComponent` identifier's field only for a pawn; for a spawned object with the field unset,
  the made `CylinderComponent` is written there and sized as `InitializeFromDefinition`'s script sizes it (read from
  the disassembly: `TriggerRadius`/`TriggerHeight` when either is above 0, `PlayerInteractionDistance` when the
  definition asks for it, `VehicleTriggerRadius` when larger and usable from a vehicle), via the script's
  `SetCylinderSize`.
- **Use** (`world/touch.rs`, marked edit): with nothing usable touched, the nearest `IUsable` within
  `PlayerInteractionDistance` of the eye and in front (R11-INVENTORY's look-at stand-in, `seen`) is used. Loot
  containers have no trigger cylinder; the engine's look-at trace is native and not read.
- **Drawing** (`population/draw.rs`): each spawned interactive object's skeletal mesh components (their templates: the
  component's archetype, else the skeletal templates of the definition's body composition) go through the pawn layer
  as R11-SKELPROPS's placed props, at the object's transform; static mesh components are counted, not drawn. A host
  cap (`OW_POPULATION_DRAW_MAX`, 160, nearest `OW_SPAWN_AT` first) keeps memory in bounds on this machine. Planned den
  pawns are listed in the summary under their labels with their archetypes (as R7-ENEMY's test enemy) and placed by
  the world once spawned.
- Test inputs: `OW_SPAWN_YAW` (beside the existing `OW_SPAWN_AT`, `play.rs`, marked) sets the view's start yaw.

### Results on this machine (headless and xvfb `--play`, llvmpipe, the install copy without texture caches)

- **Sanctuary_P**: 107 interactive objects spawned through the factories' script (8 vending machines, 96 loot
  containers, 1 ammo box, 2 other); the factory script ran to its end for all but the Black Market (stopped at
  `Actor.Trace`'s trace source of an opportunity point, not read) and the vending machines' former
  `GenerateInventory` stop (now the empty-shelf stand-in). 5 point pawns refused by the world's `Spawn` (a template
  sub-object that is not a component, `MissionDirectivesDefinition`). Dens: 24 planned; in 6 s at the player start
  11 waited disabled (mission-driven), the rest for the player's range. Drawn: 107 of 107 objects
  (`vending_machines_sanctuary_play.png`, `golden_chest_sanctuary_play.png`, `strongbox_sanctuary_play.png`).
  Bring-up failures 0.
- **SouthernShelf_P**: 303 interactive objects spawned; at `OW_SPAWN_AT` near den 18, 10 enemy pawns spawned by
  their dens through `SpawnAIPawn` (stopped after the spawn at `WillowAIPawn.SetAwesomeLevel`, since bound), each
  settled; two marauders drawn standing at their den (`southern_shelf_den_marauders_play.png`). Some begin plays stop
  after partial writes (the formation component's rigid body, a skill refresh, flag initialisation; counted).
- **Ice_P** (Three Horns Divide, headless, 10 s at the player start): 221 interactive objects spawned (161 loot
  containers, 53 ammo boxes, 5 vending machines, 2 other); 38 refused at the factory's ground trace (`Actor.Trace`'s
  trace source of an opportunity point, not read); 16 `PopulationOpportunityArea`s counted and not run; 24 den spawns
  planned, none in range of the start in 10 s (no player pawn on the first ticks, then out of range). Its bring-up
  shows 1 failure (a placed `WillowInteractiveObject`'s body composition rebuild, `NotRead`); the same failure shows
  with this lane's natives unbound, and the population starts after bring-up, so it is not this lane's.
- **Chest opened: not reached.** The use reaches the strongbox's `OnUsedBy` (its "Closed" sequence:
  `ChangeUsability`, `IncrementPlayerStat`), but the kernel follows no output link from `Behavior_IncrementPlayerStat`
  (its `Context.bSupportsDefaultOutputLink` reads false and its script activates no output), so the three
  `ChangeRemoteBehaviorSequenceState` behaviours that move the chest to "Opening" (lid clip, then `SpawningLoot`:
  `Behavior_AttachItems`, `LootSpawned`) do not run. Whether a struct property's omitted field should take the class
  default's value there was not settled.

### Not yet

- The point's and den's native spawning, the master's capacity and saved-actor paths (all stand-ins above).
- Static mesh components of spawned objects; the vending machines' stock (`GenerateInventory`); the vending machine's
  movie on use (not tried: its use was not reached in a run here).
- The chest's open chain (above), the lid clip on the drawer (the requests are recorded, `take_simple_anims`, not
  played), and its loot.
- Point pawns whose archetype holds a non-component sub-object (`MissionDirectivesDefinition`), the Black Market's
  ground trace, vehicles.
- Enemy AI movement (out of scope; no think loop is ported).
