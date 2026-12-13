## 2026-12-13: Matinee director cameras, fade tracks, quaternion moves and Matinee-driven skeletal actors

AI-assisted (Claude Code).

**Context.** Glacial_P has two Matinees with a director group, both started later by mission remote events:
- `InterpData_11`, the Bullymong and Claptrap scene: three cameras, a title card, and skeletal mesh actors with
  move, anim-control and visibility tracks;
- `InterpData_1`, Knuckledragger's intro.

The host played none of the director's tracks. It refused move tracks with `bUseQuatInterpolation`, so the scene's
cameras never moved. It also drew skeletal mesh actors only where they stood at load, and not at all when hidden at
load.

**Decision (BL2_MMO fork; host code only, no parser change).**

- **Director.** An `InterpTrackDirector`'s `CutTrack` keys (`Time`, `TargetCamGroup`) are read by property name.
  - Each update, the last cut at or before the Matinee position names a camera group. That group's actor
    (a `CameraActor`), as this update's tracks leave it, is the view: `Location`, `Rotation`, and `FOVAngle` as the
    horizontal FOV.
  - Before the first cut, or when the cut names no bound group, the player's view stays.
  - The window uses this view in place of the player's, and its FOV, while the op plays. The view is released when
    the op deactivates or the level changes.
  - Cut transition blends and the camera's aspect-ratio constraint (letterbox) are not applied.
  - This is public UE3's director rule; BL2's native is not read (UNVERIFIED).
- **Fade track.** An `InterpTrackFade`'s `FloatTrack` value is a fade to black, drawn when stronger than the HUD's
  fade. The colour is the default black (UNVERIFIED).
- **A director camera counts as cinematic**: the first-person view is not drawn under it.
- **Quaternion move tracks.** With `bUseQuatInterpolation` set, the orientation is slerped between the two
  neighbouring Euler keys, with the fraction linear in time and modes and tangents ignored. Position keeps the
  existing curve rules.
  - NATIVE_KISMET_MATINEE.md states this rule. The rotator-quaternion conversion is the standard pair for UE's axes,
    and the shortest-arc choice is UNVERIFIED.
  - Unit test: a yaw-only key pair, and a tilted constant pose round-tripped.
- **Skeletal mesh actors.**
  - Once a Matinee track has moved or posed one, the world lists it with its pawns, so the drawer follows its
    transform and anim-control clip. It has no collision or health, so hits and aim pass it by.
  - Props that are hidden at load are now loaded too and drawn once shown. The world sends every listed actor's
    `bHidden` each frame, which a visibility track changes.
  - Group anim sets are offered to skeletal props too. A set now has to match both ways: it tracks at least 3/4 of
    the actor's bones, and at least half of its tracks are bones of that actor.
- **Debugging switches:**
  - `OW_KISMET_ACTIVATE=<op name>` fires an op's first input on the first tick.
  - `OW_KISMET_MATINEES=1` lists the Matinees that have a director, with what can start them.
  - `OW_CINEMATIC_TRACE=1` prints each director update.

**Verified.** All in the host, not in the game.
- `InterpData_11`, forced with `OW_KISMET_ACTIVATE` in an xvfb window:
  - it fades in over 0.7 s;
  - it cuts between its three cameras (at about 4 s and 6 s), and the FOV goes from 70 to 50;
  - the cameras move along their quaternion tracks near the scene;
  - the window shows the Bullymong grabbing Claptrap (4 s) and a close-up of the Bullymong (8 s).
- The Claptrap, Bullymong and barge skeletal actors get their Matinee sets.
- `cargo test -p ow-host`: 716 passed. Sanctuary_P headless is unchanged (the same Kismet counts).

**Not verified / open.**
- Slomo, colour-scale and AkEvent tracks are still not played.
- The skeletal actors' facing has the same open question as decision 2026-12-13-01.
- The 8 s close-up looks very bright and flat; not looked into.
- Nothing has been checked in the running game.
