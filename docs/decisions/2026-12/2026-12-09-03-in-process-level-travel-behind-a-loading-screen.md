## 2026-12-09: In-process level travel behind a loading screen

AI-assisted (Claude Code). BL2_MMO fork.

Lane R6-TRAVEL, round 6. The maintainer's report: "When loading a new level, the game window just closes, then reopens
later in the new level. Loading a level is supposed to show a loading screen to transition into the next level." The
host carried every travel out by starting itself again on the destination (`world/travel.rs` `relaunch`), because
everything a level needs was built once by `main.rs`'s play setup.

**Tools.** bl-sdk live reads and REA are not installed on this machine: nothing was read from the running game or
decoded with REA, and nothing was substituted for them. The executable was not analysed. Evidence: the installed
script, read locally with `research/script_disasm.py`, and the packages, read with `ow-package --def-dump`,
`--exports` and `--properties` (listings under ignored `local/p2/r6-travel/`, none reproduced).

**What the game does (read, not seen).**
- A travel's loading screen is a native movie. `WillowPlayerController.ClientFindPlayMovie(LevelName)` (called from
  the front end's `LaunchSaveGameEx` and `WillowGameInfo.TestStartGame`) calls `WillowClientShowLoadingMovie` with the
  destination level's name as the movie, shown; that ends in the native `WillowShowLoadingMovie`. The class defaults
  name `BinkLoadingMovieName` "Loading.bik" and `ScaleformLoadingMovieName` "Generic.swf"; which one plays is the
  native `UseScaleformLoadingMovie`'s answer (not read), and which file a level name selects is not read either. Neither
  movie is a package object, the cloud copy of the install has no `Movies` folder, and the host has no Bink decoder.
- What closes it: the destination's `WillowHUD.InitHud`, in a map whose game sequence has no
  `SeqAct_PrepareMapChange`, calls `WillowClientShowLoadingMovie` hidden with a keep-playing time of 0.1 s;
  `WillowGameInfo.PostLogin` calls `WillowClientDisableLoadingMovie`, which sets a 0.5 s wait read by native code (not
  read). `ClientLoadingMovieShutoffDelay` (0.5) applies only to network clients.
- The transition map is the level dependency list's `LoaderMap`, `Loader`: a small black room (its one material is
  `Master_Black`) whose Kismet, on `SeamlessTravelComplete`, runs `WillowSeqAct_PrepareMapChangeFromDefinition`
  (default map `Vignette_Vert_P`, else the persistent map `SetPersistentMap` kept) and `SeqAct_CommitMapChange`; it
  also holds a teleport to a holding area, a cinematic-mode toggle, a fast-travel event and ten training messages.
- `WillowGameViewportClient.LoadingMessage` is "LOADING" in the install's `WillowGame.int`; `LoadingImage` and
  `LoadBackground` are None in the class defaults; `WillowGlobals.LoadingMovieExceptions` is empty there.

**Decision.**
1. **The host goes straight to the destination and does not model the loader map.** Its only job visible to the
   player is to load the kept map behind the loading movie, which the host's own load does; modelling it would build a
   second world (VM, actors) for a room nobody sees, and hold it in memory next to the destination's. Its training
   messages and fast-travel event are not modelled. UNVERIFIED that nothing else in it matters.
2. **A level change happens in the running window** (`crates/ow-host/src/level_load.rs`, `LevelHost`): the old
   level's world (thread joined), collision, pawns and drawer (GPU resources, definition store, scene) are dropped
   first; the character, the save and the map left are handed over in-process (`travel::hand_over`, read back with
   `travel::var` where the environment was read); the destination is read on a level thread while the window presents
   the loading screen every frame; its GPU upload runs on the window's thread, the textures decoded by the level
   thread over a channel; the player enters at `travel_arrival`. The window, the GPU device, the audio device (the
   router re-aimed with `PlayAudioBridge::for_map`), the settings, the input, the weapons with their ammunition, melee
   and grenades, the play script and the run's stats are kept. `relaunch` stays as the fallback when the in-process
   load fails, with the reason printed.
3. **Why the upload stays on the window's thread.** The definition store and the object space hold `Rc` values (not
   `Send`), the texture source reads the store, and the workspace forbids `unsafe` code, so the drawer cannot be built
   on the level thread and moved. The window presents no frame during the upload (1.3 s for Glacial_P here).
4. **The loading screen is a host stand-in** (`loading_screen.rs`), because the game's movie cannot run (above):
   black, the install's own "LOADING" text in a block letter face of the host's, and a sliding block on a bar (the
   load reports no fraction done). It closes 0.1 s (`InitHud`'s keep-playing time) after the destination's player pawn
   is placed, the host's stand-in for `InitHud`. UNVERIFIED: when the HUD initialises relative to the pawn in the game.
5. `main.rs`'s play setup is now `level_load::load` (the level's reads, in the same order and with the same printed
   lines) and `level_load::assemble`; `main.rs` keeps what the player carries (the loadout, melee and grenades, the
   script). After the GPU upload the drawer drops its texture source (`PlayDrawer::release_textures`), which frees the
   level's definition store and scene in the start-up path too; nothing read it after the upload.
6. Test conventions: a play-script segment named `travel <map>` asks for a travel on its first tick (the host's, not
   the game's); `OW_TRAVEL_HEADLESS=1` makes a headless run carry travels out in-process (without it a headless run
   still only reports the game's travel, as before).

**Seen in the host (BL2_MMO fork Linux runner, llvmpipe; "the host did this", not parity):**
- Windowed (xvfb) `--map Menumap --play --play-script` with `travel Glacial_P`: one process (pid 28472 in every one of
  230 one-second samples, no child process), the loading screen presented for 16,785 frames, Glacial_P read in
  114.6 s on the level thread and uploaded in 1.3 s, the loading screen closed 118.7 s after the travel began, then
  the script finished in Glacial_P (exit 0). Memory (VmRSS): 2,250 MiB in Menumap, 1,648 MiB after it was dropped,
  1,662 to 5,655 MiB while Glacial_P loaded, 5,513 MiB on arrival; sampled peak 5,627 MiB. Longest frame interval
  2,413 ms (the travel's teardown and the upload).
- Headless `OW_TRAVEL_HEADLESS=1`, the same script: Glacial_P entered in-process in 45.9 s, bring-up failures 0 in
  both maps, exit 0. Memory 1,878 MiB before, 1,263 MiB after the drop, 2,759 MiB after entering.
- Headless, the game's own path: `OW_MENU_KEYS` Enter presses on the front end ran New Game, the world asked for
  Glacial_P, and the host entered it in-process with the character the script chose handed over
  (`OW_CHARACTER=GD_Siren.Character.CharClass_Siren` in the new world's bring-up line), bring-up failures 0.
- Headless, two travels in one run (Menumap to Glacial_P and back): one pid, bring-up failures 0 in all three loads,
  exit 0. Memory in Menumap 1,861 MiB the first time and 2,400 MiB the second: about 540 MiB more after a round trip,
  not yet explained (freed memory the allocator keeps, or something a level leaves behind). Open.
- Automated: `cargo test --workspace --release --no-fail-fast` 5,419 passed / 4 failed (the known Linux numeric
  oracles) / 84 ignored; the capture `start_street` is byte-identical before and after (fnv1a64 `d0d1c6b46148636a`).
- Not seen: a Windows window (the maintainer's PC), a real audio device across the change, a travel whose in-process
  load fails (the fallback), and a travel in a window started from the game's own transitions (only the script
  convention was run in a window; the game's New Game travel was run headless).
