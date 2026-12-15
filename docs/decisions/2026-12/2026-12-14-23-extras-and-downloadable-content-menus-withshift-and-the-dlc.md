## 2026-12-14: Extras and Downloadable Content menus: WithShift and the DLC list read
AI-assisted (Claude Code).

A headless sweep of the main menu's entries (each opened on the maintainer's save) found two that stopped on
unbound natives. Each native is written from our own reading of the executable (local Ghidra, listings under
ignored `local/`):

- **Extras** opened with no items: its list builder stopped at `SparkInterfaceImpl.WithShift()`. The native is a
  shared stub that returns 1, so the host answers true (`crate::world::movies`). Extras now lists SHiFT,
  Achievements, Credits, Player Loyalty Rewards and Previous Menu.
- **Downloadable Content** stayed empty: `extOnMarketPlacePanelLoad` stopped at
  `OnlineSubsystemSteamworks.ReadDownloadableContentList(byte,int)` (`crate::world::steam_misc`). For the signed-in
  player, the executable returns false at once if a read is already in progress. Otherwise it starts an online
  request to the store's offer service and returns true when that starts. When the request cannot start (or for
  another player) it marks `DLCListCache.ReadState` failed, calls `DLCListCache.ReadCompleteDelegates` with false
  and returns false. The host has no such service, so it always takes that failure path (UNVERIFIED stand-in).
  `GetDownloadableContentList` fills its list only after a completed read, so here it answers its return type's
  zero. The screen now shows the game's own "Unable to enumerate the Downloadable Content offerings" dialog.

**Open.** The marketplace header shows the PlayStation Store art and the tooltips show gamepad letters. The script
passes "platform is PS3" as false (the host's platform is PC, entry 0 of `EGBXPlatform`: PC, 360, PS3), so where
the art comes from was not traced: UNVERIFIED, left as it is.

**Verified, how.** Headless front-end runs on the maintainer's save, screenshots of both screens; New Game,
Matchmaking, Network Options, Social, Select Character and Options open with no script stop. `ow-host` library
tests pass.
