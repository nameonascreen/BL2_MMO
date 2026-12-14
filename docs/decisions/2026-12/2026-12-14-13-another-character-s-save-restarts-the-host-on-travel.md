## 2026-12-14: Another character's save restarts the host on travel
AI-assisted (Claude Code).

**What changed.** The player's weapons, gear and grenade are built once per process from the save Continue would load
(decisions 2026-12-14-11 and -12). When a travel hands over a different save, because another character was picked
in SELECT CHARACTER, the host no longer travels in place carrying the first save's gear. It starts again on the
destination with that save, through the existing fallback (`crate::world::travel::relaunch`), and the new process
builds the weapons and gear from it.

- `crate::loadout::built_from()`: the save the weapons came from (set by `save_entries`).
- `crate::level_load`: a travel whose save is not that file (compared canonically) takes the fallback.

**Verified, how.** Builds; the ow-host tests pass. Not run end to end: the menu's character pick through a travel needs
a windowed run on the maintainer's PC. UNVERIFIED there.

**Known difference.** The restart shows the host's own start-up (a new window) where the original travels in place. A
rebuild of the carried state in place is the better fix and is left for later.
