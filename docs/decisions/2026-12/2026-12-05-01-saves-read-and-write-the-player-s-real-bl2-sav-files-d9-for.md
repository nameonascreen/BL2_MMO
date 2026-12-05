## 2026-12-05: Saves read and write the player's real BL2 .sav files (D9 for the fork)

AI-assisted (Claude Code). BL2_MMO fork (not upstream ReBased).

- **Maintainer decision (chat, 2026-12-04):** "saves should read/write real bl2 saves." This settles D9 (the on-disk
  save format) for the fork: the host reads and writes the player's own PC `.sav` files, in place. Upstream's D9 is
  untouched.
- **The format** (`crates/ow-save/src/sav.rs`, `proto.rs`): a SHA-1 of the rest; a big-endian length and an LZO1X
  stream; inside, a big-endian length, `WSG`, then little-endian version 2, the CRC-32 of the message and its length;
  a Huffman layer (the tree depth first, most significant bit first, then the codes); the message is protobuf. Every
  layer was checked on the maintainer's own two saves, which stay under ignored `local/` (no save, value or listing is
  in the repository): the hash and CRC match, and the decoded message re-encodes to the same bytes (the ignored test
  `real_saves`, run with `OW_SAVE_DIR`). Writing builds every layer again (its own Huffman tree; an LZO1X stream of
  literal runs only, which does not compress); a written file reads back to the same message (tested). Whether the
  real game loads a file written this way is **UNVERIFIED** until the maintainer tries one.
- **What the fields mean** (`ow_save::model`), each by what its value shows in both saves: 1 the class path, 2 level,
  3 experience, 7 playthroughs completed, 19.1 the player's name for the character, 20 the save id (the file name's
  number), 26 the last saved date. 25 (play time) and 17 (last station) are UNVERIFIED readings. Every other field is
  kept and written back as it was.
- **The game's save manager** (`crates/ow-host/src/world/saves.rs`, following NATIVE_SAVE_LOAD.md's implementer
  checklist): `GetWillowSaveGameManager` gives a real manager; the list (`GetSaveGameList`,
  `Begin/EndGetSaveGameDataFromList`, `SortResults`), the load (`Begin/EndLoadGame`, `AsyncResult` for `GetResult`,
  the controller's cache), the write (`SaveGame`: the loaded message with the checked fields set; a `.owbak` copy before
  the first overwrite in a run; the written file read back, and the copy put back if it does not give the message
  back). Not loaded yet: skills, items, weapons, missions and the rest of a character's progress.
- **Seen in headless runs** (the maintainer's saves copied to `local/saves`): the Load Character lobby lists both
  characters with the game's own layout and the "Create New" rows; a save whose class the host cannot load (a DLC
  class: the host scans `CookedPCConsole` only, not `<game>\DLC`) gets the game's own "Unloadable Save Data" dialog.
  Not seen: Up / Down moving the lobby's selection (the key reaches the lobby's handler; the selection does not move
  yet), and a loaded save carried into a map.
- **Changes beside the saves:** the wrapper SWF routes the movie's own `ExternalInterface.call` through stored
  arguments read by path (no movie clip is converted whole, and an object argument reaches script as a wrapper); an
  `ext*` call raised again while its own handler runs is dropped and counted (UNVERIFIED stand-in for synchronous
  delivery); a new movie's first `ext*` calls wait until after the script's `Start`; `Object.Localize` keeps the inner
  quotes of an unquoted value (the menus' HTML texts); `OW_VM_TRACE=<text>` traces script calls; the menu's character
  stand-in takes the spawn placement fallback; stand-ins for the travel station lookup, mission list and status,
  `InitializeWorldMissionState` (empty saved list only), `SetActiveMission`, DLC entitlement (installed taken as owned)
  and a few no-ops (LCD panel, DLC gateway stations).
- **Tests:** `ow-save` 8 passed (codec, model) plus the ignored real-save test (passed locally on both saves);
  `ow-host` and `ow-ui` pass; workspace 4,260 passed, 4 failed (the known `ow-core` / `ow-attr` number-oracle tests).
