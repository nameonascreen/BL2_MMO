## 2026-12-14: Steam support through the Steamworks redistributable
AI-assisted (Claude Code).

**What changed.** The host signs in to Steam the way the original game does, and the game's own
`OnlineSubsystemSteamworks` script runs against it. The maintainer approved the dependency in chat on 2026-12-14
(`THIRD_PARTY.md`, "Steamworks redistributable").

- **`crates/ow-steam`** (new, no dependencies): loads `steam_api64.dll` / `libsteam_api.so` at run time and calls the
  flat Steamworks API. It sets `SteamAppId`/`SteamGameId` to the original game's id (49520) and starts the API. It reads
  the sign-in state, Steam ID, persona name and state, the friends list and app ownership. It opens the overlay, sets
  rich presence and runs the callbacks. `SteamAPI_RestartAppIfNecessary` is not called, because it would start the
  original executable.
- **`ow_host::steam`**: one client per run. It looks for the DLL in `OW_STEAM_DIR`, then next to the exe, and refuses an
  account that does not own 49520 (AGENTS.md rule 11). `Play` without it stops with exit code 4 and says why, as the
  original does not start without Steam. `OW_STEAM_STAND_IN=<name>` is a stand-in client for headless tests only.
- **`world::steam_online`**:
  - Install: an `OnlineSubsystemSteamworks` object and an `OnlineGameInterfaceSteamworks` object are made from their
    class defaults. The subsystem's login fields are filled from the client: `LoggedInStatus` 2, `LoggedInPlayerNum` 0,
    `LoggedInPlayerName`, `LoggedInPlayerId` and `bHasSteamworksAccount`. The script setters of `Engine.OnlineSubsystem`
    (`SetPlayerInterface` and the rest) are called with the subsystem itself, the game interface goes in through
    `SetGameInterface`, and the result goes in the engine's `OnlineSubsystem` slot.
  - Natives bound: `OnlineGameInterfaceSteamworks.GetGameSettings`, and the six privilege queries (`CanPlayOnline`
    and the rest). The privilege queries answer `FPL_Enabled` when signed in and `FPL_Disabled` otherwise.
- **`OnlineSubsystemSteamworks.GetLoginStatus`** (`ow_world::world::online`) also accepts an int argument and keeps its
  low byte. `WillowPlayerController.GetLoginStatus` passes `GetMyControllerId()` (an int) with no cast in the bytecode,
  and a byte parameter keeps the low byte. Refusing the int hung the title screen when the game ran signed in to
  Steam (the maintainer's log, 2026-12-14).
- **Launching from Steam** (`launch::steam_front`): with the game's Steam Launch Options set to
  `"<this exe>" %command%`, Steam starts this program in front of the original. It asks, in a Yes/No/Cancel box, which
  game to play. The original is started with Steam's arguments and waited for; this project is started on the same
  install. The original game's files are not touched.

**Evidence.** Read locally with Ghidra 12.1.4 (listings under ignored `local/analysis/`) and `ow-package`. In our words:

- The Steamworks subsystem's `Init` native fetches the Steam interfaces (utils, user, friends, remote storage, user
  stats, apps, screenshots, networking, matchmaking). It falls back to offline when any is missing, makes
  `CachedGameInt` and registers its callbacks.
- `GetGameSettings(name)`, with Steam: the owning subsystem's `Sessions` entry whose `SessionName` matches, then that
  entry's `GameSettings`, else none. Without Steam: the interface's own `GameSettings` field. Bound with the first rule.
- `DefaultEngine.ini` names `OnlineSubsystemSteamworks.OnlineSubsystemSteamworks` as the default online subsystem.
- `GetPlayerNickname` is script and returns `LoggedInPlayerName`.

**Verified, how.**
- Unit tests: ow-steam 2, the `GetLoginStatus` int argument and the Steam-launch detection (invented paths, AGENTS.md
  rule 9).
- The host with the stand-in client: bring-up installs the subsystem and reports the eight interfaces set. It reaches
  the title screen with no unbound native on that path and, after the fix, gets past "Press any key" to the menu world.
- On the maintainer's PC with the real DLL: the log shows the persona name, sign-in and 45 friends read, and the
  install found through Steam.

**UNVERIFIED.**
- The main menu showing the persona name in the party slot and MATCHMAKING/SOCIAL in place of "Find Games", compared
  with the original.
- Every Steamworks native not listed above: friends reading, sessions, matchmaking, achievements, stats, voice and
  networking. They stay unbound and are reported when the script reaches them.
- The privilege answers: modelled on the signed-in state, not read from the natives.
- The launch box: written for Steam's `%command%` substitution, not yet run from Steam.
