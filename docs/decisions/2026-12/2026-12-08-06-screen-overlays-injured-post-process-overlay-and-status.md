## 2026-12-08: Screen overlays: injured post-process overlay and status screen particles from the definitions

AI-assisted (Claude Code). BL2_MMO fork.

Lane V5-SCREENFX of the visual parity plan (`docs/fork/VISUAL_PARITY_PLAN.md`). Code:
`crates/ow-host/src/post/screen.rs` (new, with `screen/tests.rs`), and marked hooks in `post.rs` (module),
`post/chain.rs` (an `overlay` laid over the resolved settings at `begin`; `settings_of` and `field_of` readers),
`world.rs` (`WorldFrame::vitals`, read after each tick), `play.rs` (`PlayDrawer::with_screen`, the per-frame call and
the census at the end of a run), `main.rs` (the overlays loaded with the play scene; `--screen-census`), `args.rs`
(`--screen-census`) and `capture.rs` (`OW_CAPTURE_SCREEN`, `OW_CAPTURE_SCREEN_SECONDS`, a `capture screen fx` line).

Tools: bl-sdk and REA are not installed on this lane's machine, so nothing here was read from the running game or
decoded with REA, and nothing was confirmed in the game. The evidence is the installed packages through the repo's
readers (`ow-host --screen-census`, which dumps the definitions below and counts objects by class over every package
with `DefStore::exports_of_class`), and a handful of script bodies read locally with `research/script_disasm.py`
(no listing leaves `local/`). Public UE3 behaviour relied on is UNVERIFIED for BL2.

What the packages and script say (counts first):

- Screen particles are the game's main screen-overlay path: `WillowPlayerController.ShowScreenParticle` and
  `HideScreenParticle` with `IScreenParticle.ScreenParticleInitParams` (template, depth, content size, scaling mode,
  stop parameters over time). 9 `StatusEffectDefinition` objects: 7 name a screen template (fire, corrosive, shock,
  slag; lava, corrosive ooze and ice water for level hazards), 2 name none (healing, the psycho fire grenade). Every
  one: depth 20 uu, content 16 x 9, `ESPSM_FitToViewport`; the stop is a 2 s fade of an alpha or spawn parameter or a
  15-unit slide down of a location parameter. 172 `Behavior_ScreenParticle` objects (enemy melee swipes, bites and
  blood, skills, drinks, level events) and 2 `Behavior_VoGScreenParticle` use the same path.
- Fight For Your Life: all 4 player classes name `GD_PlayerShared.injured.PlayerInjuredDefinition` (1 other injured
  definition exists, for the Lilith NPC). It names a screen particle, `Part_DownState_Screen` (one sprite emitter,
  material `Mat_Desat_Screen`: translucent, unlit, graph stripped, no texture), and one `Behavior_PostProcessOverlay`
  in `InjuredBehaviors`. The behaviour's script hands its `OverlayParameters` to the controller
  (`AddPostProcessOverlay`, then `SetupPostProcessOverlay`). The overlay is a full `PostProcessSettings` with 28
  `bOverride_*` flags set (bloom scale 0.5; depth of field on, focus distance 1, inner radius 2000, far 0.9, near 0.5,
  kernel 20; motion blur on; `bEnableSceneEffect` false while also overriding the scene colours; rim shader colour),
  fade in 1 s (min and max), hold -1 (until cleared), fade out 0 s. 3 `Behavior_PostProcessOverlay` objects in all.
- Low health: every class sets `LowHealthPercent` 0.3; `OnLowHealth` and `OnLowHealthRecover` are empty in all 4.
  `WillowPlayerPawn.CheckLowHealthState` is native. No screen effect hangs on low health in the data.
- Lost shield: the script path exists (`Behavior_PostProcessChain_LostShield` calls the controller's
  `BeginLostShield`, which makes an instance of a player chain's material effect and sets its health parameter to
  health over max health on a timer; `EndLostShield` clears it), but the install holds 0 objects of that class and 0
  of `Behavior_PostProcessChain`. Nothing to draw. The controller and player pawn class defaults leave
  `LostShieldMaterialInstanceConstant` and `InjuredScreenFadeMaterialInterface` unset.
- Damage direction: `AddHUDDamageIndicator` sums hit directions for the HUD movie (`GD_HUD.HUDDefinition`: at most 3
  indicators, 0.5 s each); the HUD's "pain" fields (0.35 s, rotation 1000, offset 10) are a view kick. Neither is a
  post overlay; both are left to the HUD and camera lanes.

What the host does:

- `ScreenDefs::read` reads all of the above once at load (the census lines start `screen fx`): over the whole
  install for `--screen-census` and captures; in play over the packages already loaded plus `Startup` (where the
  player classes, the injured definition and the elemental status definitions are), since a whole-install index next
  to the loaded map does not fit this machine's memory, so other maps' level-hazard statuses are not seen there. `read_vitals` reads
  the local player's pawn after every world tick: health and shield by the combat crate's getters, `InjuredState` (enum `EInjuredStage`; down for
  any stage past `INJURED_Not`, read by value name), and
  the definitions of `StatusEffectComp.ActiveStatusEffects`; they travel in `WorldFrame::vitals`.
- Down: the overlay's settings are laid over the chain's resolved settings each frame
  (`apply_overlay`: each field whose `bOverride_` flag is set moves toward the overlay's value by the weight; bools,
  bytes and references switch at any weight above 0), the weight rising linearly to 1 over the 1 s fade-in, held
  while down, dropped at once on getting up. Bloom, depth of field, ambient occlusion and the grade then draw with
  it, as they read the chain's settings per frame. How the game's native `UpdatePlayerPostProcessOverlay` blends is
  not read: the blend, the linear ramp and the override-flag mapping are UNVERIFIED. As read, `bEnableSceneEffect`
  false turns the grade's colour off while down (the grade lane's reading of that flag, also UNVERIFIED), so the host
  shows no desaturation from the overlay; the grey look the game presumably gets from `Mat_Desat_Screen` is not drawn
  (next point).
- Screen particles: on a status starting (or on going down), its template is spawned into the scene's particle world
  (lane V4-PSYSSIM) and placed each frame 20 uu ahead of the camera on the camera's axes, scaled so the 16-unit
  content width spans the view's width at that depth (the host's reading of `ContentDims` and `FitToViewport`,
  UNVERIFIED). On the status ending (or getting up) the system is deactivated and its live particles finish. A
  template none of whose emitter materials has a textured particle look is not spawned and is listed with why: this is
  `Part_DownState_Screen`, whose stripped scene-colour material would otherwise draw as a flat white sprite over the
  view, which is not what the game draws.
- Off costs nothing: healthy and unaffected, the chain's overlay is `None` (one check in `begin`) and no system is
  spawned; the per-frame call is a few comparisons inside `profile::scope("screen fx")`.

Not drawn, and why (also printed by the census): enemy melee and the other `Behavior_ScreenParticle` events (no enemy
attacks in play, so no input); the HUD's damage direction (HUD lane); low health and lost shield (no behaviour in the
data); the stop parameters over time (the particle reader evaluates a particle parameter at its constant, so a stop
does not fade by the parameter); the down-state desaturation (material graph stripped).

Captures: `OW_CAPTURE_SCREEN=injured,status:NAME` forces vitals for a capture (printed as a capture stand-in, not the
game's), and `OW_CAPTURE_SCREEN_SECONDS` (default 2.5 s) says how long the state has lasted at the view's first frame:
past the 1 s overlay fade-in, inside the status particles' single 5 s play (the fire screen particle is one burst of
4.9 s life, so the map's 8 s warm-up would show it finished). On this machine's copy, which lacks the streamed
texture files, the fire screen texture decodes from a low mip and draws blocky and untinted (its colour comes from a
stripped graph); the shock screen particle draws as a blue glow over the view. Neither has been compared with the
running game.

Verified: the counts and values above are what the repo's readers decode from the install, and the host draws what
this file says it draws (host captures and the unit tests). UNVERIFIED: everything about how the game's natives blend
the overlay, place and scale screen particles, and run the stop parameters; nothing here was seen in the game.
