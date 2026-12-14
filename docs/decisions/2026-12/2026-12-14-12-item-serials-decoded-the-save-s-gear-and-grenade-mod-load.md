## 2026-12-14: Item serials decoded; the save's gear and grenade mod load
AI-assisted (Claude Code).

**What changed.** Item serials (shields, grenade mods, class mods, relics) now decode, and a play start with no
loadout file equips the save's own gear.

- **The item layout** (`ow_save::sav::serial`): `WillowItem.UnpackSerialNumber`'s field reader makes the same reads in
  the same order as the weapon reader. Only the library types differ: the item types for the type, the item parts for
  the eleven parts (`Alpha` to `Theta`, `Material`, then the prefix and title name parts); balance and manufacturer
  as for weapons. Read locally with Ghidra 12.1.4 (listings under ignored `local/analysis/`). `Decoded::Item` now
  carries the fields.
- **A packed item's message** (`ow_save::model::PackedItem`): 1 the serial, 2 the quantity (signed), 3 equipped,
  4 the mark. A weapon's has 2 the quick slot and 3 the mark. Read from the maintainer's saves: one equipped item per
  gear slot. Entries with a negative quantity (they decode to a skin) are not backpack items and are left out.
- **Resolution** (`crate::world::serials::Libraries::item`): from the item libraries. DLC sets now load their
  `DownloadablePackageDefinition` before reading `PackageId`. That was the bug behind "set 2 has no library": set 2 is
  Tulip, package id 2. The libraries of a set load too, and the save readers open the store with the DLC folders
  (`installed_store`).
- **Gear** (`crate::inventory::gear::save_gear`): the save's items with a quantity become the run's gear, equipped
  as the save marks them, through the existing R10 path (the game's own `WillowInventoryManager` script).
- **The grenade** (`crate::grenade::read_grenade`): with no `--grenade`, the equipped gear item whose definition
  names a `DefaultProjectileDefinition`.

**Verified, how.**
- The ignored test `real_items` (the install and the maintainer's saves): 24 of 24 items resolve fully, Tulip's
  Mechromancer class mods among them.
- Headless `Sanctuary_P` with one save:
  - Gear 9 of 13 items, 4 equipped, 4 entries with no quantity left out.
  - The HUD's shield reads 6773 / 6773 (0 / 0 before).
  - The grenade is the save's Fastball at level 35.
- The decoder's unit test now covers an item's type index.

**UNVERIFIED.**
- The items' stats against the original's, and how equipped items are applied beyond the existing R10 path.
- What the negative-quantity entries are for.
- The grenade mod's part effects are not applied (as before for grenade files).
