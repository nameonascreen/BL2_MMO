## 2026-12-15: The save load applies weapons, items and missions through the game's script

AI-assisted (Claude Code).

`WillowPlayerController.LoadPlayerSaveGame` now runs past the weapons, the items and the missions on a Continue start.
What changed, in the order the load meets it:

1. **`FixupSavedWeapons`** (decision 2026-12-15-06) read the record's struct as `DefinitionData`; the field is
   `WeaponDefinitionData`, so the fixup never changed anything. Fixed.
2. **`ValidateWeaponDefinition` / `ValidateItemDefinition`** (`world/controller.rs`), read in the executable: the
   native checks that the definition (weapon type or item definition) and its balance are set, then the
   manufacturer grade and every part against the balance's lists, with one fixup retry. Ported: the first check
   only; past it the answer is true (a save the game wrote passed the game's own check). UNVERIFIED for hand-edited or
   corrupt saves.
3. **Definitions loaded with what they name** (`world/saves.rs`, `load_references`): each object of a saved weapon's
   definition data is loaded with the objects its own properties name, one level, as the engine loads an object's
   imports with it. `BuildWeaponMaterial` (which never loads) stopped on each part's unloaded `Material`.
4. **Mission tracker natives** (`world/controller.rs`), read in the executable, own words in the code:
   `IsMissionFiltered` (the record's `bFiltered`), `IsMissionBlocked` (`GlobalMissionBlocker` set and not the
   mission, or listed in `BlockedMissions`), `GetActiveMission` (`ActiveMission`), `ToggleMissionFiltered` (flips
   `bFiltered`; its replication and listeners are not ported), `GetObjectiveCount` (the objective's progress in its
   mission's record), `GetMissionDescription` (the mission's summary and description, then the turn-in text or the
   objective sets' overrides by the record's status; which out each override goes to is read from the field names,
   UNVERIFIED), and `MissionObjectiveDefinition.TranslateObjectiveCount` (the rule `ow_mission` already holds).
5. **No doubled weapons** (`inventory/world_items.rs`): with the loadout built from the save, the host no longer gives
   the loadout's weapons to the inventory manager when the manager already holds weapons (the save load gave them).
   Before, every weapon showed twice in the inventory once the script's path worked.

**Verified (host only).** Windowed Sanctuary runs with the maintainer's save copy: the inventory shows 4 equipped
weapons and 2 in the backpack (no doubles), the save's shield, grenade mod, class mod and relic equipped, and backpack
items; the shield bar fills; slot keys still switch the held gun. `cargo test -p ow-host -p ow-world` pass.

**Next stops.** The load now stops in `ApplyAwesomeSkillSaveGameData` (badass ranks: `Skill.AdjustModifiers` meets
`WeaponResourcePoolAttributeContextResolver` on a source that is not a weapon, NotRead). The mission log screen stops
on `GFxTextListContainer.EmptyData` (the text list's natives are not ported). Saving stops at
`WillowPlayerReplicationInfo.GetAllCurrencyOnHand`, as before.
