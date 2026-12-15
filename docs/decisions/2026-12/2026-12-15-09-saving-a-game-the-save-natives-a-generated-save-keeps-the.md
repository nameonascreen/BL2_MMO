## 2026-12-15: Saving a game: the save natives, a generated save keeps the file's unmodelled fields, quit to the title screen
AI-assisted (Claude Code).

**Context.** The pause menu's Save and Quit runs `WillowPlayerController.SaveGame`, which calls
`GeneratePlayerSaveGame`: a new `PlayerSaveGame`, filled by about twenty `Save...SaveGameData` functions, then handed to
`WillowSaveGameManager.SaveGame`. The run stopped at the first unbound native, so nothing was ever saved, and the quit
never reached the title screen.

**Decision.** Bind the natives on that path, each read in the executable (own words in the code; raw output stays under
`local/analysis/`), and make the writer safe for a generated save.

- `WillowPlayerReplicationInfo.GetAllCurrencyOnHand(out Values[13])`: each currency's amount, in order. The host keeps no
  golden-key count on the replication info, so that entry keeps what the array held (the save's own count).
- `WillowPlayerController.GetLocalActiveMissionNumber(optional PlaythroughIndex)`: the rule NATIVE_SAVE_LOAD.md records.
  The tracked mission's objective dependency is not checked. The number only fills a save label.
- `WillowSaveGameManager.GetCurrentSaveDateString()`: `YYYYMMDDhhmmss`. The game formats local time; the host formats
  UTC. Local time needs an `unsafe` operating-system call, and the workspace forbids that outside the FFI crates. Where
  that call should live is the maintainer's call. Until then the label is off by the time-zone offset.
- `PlayerSkillTree.SaveSkillSaveGameData(SaveGame)`: one entry per skill record (definition, grade), appended.
- `ResourcePoolManager.AllResourcePools` (iterator, the manager's 16 slots in order) and
  `ResourcePool.WasCreatedAndNotModified` (the pool's `bCreatedAndNotModified`; the client-only clear is not modelled).
- `WillowPlayerController.SaveStatsSaveGameData`: the host's stats object is not serialized (the archive format is not
  ported). The case is counted, and the file keeps its own `StatsData`.
- `SaveDLCExpansionData`: copies the controller's entries.
- `AttemptPostSaveGameCreateFixup`, which:
  - raises the level, experience, backpack and bank sizes to the loaded values;
  - clamps the 13 currencies to the game's caps (99,999,999 / 500 / 999);
  - recomputes `GeneralSkillPoints`.
- `WillowBaseStats.ReportDirtyStats`: a statistics submit to Gearbox's online service. The host sends nothing, the same
  answer as ruling R3's other submits.
- `WillowPlayerController.Set/GetWaitingForStorageSelection(Failure)`: two flags per local player.
- `PlayerController.ClientTravel(URL, ...)`: a travel request to the URL's map. A URL with no map part (the quit sends
  `?closed`) goes to the default map `MenuMap` (the install's `[URL] Map`), as a closed connection does in stock UE3.
- The save field 36, `BlackMarketUpgrades` (packed varints, read in the maintainer's save), is loaded into the save
  object and written back. Without it the controller's black-market levels were empty, so every ammo pool's upgrade
  level read 0, and a save wrote upgrade level 0 and capped ammo.
- **Writer.** `SaveGame` with an object that was not loaded from the file (every generated save) now starts from the
  message of the file it overwrites, so every unmodelled field is kept as it was. A list or record the host's natives
  left empty (skills, resources, missions, stations, black market, inventory slots) keeps the file's own, and so does a
  field that the load of that file could not take whole (for example a DLC mission whose definition this install does
  not load). Without this, the first save dropped such missions and zeroed the ammo upgrade levels. The `.owbak` backup
  and the read-back check are unchanged.

**Verified, host only.** Windowed runs on a copy of the maintainer's save:
- Save and Quit runs with no VM error, writes the file, then loads `MenuMap` in the process and shows the title screen.
- A save with no play in between differs from the original only in `LastSavedDate` (a field-by-field comparison of the
  decoded messages).
- `cargo test -p ow-host -p ow-save`: green, including a new test of the date arithmetic (synthetic instants).

**UNVERIFIED.** Every rule above against the running game. In particular:
- UTC for the date label;
- the objective dependency skipped in `GetLocalActiveMissionNumber`;
- stats not saved;
- which screen the real game shows after a quit (the title's "Press any key" here).

Progress made in this session on a field the load took only in part (missions with an unloaded DLC definition) is not
saved: the file's list is kept whole.
