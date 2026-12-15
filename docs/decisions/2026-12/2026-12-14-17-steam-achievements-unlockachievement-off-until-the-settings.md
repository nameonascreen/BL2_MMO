## 2026-12-14: Steam achievements: UnlockAchievement, off until the settings turn it on
AI-assisted (Claude Code).

**What changed.** `OnlineSubsystemSteamworks.UnlockAchievement(LocalUserNum, AchievementId)` is bound
(`crate::world::steam_online`). The game reaches it from its own script: `SeqAct_UnlockAchievement`,
`Behavior_UnlockAchievement` and the other unlock paths call `WillowPlayerController.ClientUnlockAchievement`, which
calls the online subsystem's player interface.

What the native does, in our words from the executable (read locally with Ghidra; listings under ignored `local/`):

- Nothing, unless Steam is up and `LocalUserNum` is the signed-in player.
- The Steam name is the `AchievementName` of the class's `AchievementMappings` entry whose `Id` is the id. With no
  mappings at all, it is `Achievement_<id>` (the format string is in the executable). The installed configuration
  declares no mappings, so for Borderlands 2 it is `Achievement_<id>`.
- Already unlocked on Steam (`ISteamUserStats::GetAchievement`): nothing more.
- Otherwise `SetAchievement` then `StoreStats`. A failure calls the unlock-complete delegates with false at once. A
  started store leaves them to Steam's "stats stored" callback. The host does not receive that callback yet, so it
  calls them with true at once (UNVERIFIED timing).

`ow-steam` gains `ISteamUserStats` (v013 in the shipped library; this SDK fetches the player's stats itself, so there
is no `RequestCurrentStats`): achievement names, get, set, store. The Steam report line now gives the number of
achievements Steam knows at start-up and the first one's name, which checks the `Achievement_<id>` form on the
maintainer's machine.

**Off by default.** The host writes to the player's Steam account only when its own settings file says
`steam.achievements = true` (`crate::settings`, written into `ow-host-settings.txt` as `false`). The host does not
run the whole game yet: an unlock reached at the wrong moment would be a real, lasting change to the account. With
the setting off, each unlock the game reaches is reported (`steam achievement <id> (<name>): reached, not sent`) and
nothing is sent. Turning it on is the maintainer's call.

**Verified, how.** Synthetic settings tests (the key parses, round-trips and is off by default). A headless run lists
`UnlockAchievement` as bound. No unlock was reached in a run here, and nothing has been sent to a Steam account:
UNVERIFIED in the running game, including that Borderlands 2's Steam names are `Achievement_<id>`.

**Checked later the same day.** The maintainer's Steam start of build `9fbe038d` or later logged "75 achievements
known yet (the first: Achievement_1)" from his Steam client: Borderlands 2's Steam names have the `Achievement_<id>`
form the executable builds. Unlocks themselves stay off and untested.
