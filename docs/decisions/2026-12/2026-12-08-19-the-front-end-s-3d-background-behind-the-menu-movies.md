## 2026-12-08: The front end's 3D background behind the menu movies

AI-assisted (Claude Code). BL2_MMO fork.

Lane R3-MENUBG of the visual parity plan, round 3. Code: `crates/ow-host/src/menu/scene.rs` (new, with
`menu/scene/tests.rs`), marked hooks in `world.rs`, `play.rs`, `main.rs`, `capture.rs`, `world/kismet.rs`, and edits in
`world/movies.rs`; views file `tools/visual/views_menumap.toml`.

Tools: bl-sdk and REA are not installed on this machine, so nothing was read from the running game or decoded with
REA, and the executable was not analysed. Evidence: the installed `Menumap.upk` (`ow-package --exports` and
`--object-dump`), the installed script (`research/script_disasm.py`), and headless and windowed host runs. Listings and
dumps stay under ignored `local/analysis/r3-menubg/`.

What the packages and the script say (own words):

- The front end's map is `Menumap`; its persistent level streams no other level.
- On a menu level, `WillowGameReplicationInfo.PostBeginPlay` caches the first `WillowSeqAct_InterpMenu` of the game
  sequence as `MenuMatinee`; the viewport feeds it mouse input through a native (`InputAxis`, not read). Menumap has
  one. Its `InterpData` lasts 30 s and has four groups: `Cube` (a move track on a hidden `InterpActor`), `Camera` (a
  `FOVAngle` float track with no keys, on a `CameraActor`), `ModulateBlackBG` (a material parameter track) and a
  director group with one cut, at time 0, to `Camera`.
- The camera actor is hard-attached to the cube (`Base`, `bHardAttach`, `RelativeLocation` about 110 uu to the cube's
  side, `RelativeRotation` a quarter turn back towards it). The cube stands on the primary `PlayerStandIn`, and its move
  track turns it a full turn about Z over the 30 s with a small pitch sway, so the camera circles the stand-in looking
  at it. The camera's `FOVAngle` is 90.
- In the Kismet graph, the menu Matinee is started by a remote event (`SeqEvent_RemoteEvent_6`, output "Out") and by
  another Matinee's "Completed" output (seen from the world's loaded graph). In the host it starts when the title is
  dismissed.
- The figure is the primary `PlayerStandIn`: `WillowPlayerController.RefreshPlayerStandIn` loads the cached save's
  `PlayerClassDefinition.PawnArchetypePath`, and `PlayerStandIn.Initialize` builds the body from the pawn's
  `BodyClass` (native `InitializeBodyComposition`), moves the primary's mesh by `BodyClassDefinition.
  PrimaryStandInOffset`, and sets `WillowAnimNodeBlendThirdPersonMenu.bMakeThirdPerson` in the tree.

What the host does now:

- World side (`menu::scene::world_tick`, after Kismet each tick): finds the menu Matinee (the GRI's `MenuMatinee`, else
  the level's op of that class, a stand-in for `CacheMenuMatinee`). While the fork's Kismet plays it, the host resolves
  the director's cut at `Position` (the last cut at or before it), the cut's group, the actor bound to that group (the
  op's variable link with the group's name), and the actor's pose. For a hard-attached actor that pose is its base's
  current pose composed with the relative location and rotation, because the fork's Kismet moves the base, not
  attached actors. The view and `FOVAngle` are published to the window. `PlayWorld::view` and `vertical_fov_deg` use
  them while they are current (marked hooks in `play.rs`). The horizontal FOV becomes vertical by the game's 16:9 rule
  (`world::fov::to_vfov`).
- The figure (`menu::scene::load_stand_in`, from `main.rs` and `capture.rs` on Menumap): the primary stand-in's
  location and rotation, the class it shows, that class's `PawnArchetypePath`, and the body offset are read from the
  packages. The figure is drawn by the pawn layer from the archetype's mesh component, with the pawn's own tree and the
  host's idle inputs. Which class: the newest save's class in the host's save folder, else the first class of the host
  front end's list (Axton), whose default save the host's front end loads when there is no save.
- Captures: a views file may give `camera = "menu"` and `matinee_time`. The view's eye, rotation and FOV then come
  from the same rig, with the base's pose evaluated from its move track at that time
  (`crate::world::matinee::track`). `tools/visual/views_menumap.toml` holds two such views. Captures draw the scene
  only; the movies are drawn by the play run.
- Kismet (`world/kismet.rs`, marked): a property or material parameter track whose curve has no keys now leaves the
  value as it is (public UE3: an empty interp curve evaluates to the caller's default, the current value). Before, it
  wrote 0, which set the menu camera's FOV to 0.
- Movies (`world/movies.rs`): window and test keys and the mouse go to the topmost movie whose player object has
  `bCaptureInput` or `bAllowFocus`, else to the topmost. Before, the play pawn's HUD and scope movies, opened after the
  title, took the title's keys. `SetMovieCanReceiveFocus` keeps its flag in `bCanReceiveFocus`, and 14 void
  `GFxMoviePlayer` natives (priority, timing, capture and focus keys, 3D view, data-store bindings, split screen) are
  counted no-ops. Unbound, they stopped the title's `extContinue`, so the main menu was never reached. The movies'
  stage stays transparent (V7-HUD's rule, decision 2026-12-08-10), so the scene shows wherever a movie draws nothing.

Checked structurally: the attach composition gives back the camera's stored placement in the package from its base's
stored placement and the relative offset. The load report prints the distance and whether the rotation agrees to one
unit.

UNVERIFIED (nothing here was seen in the running game):

- The InterpMenu's native rules (`AutoPlayRate` 0.5, `ManualPlayRate`, `IdleTime`, mouse and gamepad input). The fork's
  Kismet plays it as a plain `SeqAct_Interp`, and the mouse does not turn the camera.
- The director's cut rule and hard attachment, taken as public UE3.
- The stand-in's body build (`InitializeBodyComposition` modes 4 and 5) and its animation (the menu blend node is not
  read).
- Which class a fresh profile's menu shows.
- Whether the game opens the HUD in Menumap (the host does: the play pawn's HUD and scope movies are drawn over the
  menu).
- The focus rule for movie input, and the no-op natives.
- The `ModulateBlackBG` material track and the title's dark backdrop.

Seen in the host (2026-12-08, this machine's software renderer, screenshots under ignored `local/visual/r3-menubg/`).
This shows what the host did, not a comparison with the game:

- Windowed `--map Menumap --play` under xvfb, with `OW_MENU_KEYS`: the title, then the main menu and the Options page.
  The scene draws behind both: sky, mountains and the Axton figure close in front of the camera. The menu Matinee is
  found, fed by `SeqEvent_RemoteEvent_6` "Out" and `SeqAct_Interp_11` "Completed", and plays once the title is
  dismissed. The view is published from then on: 1,049 of 3,600 ticks in the headless probe, FOV 90.
- Before this change, the base build stopped at the title. The scope movie took its keys, and the title's
  `extContinue` stopped on an unbound native. Its title and legal screens drew over a dark frame. The earlier lane's
  headless menu shots (V7-OPTIONS) show the movies' flat colours with no scene behind them.
- `--capture tools/visual/views_menumap.toml`: at time 0 the menu camera matches the camera's stored placement. The
  attach check gives 0.002 uu, and the rotation agrees to within one unit. The figure is drawn textured and animated by
  its tree: 53 clips decoded, none refused.
- Still visible: the play pawn's HUD (health bar, compass, XP bar) over the menus; two flat grey rectangles at the bottom
  of the window frames (not traced); the main menu's list still drawn under the Options page.
