## 2026-12-14: Steamworks natives for the front end, sessions, friends and rich presence
AI-assisted (Claude Code).

**What changed.** With Steam signed in (decision 2026-12-14-08), the title screen's script runs to the end and the
main menu opens as the original's does online. The menu lists CONTINUE, NEW GAME, MATCHMAKING, NETWORK OPTIONS, SOCIAL,
SELECT CHARACTER, OPTIONS, EXTRAS, DOWNLOADABLE CONTENT and QUIT. My Party shows the signed-in player's name and level,
and "Invite friend..." slots. Before this, the startup stopped at the first Steamworks native the script reached. Each
native bound here was read first.

**Evidence.** Read locally with Ghidra 12.1.4 in the cloud copy of the workspace (no auto-analysis; listings under
ignored `local/analysis/ghidra2/`). Each exec wrapper (from `OwNativeTables`) was followed to the class virtual it
calls, through the class vtable (`OwVtable`, a local helper). Steam interface slots were matched to the flat API by
their order in the 2012-era interfaces the game links (for example slot 36 of `ISteamFriends` is `SetRichPresence`).
Package data was read with `ow-package` and `tools/ghidra/class_layout.py`; the presence templates are the install's
`Presence.int` and `DefaultEngine.ini`. Each behaviour is written in our words beside its binding:

- `crate::world::steam_online`:
  - `HasLinkConnection`, `IsControllerConnected`, `GetNATType` (`ISteamUser::BIsBehindNAT`), `AutoLogin`.
  - The BL3 upsell check: SHiFT product id, `-OakForceOwnership=true`.
  - `SetOnlineStatus`: the `presence` and `status` rich presence. `status` is the localized template with its
    `%TOKEN%`s filled, as Steam's friends list shows it.
  - `ReadFriendsList`, `GetFriendsList` (each friend's name, state, game and decoded presence), `GetHostStatGuid`.
  - `HasPendingInvitations`.
  - `CanPlayOnline` and `CanCommunicate` return `FPL_Enabled` whatever the argument. This corrects decision
    2026-12-14-08, which tied them to the sign-in, and drops four bindings of functions that are not native in this
    class.
- `crate::world::steam_sessions`: `CreateOnlineGame`, `StartOnlineGame`, `EndOnlineGame`, `DestroyOnlineGame` and
  `UpdateOnlineGame`. Each does the named session's bookkeeping on the owning subsystem's `Sessions`, sets the
  settings' state and open slots and owner, and calls the complete delegates.
- `crate::world::steam_misc`: about 60 small natives.
  - Voice: there is no voice engine, so answered as the original answers without one; `bHasVoice` is "FALSE".
  - Overlay pages through `ActivateGameOverlay*`: Friends, Players, a user's profile, the store.
  - SHiFT pages and flags: no SHiFT, so the calls do nothing and return true, and the flags are false.
  - Natives that return false or an empty string.
  - `UniqueNetIdToInt64`.
- Player controller: `GetDataStoreStringValue` / `SetDataStoreStringValue` for `<Registry:...>` now use the same
  registry as `UIRoot`. The setter used to be a counted no-op, so `HasBeenThroughTitleScreen` and the like were lost.
- `WillowGameViewportClient.IsPCSplitscreenEnabled` (a global flag; its default, false).
- `WillowOnlineGameSettings_DataStore.GetLevel` / `GetPlaythrough`: the first local player's replication info's
  `ExpLevel`, and the controller's `GetCurrentPlaythrough()`.
- `WillowSaveGameManager` profile-write flags: Get/Set/Notify, per player.
  - `AttemptProfileWriteIfNecessary` returns false and says so. The original would start a `profile.bin` write. The
    host does not write the original game's profile until its encoder is checked byte for byte; this is a deliberate
    difference.
- `OW_LIST_UNBOUND=<path prefix>` (a diagnostic) prints declared natives with no implementation (`Vm::unbound_native_keys`, new).

**Verified, how.**
- Headless `--play-script` runs of `Menumap` with the stand-in Steam client: no Steam native stops the title or
  front-end script. The main menu's screenshot shows the online items and the party slot.
- `cargo test` for ow-steam, ow-world and ow-host.
- Not run on the maintainer's PC with real Steam yet (the PC was offline).

**UNVERIFIED.**
- The look of the menu against the original's, item by item.
- Sessions: no Steam lobby or game server is made yet, so nobody can see or join the party. The Steam step is taken to
  complete at once and successfully.
- Friends: the joinable and voice flags read from friends' rich presence; `FriendPlatform` and `ShiftName` (SHiFT).
- Rich presence:
  - The `presence` string's exact text (its URL map part and separators).
  - `UpdateWillowProperties`, which fills the level, playthrough and mission. It stays unbound, so the status is the
    idle line until it is read.
- `IsPCSplitscreenEnabled`'s writer; `OwnsOakUpsell`'s writer; `ShowMessagesUI`'s user.
