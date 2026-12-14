## 2026-12-14: The front end loads the last saved game from the player's profile

AI-assisted (Claude Code).

The maintainer's screenshot of the original's main menu shows CONTINUE at the top, and the party slot shows the
player's level and class icon. Ours showed neither. The menu list is the game's own script
(`WillowScrollingListDataProviderFrontEnd.Populate`, run in the VM); it adds CONTINUE only when the controller's
`GetCachedSaveGame()` holds a save with a `SaveGameId` other than -1. Nothing in the host ever loaded one at start.

The script chain (own words, from `research`-style disassembly kept under ignored `local/analysis/`):
`FrontendGFxMovie.Start` → `DoStartupDeviceSelection` → … → `StartupDeviceSelectionComplete` →
`CheckSaveGamesAvailable` → `StartupLoadLastSaveGame`. That last one sets the `OnLoadLastSaveGameComplete` delegate
and calls `NotifyInitialDeviceSelectionComplete`, a script function (not a native: it has a body and is not in the
executable's native registration tables), which calls `LoadLastSavedSaveGame` → `ConditionalLoadDefaultSaveGame`. That reads profile setting **116** (`WPS_LastSavedId`,
written by `WriteLastSavedId`), names the file through `GetSaveGameNameFromid`, and loads it with `LoadGame`.
`FinishSaveGameLoad` then caches the save and publishes it to the player's replication info, and
`OnLoadLastSaveGame` fires the delegate.

What changed:

- `ow_save::sav::read_profile` reads the player's `profile.bin` (read only; it is never written). The outer layers are
  a `.sav`'s: the SHA-1, a big-endian length, then LZO. Inside is a big-endian count, then records of owner byte, id,
  type byte, value and a trailing byte. Values are big-endian: int and float 4 bytes, byte 1, string and blob
  length-prefixed. Structural check: on the maintainer's profile the 68 records use the 2307-byte block exactly, and
  setting 116 reads 6, which is the file id of the save the original's menu shows (the Siren). Types 2, 3, 5 and 7 did
  not occur; their sizes are UE3's and UNVERIFIED here. Synthetic test: `an_invented_profile_reads_and_a_short_count_is_refused`.
- `menu::options` seeds the run's profile with the file's int, byte, float and string values, except the settings the
  host's own settings file keeps. Blobs and 64-bit values are skipped and counted.
- The getter the front end calls is `GetHasSaveGamesAvailable`. The host had bound `HasSaveGamesAvailable`, which is
  not a function of the class, so the getter answered false.
- Nothing else was needed: with the profile read and the getter answering, the game's own script chain runs to the
  end. A host binding over `NotifyInitialDeviceSelectionComplete` was tried first on the assumption that it was
  native; it was removed once the function was found to be script, so the VM runs the game's own body.

Checked in a window run on the install with copies of the maintainer's saves: the main menu shows CONTINUE, and the
party slot shows the character's name, Siren icon and level 19.

Still different from the original, and not changed here: the party slot shows the character's name where the
original shows the Steam persona name; the menu figure does not wear the save's head and skin; MATCHMAKING and SOCIAL
need the online state.
