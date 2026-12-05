## 2026-12-05: Merge with upstream main; the README matches upstream again

AI-assisted (Claude Code). BL2_MMO fork.

**What.** `upstream/main` (zuhuHix/bl2_rebased, at 1927c310, 243 commits since the last merge base) is merged into
the fork's `kismet-runtime`. The README is upstream's again: the fork banner is removed, at the maintainer's request.
The fork's changes stay described in `docs/fork/FORK_NOTES.md`.

**Conflicts (5 files) and how they were resolved:**
- `crates/ow-combat/src/hit/pools.rs`, `crates/ow-combat/src/run/tests.rs`: upstream now allows one resource twice in
  `ApplyCharacterClassStartingValues`, with `CreatePool`'s flag false and a record
  (`NATIVE_RESOURCE_POOL_GAPS.md` sections 2.3 to 2.5). That is the behaviour of the fork's decision 2026-12-05-04, so
  upstream's code and tests are taken, and that decision is superseded by upstream's.
- `crates/ow-world/src/pools.rs`: upstream no longer refuses an unread "current value changed" pool hook. Upstream's
  version is taken; the fork's per-class exemption service (`ExtraEmptyHooks`) and its registration in
  `crates/ow-host/src/world/saves.rs` are removed (decision 2026-12-05-03 named it).
- `crates/ow-attr/src/context_resolvers/pending.rs`: upstream split the skill resolver into `skill_resolve` and added a
  read-only path. Upstream's structure is kept, and `skill_resolve` gives the fork's answer (None for every source,
  decision 2026-12-05-08).
- `crates/ow-attr/src/context_resolvers/pools.rs`: upstream added an explicit refusal for a source that is not a
  weapon. The fork's rule (such a source uses the primary hand's resource) replaces that refusal; the rest is
  upstream's.

**Checked after the merge** (headless, this workspace):
- `cargo build --workspace` is clean; `cargo test --workspace` gives 4,508 passed and 4 failed (the same four
  number-oracle tests as before the merge).
- Save0006 in PandoraPark_P: level 19, 43 missions, 110 bring-up failures (unchanged).
- Save0007 in Grass_Cliffs_P: level 40, 36 skill points, 94 missions, 75 failures.
- The lobby flow travels on Continue, and the game's backup decodes byte-identical to the original.
- The H4 walk passes: 3,562.2 uu, no start-solid tick.

`ctest` and `tools/verify_packages.py` were not run (no C++ build in this workspace).

**After the merge: the menu movies in the window.** Reported by the maintainer: `--map Menumap --play` in a window
showed no movies and no main menu. The log said `UI_Frontend_Legal.FrontEnd_Legal not loaded (no device)`: the
front end starts its first movie while the world loads, and the window (whose device the movies draw with) opens only
after the load. `GFxMoviePlayer.Start` without a device now keeps the start pending and answers true; the first tick
that has the window's device loads it (`crates/ow-host/src/world/movies.rs`); `Close` drops a pending start. Seen under
a virtual display with software Vulkan: the legal movie waits, then plays. Headless runs, which have their device from
the start, are unchanged (the lobby flow still travels on Continue).
