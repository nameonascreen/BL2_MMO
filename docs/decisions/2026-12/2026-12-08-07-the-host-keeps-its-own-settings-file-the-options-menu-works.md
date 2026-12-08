## 2026-12-08: The host keeps its own settings file; the options menu works as the original

AI-assisted (Claude Code). BL2_MMO fork.

The maintainer's ruling (2026-12-08), on the question lanes V5-DOF and V5-AA raised (whether the host may read the
player's own system settings for the depth of field, ambient occlusion and FXAA switches):

- **The host reads and writes its own settings file**, in its own folder, never the game's. The player's own game
  configuration is not read or written: the guard test `off_url_and_config_have_no_readers_in_source`
  (`crates/ow-cli/src/cmd/after_login_census.rs`) stays as it is, and the host's file must not use the game's file
  names, folder or format names the guard looks for.
- **The game's normal options menu must work one to one with the original**: every option the original menu offers
  is there, behaves as it does in the game (its values, ranges, defaults and side effects), and the host applies it
  and keeps it in its own settings file. Defaults the original takes from the install's shipped configuration are
  recorded as findings and seeded into the host's own file; how each was found is written down, and what is not
  proven stays UNVERIFIED.
- Until that lands, the switches stay as the lanes left them: the packages decide (on Sanctuary, depth of field and
  ambient occlusion on; FXAA on as the host default).

What is verified: nothing yet; this records the decision, not an implementation. The options menu's behaviour is
menu work, so per `AGENTS.md` it is re-observed in the real game before it counts as matched.

Follow-up: a lane (V7-OPTIONS in `docs/fork/VISUAL_PARITY_PLAN.md`'s queue) builds the settings file and the options
menu's wiring.
