## 2026-12-10: The inventory's gear slots, drop and pick-up

AI-assisted (Claude Code). BL2_MMO fork. Lane R11-INVENTORY.

**Tools.** bl-sdk live reads and REA are not installed on this machine, there is no Ghidra here and the maintainer's
PC was not reachable: nothing was read from the running game or from native code, and nothing stands in for them. The
script was read with `research/script_disasm.py` and R10's listings; the class declarations named below with a
throwaway export lister over `research/native_count.py`'s package reader. All listings stay under ignored
`local/analysis/r11-inventory/` (and R10's `local/analysis/r10-inventory/`); none is reproduced. **Every rule here is
UNVERIFIED in the running game.** Every native answer is counted in the run's report under its own text.

Builds on R10-INVENTORY (decision 2026-12-10-03), which left open: the gear slots (stopped at `Actor.SetBase` and the
item `ChooseRandomNameParts`), drop and pick-up, the unequipped weapon reaching the backpack, the backpack cells'
pictures, and the sort.

### 1. Gear slots

- **`Actor.SetBase` for the item classes** (`crates/ow-world/src/world/set_base.rs`, small edit). The receivers were
  `WillowShield`, `WillowGrenadeMod`, `WillowClassMod`, `WillowArtifact` (first native classes not in the eight tables
  NATIVE_ACTOR_SETBASE.md section 3 read, nor in the fork's `WillowItem` addition of decision 2026-12-05-63).
  NATIVE_SET_PHYSICS_GAPS.md section 3.2 is a census of all 410 `Actor` subclasses: every native class outside the
  `Pawn` family takes `Actor`'s body, the five forwarding overrides it names being none of the inventory's. So a
  receiver on the `Inventory` chain and off the `Pawn` chain now takes the rule. The `Pawn` family keeps the refusal.
  A new ow-world test checks an invented `Inventory` subclass. UNVERIFIED in the game, as the census is.
- **`WillowItem.ChooseRandomNameParts`** (`ow_inventory::equip::name_parts::choose_item_name_parts`). No note reads
  the item body. The packages declare the item side with the weapon's shape (`ItemDefinition` and
  `ItemPartDefinition` hold `PrefixList` / `TitleList` of `ItemNamePartDefinition`, which holds
  `MinExpLevelRequirement`, `MaxExpLevelRequirement`, `Priority`, `Expressions`; `ExpLevel` is `WillowInventory`'s).
  Stand-in: NATIVE_CACHE_WEAPON_CARD.md section 2's weapon rule over `DefinitionData.ItemDefinition`, the nine item
  part slots in order, written to `PrefixItemNamePartDefinition` / `TitleItemNamePartDefinition`. UNVERIFIED that
  the item body is this rule.
- The equip then stopped at three more natives, now answered:
  - `Actor.IsPlayerOwned`: NATIVE_OBJECTIVE_TRIGGERS.md's rule (the `Owner` chain's root, its controller, true for a
    `PlayerController`), the rule the mission bridge already binds on its own VM.
  - `WillowEquipAbleItem.OnEquipped` / `OnUnequipped`: NATIVE_INVENTORY_EQUIP.md's event, bound as R10 bound
    `WillowWeapon.OnEquip` (the fork's definition-event rule of decision 2026-12-05-63).
  - `WillowHUDGFxMovie.ResetShieldPrimeCachedValues`: counted no-op (the fork's HUD caches no shield figures).
- In play the four equipped items now go through `ServerReadyItemFromBackpack` to the end (see Evidence). The gear
  cells show the movie's own cell and the item's mark; the game renders each cell's item into a render texture,
  which the fork does not, and the fork has no item mesh thumbnail renderer: **the gear cells get no picture**.

### 2. Drop

- **`Controller.GetActorEyesViewPoint`** and **`Pawn.GetActorEyesViewPoint`**: no note. Stand-in in public UE3's
  shape: with a pawn, the pawn's view location by NATIVE_PLAYER_MOVEMENT.md's `GetPawnViewLocation` rule (with
  `bUpdateEyeheight`: `Location + WalkBob + (0, 0, EyeHeight)`, else `Location + (0, 0, BaseEyeHeight)`) and the
  controller's `Rotation`; without, the controller's own. UNVERIFIED.
- **`WillowPlayerPawn.SetMenuMeshVisibility`**: counted no-op that keeps `bLastMenuMeshHidden = !bVisible` (the fork
  draws no third-person menu mesh). UNVERIFIED.
- **The black menu after Q** (R10's `after_drop_key_menu_black_movie_t61.png`). With these two natives bound, the
  frame after Q shows the menu with slot 1 `(EMPTY)` (`drop_menu_after_q_slot1_empty_movie_t37.png`). R10's key handler
  stopped inside `HandleInputKey` at `SetMenuMeshVisibility`, half way through the menu's own state change; the
  black frame came with that stop. The exact mechanism (which clip went dark) was not traced further: **UNVERIFIED**.
- **`SkeletalMeshComponent.GetSocketWorldLocationAndRotation`** on the player pawn's own mesh: the drop asks it for the
  pickup's spawn rotation (`WillowWeapon.GetDroppedPickupRotation`). Its Off binding (NATIVE_L5_LOOT_TOSS_AND_PICKUP_SPAWN.md
  section 4.4) refuses when the socket and bone match, as it needs bone transforms the fork does not build. Stand-in
  for that receiver only: the native's own miss answer (false, zeroed outputs), so the script's fallback rotation
  (zero) applies. The dropped weapon spawns unturned. UNVERIFIED.
- **The pickup's set-up** (as ow-cli's pickup world for the equip run does it, hub ruling 1 on #581 and #597): the
  globals definition's `PartPickup` loaded, the `ParticleSystemComponent` class and default object recorded, the hub's
  slice particle engine flags. Harness inputs, UNVERIFIED.
- **The fall, a host stand-in** (`crate::inventory::pickups::settle`). The script starts the pickup with
  `SetPhysics(PHYS_Falling)` and the toss velocity, and the pickup switches to rigid-body physics; the world steps
  neither for an actor that is not the player's pawn (its tick refuses, as for the placed AI pawns). Once per tossed
  pickup (physics falling or rigid body, a non-zero velocity), the flight is followed through play's level collision
  snapshot under the world's `GravityZ`, and the pickup's `Location` written where it meets the geometry (raised by
  its cylinder's `CollisionHeight`), `Velocity` zeroed. No `Landed` event, no bounce, no rest rotation. UNVERIFIED.
- **Drawing** (`crate::inventory::pickups`, `crate::weapon::view::ViewModel::prepare_gun_in_world`). The world thread
  publishes every live `DroppedPickup` (location, rotation, the inventory's identity); the play drawer draws a pickup
  that holds one of the loadout's weapons with that weapon's own gun (its view model, bind pose) in the scene's
  world-object pass, lying on the floor below the pickup. An item that is not a weapon is listed and not drawn (no
  item mesh drawer). The held weapon's view model is never borrowed (its buffers are the first-person draw's). Host
  presentation, UNVERIFIED against the game's pickup mesh and its pickup particles.

### 3. Pick-up

In the game the use key on a pickup runs the controller's `PickupSomething(bReadyAfterPickup)` (script), which takes
`GetCurrentPickupable()`: the touched pickup its own `Touch` reported (`TouchedPickupable`, after
`DroppedPickup.TouchPickupTrace`), else the one the player looks at, which the engine reports natively through the
`SawPickupable` event (the look-at trace is not read). The touch trace needs the world's collision service, which the
play world does not install, so the pickup's own `Touch` stops there (counted).

**Stand-in** (`crate::world::touch::pick_up`, small edit to the host's use; UNVERIFIED): on `inv use` / E with no
`IUsable` touched, the nearest touched `IPickupable`, else the nearest one within the globals definition's
`PlayerInteractionDistance` (350 in the installed data) of the pawn's eye and in front of the controller's facing, is
reported through `SawPickupable`, then the game's `PickupSomething(false)` runs. It then stopped at
`Actor.PlayAkEvent` (no audio layer): a counted no-op now, only for that refusal and only on a pickup, a player
controller or the player's pawn receiver (as R10 counted `Weapon.WeaponPlayAkEvent`).

In play `PickupSomething` ran to the end on the dropped pistol, and the next use found no pickup within 1022 uu (the
dropped one was gone). Where the script put the pistol back (backpack or a slot) is **not shown**: the reopened menu's
screenshot was not reached in that run.

### 4. Unequip into the backpack

**Not re-verified.** R10's key sequence (`Right`, `Left`, `Enter`, `Down`, `Enter` on slot 1) was re-run with
`ClearResourcePoolReference` bound: the handlers ran without a stop (after `WillowItem.GetInventoryStatNumberData`
got a no-rows stand-in, below), but no unequip happened (no world move; slot 1 still filled,
`unequip_not_reached_slot1_still_filled_movie_t69.png`). With the gear now in the world the menu's focus and
selection differ from R10's run (the shield is listed and selected in the backpack), so the same keys no longer reach
the unequip choice; the right key path was not worked out here. Equipping back from the backpack was therefore not
shown either.

`WillowItem.GetInventoryStatNumberData` / `WillowClassMod`'s (no note; the item card's stat rows, asked when a gear
item is selected or compared): stand-in, no rows. The card shows the item's own name, generated by the item naming
above ("My First Shield", Tediore, `backpack_shield_card_named_my_first_shield_movie_t74.png`); its stat lines are
stale from the last weapon card (UNVERIFIED and wrong as shown).

### 5. Backpack cell pictures

The movie takes the picture as a render texture: the cell's `thumbnail` clip attaches the linkage `exportbp<N>`
(`PrepareCell`), and the script binds it (`extOnNewBackpackRenderer`: `SetExternalTexture`,
`GearboxRenderTextureManager.SetThumbnailMesh`; both native, not read). The fork has no render-texture path into the
movie (Ruffle), so, as R8 did for the equipped cells, the host lays its own 3D thumbnails over the cells: the
backpack list's renderers (`storagePanel.list.container.mainRenderer<N>`, N below 8 as the panel's `Init` sizes
`InventoryCellsData`), each cell's bounds read from the movie, and the item from the script's
`InventoryCellsData[N].Inv`, else the listed thing at that index (an unscrolled list; UNVERIFIED once scrolled). Only
weapons get one. The menu screenshots (`OW_MENU_SHOTS`) now paint the same thumbnail image over the movie as the
window does.

### 6. Sort

No NATIVE note covers `InventoryListPanelGFxObject.ApplySortConfiguration` or the sort behind it (AGENTS.md: the
backpack sort is native), so the list stays in the order the script gives, as R10 left it.

### 7. Open

- The save's item serials (R9's decision, section 5).
- Gear cell pictures (no item thumbnail renderer); a dropped item that is not a weapon is not drawn.
- `DroppedPickup.TouchPickupTrace` needs the world's collision service (`ow_world::placement::CollisionService`),
  which the play world does not install; installing play's level collision as that service touches every spawn
  placement and was not done here.
- `WillowPickup.SpawnPickupParticles` (see Evidence for how far it got).
- The marks: gear and backpack items show the movie's trash mark (`Mark` 1); the `Mark` enum's order is R9's
  UNVERIFIED reading.

### Evidence

On this machine (llvmpipe, the install copy without the texture caches), Sanctuary_P with the world,
`local/weapons/r10/loadout.txt` (R9's three weapons, four equipped gear items, one backpack shield; ignored), headless
`--play --play-script` under xvfb. Logs, scripts and screenshots under ignored `local/visual/r11-inventory/`.

- Bring-up `failures 0` in every run (open, drop, drop and pick-up, lying, unequip).
- Gear: `ServerReadyItemFromBackpack ran` for `Artifact_AggressionA`, `ClassMod_Siren_Cat`, `GrenadeMod_Standard`,
  `Shield_Standard`; `AddBackpackItemFromDefinitionData ran (Shield_Standard)`. The four gear cells show the item's
  mark (`gear_cells_filled_backpack_smg_thumbnail_movie_t30.png`; R10's showed three empty cells and one).
- Backpack thumbnails: `backpack thumbnails: 1 of 1 weapon cells have a thumbnail`; the SMG's 3D thumbnail sits in
  its storage cell in the same shot (the shield's cell keeps `(OFFLINE)`: no item renderer).
- Drop: `pickup fall (host stand-in): from (694, -6340, 2800) at velocity (354, 354, 200), gravity -500
  (DefaultGravityZ): landed at (1076, -5958, 2720)`, `pickup drawn: WillowGame.WillowWeapon (view model 1) at
  (1076, -5958, 2720)`; the menu after Q shows slot 1 `(EMPTY)` (`drop_menu_after_q_slot1_empty_movie_t37.png`, its
  stale thumbnail over the cell is the next item below); play switches to the Dahl and the Maliwan lies on the street
  ahead (`dropped_pistol_lying_in_world_holding_dahl_play_end.png`).
- Pick-up: `use: SawPickupable(WillowGame.WillowPickup) sent`, `use: PickupSomething on WillowGame.WillowPickup`;
  the pickup is gone in the end frame (`pickup_gone_after_use_play_end.png`).
- **The player could not walk at the map's own spawn** (`end 655.63 -6348.89 2800.00` after forward, back and strafe
  segments, with and without the menu); raised 30 uu with the existing `OW_SPAWN_AT=655.63,-6348.89,2830` test
  input it walks. The pick-up and lying runs use that input. Not this lane's code; not investigated.
- The play drawer's timed shots (`OW_PLAY_SHOTS`) repeated one early frame in these 0.8 to 1.1 fps runs (R10 saw the
  same), so only the start and end frames are used as play evidence.
- A gun mesh hangs above the street in this view in several of this lane's frames (start frame included) and in none
  of R10's; it was not traced. It is not drawn by the pickup drawer (no `pickup drawn` line before the drop).

Gates (Linux, this machine): `cargo test --workspace --release --no-fail-fast` 5481 passed / 5 failed / 85 ignored:
the 4 known numeric-oracle failures and this lane's new ow-world test, whose class-chain check first went through the
name table (the fixture's class names are not in it); fixed to walk the class paths, then `cargo test -p ow-world
--lib` 933 passed / 0 failed / 8 ignored. Not rerun as a whole workspace after that fix.

Nothing here was compared with the running game.
