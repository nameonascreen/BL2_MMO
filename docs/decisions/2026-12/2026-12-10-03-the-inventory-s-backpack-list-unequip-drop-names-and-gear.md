## 2026-12-10: The inventory's backpack list, unequip, drop, names and gear

AI-assisted (Claude Code). BL2_MMO fork. Lane R10-INVENTORY.

**Tools.** bl-sdk live reads and REA are not installed on this machine, there is no Ghidra here and the maintainer's
PC was not reachable: nothing was read from the running game or from native code, and nothing stands in for them. The
script was read with `research/script_disasm.py`; the movies' ActionScript (the converted `StatusMenu`,
`SharedWillowInventory` and `ConsoleComponents`) with a throwaway AVM1 lister written from Adobe's public SWF
specification; Ruffle's own import code was read in its source (THIRD_PARTY.md "Ruffle crates"). All listings stay under
ignored `local/analysis/r10-inventory/`; none is reproduced. **Every rule here is UNVERIFIED in the running game.**
Every native answer is counted in the run's report under its own text.

Builds on R9-INVENTORY (decision 2026-12-10-01), which put the loadout's weapons into the world's
`WillowInventoryManager` and left five things open: the backpack list, unequip, names, drop and pick-up, gear.

### 1. The backpack list: why the storage panel never drew

Not a None panel object in the script, as R9 guessed. The StatusMenu places its storage panel (`storagePanel`) from a
character it imports from `SharedWillowInventory` (`inventory - storage panel`). Ruffle preloads an imported library
once, and that preload stops at the library's first `ImportAssets` tag (it waits for the nested import and is never
resumed: only a root movie's preload is). `SharedWillowInventory` imports from `SharedWillowComponents` before it
exports the storage panel, so the export never registered, the placement made nothing, and the script's
`GetObject('storagePanel')` answered None (the movie's own `typeof storagePanel` was `undefined` in the trace). The
script's calls on the panel were then skipped as calls on None are.

- **The converter** (`ow_ui::gfx::defer_library_imports`, applied by the host to every library it converts): a
  library's import tags move after its exports (before `End`), the tags of one URL merged. Every export now
  registers; the import then registers its names and the nested library fills them in when it loads. Only a
  library's first import tag is still reached; the count of the later ones is reported
  (`SharedWillowInventory`: 3 moved, 1 not reached: the `ConsoleComponents` button prompts). Not a game rule:
  Scaleform resolves nested imports itself.
- **The rows** (`crate::inventory::list`): the movie's list asks its provider for each row synchronously
  (`_dataProvider.requestItemAt(i, this)`) and reads the answer at once, while the fork's `SetFunction` relay runs the
  script after the ActionScript returns, so the script's `RequestItemAt` answer never arrived. `SetList`'s stand-in now
  also puts the row objects on the movie's provider by index and gives it the movie's own
  `gfx.data.DataProvider.prototype.requestItemAt` (`this[index]`), and calls the movie's `invalidate(length)` with the
  length (R9's call passed none).
- **The list's initial set-up:** the movie's `MultitypeScrollingList` draws nothing until its `bInitialInitComplete`,
  which only its `ContinueInitialInit` sets (one row per call). The script reaches it through the native
  `MultitypeScrollingListGFxObject.ContinueInitialInit`, which has no script caller (the engine steps it; not read).
  Stand-in: right after `SetList`, the movie's `ContinueInitialInit` is run until it answers true, the script-side flag
  set from it, then the list's `invalidateData`. The native is bound to one step of the same.
- **The bridge:** `GFxObject.ActionScriptObject` / `GFxMoviePlayer.ActionScriptObject` (a method returning an object:
  `getRendererAt`, `GetCurrentSelectedCell`): a new harness op `keep` calls the method and keeps its result at
  `_level0.__owkept[i]`; the answer is a wrapper of that path. `GFxObject.GetDisplayInfo` / `SetDisplayInfo`: the
  `ASDisplayInfo` fields by name as the clip's display members (`X` is `_x`, ...), the `has<Field>` flags read and set.
- The sort stays native and unread: `ApplySortConfiguration` keeps the configuration in `CurrentSortFilterConfig` and
  leaves the order as listed; `SetSortLabel` is a counted no-op.

### 2. Unequip: `EndState` on destroy (ow-world, ow-vm)

`crates/ow-world/src/actors.rs`. NATIVE_ENGINE_CORE.md's destroy routine, step 5: an actor in a state is sent script
`EndState(None)` (probe rule on the `EndState` bit, through the state frame's own lookup: the active state, its
parents, the class chain), after `bPendingDelete` and before `Destroyed()`; if that destroyed the actor the routine
returns (the first `bDeleteMe` checkpoint of NATIVE_ACTOR_DESTROY_REENTRANT.md section 2). Off only; Reference keeps
refusing an actor in a state. This replaces the hub's empty-`EndState` lift (NATIVE_ACTOR_SETBASE.md section 4.3) and
R9's widening of it: a bare `EndState` is now sent and does nothing. The note's own condition ("a state frame with
non-zero latent bookkeeping", its least certain part) is taken as "the actor is in a state": **UNVERIFIED**.
Refused before any write, as before, when the `EndState` cannot be sent load-free: no frame, a lookup that would need a
load, or a native `EndState`. Each such destroy logs a harness-input line (`destroy in state <S>: EndState(None)
sent before Destroyed`). The ow-world test of the lift now checks the order (the `EndState` body, then `Destroyed`).

In play: the unequip's `Destroy` of the weapon in `Inactive` and in `WeaponPuttingDown` runs to the end.

### 3. Weapon names

`crate::inventory::world_items::name_unnamed_weapons`. The script builds the name from the definition data
(`GenerateHumanReadableNameFromDefinitionParts`: manufacturer, model, prefix, title; else the type's `Typename`). A
save's weapon carries its prefix and title, and `InitializeFromDefinitionData` keeps them; the loadout files name none,
so the card's title was blank. A loadout weapon with neither name part is named as the game names a weapon whose name
parts are chosen at initialisation: `ChooseRandomNameParts` on the world's weapon (NATIVE_CACHE_WEAPON_CARD.md section 2,
bound in Off by `ow_inventory::equip::name_parts`: the type's and parts' lists by level, priority and expressions, no
random draw), then `bItemNameGenerated` cleared. The name-part branch's other steps (the name parts' attribute slots
and effects) are not run: **UNVERIFIED** whether a loadout weapon should carry those effects. A file may name
`part Prefix` / `part Title` itself. The name parts no longer count in the world/loadout weapon identity.

### 4. Gear in the loadout file

`crate::inventory::gear`. A loadout line `gear FILE` (equipped) or `gear backpack FILE` names an item file:
`definition`, `balance`, `manufacturer`, `part <Alpha..Theta|Material|Prefix|Title> <path>`, `level`. Its
`ItemDefinitionData` is `WillowItem`'s class default with those fields (`GameStage` and `ManufacturerGradeIndex` at the
level, as for weapons). Equipped items go through the manager's `ServerReadyItemFromBackpack(Data, Mark)`, backpack
items through `AddBackpackItemFromDefinitionData(Data)`. The definitions the data names are loaded first, four references
deep (the store's `ensure_loaded`; the item paths run natives in load-free scopes, which refuse a handle not loaded yet,
such as a class mod part's attribute initialisation).

What the item paths stopped at, and what answers now:
- `WillowItem.BuildCompositeMesh` for a compositing item: the weapon's rule (NATIVE_BUILD_COMPOSITE_MESH.md) over
  `ItemDefinitionData` (`ow_inventory::gestalt::build_item_composite_mesh`, `ItemDefinition` and the nine item part
  slots). NATIVE_SKELMESH_MERGE.md section 1 reads the item twin as having the weapon's part-walk shape; that it is the
  same rule is **UNVERIFIED**.
- `SetElementalFrame` of equipable items, grenade mods and relics: the weapon's script rule with damage type 0
  (`ElementalFrameNames[0]`); the item's own element is not read.
- `WillowInventory.IsDLCRequirementMet` for an item: the weapon's rule of NATIVE_UPDATE_AMMO_COUNTS_AND_TAKE.md 3.6
  (no balance or no `DlcItemSet`: true) over the item's data; anything else still reaches the existing refusal.

### 5. Drop and pick-up

A play-script segment `inv use` uses what the player is at (the window's E); the menu's `Q` reaches the script's drop.
**Not finished.** The drop path now passes `Actor.ClearResourcePoolReference` (stand-in below) and stops at
`Controller.GetActorEyesViewPoint` (where the toss starts) and `WillowPlayerPawn.SetMenuMeshVisibility`; no dropped
pickup was seen, and `inv use` found nothing usable touched. Both natives are the next stops; neither is bound here.

### 6. Ticks that stopped, and other natives

- `SpecialMoveComponent.IsPlaying(Def)`: stand-in, `Def` is `CurrentSMData.SMD` (the component reports a started move
  as current, NATIVE_SPECIAL_MOVE_PLAY.md section 5; `IsPlayingClass` answers from the same field).
- `WillowPlayerController.GetNumGoldenKeysAcquired` / `GetNumGoldenKeysAvailable`:
  NATIVE_MISSION_VENDORS_AND_ATTR_RESOLVER_GAPS.md 2.1, a local controller sums the profile's golden-key records; the
  fork loads no profile, so 0 (the note's no-profile case).
- `WillowPawn.GetBodyWeaponSMD`: stand-in None (no third-person body move played).
- `SpecialMoveComponent.StopAnyLocal`: nothing to stop with no current move; a current move is refused, named.
- `WillowPlayerPawn.StopFirstPersonAnimations`, `Weapon.WeaponPlayAkEvent`: counted no-ops (the view model plays its
  own clips; no audio).
- `LocalPlayer.ClearPostProcessSettingsOverride` / `OverridePostProcessSettings`: R8's counted no-ops, which another
  lane's `NotRead` binding had kept from applying, now replace it (the menu's close stopped there).
- `WillowWeapon.OnEquip` / `OnUnequip`: NATIVE_INVENTORY_EQUIP.md's event raised with the weapon's consumer, by the
  fork's definition-event rule already used for the items' `OnEquipped` / `OnUnequipped`.
- `WillowHUDGFxMovie.GetUncappedXP`: stand-in, the controller's `ExpPool` current value, else 0.
- `PrimitiveComponent.SetRotation`: the public UE3 field write (`Rotation`).
- `ItemDefinition.PlayerClassRequirementMet` / `ClassModDefinition`'s: stand-in, true when `RequiredPlayerClass` is
  None, else whether it is the controller's `PlayerClass.CharacterNameId.CharacterClassId`.
- `WillowWeapon.IsPuttingDown`: stand-in, in state `WeaponPuttingDown` (state frame, load-free).
- `Actor.ClearResourcePoolReference(out Ref)`: stand-in, the reference zeroed (invalid by NATIVE_COMBAT_GROUNDWORK.md
  1.7's rule); the pool is not touched.

### 7. Not done, open

- The save's item serials (R9's decision, section 5).
- **Gear slots stay empty.** The four equipped items are built by the manager's script (spawn, init, composite mesh,
  name, DLC and class checks pass) and stop in `AddInventory` -> `GivenTo` at `Actor.SetBase` ("the class's own
  implementation is not resolved", NATIVE_ACTOR_SETBASE.md section 3); the backpack shield stops at the native
  `WillowItem.ChooseRandomNameParts` (no note for the item form). The stopped items still reach the list (the
  backpack listed five entries), but the gear cells show `(EMPTY)`.
- **Drop and pick-up** (section 5).
- The backpack cells show the movie's placeholder thumbnail (`(OFFLINE)`): the game renders each cell's item into a
  render texture (`exportbp<N>`), which the fork does not; R8's 3D thumbnails cover the equipped slots only.
- Compare and sort: the sort is native (not read); the compare card is the script's own (R9).
- Selling at a vendor waits for vendors to spawn.

### Evidence

On this machine (llvmpipe, the install copy without the texture caches), Sanctuary_P with the world,
`local/weapons/r10/loadout.txt` (R9's three weapons, four equipped gear items, one backpack shield; ignored),
headless `--play --play-script` under xvfb; logs, scripts and screenshots under ignored `local/visual/r10-inventory/`.
Menu images are the movie's own (`OW_MENU_SHOTS`, movie time): the play drawer's timed shots kept an old menu frame
over the scene in these runs, so they are not used as menu evidence.
- Bring-up `failures 0` in every run.
- Names: `ChooseRandomNameParts ran: prefix None, title ...Title__Pistol, short name "Aegis"` (Maliwan) and
  `... Prefix_Grip_Dahl, ... Title__Repeater, short name "Smooth Repeater"` (Dahl); the card title reads "Aegis"; the
  backpack SMG's card "bandity smig" (its own title part from the script).
- Backpack: `library SharedWillowInventory...: 3 import tag(s) moved after its exports; 1 later import tag(s) not
  reached`; `SetList (stand-in) listed 1 thing(s)`, `MultitypeScrollingList initial init (stand-in) complete true`;
  the storage panel draws its rows (placeholder thumbnails), `Right` selects the backpack row and the compare cards show
  the SMG beside the Aegis (`backpack_listed_selected_compare_cards_named_movie_t70.png`). With the gear given, the
  list held five entries (`backpack_lists_five_weapon_and_gear_items_movie_t55.png`).
- Unequip: `Enter, Down, Enter` on slot 1: `world moved ... Maliwan_Pistol slot 1 -> 0`, `destroy in state Inactive`
  and `destroy in state WeaponPuttingDown: EndState(None) sent before Destroyed`, slot 1 shows `(EMPTY)`
  (`unequip_slot1_empty_movie_t100.png`); `Escape` then closed the menu (`menu_closed_after_escape_movie_t112.png`,
  `closed a movie x1`), and play holds the Dahl. In that run the unequipped pistol did not reach the backpack list:
  the key handler stopped at `Actor.ClearResourcePoolReference`, bound after it and not re-run on this path.
- Drop: stops as section 5 says. Gear: stops as section 7 says.

Nothing here was compared with the running game.
