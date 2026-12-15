## 2026-12-14: Weapon names on the item card from the game's own name builder
AI-assisted (Claude Code).

**What changed.** The inventory card's title for a weapon built from the save (decisions 2026-12-14-11 and -12) is
now the name the game's script gives it, not the weapon type's name.

- `crate::loadout::weapon_name` runs the script function `WillowWeapon.GenerateHumanReadableNameFromDefinitionParts`
  on the weapon's definition data with the arguments `(False, True, True)`, which is what the card's own path passes
  (`GetShortHumanReadableName` calls `GetInventoryCardString(False, True, True)`, which calls the builder with its
  three flags). That means no manufacturer name, then the model name, the prefix and the title.
- The three flags are optional parameters of the builder. Called with the definition data alone they are all False
  and the builder returns an empty string; that was the cause of the empty names while this was being written.
- `inventory::model::Item` gains `name`, which the card's title uses when it is set. The save's Prefix and Title
  parts are now part of the item's parts.
- `inventory::natives::name_natives` binds the builder's two natives, in the world's VM and in the loadout's own VM:
  - `ManufacturerDefinition.GetManufacturerGradeDisplayName`: the `DisplayName` of `Grades[grade]`, or past the end
    the text "<object name> INVALID <grade>", from our own reading of the executable. The card's path never calls
    it (no manufacturer).
  - `WillowInventoryPartDefinition.GetRarityLevel`: unchanged stand-in (the part's `Rarity` term), UNVERIFIED.

**Verified, how.** A headless Sanctuary run on the maintainer's save gives, for the six weapons: "Waka Deee!",
"Crammed Unkempt Harold", "Energizing Lady Fist", "Sublime Snider", "Filled Law" and one with the title text the
installed game data carries. These have the shape of BL2's card names (prefix, then title). Not compared on screen
against the running game: UNVERIFIED there. Items (shields, grenade mods) still show their type's name.
