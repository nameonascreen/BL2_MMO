## 2026-12-08: Every stored option takes effect in the host

AI-assisted (Claude Code). BL2_MMO fork.

Lane R2-OPTIONS of the visual parity plan, after lane V7-OPTIONS (decision `2026-12-08-12`) and the maintainer's ruling
2026-12-08-07 (the host keeps its own settings file; the options menu works 1:1 with the original). Census of the
menu: `docs/verification/OPTIONS_MENU.md` (section 4 updated by this lane).

Tools: bl-sdk and REA are not installed on this machine, so nothing was read from the running game or decoded with
REA, and nothing stands in for them. Evidence: the installed script read locally with `research/script_disasm.py`
(listings under ignored `local/analysis/v7-options/`, none reproduced), class defaults and definitions read with
`ow-package --object-dump` (`Default__DecalManager`, `GD_Globals.General.Globals`, `GD_Input.Devices.*`, four
`GD_Input.Actions.*`), and headless host captures. The executable was not analysed. **Every rule below is UNVERIFIED in
the running game.**

What was decided and built (`crates/ow-host/src/settings/apply.rs`, `settings/bindings.rs`, `menu/options.rs`):

- **The values.** Each option has a typed reader whose choice-to-value rule is the script's: gamma `1.5 + 0.1 x
  brightness`; anisotropy 0 or `2^choice`; texture quality `2 - choice`; foliage multiplier 0.5 / 1.0; decals on when
  above Off; volumes `value / 10` (VOIP clamped); HUD scales `value / 100`; controller sensitivity
  `0.25 + (value / 10) x 2.5`; population adjustment `(2 - choice) x -20`; frame caps from the entry's captions
  (smoothed 22-62, 30, 50, 60, 72, 120, unlimited).
- **When.** As the original's script applies them: at once for the `SCALE SET` options, brightness, volumes, HUD scale
  and FOV; on close (`OptionsGFxMovie.OnClose`, wrapped) for what `SetSettingsFromProfile` applies (UI sway, mouse
  sensitivity and invert, which V7-OPTIONS had applied at once, the gamepad values) and for the decal pool cap.
- **Only when the file is loaded.** Every reader answers the host's previous behaviour unless the settings file was
  loaded (window runs; headless runs and captures with `OW_SETTINGS_DIR`), so scripted runs and the suite draw as
  before. Captures gain that marked way to read the file (`capture.rs`). The `MaxAnisotropy` seed is now 3 (8x, what
  the samplers used), so a fresh file draws as before too.
- **Wired:** brightness to the post chain's output pass (exponent `2.2 / gamma` on linear colour before the encode,
  public UE3's `1 / DisplayGamma`; skipped at exactly 1); view distance (scales 0.5, 0.75, 1.0, 2.0) and foliage
  distance to the cull distances in `draw/cull.rs` (foliage placements are lane V2-FOLIAGE's set); anisotropy and
  texture quality (`lod_min_clamp`) to the scene, terrain colour and water samplers; the frame cap to the window
  loop (`app.rs`, `FramePacer`); bullet decals to `decals.rs` (Off refuses combat spawns, the close's cap and clear);
  HUD scale to the HUD movie's root (`hud.rs`, scaled about the stage centre); key bindings to play input by the
  game's action names (`play.rs`).
- **Key bindings.** Defaults: the globals' `InputDeviceCollection` (`DeviceCollection_Default`), its PC devices'
  axes and buttons with their actions' `ActionName`s, read in the world at registration. The rebinding text (profile
  149, now kept in the file) is the script's: `default,new` pairs, the whole difference from the defaults; an empty
  text resets. `GetKeyForAction` (third argument true: the default) and `SetKeyRebindings` answer from them. Play acts
  on `MoveForward`, `MoveBackward`, `StrafeLeft`, `StrafeRight`, `Sprint`, `Jump`, `Use` by the key bound now; the
  host's Escape, F1 and fly keys stay; with no defaults read, play keeps its own keys.

Values that are host choices, not read (UNVERIFIED; the maintainer's engine configuration has the real ones): view
distance Low 0.5 and Medium 0.75 (Ultra high 2.0 is the shipped `ViewDistanceUltraHighScale`, High 1.0 keeps the
packages' distances); the decal caps (start 256, Normal 128, High 256: `Default__DecalManager` tags none, they are
configuration); the smoothed frame rate's averaging weight (1/30); how BL2's natives apply gamma, anisotropy, texture
quality and HUD scale (the public UE3 reading named above).

What the host cannot do yet, one line each:

- Volumes, mute on focus loss, player callouts, push to talk: the host has no audio; `settings::audio()` is where it will read them.
- Gamepad options: the host reads no gamepad; `settings::gamepad()` is where it will read them.
- UI sway: the host's HUD has no sway motion (the 3D movie's sway is native, not read), so On and Off draw alike; `settings::ui_sway()` holds the flag.
- Anisotropy and texture quality apply when the renderer is built (map load), not at once: every material bind group holds the sampler.
- Game detail (population adjustment): the host spawns no population; `settings::population_adjustment()` holds it.
- PhysX level: the host has no PhysX effects.
- Texture fade: native `UpdateTextureFade` not read; the host has no texture fade-in.
- The keyboard page's key list: the page's script returns early when the controller has no `PlayerInput`, which the host's controller lacks (lane owner: the world); the natives under it are bound for when it has one.
- Mouse buttons and the mouse axes stay on the host's own handling (only keyboard keys go through the bindings).
- Gameplay flags (crouch and aim toggles, minimap, trading, censoring, gunzerking, steering): the host has no system that reads them yet.

Hooks in shared files, each marked R2-OPTIONS: `post/chain.rs` (output gamma uniform, group 1), `draw/cull.rs`
(distance factor), `render.rs`, `terrain/layers.rs`, `water.rs` (samplers), `app.rs` (frame cap), `decals.rs` and
`particles/combat.rs` (`SpawnOutcome::Off`), `hud.rs` (root scale writes), `play.rs` (bindings), `capture.rs`
(settings with `OW_SETTINGS_DIR`).

Verified: the host suite (synthetic settings and bindings) and headless captures of the `rooftops` view at several
settings (results in the lane's report; images under ignored `local/visual/r2-options/`): "the host did this", not a
comparison with the game.
