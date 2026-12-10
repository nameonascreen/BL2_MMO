## 2026-12-10: The world's inventory manager holds the loadout's weapons and the StatusMenu script fills itself

AI-assisted (Claude Code). BL2_MMO fork. Lane R9-INVENTORY.

**Tools.** bl-sdk live reads and REA are not installed on this machine, there is no Ghidra here and the maintainer's
PC was offline: nothing was read from the running game or from native code, and nothing stands in for them. The
script was read with `research/script_disasm.py` (whole-class listings under ignored `local/analysis/r9-inventory/`),
and the StatusMenu movie's ActionScript constant pools with a throwaway reader under the same folder; none is
reproduced. **Every rule here is UNVERIFIED in the running game.** Every native stand-in below is counted in the run's
report under its own text (`inventory (R9-INVENTORY) native ...`), so none hides.

Builds on R8-UPINV (decision 2026-12-09-10), which opened the game's StatusMenu through its own script but fed the
card from the host because the world's `WillowInventoryManager` held nothing.

### 1. The loadout's weapons are real `WillowWeapon`s in the world's manager

`crates/ow-host/src/inventory/world_items.rs`. Once the local pawn's `InvManager` is a `WillowInventoryManager` and the
loadout is published, each loadout weapon's `WeaponDefinitionData` is built from `WillowWeapon`'s class default struct
(type, balance, manufacturer, parts by object path; `GameStage` and `ManufacturerGradeIndex` at the weapon's level, the
inputs `ow-package --equip-run` uses; UNVERIFIED that the game's grade index is the level) and handed to the
manager's own script:

- a slotted weapon: `ServerReadyWeaponFromBackpack(DefinitionData, Slot, Mark)` (the game's "ready from the backpack":
  `Spawn(WillowWeapon)`, `InitializeFromDefinitionData`, `PendingQuickSlot`, `AddInventory(Weapon, true, true)`);
- a backpack weapon: `AddBackpackWeaponFromDefinitionData(DefinitionData)` (spawn, init, then
  `ClientAddWeaponToBackpack` -> `AdjustWeaponForBeingInBackpack` -> `AddInventoryToBackpack`).

The game's own rules apply: `AddInventory` readies a weapon only when `CanBeUsedBy` passes, so a level 5 weapon given
to a new (level 1) Maya goes to the backpack, as in the game. The lane's test loadout is therefore the R4 weapons at
level 1 (`local/weapons/r9/`, ignored). The manager is read back every world tick (chain and backpack: class, slot,
`bReadied`, `Mark`, balance) and published as plain data for the play thread.

The save's own path, found on the way: `WillowPlayerController.ApplyWeaponSaveGameData` takes each saved
`WeaponSaveGameData` (its `WeaponDefinitionData`, `QuickSlot`, `Mark`) to `ServerSetWeaponSaveGameData` (slotted) or
`ClientAddWeaponToBackpack` (backpack). The definition data is already decoded there; see section 5.

### 2. Natives the paths stopped at, and what answers them

`inventory/natives.rs` and `inventory/list.rs`. Bound on the world VM when the loadout is given, each with
`ow_combat::hit::bind_fn` (an existing binding wins) unless said otherwise:

- **Construction and equip:** `WillowWeapon.IsScoped` (false), `SetViewDistanceScaleWeaponZoomFactor` and
  `PreRemoveNotify` (the combat pack's own opt-in headless presentation stand-ins, hub ruling R2 of 2026-12-04-32,
  turned on), `SkeletalMeshComponent.AttachComponentToSocket`, `PrimitiveComponent.SetShadowParent`,
  `WillowWeapon.PostInitNotify`, `PlayAnimation` / `StopAnimation` / `PlayFirstPersonBodyAnimation` /
  `AddWeaponBoneControllers` (counted zero answers: the fork's view model draws and animates the held gun),
  `InstanceDataHelper.SetInstanceDataState` (keeps nothing, answers true) with `GetFirstInstanceDataObject`
  **wrapped** for weapon contexts only (answers the default, consistent with nothing kept; every other context still
  reaches the behaviour lanes' binding), `ExplosionCollectionDefinition.GetExplosion` (the rule WEAPON_PROJECTILES.md
  section 8 records: the first `Explosions` entry whose expression holds; an evaluator object is asked through its own
  `Evaluate`), `WillowWeapon.StaticCalculateWeaponRarityLevel` / `WillowItem.StaticCalculateItemRarityLevel` and
  `WillowInventoryPartDefinition.GetRarityLevel` (NATIVE_INVENTORY_VALUE.md section 2's rarity sum, applied to
  definition data; that the static functions use it is this lane's reading), `GlobalsDefinition.GetRarityForLevel` /
  `GetRarityColorForLevel` (the first `RarityLevelColors` entry holding the level), `WillowPawn` /
  `WillowPlayerPawn.GetExpLevelForEquip` (the pawn's `GetExpLevel`), `ResourcePool.AddCurrentValueImpulse`
  (NATIVE_DAMAGE_DEATH.md's `SetCurrentValue(current + impulse + delta)`, no pending impulse),
  `WillowInventoryManager.ReplaceHolsteredWeapon` / `SetHolsteredWeapon` (presentation, NATIVE_INVENTORY_EQUIP.md:
  "may be a no-op in the host"), `MissionTracker.EvaluateStat` (no stat objectives tracked), `WillowWeapon.
  SelectAnimation` (the list's first entry), `AnimNode.FindAnimNode` (public UE3 depth-first search by `NodeName`),
  `AnimNodeSequence.SetAnim` / `PlayAnim` / `StopAnim` (their script-visible fields only), `Pawn.IsFirstPerson` (true
  for the local player's pawn) and `PlayerController.IsMoveInputIgnored` (public UE3: `bIgnoreMoveInput > 0`). The
  equip path's world layers are added as `ow-package --slice-gate`'s pickup world adds them (an empty component
  registry and scene layer, the pickup at-rest body pose).
- **One shared engine change** (`crates/ow-vm/src/interp/load.rs`, `crates/ow-world/src/actors.rs`, marked
  R9-INVENTORY): the Off destroy lift for an actor in a state (the hub's ruling on NATIVE_ACTOR_SETBASE.md 4.3: an
  `EndState` whose body is a bare return is not sent) also accepts an `EndState` whose whole body is a call of the
  root's empty `Core.Object.EndState` (`WillowWeapon.Inactive.EndState` is one). Without it the backpack path's
  `Destroy` of the spawned weapon refused. Read from the decoded script, loading nothing; UNVERIFIED like the lift.
- **The StatusMenu:** `WillowGFxMovie.GetCappedDisplayCurrencyAmount` (the amount unchanged; the cap not read),
  `WillowGFxMovie3D.AddSlidingObject` / `FocusOn` / `ClearSplitscreenPanningCache` (3D menu, counted no-ops),
  `Object.GetLanguage` (`INT`, the localization the fork's movies are converted with), `WillowGlobals.
  ResolveCustomMarkupString` (the text unchanged), and the R8 stand-ins.
- **The item card** (now the script's `ItemCardGFxObject.SetItemCardEx`): `WillowWeapon.GetInventoryStatNumberData`
  (the rows R8 ported from upstream, Damage, Fire Rate, Reload Speed, Magazine Size, for the loadout weapon with the
  same definition data, arrows against the compared weapon), `GenerateFunStatsText` (empty), `WillowInventory.
  GetCurrencyTypeInventoryIsValuedIn` (credits), `GetMonetaryValue` (the stored `MonetaryValue`), `IsDLCRequirementMet`
  (true), `GetDLCRestrictedMessage` (empty), `ManufacturerDefinition.GetManufacturerGradeDisplayName` (empty),
  `ItemCardGFxObject.RegisterRainbowCardToHUD`, `WillowGFxMovie.GetRecommendedThumbnail` and `GearboxGFxMovie.
  SetExternalTexture` (no render-target thumbnails: R8's 3D thumbnails stay).
- **The backpack list** (`list.rs`): `InventoryListPanelGFxObject.SetList` makes one movie object of
  `InventoryDataProviderElement` per thing, with the data fields the movie's list renderer reads (`label`, `color`,
  `mark`, `frozen`, `bEquipped`, `bSoldOut`, `bUnloadable`, `type` = the movie's `MultitypeListType.MAIN`), `Kind` 0,
  into the provider's `CachedObjects`, then the provider's own `Invalidate`; no sort and no filter (the game's sort is
  native). `GetInventoryAtIndex`, `FindIndexOfThing`, `GetEntryKindAtIndex`, `EmptyData` and `FixupSelectedIndex` answer
  from the things kept per provider; sort, labels and the provider's `OnTrashFavChanged` are counted no-ops.
- `WillowGFxMovie` money and Eridium on the card's and panel's counters are the script's own: the PRI's
  `GetCurrencyOnHand` (0 and 0 with no save; whatever the fork's world holds, not read from a save).

### 3. The host's card writes are retired; the cells and thumbnails stay

`feed.rs`: once the world's manager is published, the card is no longer written by the host (the script fills
title line, manufacturer, type icon, stat rows, value and level requirement). The equipped cells' clip visibility is
still written, now from the world's manager (the game's `SetCellInfo` reaches the movie, but its cells keep the
movie's placeholders here). `status_menu::status_movie` also finds the movie among the UI manager's `ScreenMovies`
when `WillowHUD.PlayStatusMovie` stops before storing it in `StatusMenuExMovie`. The 3D thumbnails are drawn by the
weapon now in each slot (`sync::id_in_slot`), so a swap moves them.

### 4. Menu actions and the gun in play

`actions.rs`: a play script segment `inv key <Name>` presses a key into the open menu through the window's key queue;
the StatusMenu's own script acts on it (Enter or E starts an equip, Q drops, Left and Right change panels).
`sync.rs`: every play step, when the world's published inventory changed, the loadout's weapons take the slots of the
world weapons with the same definition data (readied first, one to one; the rest to the backpack), and when the
world's pawn holds a weapon that play does not, play asks for that weapon's slot, so the loadout's own put-down,
equip and view model run. `loadout.rs`: the backpack's weapons are loadout weapons too (slot 0, view-model ids from 5),
so a weapon equipped from the backpack can be held; their ammunition joins a pool only when a readied weapon made one
for its resource. The rule is the host's mirror of the world, UNVERIFIED.

### 5. What decoding the save's items needs (for the maintainer's Ghidra session)

The fork's save reader stops at the packed item data; no serial format is invented here and no save editor's code
was read. In the script, the decoded form is already there: `PlayerSaveGame.WeaponData` holds `WeaponSaveGameData`
with a `WeaponDefinitionData`, `QuickSlot` and `Mark` (and `ItemData` the same for items), and
`ApplyWeaponSaveGameData` / `ApplyItemSaveGameData` apply them. So what turns the file's packed entries into those
structs is native, and is what needs reading, in this order:

1. The save loader that fills `PlayerSaveGame` from the file: which native reads the packed weapon and item entries
   (their serial bytes and the per-entry quick slot, mark and flags) and calls the unpack step for each. Its inputs,
   outputs and order are the note's first section.
2. `WillowWeapon.UnpackSerialNumber` and `WillowItem.UnpackSerialNumber`: the bit layout of a serial (version,
   header, any checksum or scrambling, how each definition slot is encoded: an index into which table, how many bits,
   how the table is chosen), and how a failed or unknown entry is reported. `PackSerialNumber` and `CreateSerialNumber`
   are the inverse and settle the same layout from the other side.
3. `Engine.WillowInventory.CreateInventoryFromSerialNumber`, `CreateInventoryFromSerialNumberString`,
   `GetSerialNumberString`, `PeekIsWeapon`, `PeekIsItem`, `IsSerialNumberNone`, `IsSKULoaded` (the bank and stash use
   them in script: `LoadTheBank`, `SaveTheBank`), and `WillowWeapon.CreateWeaponFromSerialNumber` /
   `WillowItem.CreateItemFromSerialNumber`, `SerialNumberMatchesDef`, `CheckDefMatch`: what they share with the unpack
   step and what tables they consult.
4. The tables themselves: where the part and definition lists the indices point into come from (a package-load
   order, a hashed name table such as `GetHashString` / `DefinitionFromHashString` suggest, or a fixed list), so the
   fork can rebuild them from the installed packages rather than ship them.

Until then the items keep coming from the loadout file, given to the world as section 1 says; once decoded, the
natural route is the game's own `ApplyWeaponSaveGameData` / `ApplyItemSaveGameData` on a `PlayerSaveGame` holding the
decoded structs.

### 6. Not done, open

- **Shields, grenade mods, class mods and relics** are not in the fork's loadout file (it names weapons only), so
  those cells stay empty; the script path for them is the same (`AddInventory`, `GetEquipmentLocation`) once item
  definitions are loaded.
- **The backpack list on screen is not drawn.** The script's `RefreshBackpackPanel` and `SetBackpackList` run, but
  the `SetList` stand-in was never reached in the recorded runs (the panel's call on its `BackpackPanel` is skipped
  without an error, which points at a None panel object; not settled), and with focus moved to the backpack the
  storage panel does not appear in the fork's flat drawing of the 3D menu (upstream had to force its tween and
  placement). The list natives are bound and unit-sized, but no screenshot shows a listed backpack. Open.
- **Item names** come from the weapon's name parts, which the R4 weapon files do not give (no `Prefix` / `Title`), so
  the card's title line is empty.
- **A weapon leaving the equipped slots** (the equipped panel's Enter, Down, Enter: the script's unequip to the
  backpack) moves it in the world (`QuickSelectSlot` 0, `bReadied` false), but the script then stops at `Destroy` of the
  readied weapon actor: its state's `EndState` has a real body, which the Off destroy lift does not send (the
  W5-STATES gap). The menu's key handler stops there, so a later Escape no longer closes the menu in that run.
- **The HUD's and controller's ticks** now meet `SpecialMoveComponent.IsPlaying` and
  `WillowPlayerController.GetNumGoldenKeysAcquired` (reached because the pawn holds a weapon); not bound here.
- **Drop and pick up**: `Q` reaches the script's `DropSelectedThing`; what it reaches after is in the evidence.

### Evidence

On this machine (llvmpipe, the install copy without the texture caches), Sanctuary_P with the world,
`local/weapons/r9/loadout.txt`, headless `--play --play-script` under xvfb (logs and screenshots under ignored
`local/visual/r9-inventory/`):
- World bring-up `failures 0`, 0 "world bring-up failure" lines.
- The world's manager after the loadout was given: chain `WillowWeapon` slot 1 readied (Maliwan pistol), chain slot 2
  readied (Dahl pistol), backpack `WillowWeapon` slot 0 (Bandit SMG): `AddBackpackWeaponFromDefinitionData ran`,
  `ServerReadyWeaponFromBackpack ran` (slot 2); slot 1's call returns with an error late in its equip (the world's
  first-person setup of the held weapon, after the weapon was readied and slotted), counted in the report. With the
  R4 files at level 5 the same calls put all three in the backpack (`CanBeUsedBy` against a level 1 pawn).
- The StatusMenu, opened by its script, first seen open at world tick 188; the card filled by the game's script
  (manufacturer, type icon, Damage 17, Fire Rate 2.5, Reload Speed 2.1, Magazine Size 6 for the level 1 Maliwan pistol,
  value $28, the equipped mark), money and Eridium counters 0 from the PRI; the movie's callbacks `extInitLeftPanel`,
  `extInitRightPanel`, `extInitItemCards`, `extInitComplete` and `extOnSetActive` all ran without a stop; 35 distinct
  native stand-in lines counted in the final run.
- Actions: `inv key Enter`, `Down`, `Enter` on the equipped panel reached the script (`InventoryPanelInputKey`); the
  world moved the Maliwan out of slot 1 and the pawn held the Dahl; play followed (`world moved ... slot 1 -> 0`,
  request slot 2, put-down 0.45 s, `ChangedWeapon`, equip 0.33 s), and the end frame shows the Dahl pistol in hand where
  frame 30 showed the Maliwan. `Right` moved the menu's focus to the backpack (the equipped panel slid left, the
  tooltips gained "Sort"); the storage panel itself did not draw.
- 3D thumbnails made for ids 1, 2 and 5 (the SMG's, new: the backpack weapon now has a view model).

Nothing here was compared with the running game.
