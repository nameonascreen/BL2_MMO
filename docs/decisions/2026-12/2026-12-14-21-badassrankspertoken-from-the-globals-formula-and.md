## 2026-12-14: BadassRanksPerToken from the globals' formula, and TryUpdateProfileCounts
AI-assisted (Claude Code).

**The bug.** The maintainer's front-end session logged the options screen's key handler and a menu click callback
both stopping at the VM's step limit, with "badass ranks per token asked" answered 377,254 times. The host's
stand-in for `WillowPlayerController.BadassRanksPerToken` answered 0 for every token count. `SetupBadassInfo` (run
when the options screen closes) searches upward for the first token count whose rank exceeds the player's rank, so
with every answer 0 the search never ended.

**What changed** (`crate::menu::options`), each from our own reading of the executable (local Ghidra, listings under
ignored `local/`):

- `BadassRanksPerToken(Tokens)`: 0 for no tokens. Otherwise the native puts the token count in global attribute slot
  1 (the slot `GlobalAttributeValueResolver` reads), then evaluates the globals definition's `BadassRanksForToken`
  against the first local player, truncated. The host does the same with its attribute system, as
  `GetExpPointsRequiredForLevel` does with slot 0. The property name is fitted to the offset the executable reads
  (the one globals property of that name), UNVERIFIED.
- `TryUpdateProfileCounts()`, reached by the same close and unbound until now, which left the options screen open
  on Escape. It compares counts kept in the player's profile with ones kept per save slot, copies the newer over and
  returns true. Without that profile data it returns false and changes nothing. The host keeps none, so false
  (UNVERIFIED stand-in).

**Verified, how.** Headless front-end runs on the maintainer's save, driving main menu → Options → Escape: Escape
closes the options screen, `SetupBadassInfo` runs to its end after two `BadassRanksPerToken` calls, and nothing hits
the step limit. With the profile's 332 earned tokens the formula gave 34,518 ranks for token 332 and 34,705 for
token 333 (a temporary trace, removed), which have the shape of the game's badass rank curve. Not compared with the
running game: UNVERIFIED there.
