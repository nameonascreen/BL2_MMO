## 2026-12-14: Steam status line, matchmaking flag and the menu's Steam submenus
AI-assisted (Claude Code).

**What changed.**
- **The Steam status line.** It is built as the original builds it: Steam's friends list now shows "Level 19 Siren /
  Preparing for 1-12" (one of the maintainer's saves) at the main menu, where it used to show the idle line.
  - `WillowPlayerController.UpdateWillowProperties(out Props, StatusId)` appends four int32 settings, each advertised
    to the online service (`AdvertisementType` 1): 0x10000001 the replication info's `ExpLevel` (only when there is a
    replication info); 0x10000009 the current playthrough + 1; 0x1000000C `GetActiveMissionNumber()` + 1; 0x10000022
    `GetActivePlotCriticalMissionNumber(-1)` + 1.
  - `UpdateWillowContexts(out Contexts)` appends `CHARACTER_CLASS` (id 0), whose value is the replication info's
    `CharacterNameIdDef.XlastCharacterIdOffset`.
  - The executable's own functions behind the two mission numbers were compared with the host's existing
    implementations of those natives (decision 2026-11-19-93's rules): the same scan of the tracker's plot-critical,
    non-DLC missions, and the same fallback.
- **`WillowPlayerController.IsMatchmakingDisabled()`**: `bDisableMatchmaking` in section `[WillowOnlineConfig]` of a
  `DLCManager.ini`, false when the file or key is missing. The install has none: false.
- **Presence templates.** They hold `\n`, which the shared `Object.Localize` refuses (escape handling unread).
  `Localization::raw` (new, ow-world) gives the raw text of one key. The status builder (decision 2026-12-14-09) uses it
  and turns `\n` into a line break.

**Evidence.** Read locally with Ghidra 12.1.4 (listings under ignored `local/analysis/`). Earlier tries could not find
`WillowPlayerController`'s vtable from its name string. It was found as the vtable whose slots from 0x500 match its
parent `GearboxPlayerController`'s (a local helper, `OwDerivedVtables`). Field names come from
`tools/ghidra/class_layout.py`: `MissionDefinition.bPlotCritical` / `DlcExpansion` / `MissionNumber`, and
`PlayerNameIdentifierDefinition.XlastCharacterIdOffset`.

**Verified, how.**
- Headless `Menumap` runs with the stand-in Steam client, with no Steam native unbound on the way:
  - The log shows the presence string `?sid=1?c0=2?p0=19?p1=1?p2=12` and the status text above.
  - The menu's MATCHMAKING opens QUICK MATCH, MATCH BROWSER and PREVIOUS MENU.
  - SOCIAL opens FRIENDS, SHiFT SEARCH, RECENTLY MET, INVITATIONS, IDENTITY, BLOCKED and PREVIOUS MENU, as in the
    original's 2019+ menus.
- `cargo test` for the touched crates.

**UNVERIFIED.**
- The status as Steam shows it (line break or literal `\n`), and the presence string's exact text.
- Where a player's `DLCManager.ini` would live.
- QUICK MATCH and MATCH BROWSER do not find games: there is no Steam lobby or server search yet.
- SOCIAL's pages open SHiFT's overlay in the original; the host has no SHiFT, so they do nothing.
