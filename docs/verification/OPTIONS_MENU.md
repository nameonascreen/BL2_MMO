# The options menu: census and the host's settings layer (lane V7-OPTIONS)

AI-assisted (Claude Code). BL2_MMO fork. Decision `docs/decisions/2026-12/2026-12-08-12-the-options-menu-runs-on-the-host-s-own-settings-file.md` (this
lane's), after the maintainer's ruling 2026-12-08-07 (the host keeps its own settings file).

**Tools and evidence.** bl-sdk and REA are not installed on this lane's machine, so nothing here was read from the
running game or decoded with REA. The evidence is: the installed script, read locally with
`research/script_disasm.py` (listings stay under ignored `local/analysis/v7-options/`; none is reproduced here);
class defaults from the installed `WillowGame.upk` read with `ow-package --object-dump` (the
`WillowProfileSettings`, `WillowSystemSettings` and option-page defaults); and the install's English localization
(`WillowMenu.int`, `WillowGame.int`, `PatchedWillowMenu.int`) for captions. The executable was not analysed by this
lane. **Every behaviour below is UNVERIFIED in the running game** (menu work is re-observed in the real game per
`AGENTS.md`; that was not possible here). Names of game objects, counts and the short constants needed to describe
behaviour are recorded; captions are summarized, not copied.

## 1. What drives the menu

- **Movie:** `UI_Options.Options` (the front end opens it from the main menu's Options item; the pause menu opens the
  same movie class). Script class `OptionsGFxMovie`; its movie object `OptionsGFxObject` (header, tooltips, the
  description line, aspect ratio).
- **List:** one `WillowScrollingList` in the movie. Each page is a data provider pushed on the list's stack:
  `WillowScrollingListDataProviderTopLevelOptions` first; a click on an item asks the provider for a sub-page
  (`GetSubmenuForEvent`) and pushes it; Escape (or the gamepad B) pops a page, and pops the movie when the top page
  is left (`OptionsGFxMovie.CloseMovie` -> the front end's `HideOptionsMovie`).
- **Item kinds:** plain items (`AddListItem`), spinners (`AddSpinnerListItem`, a list of choice captions) and sliders
  (`AddSliderListItem`, min / max / step). Every page derives from `WillowScrollingListDataProviderOptionsBase`, which
  builds items of two sources:
  - **profile settings** (`AddProfileSettingListItem(Id, caption, description)`): the item's kind comes from the
    profile mapping of that id (`WillowProfileSettings.ProfileMappings`): mapping type 3 (id-mapped) is a spinner of
    the mapping's value names, type 0 (raw value) is a slider over the mapping's `MinVal`..`MaxVal` by
    `RangeIncrement`. The current value is read with `GetProfileSettingValueId` / `GetProfileSettingValueInt` on the
    controller's profile object; a change is written with `SetProfileSettingValueId` / `SetProfileSettingValueInt`,
    then `UpdateRealtimeSetting` applies the few settings that act at once (below).
  - **system settings** (`AddSystemSettingListItem(Name, caption, description, ...)`): an entry of
    `WillowSystemSettings.SystemOptions` by name; a spinner of the entry's `ValueStrings`, its event id `1000 +` the
    entry's index. A change calls `WillowSystemSettings.UpdateSystemOption(Name, choice)`. The page calls the native
    `WillowSystemSettings.LoadSystemSettings` first, which fills each entry's `CurrValue` from the engine (native, not
    read). An option marked "requires restart" records its first value; leaving the page with one changed shows a
    restart notice (the PhysX option is the one page item passed that flag).
- **Closing:** `OptionsGFxMovie.OnClose` saves (`SaveOptions`: `SetSettingsFromProfile` on the controller, then a
  profile write: at once in the menu level, else marked for later), applies the decal cap to the world's decal
  manager by the decal option (normal or high), and cleans up.

## 2. Pages and options

Event ids are the script's; "profile N" is a `WillowProfileSettings` id; defaults are the class defaults'
`DefaultSettings` (installed packages) for profile settings. Profile defaults: the class also carries a three-entry
`DefaultConsoleSettings` (crouch toggle on, push to talk off, FOV 70); which list a fresh PC profile takes is decided
by the native `SetToDefaults` (not read) — UNVERIFIED, and the host seeds from `DefaultSettings`.

### Top level (`TopLevelOptions`)

GAMEPLAY (0), AUDIO (1; disabled for a non-primary splitscreen player), VIDEO (2), KEYBOARD / MOUSE (3, PC), CONTROLLER
(4, PC only while a gamepad is connected), CHANGE STORAGE DEVICE (5, consoles), BACK (99, PC: hides the movie).

### Gameplay (`GameOptions`)

| Option | Source | Values (default) | Effect in the original (through `SetSettingsFromProfile` unless noted) |
|---|---|---|---|
| Training messages | profile 118 | On / Off, id 0 / 1 (On) | the player's training-disabled flag; turning it off is reported to telemetry on close |
| Duel requests | profile 109 | Decline / Accept (Accept) | dueling allowed |
| Weapon aim toggle | profile 135 | Off / On (Off) | iron sights toggle instead of hold (stops alt fire when switched off) |
| Crouch toggle | profile 134 | Off / On (Off) | crouch toggle instead of hold |
| Fixed minimap rotation | profile 140 | Off / On (Off) | absolute minimap |
| Item rotation | profile 153 | Free / Locked (Locked) | inventory inspect control scheme |
| Lock camera when braking | profile 145 | Disable / Enable (Disable) | vehicle drift camera lock |
| Inverted reverse steering | profile 165 | Off / On (Off) | vehicle reverse steering; sent to the server |
| Trading | profile 148 | On / Off, id 0 / 1 (On) | trading disabled flag; sent to the server |
| Censor gore | profile 157 | No / Yes (No) | the controller's censored-content flag |
| Gunzerking autoswitch | profile 159 | No / Yes (No) | swaps the gunzerking fire buttons (stops both fires) |
| Vehicle steering | the save game, event 146 | Camera-based / Traditional (Traditional when unset) | the controller's steering mode (1 or 2), sent to the server; kept in the character save, not the profile |
| Extra wubs | profile 160 | Off / On (Off) | an easter-egg flag (its description says it does nothing) |

### Audio (`AudioOptions`; the volumes only for the primary player)

| Option | Source | Values (default) | Effect |
|---|---|---|---|
| Music volume | profile 107 | slider 0..10 step 1 (10) | `SetAudioGroupVolumesFromProfile`: the globals' music RTPC at value / 10, at once |
| Sound effects volume | profile 108 | 0..10 (10) | SFX RTPC and the engine's SFX volume at value / 10, at once |
| Dialog volume | profile 127 | 0..10 (10) | VO RTPC and the engine's voice-over volume at value / 10, at once |
| Subtitles | profile 111 | Off / On (On) | subtitles shown |
| Player callouts | profile 117 | On / Off, id 0 / 1 (On) | optional player VO heard |
| Push to talk | profile 125 | Off / On (On) | PC with the Steam subsystem only; voice transmission start/stop |
| VOIP chat volume | profile 124 | 0..10 (10) | the voice interface's volume, clamped 0..1, at once |
| Mute audio on focus loss | system `AudioFocus` | On / Off | sets the engine's `bMuteAudioWhenNotInFocus` (On = mute) and saves the engine's configuration |

Each volume slider plays a sample sound while focused (stopped when leaving). A master volume (profile 101, slider
0..10, default 12 in the defaults) is applied by the same function but has no menu item.

### Video (`VideoOptions`)

| Option | Source | Values (default) | Effect |
|---|---|---|---|
| Brightness | profile 112 | slider 0..15 step 1 (7) | console `gamma (1.5 + 0.1 x value)` at once (2.2 at the default) |
| Splitscreen orientation | profile 147 | Horizontal / Vertical | consoles; splitscreen direction at once |
| HUD H. bounds / V. bounds | profiles 141 / 142 | sliders 85..115 step 1 (100) | the controller's HUD scale x / y = value / 100, at once |
| HUD scale | profile 120 | slider 50..100 step 2 (100) | HUD scale = value / 100, at once |
| UI sway | profile 163 | On / Off, id 0 / 1 (On) | the controller's disable-UI-sway flag |
| Field of view | profile 129 | slider 70..110 step 2 (90 in `DefaultSettings`; 70 in `DefaultConsoleSettings`) | `SetPlayerFOV`: the horizontal angle at 16:9 converted with `ToVFOV`, set as default, desired and current FOV, at once |
| Resolution | item 5000 -> page | the display's modes; `APPLY CHANGES` (5000 on the sub-page) | queued, applied on Apply or on leaving the video page (below) |
| Window mode | item 5001 -> page | Fullscreen / Windowed / Fullscreen windowed | queued, as resolution |
| VSync | system `VSync` | On / Off | queued; applied with the resolution path |
| Framerate | system `FramerateLocking` | Smoothed 22-62 / capped 30, 50, 60, 72, 120 / Unlimited (7 choices) | `SCALE SET FramerateLocking <choice>` |
| Anisotropic filtering | system `MaxAnisotropy` | Off, 2x, 4x, 8x, 16x | `SCALE SET MaxAnisotropy` 0 for Off, else 2^choice |
| Bullet decals | system `NumberOfDecals` | Off / Normal / High | `SCALE SET NumberOfDecals <choice>` and `DynamicDecals` (choice > 0); on close the decal manager's cap is set by Normal / High |
| Foliage distance | system `FoliageDistance` | Near / Far | `SCALE SET FoliageDrawRadiusMultiplier` 0.5 (Near) or 1.0 (Far) |
| Texture quality | system `TextureQuality` | Low / Medium / High | `SCALE SET TextureQuality (2 - choice)` |
| Game detail | system `GameDetail` | Low / Medium / High | `SCALE SET PopulationAdjustment ((2 - choice) x -20)`: -40, -20, 0 |
| Ambient occlusion | system `AmbientOcclusion` | On / Off | `SCALE SET AmbientOcclusion` TRUE at even choices |
| Depth of field | system `DepthOfField` | On / Off | `SCALE SET DepthOfField` likewise |
| FXAA | system `FXAA` | On / Off | `SCALE SET FXAA` likewise |
| View distance | system `ViewDistance` | Low / Medium / High / Ultra high | `SCALE SET ViewDistance <choice>`; on leaving the page `SetGlobalViewDistance(choice)` when 0..3 |
| PhysX effects | system `PhysXLevel` | Low / Medium / High | `SCALE SET PhysXLevel <choice>`; marked "requires restart" |
| Texture fade | system `TextureFade` (patch caption) | On / Off | the native `UpdateTextureFade(choice)` (not read) |
| Colorblind mode | profile 16 | Off / Deuteranopia / Protanopia / Tritanopia, stored 1..4 | the globals' colour blind mode; stored when leaving the page |

System entries not on the pages: `LensFlares` (On / Off, `SCALE SET LensFlares`) and `bNVIDIA3d` (On / Off).

**Resolution, window mode and vsync** (`WillowSystemSettings.UpdateResolution`, on Apply or when the video page is
left): when the queued resolution differs from the current one, vsync is applied first if it changed
(`SCALE SET UseVsync`), the console's `SetRes <w>x<h>` runs, and a Yes/No dialog asks to keep it with a 15 second
countdown (one-second ticks); Yes saves `ResX`, `ResY` and `Fullscreen`; No or the timeout restores the previous
resolution and vsync. When only the window mode changed: vsync if queued, `SetRes` with the mode letter (`f`, `w`,
`z`), `SCALE SET Fullscreen` and `SCALE SET WindowedFullscreen`, no dialog. When only vsync changed: `UseVsync` and
`SetRes` at the current size.

### Keyboard / mouse (`KeyboardMouseOptions`, PC)

| Option | Source | Values (default) | Effect |
|---|---|---|---|
| Invert mouse look | profile 105 | Off / On (Off) | `PlayerInput.bInvertMouse` |
| Mouse sensitivity | profile 121 | slider 10..100 step 5 (60) | `PlayerInput.SetSensitivity(value)` |
| Mouse smoothing | profile 152 | Off / On (Off) | `PlayerInput.bEnableMouseSmoothing` |
| Aim assist | profile 167 | Off / On (Off) | the controller's mouse auto-aim flag |
| Key bindings | item 1000 | opens the movie's binding clip | the actions' keys come from the player input's bindings (`GetKeyForAction`); push to talk is hidden on the Epic store subsystem; a rebind is stored in profile 149 |
| Reset key bindings | item 1001 | a confirm dialog | restores the default bindings |

### Controller (`GamepadOptions`; on PC only with a gamepad connected)

Invert look / turn / move / strafe (profiles 2, 154, 155, 156; Off / On, Off), sensitivity X / Y (profiles 102,
103; slider 1..10, 6; applied as `0.25 + (value / 10) x 2.5`), aim assist (profile 113, Off / On, On), per-shot
vibration (profile 128, Off / On, On), and controller presets (profile 115, a text; with a customize mode and its
dialogs). The PC page shows the "gamepad" captions for the invert items.

### Network (`NetworkOptions`)

Network mode, crossplay and friend sync items (ids 0..2): online-platform features, not part of the PC options pages
the top level lists.

## 3. Defaults the original takes from its shipped configuration

The system options' values come from the engine's system settings, which the original loads from its shipped
engine configuration and the player's copy of it. This machine's copy of the install carries only the shipped game
defaults file, not the engine's. Recorded findings:

| Option | Shipped value | How found |
|---|---|---|
| AmbientOcclusion | True (choice 0, On) | the maintainer's install, recorded in `docs/BL2_REMASTER_ANALYSIS.md` section 4.2 ("verified locally") |
| PhysXLevel | 0 (choice 0, Low) | the same record |
| every other system option | not found | the shipped engine configuration is not on this machine; the host seeds a choice of its own (UNVERIFIED) |

The host's seeds and their provenance are the table `SYSTEM_OPTIONS` in `crates/ow-host/src/settings.rs`; the
profile seeds are `PROFILE_OPTIONS` (the class defaults above), and the live run reads the class defaults from the
packages for every id the file does not hold.

## 4. What the host does (lane V7-OPTIONS)

- **The settings file:** `ow-host-settings.txt`, the host's own plain `key = value` format, in the folder named by
  `OW_SETTINGS_DIR` or else the folder of the `ow-host` executable. Window runs always load it (writing the seeds
  when it is missing); headless runs only when `OW_SETTINGS_DIR` is set. The game's configuration and profile are
  never read or written.
- **The menu:** the game's own movie and script run unchanged; the host answers the engine side
  (`crates/ow-host/src/menu/options.rs`): the profile object (a `WillowProfileSettings` made from its class defaults,
  stored as the controller's cached profile), the profile get/set natives over the settings file, the system-settings
  load, the console commands the script sends, and a wrapper after `UpdateSystemOption` that saves the choice it
  stored.
- **Applied by the host:** FXAA (the FXAA pass), depth of field and ambient occlusion (the passes' system switches:
  Off turns the effect off; On leaves it to the packages), vsync (present mode), resolution and window mode (window
  size, exclusive fullscreen at a matching display mode else borderless, borderless for fullscreen windowed), field of
  view (the play camera), mouse sensitivity (scaled from the host's own rate at the default 60) and invert mouse.
- **Applied since lane R2-OPTIONS** (decision `2026-12-08-14`; `crates/ow-host/src/settings/apply.rs`): brightness
  (the post chain's output gamma), view distance and foliage distance (the cull distances), anisotropy and texture
  quality (the samplers, when the renderer is built), the frame cap (the window loop), bullet decals (combat spawns
  off at Off, the pool cap and clear on close), HUD scale (the HUD movie's root), key bindings (play reads keys by the
  game's action names, defaults from `GD_Input.Devices.DeviceCollection_Default`, the rebinding text of profile 149
  applied). Mouse sensitivity and invert now take effect on close, as `SetSettingsFromProfile` applies them.
- **Kept, with a reader for when the host has the system:** the volumes and mute on focus loss (no audio), the gamepad
  values (no gamepad), UI sway (no sway motion in the host's HUD), game detail (no population). Not applied: PhysX,
  texture fade, the gameplay flags. The decision file gives one line for each.

### Applied, seen in host captures (lane R2-OPTIONS, 2026-12-08)

Headless captures of the `rooftops` view with `OW_SETTINGS_DIR` (images under ignored `local/visual/r2-options/`);
"the host drew this", not a comparison with the game: with the file at its seeds the PNG is
byte-identical to the capture without a file (fnv1a64 `586f6197c105d99b` both); brightness 0 (gamma 1.5) drew a mean
luma of 57.5 and brightness 15 (gamma 3.0) 102.0, against 80.3 at the default; view distance Low with foliage Near
culled 2,849 of 3,679 distance groups (172 foliage section instances) against 1,930 (87) at High / Far; texture
quality Low with anisotropy Off (2 mips dropped, 1x) changed 587,880 of 921,600 pixels (mean absolute difference
3.0 of 255).

### Seen in the host (headless Menumap runs, 2026-12-08)

`ow-host --map Menumap --play-script` with `OW_MENU_KEYS` / `OW_MENU_MOUSE` / `OW_MENU_SHOTS` and `OW_SETTINGS_DIR`
(screenshots under ignored `local/visual/v7-options/menu/`). "The host drew this", not a comparison with the game:

- The main menu's Options opens the game's movie; the top level lists GAMEPLAY, AUDIO, VIDEO, KEYBOARD / MOUSE and
  PREVIOUS MENU (no gamepad here, so no CONTROLLER).
- Video lists, in order: Brightness (7), HUD H. bounds (100), HUD V. bounds (100), HUD scale (100), UI sway (On),
  Field of view (90), Resolution, Window mode, VSync, Framerate, Anisotropic filtering, Bullet decals, Foliage
  distance, Texture quality, Game detail, Ambient occlusion, Depth of field, FXAA, View distance, PhysX effects (shown
  disabled: the host answers no PhysX GPU), Texture fade, Colorblind mode, Previous menu. The resolution sub-page shows
  a spinner of the host's list at 1280x720 and a disabled APPLY CHANGES.
- Audio lists the three volume sliders (10), Subtitles (On), Player callouts (On), Mute audio on focus loss, Previous
  menu (no push to talk or VOIP volume: the host's online subsystem is not the Steam one the page asks for).
- Gameplay lists the census's items with their defaults; Keyboard & mouse lists Invert mouse look, Mouse sensitivity
  (60), Mouse smoothing, Aim assist, Key bindings, Reset key bindings, Previous menu.
- Changing a spinner or slider wrote the host's file at once (seen: view distance, ambient occlusion, FXAA off and on,
  field of view 90 -> 92 -> 90); leaving the video page and closing the menu ran the game's save path to the end
  and returned to the main menu.
- Not seen: the background behind the menu is the movie's flat green (the game shows its 3D menu scene there; the host
  draws none), the window-mode and resolution apply flows (no window headless), and any of the effects in a window.

## 5. To check in the real game (the maintainer)

1. A fresh profile's field of view: 70 or 90 (the defaults list says 90, the console list 70). Likewise crouch
   toggle and push to talk on a fresh PC profile.
2. Each system option's shipped default on a clean install (the engine configuration's system settings), especially
   FXAA, depth of field, vsync, framerate, anisotropy, view distance, texture quality, game detail.
3. That every page lists the items in the order of section 2, with the captions, value names and slider ranges given;
   that the controller page appears only with a gamepad connected.
4. The resolution flow: the confirm dialog, its 15 second countdown, and the revert on No / timeout; that a window
   mode change applies with no dialog.
5. That leaving the video page with a changed PhysX level shows the restart notice.
6. Which options act while the menu is open (volumes, brightness, HUD scale, FOV) and which only on close.
7. The mapping of the mouse sensitivity value to turn speed (the host scales linearly from 60).
8. The order of the video page's items as the host shows it (above), that Brightness is shown on PC, and that the
   PhysX item is greyed out on a machine without a PhysX GPU.
9. That the audio page on Steam shows push to talk and VOIP volume.
10. Which item has focus when a page opens (the host focuses the first item; one early run opened the video page on
    VSync before the profile items existed).
11. Lane R2-OPTIONS: how dark brightness 0 and how light 15 look against the default 7; how far view distance Low and
    Ultra high draw against High; whether foliage distance Near hides Sanctuary's shrubs sooner (the host scales
    its foliage-flagged static meshes); how texture quality Low and anisotropy Off look; that the frame cap holds each
    rate; how HUD scale and bounds move the HUD; that a rebound key moves the action at once on leaving the keyboard
    page; the decal caps of Normal and High.
