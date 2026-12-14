## 2026-12-14: Continue loads the save's weapons into the loadout and WeaponData
AI-assisted (Claude Code).

**What changed.** A play start with no `--weapon` or `--loadout` (Continue, a double-click start) gives the player the
save's own weapons. Before this, the player started with no weapon.

- **The loadout** (`crate::loadout::save_entries`):
  - Each packed weapon of the save (field 54) is decoded and resolved as decision 2026-12-14-07 does for the menu
    figure, then written as a weapon file's text: definition, balance, manufacturer, parts, prefix, title, and its game
    stage as the level.
  - A weapon in quick slot 1 to 4 asks for that slot; any other goes to the backpack. The inventory screen and the
    held gun read the loadout as before.
  - `LoadoutEntry` can carry its text in memory, and can be marked for the backpack.
- **Which save** (`choose_save_file`): `OW_SAVE_FILE` or the travel's handed-over save, else the save Continue loads:
  the profile's last saved game (setting 116), else the newest. That is the menu figure's choice (decision 2026-12-14-05).
- **The script's save object** (`crate::world::saves`): a loaded `PlayerSaveGame` now has its `WeaponData`. Each
  entry is a `WeaponSaveGameData`: the resolved `WeaponDefinitionData`, including `ManufacturerGradeIndex`, `GameStage`
  and `UniqueId` from the serial, plus the entry's `QuickSlot` and `Mark`. The original's loading unpacks the serials
  into this array, and the script's `ApplyWeaponSaveGameData` reads it. A weapon whose type or balance does not
  resolve is left out.

**Verified, how.** A headless `Sanctuary_P` run with one of the maintainer's saves (`OW_SAVE_FILE`):
- `WeaponData` written for 6 of 6 weapons.
- Loadout: slot 1 a Maliwan sniper, slot 2 a Hyperion pistol, slot 3 a Torgue pistol, slot 4 a Torgue launcher, each
  evaluated with its damage, clip and reload. Two weapons in the backpack; the ammo pools come from the save.
- The inventory model lists 4 equipped and 2 in the backpack.
- `cargo test` for ow-host.

**UNVERIFIED.**
- That every weapon matches the original's stats, and which weapon the game holds after loading (slot 1 here, as
  before).
- Picking another character in the menu does not rebuild the loadout yet: it is built once per process, from the
  save Continue would load.
- Items (shields, grenade mods, class mods, relics) are still not decoded: their serial layout is not read.
