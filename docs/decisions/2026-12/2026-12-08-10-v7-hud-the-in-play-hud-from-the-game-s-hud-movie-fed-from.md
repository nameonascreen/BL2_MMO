## 2026-12-08: V7-HUD: the in-play HUD from the game's HUD movie, fed from play

AI-assisted (Claude Code). BL2_MMO fork.

Lane V7-HUD of the visual parity plan (`docs/fork/VISUAL_PARITY_PLAN.md`). Code: `crates/ow-host/src/hud.rs` (new,
with `hud/tests.rs`), and marked hooks in `world/movies.rs`, `world.rs`, `lib.rs`, `movie_overlay.rs`, `app.rs` and
`play.rs`.

Tools: bl-sdk and REA are not installed on this lane's machine, and the executable was not analysed here, so nothing
below was read from the running game, decoded with REA or taken from native code. The evidence is the game's script,
read locally with `research/script_disasm.py` (no listing leaves `local/`), the converted movie's frame labels and
clip names (read locally), and the real-game reads already recorded in `docs/verification/HUD_PARITY.md` and
`HUD_MINIMAP.md` (2026-10-22, the retired UE5 host's HUD lane).

What the script says:

- The HUD movie is opened by the game's own script: `WillowHUD.PostBeginPlay` sets a 0.01 s timer for `OpenHUDMovie`,
  which goes through `_OpenHUDMovie` to `CreateHUDMovie`. That spawns `HUDDefinition.HUDMovieDefinition`
  (`UI_HUD.HUD_Definition`) through `GFxMovieDefinition.SpawnPlayerMovie`, sets `MyHUDOwner` and `MyHUDDefinition`,
  and calls `Start`. `WillowHUDGFxMovie.Start` puts the movie's root on its `none` frame, then reads the XP through
  the native `GetUncappedXP` and ends in the native `DoInitialSetupStuff`.
- The values reach the movie through natives of `WillowHUDGFxMovie` (`UpdateHealth`, `UpdateShield`, `UpdateAmmo`,
  `UpdateGrenades`, ...; 98 of the class's 127 functions are native), called from its native tick. Their bodies were
  not read.
- The weapon scope movie (`WeaponScopeGFxMovie`, `UI_Scopes`) is opened the same way, by a timer `_OpenHUDMovie`
  sets; its `Start` puts it on its `off` frame (empty).

Why the HUD did not show before: `SpawnPlayerMovie` found the HUD's definition as an unloaded handle (a stand-in
with no property slots, reached through the globals definition) and answered None; the HUD's own native
`InitFromDefinition` was unbound; and a loaded movie's `SetBackgroundColor` reached Ruffle's stage (Ruffle applies a
child movie's colour when the stage has none), so a movie painted its whole frame (the scope's blue, the HUD's grey).

What the host does now:

- `SpawnPlayerMovie` loads a definition that is still an unloaded handle first (`DefStore::ensure_loaded`; counted
  "loaded a movie definition at spawn"), as the game holds it loaded. UNVERIFIED stand-in for the package load.
- `hud::register` binds 11 void `WillowHUDGFxMovie` natives as counted no-ops (`InitFromDefinition`,
  `DoInitialSetupStuff`, `InitCachedValues`, `UpdateCachedViewportInfo`, `UpdateCachedPlayerInfo`, and the value
  pushes `UpdateHealth`, `UpdateShield`, `UpdateAmmo`, `UpdateGrenades`, `UpdateXP`, `UpdateLevel`). `GetUncappedXP`
  returns a value and stays unbound, so `Start` stops there (counted in the VM's report); the movie is already
  started by then.
- The movies' stage background is a transparent colour instead of none, so no movie paints its frame.
- Every playing movie is drawn, in start order, into the window's texture (`hud::Layers`, premultiplied alpha), not
  only the top one; each is rasterised only when Ruffle reports it needs it (`Player::needs_render`: a frame ran) or
  the set of movies changed, and the layers are laid out only then. Which movie draws over which in the game is not
  read (UNVERIFIED).
- `hud::tick`, once per world tick: finds the controller's `myHUD.HUDMovie`, waits until the movie has streamed in
  whole (`_framesloaded` = `_totalframes`; before that the root's `16_9` label is not found and it stayed on frame 2,
  seen headless), works out play's values and sends only the writes that changed since the last ones.

The writes (`hud::plan`), a stand-in for the unread natives, UNVERIFIED as a whole:

- Root: frame `16_9` for the 16:9 stage (labels `none`, `16_9`, `4_3` and split-screen regions; chosen by the labels'
  names, since the native that picks one was not read). Without it the root stays on `none`, which holds no HUD.
- Health and shield (`p1.health`, `p1.shield`): bar frame `1 + round((1 - current / max) * 99)` (frame 1 full; seen in
  the Ruffle bench), text the pool rounded to the nearest integer (read live); the shield's `none` label at no
  capacity. From the player pawn (`post::screen::read_vitals`).
- Compass (`p1.minimapEcho.minimap`): `mapPlaceholder._rotation = -yaw` in [-180, 180), the `north` marker where north
  (world +X) meets the 58 x 48 box plus `NorthMarkerOffset` (-16, -18.8), twips rounded down, `DirArrow._rotation` 0
  (read live). From the controller's `Rotation.Yaw`, which the host writes from its view.
- Ammo (`p1.bullets`) and the crosshair's weapon frames: the rules are in place (magazine / size bar,
  `<mag> / <reserve>` with no-break spaces, pistol 3/9/3 and shotgun 7/17/5 frames, read live) but play has no
  input: the game's player pawn holds no weapon (`Pawn.Weapon` None) and the play gun has no ammunition model.
  The bullets panel is hidden; the crosshair keeps the movie's own frames.
- Hidden for want of input: `bossModule` (a full boss bar placeholder) and `grenades` (no grenade ammunition).
- Not driven: the minimap's map movie and icons, the damage direction indicators (`dmg_u/d/l/r`; the HUD definition's
  3 indicators of 0.5 s, lane V5-SCREENFX; play has no hit-direction input), XP, level, the action-skill emblem (left
  static as the movie has them).

Captures (host, not compared with the game): with the HUD build the movie draws over the play frame (VOGChamber,
windowed under xvfb, `--screenshot`): health 100 with a full bar, the shield hidden (Maya's pawn has no capacity
here), the compass "N" turning with the view, the movie's crosshair and the static XP bar. Sanctuary's windowed play
run is killed for memory on this machine before its first frame (exit 137, before and after this change), so the
Sanctuary HUD was captured headless (`OW_MENU_SHOTS`, the movies alone). Neither has been compared with a real-game
frame; "the host drew this", not parity.

Cost: a still HUD sends no movie calls; the bridge writes cost one call each when a value changes. The movies
service's rasterisation now runs at the movies' own frame rate (the wrapper's 24 fps) instead of every host frame.
Measured on this machine's software renderer (llvmpipe, VOGChamber windowed play, 44 frames of about 8 world ticks
each): the HUD driver (`world: hud (V7-HUD)`, with the vitals read) 0.68 ms per host frame, the overlay draw on the
main thread 0.003 ms, and the movies' tick 374 ms per host frame, of which Ruffle's rasterising and the layer pass
are 357 ms (two movies, the HUD and the empty scope). That last figure is the CPU rasteriser doing GPU work
synchronously; it has not been measured on a hardware GPU, where the same work is submitted and runs off the CPU.

Verified: the script chain above (local disassembly), the clip names and labels (local read of the converted movie),
and that the host drew what this file says (captures, the read-back line `hud read back: root frame 3, p1 present,
health frame 1, health text 100`, and the unit tests). UNVERIFIED: every write rule as a stand-in for the natives,
the root label choice, the movie order, and the definition load at spawn.
