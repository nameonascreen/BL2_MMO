## 2026-12-06: Merge upstream main into the fork (2026-12-06)

AI-assisted (Claude Code). BL2_MMO fork.

Merged `upstream/main` (zuhuhix/bl2_rebased, 229 commits since merge base 1927c310) into `kismet-runtime`.

What was taken from upstream as-is, superseding fork code:

- `ow-attr` context resolvers (`pending.rs`, `pools.rs`): upstream now ports the skill resolver; the fork's
  skill-resolver `None` rule and non-weapon pool source are dropped.
- `ow-combat` `default_physics.rs` (archetype-less `plan` is now a native no-op upstream, so the fork's archetype
  fallback is gone), `bleed_natives.rs`, `go_down.rs` (SetAnchor and the vehicle lifetime manager moved to
  `l14_respawn_tail`).
- `ow-world` `tree_ticks.rs`: upstream derives node steps by class ancestry; the fork's `inherited_step` is obsolete.

What the fork kept on top of upstream (all fork-host only: `ParityMode::Off` with the fork's host services installed):

- `go_down.rs`: `GetTheLCDHelper` binding and the `world()` fallback to the actor table's WorldInfo.
- `delegate.rs`: the fork's Off delegate reading (`call_off`) now runs only when the new
  `ow_vm::interp::ForkDelegateReading` service is installed (the host installs it in `build_installed`), so
  upstream's delegate tests run on upstream's path.
- `kernel.rs`: the fork's numeric-input binding chained after upstream's `ContextInputGuard`.
- `default_physics.rs`: in a fork host (`SpawnFallbacks` service), `SetCollision` changes `bCollideActors` without
  the attached-component and spatial-collision refusals (re-applies the fork rule upstream's new
  `plan_set_collision` path dropped; without it Sanctuary had 14 bring-up failures). UNVERIFIED against the game.
- `ow-package/src/store.rs` (sensitive): the fork's `extra_roots` field added to upstream's new `preview_clone`.
  No parsing behaviour change.
- `crates/ow-items/src/pools/tests/README.md`: placeholder folder so upstream's `#[path = "../../pools_gaps_tests.rs"]`
  resolves on Linux.

Checks after the merge (host runs, not parity): workspace tests 4905 passed, 4 failed (the 4 known numeric-oracle
failures, unchanged); headless bring-up failures Sanctuary 0, Glacial 0, SouthernShelf 0, Dam 0, Frost 0, Grass 0,
Interlude 0, Ice 1 (same as before the merge); main menu reaches Load Character. Nothing here was checked in the
real game.
