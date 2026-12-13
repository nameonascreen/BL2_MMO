## 2026-12-12: Cinematic mode, Kismet default handlers and the new-game cinematic gate

AI-assisted (Claude Code).

**Context.** Glacial_P's opening scene (the ClaptrapIntro sequence in `Glacial_Dynamic`) never started in the host.
There were three reasons. First, `WillowSeqCond_ShouldStartNewGameCinematics` had no handler. Second,
`SeqVar_Player` gave no targets. Third, a Kismet action with an empty `HandlerName` called nothing, so
`ToggleCinematicMode` and `CameraFade` never reached the controller.

**Decision (BL2_MMO fork, host code only; no parser change).**

- **Default handler.** An action with an empty `HandlerName` calls "On" followed by the part of the class name after
  its first underscore (`SeqAct_ToggleCinematicMode` → `OnToggleCinematicMode`). This is UE3's documented rule;
  how BL2's native applies it is not read (UNVERIFIED).
- **Player variables.** `SeqVar_Player` and `SeqVar_PrimaryLocalPlayer` resolve to the local player controller.
- **New-game gate.** `WillowSeqCond_ShouldStartNewGameCinematics` takes Yes when the cached save holds no mission
  with a status above zero (or there is no save), and No otherwise. `OW_NEW_GAME_CINEMATICS=1/0` forces either
  output. This is a host stand-in, not the native rule (UNVERIFIED).
- **Latent stand-ins.** `SeqAct_StreamInTextures` fires All Loaded and then Out on the next update, reading
  `Seconds` as a maximum. `SeqAct_AkLoadBank` fires Finished at once. Both are UNVERIFIED.
- **Cinematic state.** The host reads the controller's `bCinematicMode`, `bCinemaDisableInput*`,
  `bCinematicModeHidePlayer` and `myHUD.bShowHUD` each frame. In cinematic mode it masks movement, look and button
  input as those flags say, and hides the first-person arms, view model, crosshair and HUD movies.
- **Fade.** The fade is drawn from the fields that the already-ported `WillowHUD.StartFade` writes. Opacity blends
  linearly from start to target over the duration, using WorldInfo time, and is drawn as a full-screen colour pass.
  The linear blend is UNVERIFIED.
- `OW_KISMET_TRACE=1` and `OW_CINEMATIC_TRACE=1` print the activations and the cinematic state.

**Verified.**
- In the host, Glacial_P now enters ClaptrapIntro: cinematic mode turns on from the second tick and Matinee
  `InterpData_2` starts.
- Sanctuary_P's headless run still has no halt and the same start position.
- `cargo test -p ow-host -p ow-vm`: 711 and 251 passed.

**Not verified.** Nothing above has been checked against the running game. Gearbox dialog
(`GearboxSeqAct_TriggerDialog`) still does not finish, so the scene stops at its first line. Director and camera
tracks and pawn animation tracks are not drawn yet.
