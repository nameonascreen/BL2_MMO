## 2026-12-12: The HUD shows the level and the XP bar

AI-assisted (Claude Code).

The HUD's XP bar showed "LV" with no number: the fork's HUD driver (`crate::hud`, a stand-in for the movie's natives
`WillowHUDGFxMovie.UpdateLevel` and `UpdateXP`, not read) did not drive them.

**What changed.** The driver writes the level, zero-padded to two digits, to `p1.levelClassMod.level`, and puts
`p1.xpbar` on frame N for N percent through the level, 1 to 100 (both read live earlier: HUD_PARITY.md and decision
2026-09-26-03). The level is the player pawn's `PlayerReplicationInfo.ExpLevel` (the rule of
`WillowPlayerPawn.GetExpLevel`, NATIVE_RESOURCE_POOL_GAPS.md section 4.1), else the pawn's own `ExpLevel`; the
fraction is the controller's `ExpPool` as (current - min) / (max - min). UNVERIFIED against the game's natives.

**Seen (host, windowed under xvfb, Sanctuary).** "LV 01" beside the empty XP bar at level 1. `ow-host` hud tests:
18 passed, one new.
