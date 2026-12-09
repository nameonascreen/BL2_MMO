## 2026-12-08: Menu fixes: no play pawn on the front end, the camera's idle hold, the figure's menu pose, no placeholder weapon

AI-assisted (Claude Code). BL2_MMO fork.

Lane R4-MENUFIX. It follows R3-MENUBG (decision 2026-12-08-22) and fixes the four problems the maintainer saw in its
screenshots.

Tools: bl-sdk and REA are not installed on this machine. Nothing was read from the running game or decoded with REA,
and the executable was not analysed. The evidence is the installed script (`research/script_disasm.py`), the packages
(`ow-package --object-dump`), the converted movies' ActionScript (read locally), and host runs. Listings stay under
ignored `local/analysis/r4-menufix/`.

### 1. The play pawn's HUD on the front end (fixed at its cause)

What the script says:

- `WillowHUD.CreateHUDMovie` opens the HUD movie only when the HUD's owner has a pawn (and is not in cinematic mode,
  and no blocking movie plays).
- On the front end the controller gets no pawn. In `PlayerWaiting.WaitForGRI`, when `WillowGameInfo.
  ShouldRestartPlayerAfterLogin` is false, `ShouldEnterLobbySpectatorMode` (true on a menu level) sends it to
  `PlayerLobby`. That state's `BeginState` refreshes the stand-in, and `CanRestartPlayer` is false.

What was wrong in the host:

- The host started player 0 with the restart flag set on every map, standing for the front end's open of a play level.
  On Menumap, which the game boots into with no such open, that spawned a pawn, and with the pawn came the HUD and scope
  movies.
- `WorldInfo.IsMenuLevel` read the map name from the world info's object path, whose first part is the level
  (`PersistentLevel`), so it answered false on Menumap too.

Now:

- An unset player 0 answers true except on the front end's map.
- `IsMenuLevel` takes the loaded map's name (`travel::LoadedMap`), else the path as before (`world/controller.rs`,
  marked).
- Seen: on Menumap the controller has no pawn and the HUD movie is not started. The scope movie still starts, but is not
  drawn (point 3).

### 2. The two grey rectangles and the crosshair (fixed)

They were the host's own first-person placeholder (`crate::overlay`): a grey block where the held weapon will be, and a
crosshair. Neither belongs to the game. They are no longer drawn while the menu camera is the view (`play.rs`, marked).

Also: a movie whose player object has `GearboxGFxMovie.bRenderingDisabled` set is no longer drawn
(`world/movies.rs`). The scope movie sets that flag when it closes. That the engine skips the whole movie is
UNVERIFIED (its reader is native).

### 3. The figure (checked against the data, partly fixed)

The rig is what the data says, not a misread:

- The camera's stored placement in the package equals its base's stored placement composed with its relative offset
  (0.002 uu; checked again here).
- The cube's move track starts at the cube's placed pose, and the stand-in stands on the cube.
- The body comes from body composition attachment 0 (`SkeletalMeshComponent_1101`, the pawn's mesh, translation
  (-20, 0, -80)). `BodyClassDefinition.PrimaryStandInOffset` adds (0, 0, -8).
- So the camera stands 110 uu from the figure, about chest height, with FOV 90 (the camera actor's `FOVAngle`; its
  property track has no keys). The frame shows roughly from the thighs to the head. That close portrait is the data's
  framing. Not compared with a real-game frame.

What changed:

- **The Matinee's rate.** R3 played the menu Matinee at the plain `SeqAct_Interp` rate, so within seconds the camera
  went round to the figure's back, into the sun, and showed a dark silhouette. The op holds `IdleTime` (20 s) and
  `AutoPlayRate` (0.5). The host now holds the Matinee at its start (the camera's placed view, facing the figure) until
  `IdleTime` passes with no menu input, then plays it at `AutoPlayRate` (`menu::scene::menu_rate`). This is a stand-in
  read from the property names only: the op's native update is not read. UNVERIFIED.
- **The menu pose.** `PlayerStandIn.Initialize` sets `WillowAnimNodeBlendThirdPersonMenu.bMakeThirdPerson`. The
  figure's tree input `menu` is now 1, the menu child (`Pawn::select`, a marked field in `anim/pawns.rs`). The load
  report lists the tree's menu blend nodes.

Open:

- The head. The body composition's `CustomHead` entry holds a placeholder mesh. The real head comes from the
  customization natives (`GetDesiredCustomizationOfType`, `AllowFallbackToDefaultCustomizations`,
  `CustomizationApplied`), which are not read. This machine's install copy also has no soldier head packages, so the
  figure is drawn headless.

### 4. The main menu's list under the Options page (not fixed)

Searched, with no hiding or covering found:

- In script: `FrontendGFxMovie.ShowOptions` (opens the page through `WillowGFxUIManager.PlayMovie`) and
  `WillowGFxUIManager` (focus via `bTakeFocus`, pause, the screen movie list). No visibility, frame or close call on
  the front-end movie.
- The movie states (`GFxMovieDefinition.AutoActivateStates`): `UI_Options.Options_DEF` and
  `UI_FrontEnd_TitleMenusClik.Lobby_DEF` hold none.
- The front-end movie's own ActionScript (`FrontEndMenu`, `MenuOpenTransition`): nothing that hides the list when
  another movie opens.

What is left is native (the movies' 3D placement, `WillowGFxMovie3D.Set3DMatrices` and its focus offsets, which the
host draws flat) or the running game. Both are needed to settle it. The host keeps drawing both movies.

Hooks in shared files, each marked R4-MENUFIX: `world/controller.rs` (restart flag, `IsMenuLevel`, `current_map`),
`play.rs` (placeholder overlay), `world.rs` (the menu tick's delta), `anim/pawns.rs` (`select`).
