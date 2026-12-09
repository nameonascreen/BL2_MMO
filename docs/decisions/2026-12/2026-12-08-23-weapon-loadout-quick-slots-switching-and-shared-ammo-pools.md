## 2026-12-08: Weapon loadout: quick slots, switching and shared ammo pools

AI-assisted (Claude Code). BL2_MMO fork.

Lane R4-LOADOUT of the visual parity plan, round 4. Before it, the play mode held one weapon (`--weapon FILE`), whose
rounds were its own `StoredAmmo` (decision 2026-12-08-20), and nothing switched weapons.

**Tools.** bl-sdk live reads and REA are not installed on this machine: nothing was read from the running game or
decoded with REA, and nothing was substituted for them. The executable was not analysed. Evidence: the installed
script, read locally with `research/script_disasm.py` (listings under ignored `local/analysis/r4-loadout/`, none
reproduced); the native facts already recorded in `NATIVE_INVENTORY_EQUIP.md` (slots, `WeaponReadyMax`,
`ConditionalFixWeaponReadyMax`) and `NATIVE_DAMAGE_DEATH.md` (`SetCurrentValue`, `AddCurrentValueImpulse`); data read
from the installed packages with `ow-package --properties` and the host's own readers; the player's save through the
fork's checked save fields. **Every rule below is UNVERIFIED in the running game.**

**What is read** (`crates/ow-host/src/loadout.rs`):
- From the save (`OW_SAVE_FILE`, else the newest `.sav` of the save folder; the menu stand-in takes the same one):
  `InventorySlotData.WeaponReadyMax` (field 13.2) and every `ResourceData` entry (field 11: resource, pool definition,
  `Amount`, `UpgradeLevel`), the fields `ow_save::model` checked. The save's weapons are **not** read: the field that
  holds them is not checked in the fork and they are stored packed (an item serial whose decoding is not ported). The
  weapons come from `--weapon` files (now repeatable) or a `--loadout FILE` (one weapon file per line, optionally after
  its slot).
- With no save value, `WeaponReadyMax` is `WillowInventoryManager`'s class default (2 on the installed game).
- Per weapon, in the world `weapon::evaluate` builds: what it read before (damage, fire interval, projectiles, range,
  the ammunition), and now the instance's `PutDownTime` and `EquipTime` (bases copied from the type by
  `CalculateWeaponBaseValues`) and the type's `GrabEquipTime`; the pawn's `WeaponSwapTimeMultiplier` from the player
  pawn archetype (1 on the installed game).
- Pools: each resource's `ResourcePoolDefinition` (the save's, else the resource's own
  `DefaultResourcePoolDefinition`): `BaseMaxValue`, `MaxValueUpgrade`, `UpgradeLevelAttribute`, `TotalUpgradeCount`,
  `BaseMinValue`, `StartingValue`, `StartWithMinValue`, `StartWithMaxValue`, and the resource's `bIntegerOnlyUpdates`.
  `MaxValueUpgrade` is evaluated by `ow-attr` in a world whose globals are set up as the host's bring-up does, with
  the upgrade level put in place of the definition's `UpgradeLevelAttribute` (a black market upgrade value on the
  player controller, which `SetUpgradeLevel` sets). On the installed game the repeater pistol pool reads 200 at level
  0 and 100 more per level (800 at level 6 of 6), the patrol SMG pool 360 and 180 more per level.
- Bindings: the input actions' names, read from `GD_Input.Actions`: `NextWeapon`, `PreviousWeapon` (console commands
  `NextWeapon`, `PrevWeapon`) and `Slot1` to `Slot4` (commands `EquipWeaponFromSlot QuickSelectUp`, `Down`, `Left`,
  `Right`: quick slots 1 to 4). Which keys the devices bind them to was read by scanning the devices' raw property
  bytes for the key names and the action references after them (`ow-package --payload`; the CLI does not decode the
  struct arrays): One to Four the four slots, `MouseScrollUp` the previous weapon, `MouseScrollDown` the next. Play
  uses the bindings the world reads (`settings::bindings`), with these as the fallback when they are not read.

**Rules, each read from the script** (the module documentation states each in our words): `WillowPlayerController`
`EquipWeaponFromSlot`, `NextWeapon`, `PrevWeapon`; `WillowInventoryManager` `EquipWeaponFromSlot`, `NextWeapon`,
`PrevWeapon`, `FillWeaponSwitchSlots`, `ChangedWeapon` (`ClearAllPendingFire`), `AssignNextAvailableDefaultQuickSlot`;
`Engine.InventoryManager` `SetCurrentWeapon`, `InternalSetCurrentWeapon`, `SetPendingWeapon`, `ChangedWeapon`;
`WillowWeapon` `TryPutDown` (stops a reload), `TryPutDownEx`, `GetPutDownTime`, `GetEquipTime`, `TimeWeaponPutDown`,
`TimeWeaponEquipping`, `PlayWeaponPutDown`, `PlayWeaponEquip`, `WeaponPuttingDown` and `WeaponEquipping` states,
`InitializeAmmoAfterBringUp`, `WeaponEquipped` (reload of an empty magazine), `WeaponPuttingDown.CanPerformAction`,
`BeginReload`, `AssociateAmmoPool`, `AddAmmo`, `GivenTo`; `Weapon` `Active.TryPutDown`, `WeaponPuttingDown.TryPutDown`,
the states' `EndState` timer clears, `Activate`, `Active.BeginState` (pending fire); `ResourcePool`
`InitializeAuthoritative`, `CalculateBaseValues`, `ApplyUpgrades`, `GetUpgradeLevel`, `SetUpgradeLevel`;
`WillowPlayerController` `ServerSetResourceSaveGameData`, `ServerSetWeaponSaveGameData` (a save's weapon carries no
stored ammo).

**Decided, with what is not the game's:**
- A switch is allowed while firing and while reloading: the script's `TryPutDown` stops the reload (a refill not yet
  done stays undone) and the put-down's `BeginState` ends firing. R is refused during a put-down; R during the equip
  starts a reload and ends the equip (`BeginReload` changes state from any state). This follows public UE3 state
  function lookup (a state's function wins over the class's global one), UNVERIFIED for BL2.
- A trigger held across `ChangedWeapon` does not fire the new weapon until pressed again (the change clears the
  pending fire; the engine raises `StartFire` on a press only: public UE3 input behaviour, UNVERIFIED).
- A phase's time counts from the step it started on, that step included; a phase ending within a step starts the
  next one on that step with no carried time (the host's reading of UE3 timers, UNVERIFIED).
- At the start the lowest filled slot is held, ready, with no draw (which weapon the game holds after loading is
  native: UNVERIFIED).
- With no save, a resource's pool is its `DefaultResourcePoolDefinition` and each weapon given adds its
  `StartingAmmoCount` (capped by its `MaxStoredAmmo`) to it; with a save, the saved pool, level and amount, and the
  weapons add nothing. How the game creates a new character's pools is native: UNVERIFIED.
- `ConditionalFixWeaponReadyMax` (which can raise a save's `WeaponReadyMax` by two missions' completion) is not
  applied; the missions' numbers are not read.
- `GrabEquipTime` is read and reported, never used (no weapon pickups in play).
- The view model: every slot's is loaded at start (`ViewModel::load` per weapon; the drawer uploads all at attach), so
  a switch loads nothing. A put-down plays the hold set's `Holster` and an equip its `Draw` on `WeaponAction`
  (`ViewModel::draw`, now called), each stretched to the put-down or equip time (the script passes the time as the
  animation's duration; clip length over duration as the rate is public UE3, UNVERIFIED). The drawn view model changes
  at `ChangedWeapon`. The gun mesh's own equip and put-down animations (`WeaponEquipAnimations`,
  `WeaponPutDownAnimations`) are not played; the third-person and sound side of the switch are not modelled; the
  combat effects and the weapon audio key stay those of the first held weapon.
- A play-script segment whose name starts with `switch` then a slot number, `next` or `prev` asks for that switch on
  its first tick (a host convention, as `reload` is for R).

**Not modelled, named:** the save's weapons; a dual-wield action skill's switching; the shared weapon actions
(melee, grenade) and interaction icons that block switching (none in play); zoom (`TryTimeWeaponPutDown`); the
integer-only pool remainder the native keeps; ammo regeneration (`AmmoResourcePool.GetExtraAmmoRegen`); pickups.

**Verified (host only, not the game):** host tests with invented values: `loadout::tests` (13: slots, the loadout
file, script and binding requests, pool start, clamp and upgrades, two weapons sharing one pool, the pool capping
what weapons add, put-down/change/equip timing, requests during a put-down, the wheel over gaps, a switch stopping a
reload and the held trigger waiting for a new press, R during the equip, an empty magazine reloading when equipped);
`args` tests for the repeatable `--weapon` and `--loadout`. Headless `--play-script ... --no-world` runs on the
installed game with three weapon files under ignored `local/` (two pistols of one ammo resource and an SMG): with no
save, `WeaponReadyMax` 2 left the SMG in the backpack and the two pistols shared one 200-round pool (60 rounds from
their two `StartingAmmoCount`s); with the maintainer's save (kept under `local/`, values not recorded here), all three
took slots, the pistols shared the saved pistol pool and the SMG used the saved SMG pool. In both runs the put-down
lasted 0.45 s and the pistols' equip 0.33 s (the SMG's 0.6 s), a reload was stopped by a switch, a second request
during a put-down changed the pending weapon, asking for the weapon being put down took it back at once, R during a
put-down was refused, and the trigger held across a change did not fire until pressed again. Captures
(`--capture ... --view start_street` with `OW_CAPTURE_VIEWMODEL` and each slot's weapon file as `OW_CAPTURE_WEAPON`)
show the three slots' view models, each with its own gun mesh and materials, under ignored `local/visual/r4-loadout/`;
the slot-1 capture is byte-identical before and after the change (the capture mode is untouched). A window run of the
switch (`--play --no-world` under xvfb, `OW_PLAY_SHOTS`) was killed by this machine's memory limit (exit 137) before
its first frame, so the drawer's view model change, holster and draw were not seen drawn here: open, for the
maintainer's machine. That is "the host did this", not a comparison with the game. The cheapest check in the game: a bl-sdk read of `Pawn.Weapon`, its state name, `ReloadCnt` and the pistol
pool's `CurrentValue` around one switch made during a reload.
