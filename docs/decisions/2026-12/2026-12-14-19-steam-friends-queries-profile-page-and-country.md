## 2026-12-14: Steam friends queries, profile page and country
AI-assisted (Claude Code).

Six more `OnlineSubsystemSteamworks` natives, bound in `crate::world::steam_misc` from our own reading of the
executable (local Ghidra, listings under ignored `local/`). Each function's comment there gives the rule:

- `IsFriend(LocalUserNum, PlayerId)`: Steam's friend relationship is "friend" (3), for the signed-in player only.
  An id with the top bit of its high half set takes the executable's SHiFT friend path. The host has no SHiFT
  service, so that is false (UNVERIFIED stand-in).
- `AreAnyFriends(LocalUserNum, out Query)`: sets `bIsFriend` on each queried entry that is a friend. Its return
  value is not set by the executable for a non-empty query; true here (UNVERIFIED).
- `UniqueNetIdToPlayerName(PlayerId)`: Steam's persona name for the id.
- `Int64ToUniqueNetId(String, out NetId)`: false for an empty string, else the C library's `_wtoi64` reading.
- `ShowProfileUI(LocalUserNum, SubURL, PlayerId)`: the overlay's browser at
  `http://steamcommunity.com/profiles/<id>/` (the player's own id for a zero id), with the sub-URL added only when
  each of its characters is in the executable's allowed set.
- `GetCountryString()`: Steam's IP country code.

`ow-steam` gains `GetIPCountry`, `GetFriendRelationship`, a persona name for any id, and
`ActivateGameOverlayToWebPage`.

**Verified, how.** Synthetic tests for the `_wtoi64` reading and the sub-URL filter. A headless run with the Steam
stand-in: 55 Steamworks natives left unbound (61 before), the world does not halt. Against a real Steam client: not
run, UNVERIFIED.
