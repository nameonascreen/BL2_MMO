## 2026-12-11: Spawned chests open, their statics draw, and the Black Market spawns

AI-assisted (Claude Code). BL2_MMO fork. Lane R13-LOOT.

**Tools.** bl-sdk live reads and REA are not installed on this machine, there is no Ghidra here and the maintainer's
PC was not reachable: nothing was read from the running game or from native code in this lane, and nothing stands in
for them. Script logic was read with `research/script_disasm.py` (listings under ignored `local/analysis/r13-loot/`,
none reproduced here), data with `ow-package --properties`, `--exports` and `--behavior-dump`, and one native rule from
the existing own-words note `NATIVE_LOOT.md`. **Every rule here is UNVERIFIED in the running game.**

Builds on R12-POPULATION (decision 2026-12-11-01), which spawned Sanctuary's 8 vending machines and 96 loot
containers but stopped a strong box's open chain after `Behavior_IncrementPlayerStat`.

### 1. The cause: a struct tag omitting a field lost the archetype's value (parsing change)

`Behavior_IncrementPlayerStat_4` of the strong box's provider tags `Context` with only `BehaviorContext`. The class
default `Default__BehaviorBase` sets `Context.bSupportsDefaultOutputLink` to 1; the struct `BehaviorContextData`'s own
default is 0. The decoder started every tagged struct from the struct's defaults, so the instance read 0 and the kernel
followed no default output link. Public UE3 serializes a tagged struct into the object's memory, which was first set
from its archetype, so an omitted field keeps the archetype's value.

`crates/ow-object/src/decode.rs` (module notes, "Structs read in place"): in `ParityMode::Off` a struct tag of an
object's own stream is now read over the slot's current value (the archetype's, the class default object's, or an
earlier class's default tags), and a nested struct field over that field's current value. Dynamic-array struct
elements and the struct default streams still start from the struct's defaults. `ParityMode::Reference` keeps the C++
rule (struct defaults), so the C++ parity is unchanged. No check was loosened. Test:
`a_struct_tag_is_read_over_the_slot_off_and_over_the_struct_defaults_in_the_reference_mode` (synthetic: two class
default objects tag the same struct, Off keeps the parent's field, Reference does not). What is verified: the decode of
that one instance against its class default, read with `ow-package`. UNVERIFIED: that BL2 follows the UE3 rule (it is
the public engine's), and every value this changes elsewhere (any object whose struct tag omits a field its archetype
sets now reads differently in Off; the workspace suite's result is below).

### 2. The open chain to its end

- **`BehaviorHelpers.ResolveBehaviorProviderDefinitionReference`** (`world/actor_natives.rs`, decision 2026-12-05-68's
  binding, marked edit): `NameBasedObjectPath.PathComponentNames` is a static array of 6 names, held as six field slots
  of the struct value, not an array value; the binding read only slot 0 (`None`) and returned None, so every
  `Behavior_ChangeRemoteBehaviorSequenceState` with a path did nothing. It now reads the six slots and leaves `None`
  slots out; ":" before a sub-object is tried for both readings of `IsSubobjectMask` (which slot a bit marks is not
  read). A path that names nothing is logged.
- **`BehaviorKernel.ActivateBehaviorEventFromScript` to a running provider** (`ow-behavior` kernel natives, marked):
  the strong box's `SpawningLoot` fires `LootSpawned` on its own provider's `Opening` sequence while that provider is
  lent out; in Off, with no link filter, the event now goes through the deferred queue decision 2026-12-06-04 made for
  broadcasts, instead of the re-entrancy refusal. UNVERIFIED.

With these, a use runs Closed → Opening (the lid clip asked) → SpawningLoot (`Behavior_AttachItems`,
`Behavior_RemoteCustomEvent`) → Opened.

### 3. The loot: as far as reachable

`crates/ow-host/src/population/loot.rs` (new):
- `WillowInteractiveObject.GetAttachedLoot(out SpawnedLoot)` (native, no note): stand-in. The container's `Loot`
  configurations are drawn by their weight's constant part from the VM's engine-seeded stream, each attachment kept by
  its `PoolProbability`, its `ItemPool` rolled through the game's `ItemPool.SpawnBalancedInventoryFromPool` (bound by
  `ow_combat::loot` in Off) with the container's game stage, awesome level and itself as context; each spawned
  inventory becomes an entry with its attachment point. Counted.
- `InventoryBalanceDefinition.GetInventoryPartListCollection`: NATIVE_LOOT.md's own-words rule (own collection with no
  manufacturers, or a listed manufacturer with interpolation or the grade in range; else the base; the instance check
  of the asked class), with `PartListCollection` and, where None, the class's own collection fields (this lane's
  reading, counted).
- **Where it stops:** the item's construction reaches `WillowItem.ChooseRandomParts`, which is not ported (NATIVE_LOOT.md
  records only its weight rule). So the roll makes no inventory, `GetAttachedLoot` answers 0 entries, and no pickup is
  made: **loot lying out and its pick-up were not reached.** `Behavior_SpawnItems` stops at the same native.

### 4. The lid on the drawer

`anim/pawns.rs` (`Pawn::simple`, `PawnLayer::play_simple`) and `play.rs` (marked): the simple-anim requests R12
recorded are delivered to the pawn layer each snapshot (named by the object's host label, resolved after the spawn
sets it); the pawn is posed by the clip of that name from its AnimSets, played once and held on its last frame, in
place of its tree (a stand-in for `WillowAnimNode_Simple` with `EC_StopOnLastFrame`, whose blend is not read). The
strong box's `Open` clip: 27 frames, 0.87 s, one bone turning 125 degrees; the pose is computed and held (logged).
**The screenshots show no visible change of the box**, and the cause was not found in this lane (open item).

### 5. Spawned static mesh components drawn

`Scene::add_spawned_static` (`ow-assets` scene, hook) places a running-world static mesh as a scene placement under
`ExportKey { level: SPAWNED_LEVEL, .. }`, reading its mesh by its holder file (a static mesh is an engine-native
stand-in the store never loads) and its materials as a placed component's are; `population/draw.rs` passes each
spawned object's static mesh components with the object's pose and the component's own (`Pose::Attached`). Sanctuary:
4 of 4 drawn (the two slot machines' arms).

### 6. The opportunity point's ground trace

`Actor.Trace` on a population opportunity (`GetSpawnLocation` with `bSpawnObjectOnGround`) is wrapped (`loot.rs`,
`wrap_trace`): through the world's collision service when one is installed, else play's level collision snapshot,
else (the play world installs none, and the population starts before play hands over its snapshot) a miss, so the
object goes at the spawn location as given. Counted, UNVERIFIED; every other receiver keeps the shared binding.
Sanctuary's Black Market now spawns and draws (9 vending machines drawn, was 8).

### Not reached

- Loot pickups (blocked at `WillowItem.ChooseRandomParts`), and so pick-up with E.
- Vending machines: `GenerateInventory` stays R12's empty-shelf stand-in (its stock would meet the same item
  construction natives); the vending movie on use and buying were not tried.
- The lid's visible motion (section 4).

### Results on this machine (llvmpipe, the install copy without texture caches)

Logs and screenshots under ignored `local/visual/r13-loot/`.
- `cargo test --workspace --release --no-fail-fast`: 5,493 passed / 4 failed / 85 ignored (the 4 known Linux
  numeric-oracle failures; one test added).
- Sanctuary_P headless (`idle20.script`): bring-up failures 0; 108 interactive objects spawned (8 vending machines and
  the Black Market, 96 loot containers, 1 ammo box, 2 other), the Black Market's trace the as-given miss.
- Sanctuary_P, use on the strong box at (8505, -3798, 4204) (`OW_SPAWN_AT`, `OW_SPAWN_YAW`, and the new test input
  `OW_SPAWN_PITCH`): the chain ran to `Opened`; `Open` posed and held; `GetAttachedLoot` drew a configuration and its
  pool roll stopped at `WillowItem.ChooseRandomParts` (0 entries). Screenshots `after/strongbox_t2.9.png` and
  `_t8.5.png` (no visible lid change).
- The Black Market: `before/black_market2_t2.5.png` (not there) against `after/black_market2_t2.5.png` (its panel on
  the right). The machine stands behind other geometry from every spot tried; a clear view was not found.
- Ice_P headless: 259 interactive objects (was 221): the 38 points R12 saw refused at the trace now spawn at their
  location as given. Its bring-up failure (1) is R12's, unchanged.
