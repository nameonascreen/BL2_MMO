## 2026-12-12: Item marks: standard by default and the movie's numbering

AI-assisted (Claude Code).

Every item in the inventory and shop lists that was not equipped drew the red trash mark, and the equipped gear slots
did too.

**Two causes, both fixed.**
- The host readied the loadout's weapons and gear with mark 0 (`ServerReadyWeaponFromBackpack` and
  `ServerReadyItemFromBackpack`). `PlayerMark` (Engine) is `PM_Trash` 0, `PM_Standard` 1, `PM_Favorite` 2 (the
  enum's names, read from the package), so they were marked trash, which a shop's "Sell Trash" would sell. They now
  get `PM_Standard`, the mark the script's own `AddBackpackWeaponFromDefinitionData` gives an item
  (`ByteConst(1)`).
- The list rows (`InventoryListPanelGFxObject.SetList`, the host's stand-in) passed `GetMark()` to the movie
  unchanged; the movie's cell takes 0 none, 1 trash, 2 favourite (the earlier lanes' reading of its ActionScript,
  `SetTrashFavoriteMark`). Standard items (1) drew as trash. The stand-in now converts: `PM_Trash` to 1,
  `PM_Favorite` to 2, anything else to 0. The game's native that fills the row is not read: the conversion is the
  host's, UNVERIFIED.

**Seen (host, windowed under xvfb, Sanctuary, the inventory screen).** No trash mark on the storage SMG and shield or
on the equipped gear; the readied pistols report mark 1. `ow-host` inventory tests: 27 passed.
