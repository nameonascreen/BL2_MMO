## 2026-12-08: The options menu runs on the host's own settings file

AI-assisted (Claude Code). BL2_MMO fork.

Lane V7-OPTIONS of the visual parity plan (`docs/fork/VISUAL_PARITY_PLAN.md`), after the maintainer's ruling
2026-12-08-07 (the host keeps its own settings file; the options menu works as the original). The census of the menu
(pages, options, values, ranges, defaults and what each changes, in own words) is
`docs/verification/OPTIONS_MENU.md`.

Tools: bl-sdk and REA are not installed on this machine, so nothing was read from the running game or decoded with
REA. Evidence: the installed script read locally with `research/script_disasm.py` (listings under ignored
`local/analysis/v7-options/`), class defaults from the installed packages (`ow-package --object-dump`), the install's
localization, and headless host runs. The executable was not analysed.

What was decided and built:

- **The file.** `ow-host-settings.txt`, the host's own `key = value` text (system options by name as the menu's choice
  index, the pages' profile settings by id, the confirmed window), in the folder `OW_SETTINGS_DIR` names, else beside
  the `ow-host` executable (`crates/ow-host/src/settings.rs`). Window runs always load it and write the seeds when it
  is missing; headless runs only with `OW_SETTINGS_DIR`, so scripted runs keep their defaults. It reads and writes no
  game configuration or profile, uses no game file name or format, and the config-reader census
  (`off_url_and_config_have_no_readers_in_source`) is unchanged and passes.
- **Seeds.** System options: the shipped engine defaults where one is on record (ambient occlusion on, PhysX level 0,
  from the maintainer's install as `docs/BL2_REMASTER_ANALYSIS.md` records them); every other one is a host choice
  matching what the host draws now, labelled UNVERIFIED with how it was (not) found. Profile settings: the
  `WillowProfileSettings` class defaults' `DefaultSettings`; the live run reads them from the packages for every id the
  file does not hold. Which defaults list a fresh PC profile takes (the class also has a console list with FOV 70) is
  native and not read: UNVERIFIED; the host seeds FOV 90 from the defaults list, so the play camera's FOV is now 90
  where it was a fixed 70.
- **The menu is the game's.** Its movie and script run unchanged; the host answers the engine side
  (`crates/ow-host/src/menu/options.rs`): the controller's cached profile (a `WillowProfileSettings` from class
  defaults, stand-in for the online subsystem's read), the `OnlinePlayerStorage` / `OnlineProfileSettings` value
  natives over the settings file, `WillowSystemSettings.LoadSystemSettings` from the settings (resolution list from the
  display, headless a host list), a wrapper after `UpdateSystemOption` that saves the choice it stored, the console
  commands the script sends (`SCALE SET`, `SetRes`, `gamma`), the globals' colour blind mode and `HasPhysXCapableGPU`
  (false). All stand-ins are UNVERIFIED: the natives are public UE3 declarations or not read.
- **Applied by the host:** FXAA, depth of field and ambient occlusion (switches through new marked hooks on the passes'
  handles; on leaves the effect to the packages), vsync (present mode, `Gpu::set_vsync`), resolution and window mode
  (window size, fullscreen modes), FOV (play camera) and mouse sensitivity / invert (play input). Everything else is
  kept in the file and listed as not applied (no audio, gamepad, gamma, frame cap or the other quality switches yet).

Hooks in shared files, each marked V7-OPTIONS: `lib.rs` (modules), `world.rs` (registration, report lines),
`play.rs` (FOV, mouse, renderer registration), `app.rs` (window open, per-frame window apply), `main.rs` (load at
start, window size and vsync), `gpu.rs` (`set_vsync`), `post/dof.rs` (live system switches).

Two small changes outside the lane's own files: `ow-ui`'s localization loader also keeps a patch file's keys under its
own name, because script names `$PatchedWillowMenu...` directly (the texture-fade caption showed its key before); and
the stand-ins the save path needs (`SetShowSubtitles`, `SetAudioProfileAkRtpc`, `UnpackBadassRewardArray`,
`BadassRanksPerToken` answering 0, `Engine.GetEngine` from the world's engine object, the data-store string setters,
`DirtyViewPoint`, `ClearAllPoolComponents`) are bound only where nothing else binds them; `StopLoopingSound` (no audio)
and `SetGlobalViewDistance` (not applied yet) are bound by this module. All counted, all UNVERIFIED.

Verified: the host suite (synthetic settings files, the choice-to-command mapping both ways, the console commands on
the live state) and headless Menumap runs (results in the lane's report and `local/visual/v7-options/`): "the host
did this", not a comparison with the game. Nothing here was observed in the running game; the list of real-game
checks is section 5 of the census.
