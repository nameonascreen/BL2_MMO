## 2026-12-13: Bind the intro's cinematic void natives at world setup

AI-assisted (Claude Code).

**Context.** In a 90 s headless run of Glacial_P's new-game intro, one `SeqAct_ToggleCinematicMode` and one
`SeqAct_Destroy` were not run because a script call failed:
- `WillowPlayerController.OnToggleCinematicMode` reached `WillowHUD.HUDIsClosing` before anything had bound it. The
  status menu binds it as a counted no-op (`crate::inventory::status_menu::NOOP_NATIVES`), but only when the menu
  first opens.
- `WillowAIPawn.OnDestroy` reached the unbound `WillowPawn.EndMeleeOverTime`.

**Decision (BL2_MMO fork; host code only).**
- `world::cinematic::register` binds both natives at world setup as counted void no-ops. The bind skips any native
  with a return value, so no value is invented.
- The bodies are not read. By name only (UNVERIFIED): `HUDIsClosing` tells the HUD's native side its movie is
  closing, and `EndMeleeOverTime` ends a melee-over-time effect, which the host keeps none of.
- The status menu's later bind keeps the first binding, so the counts move to this module. The end report prints
  `cinematic native <name> (not read; counted no-op) xN`, and also `script sounds posted: N` (decision 2026-12-13-07).

**Verified.**
- The same 90 s run has no op left unrun. The report shows `HUDIsClosing` x4 and `EndMeleeOverTime` x1.
- `cargo test -p ow-host` passes.

**Not verified.** What the two natives do in the game.
