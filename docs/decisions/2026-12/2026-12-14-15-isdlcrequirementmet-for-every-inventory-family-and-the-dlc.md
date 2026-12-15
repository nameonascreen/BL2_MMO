## 2026-12-14: IsDLCRequirementMet for every inventory family, and the DLC item set's check
AI-assisted (Claude Code).

**What changed.** `WillowInventory.IsDLCRequirementMet(Other)` (`crates/ow-inventory/src/pickup_take.rs`) now
follows the complete 15-class census already recorded in NATIVE_INVENTORY_PICKUP_TAKE_AND_HUD_HARNESS_GAPS.md,
sections 1.2 and 1.3, instead of stopping at anything but `WillowWeapon`:

- A first native class of `Engine.WillowInventory` or `Engine.Weapon`: true.
- The `WillowWeapon` family (4 classes) and the `WillowItem` family (9 classes): the same rule. No balance, or no
  `DlcItemSet`: true.
- A set `DlcItemSet`: `CanUse(Other)`, which is `IsInstalled() && IsLicensed(Other)`, asked of the set through its
  own `IsInstalled` and `IsLicensed`. The host binds both as true for a DLC the install carries (the existing
  stand-in in `world/saves.rs`, UNVERIFIED: no store license check). A set whose class declares neither is still
  `DLC_ITEM_SET` (`NotRead`).
- Other classes keep `OTHER_INVENTORY` (`NotRead`).

The report lines of the gear now walk the manager's `ItemChain` (the equipped items) as well as its chain and
backpack, and name each item by its own `GetShortHumanReadableName` (the game's script).

**Why.** The maintainer's save holds two Mechromancer class mods. Giving them stopped at `IsDLCRequirementMet`, so
they never reached the inventory.

**Verified, how.** Synthetic tests (`pickup_take` tests; the item family without `DefinitionData` is a script error,
a class outside every family is still `NotRead`). A headless Sanctuary run on the maintainer's save: all 9 items
are held (4 equipped, 5 in the backpack), the two class mods included, each named by the game's script, for example
"Rockin' Explosive Spike Shield" and "Speedy Jill of All Trades Class Mod". The rule itself is from the executable
and stays UNVERIFIED in the running game, as section 1.2 says.
