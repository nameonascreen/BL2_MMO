## 2026-12-14: Steam achievements: read, list, overlay page and progress pop-up
AI-assisted (Claude Code).

Follows decision 2026-12-14-17 (`UnlockAchievement`). Four more `OnlineSubsystemSteamworks` natives are bound in
`crate::world::steam_online`, each written from our own reading of the executable (local Ghidra, listings under
ignored `local/`). Each function's comment there describes the behaviour in full. In short:

- `ReadAchievements(LocalUserNum, TitleId, ...)`: false unless Steam is up and `LocalUserNum` is the signed-in
  player. The original asks Steam for the player's stats once, marks `UserStatsReceivedState` in progress, and calls
  the `AchievementReadDelegates` with the title id from Steam's "stats received" callback. The Steam library the
  host ships fetches the stats by itself, so the host marks them read (2) and calls the delegates at once (UNVERIFIED
  timing for the first call).
- `GetAchievements(LocalUserNum, out Achievements, TitleId)`: returns `UserStatsReceivedState`, and fills the list
  when it is 2. With no `AchievementMappings` (the installed configuration declares none) it walks `Achievement_1`,
  `Achievement_2`, ... until Steam has no display name. Each entry has that number as `Id`, Steam's `name` and `desc`
  display attributes, and both "achieved" flags when unlocked. The icon texture the executable makes is left None
  (UNVERIFIED stand-in).
- `ShowAchievementsUI(LocalUserNum)`: opens the Steam overlay's "achievements" page for the player's own Steam id.
- `DisplayAchievementProgress(Id, Progress, Max)`: Steam's `IndicateAchievementProgress` pop-up, under the same
  name `UnlockAchievement` uses. It writes nothing to the account, so it is not behind `steam.achievements`.

`ow-steam` gains `GetAchievementDisplayAttribute` and `IndicateAchievementProgress`.

**Verified, how.** Built and run headless with the Steam stand-in: the four natives are bound (`OW_LIST_UNBOUND`
lists no achievement native), and the world does not halt. Against a real Steam client: not run. UNVERIFIED in the
running game, including whether the game's own scripts reach these on PC.
