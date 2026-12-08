## 2026-12-08: Port upstream audio, door and level collision, and mouse-look fallback

AI-assisted (Claude Code). BL2_MMO fork.

Lane R2-UPSTREAM. The coordinator decided not to merge upstream BL2_ReBased (`upstream/main`, 346 commits past the
merge base `2a42d316`) whole: upstream built many of the fork's systems again with different code. This lane ports
the upstream features the fork lacked and keeps the fork's implementation wherever both exist. Upstream is the same
project under the same MIT licence; each ported commit is credited by hash below. Upstream's code was AI-assisted
there (Antigravity / Gemini 4 Neon, per its file headers, kept in the ported files). Tools line: bl-sdk live reads
and REA are not installed on this machine; neither was used, and nothing was substituted for them.

### Ported

- **Audio, upstream 17926883 (A1), cbbcb7d7 (A2), 626b2b8d (F3): fully, by cherry-pick.** `ow-assets` `wwise.rs`
  (the clean-room `.pck`/`.bnk` v62 reader, std and `ow-core` only), `ow-host` `audio.rs` (ww2ogg + lewton decode,
  mixer, cpal output that degrades to silent with no device) and `audio/cues.rs` (the cue catalog, per-weapon
  `SwitchCntr`-filtered routing, `PlayAudioBridge`), with their tests. Upstream's decision files for these commits
  are not copied (this file replaces them; read them with `git show 17926883 cbbcb7d7 626b2b8d`).
- **Audio wiring, upstream bb3302bb (A3): adapted by hand.** Upstream's bridge read upstream's `sim::Snapshot`
  (its loadout HUD, arms action, door and world cues, Phaselock orb). The fork's snapshot has none of these, so the
  bridge now reads an `AudioFrame` (`audio/cues.rs`, marked R2-UPSTREAM) that the fork's `PlayDrawer` fills from
  its snapshot: the view (footsteps, jumps, landings), this frame's shot, the doors' cues, and the held weapon's
  family and manufacturer read from the `--weapon` file's definition name (`WeaponAudioHud::from_definition`, a name
  match, UNVERIFIED). Local stand-ins replace upstream's `WeaponFamily`, `ArmsAction`, `DoorAudioCue`,
  `WorldAudioCue` and `LoadoutHudView` types. Arms actions, world cues (chests, pickups, vendors) and Phaselock
  never fire in the fork yet: nothing in the fork's host produces them. Upstream's `PlayDrawer` integration test is
  replaced by one on `AudioFrame::from_snapshot`; the ignored real-install test drops its upstream-loadout block.
- **Door collision, from upstream ec355c99 (I1): partly.** Taken: the collision-source toggle on `CollisionWorld`
  (`set_source_enabled`, `is_source_enabled`, `disabled_source_count`; `&mut self` and a `DetSet` here instead of
  upstream's lock, and checked before the fork's V6 masks) with upstream's test. New `ow-host/src/doors.rs`
  (`MoverCollision`): each mover placement's brushes (tagged by placement ordinal) are switched off while the world's
  read-back puts its actor more than 1 uu or about one degree from its first read pose, and on again at rest; a
  switch gives an Open or Close cue to the audio. Not taken: upstream's door finding by mesh name and bounds, its
  easing, its GPU transform path and its `[E]` prompt, because the fork already opens doors the game's way (E runs
  the game's `WillowPlayerController.Use`, `world/touch.rs`; the Matinee moves InterpActors; `draw/movers.rs` draws
  them; `overlay::use_prompt` is the prompt). UNVERIFIED: the engine moves an InterpActor's collision with it; the
  toggle is a host simplification, and a moving platform loses its collision while away from its start pose.
- **Level collision, from upstream e63c5147 (F1): partly.** Checked against the fork first: the fork's V6-MESHCOLL
  already gives body-less and empty-hull meshes their triangle collision, and the fork already has terrain and BSP
  collision, so upstream's floor collision is not taken. What the fork lacked: a level hidden at start (on
  Sanctuary, `Sanctuary_Outer`, which the fork already does not draw) still blocked the pawn. Upstream excluded
  `Sanctuary_Outer` by name; here `doors::LevelCollision` switches off the placements of every level the fork's
  start visibility hides, and with a world a dynamic level's collision follows the same streaming decision the
  drawer makes (a `Streamer` of the sim's own on the world's Kismet requests and the pawn's eye). Terrain and BSP
  brushes carry no placement tag and are not switched. UNVERIFIED.
- **Mouse-look fallback, upstream 82a2c6ab: fully, by hand.** `app/cursor.rs` (upstream's `CursorFallback` and its
  tests, moved to a submodule), its wiring in `app.rs`, and in `InputCollector` the right-button drag-look and
  arrow-key look with `take_with_dt`. The fork's arrows had no other use in play; a press is ignored while a UI movie
  is shown (the movies get the arrow keys). Upstream's vendor-UI latches on the arrows are not taken (the fork has no
  host vendor UI). Thresholds are upstream's host choices, UNVERIFIED.

### Not ported

- **Chests, loot beams and vending machines, upstream 5b4bb28d (I2).** Upstream's `loot.rs` and `vendors.rs` are a
  host stand-in gameplay layer built on upstream's rolled loadout (`loadout.rs`, G3), its VFX renderer (`vfx.rs`,
  G2) and its view model (`viewmodel.rs`, G4), none of which the fork has; the fork's weapon and view model are its
  own (`weapon/`, out of this lane's bounds). The fork's path for chests and vending machines is the game's own: E
  uses the touched `IUsable` object and its behaviors run in the world. Porting I2 would mean porting G2 to G4 as a
  second weapon system.
- **FOV and Phaselock, upstream dbc32426 (F2).** The FOV part is already the fork's (options menu, host settings
  file). The enemy-only Phaselock part changes upstream's host Phaselock cast (`GameplayWorld`, `HostInteract`
  auto-aim), which the fork's host does not have (Phaselock exists in the fork only in `ow-skills`); there is
  nothing to apply it to.

### Dependencies (maintainer decision, rule 6)

`crates/ow-host/Cargo.toml` (named as a sensitive workspace file's sibling; the workspace `Cargo.toml` is not
touched) gains `cpal = "=0.18.2"`, `lewton = "=0.10.2"`, `ww2ogg = "=0.1.0"`, and `Cargo.lock` the packages they
pull (`cpal`, `lewton`, `ww2ogg`, `dasp_sample`, `ogg`, `tinyvec`, `alsa`, `alsa-sys`, `coreaudio-rs`, `mach2`, and
four `objc2-*` audio bindings, as upstream lists). Upstream's `THIRD_PARTY.md` section for them is copied as it is,
with a note that the fork's maintainer has not yet approved it; `tests/crate_edges_test.py` allows the three crates
in `ow-host` only. These land only with the fork maintainer's approval.

### Evidence

On this machine's install copy the base-game Wwise archives (`Audio_Banks.pck`, `Audio_Streaming.pck` and the
`English(US)` pair) are absent, so no event resolves or decodes here; there is no sound device either. What was
seen (GATES row R2-UPSTREAM): the synthetic-bank tests pass; `--audio-census Sanctuary_P` finds 156 of the
catalog's 157 event names among the `AkEvent` exports of the six packages upstream scanned (Startup, WillowGame,
Sanctuary_Dynamic, Sanctuary_Audio, GD_Siren_Streaming_SF, Sanctuary_P) and a candidate for 28 of 28 cues, and says
the archives did not open. A `--play --no-world` run switched off 16 placements' collision in the 1 level hidden at
start; the idle path digest is unchanged. Runs with the world were killed for memory after bring-up (the known limit
here), so the mover toggle's counts were not seen, and no scripted run can press E. Audio playback, doors opening
and the level toggle in the running game are not verified.
