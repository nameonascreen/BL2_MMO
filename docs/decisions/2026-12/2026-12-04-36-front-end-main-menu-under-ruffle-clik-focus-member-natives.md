## 2026-12-04: Front-end main menu under Ruffle: CLIK focus, member natives, subset fonts

AI-assisted (Claude Code). BL2_MMO fork (not upstream ReBased).

- **What:** the game's own main menu (`FrontendGFxMovie` over `UI_FrontEnd_TitleMenusClik`) now builds, draws and
  takes keys in the Rust host: its items come from the game's script (`WillowScrollingListDataProviderFrontEnd`)
  through the movie's own CLIK list, translated from the install's localization; Up / Down move the selection, Enter
  raises the list's `itemClick` to script, and Options opens the game's Options submenu (`UI_Options.Options`). Seen
  in headless runs only (`OW_MENU_SHOTS`, `OW_MENU_KEYS`); nothing here was checked against the running game.
- **Why the menu was empty:** `ow-world` binds `GFxMoviePlayer.GetVariableObject` first with a stand-in that answers
  None (its mission screen is not hosted), and a later binding of the same native is skipped, so the movie host's own
  binding never ran and every list, header and player-list object was None. `Vm::replace_native_for` (new) lets the
  movie host replace it.
- **Conversion change (`ow_ui::gfx::merge_subset_fonts`):** a movie can carry two fonts of one name and style, an
  authoring tool's partial embed (11 glyphs of `WillowBody` here) beside the full font. Ruffle takes the first font of
  a name, so "MAIN MENU" drew with the partial one and showed nothing. The edit texts of the smaller font now use the
  fuller one, and the smaller is renamed `<name> subset <id>` (its static texts keep it by id). UNVERIFIED stand-in for
  Scaleform's lookup through its font library; a movie with one font per name is left byte for byte (test).
- **Scaleform's controller extensions:** the movie's CLIK focus handler sets focus only through
  `Selection.getControllerMaskByFocusGroup`, `Selection.getControllerFocusGroup`, `Selection.numFocusGroups` and
  `System.capabilities.numControllers`, which Ruffle lacks; read locally from the movie's ActionScript (own words
  only; no listing kept outside `local/`). The wrapper SWF defines them for one controller (0, mask 1, one group, one
  controller). UNVERIFIED: the documented meaning of the names, not Scaleform code.
- **Bridge additions:** `CreateObject` (`new Class()` at `_level0.__ow.o<N>`), references (a wrapper passed to the
  movie arrives as its object), the `GFxObject` member natives by name and index, `SetFunction` and
  `ActionScriptSetFunction[On]` (members that call script back after the movie call returns, their arguments read by
  path, an event struct's fields matched to ActionScript names ignoring case), keys the script does not take passed on
  to the movie, `$` strings translated before they reach a movie, and a new movie run until its first frame and one
  more before `Start` returns (its components set up, as the game's first `Advance`). UNVERIFIED stand-ins; module
  notes of `crates/ow-host/src/world/movies.rs` and `crates/ow-ui/src/harness.rs`.
- **VM (`fit_for_heap`):** the heap's representation rules now also apply inside a struct by its fields' kinds and
  inside an array by its element kind, so a struct built in a local with an object in an interface field
  (`InterfaceCast` gives the object as it is) can be stored in a property (`WillowScrollingList.PushDataProvider`).
  Both parity modes; the C++ bag has no typed slots to refuse it.
- **Stand-ins added (counted or UNVERIFIED):** `SequenceEvent.CheckActivate` (refusals by `bEnabled`,
  `MaxTriggerCount`, `ReTriggerDelay`; activation queued for the next Kismet run; the player-only and originator filters
  not checked, noted), `MissionTracker.GetMissionForNumber`, `UIInteraction.GetPlayerIndex`,
  `SwfMovie.GetPathForLoadMovie`, `WillowPlayerController.HasSignedAllEulas` (offline: true), and `go_down`'s world
  lookup falling back to the world actor service's WorldInfo.
- **Tests:** `ow-ui` 19 passed (new: the subset-font merge); `ow-host` alias parser test; workspace: 4,249 passed,
  5 failed: the 4 known `ow-core` / `ow-attr` number-oracle failures and the config-reader census, which now passes
  after the alias read went through `game_info::installed_default_game_text` (the census's one exempt reader).
