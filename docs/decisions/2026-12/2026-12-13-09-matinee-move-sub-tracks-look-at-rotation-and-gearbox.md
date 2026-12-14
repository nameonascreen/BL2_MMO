## 2026-12-13: Matinee move sub-tracks, look-at rotation and Gearbox behavior tracks

AI-assisted (Claude Code).

**Context.** A census of the `InterpTrack*` export classes in the 552 installed package files (scratch probe outside
the repository; only counts recorded) shows which track kinds the game's Matinees use:

| Count | Track kinds |
|---|---|
| over 1 000 each | Move, Toggle, AkEvent, FloatProp |
| 923 | FloatMaterialParam |
| 425, 406, 388 | ColorProp, Event, Visibility |
| 255, 181 | VectorMaterialParam, AnimControl |
| 109 | MoveAxis |
| 103 | Behaviors |
| 81, 75 | Director, VectorProp |
| 33, 22, 18 | Fade, Slomo, ColorScale |
| 11 | FloatParticleParam |

Single exports of other classes are class defaults.

The host refused move tracks with sub-tracks (the 109 `InterpTrackMoveAxis`, 66 of them in Boss_Cliffs) and move
tracks with `RotMode` `IMR_LookAtGroup`. It did not play `WillowGame.InterpTrackBehaviors`, Gearbox's own track.

**Decision (BL2_MMO fork; host code only).**

- **Move sub-tracks.** When an `InterpTrackMove` has `SubTracks` (`InterpTrackMoveAxis`, each a `FloatTrack` and a
  `MoveAxis`), each translation axis and each rotation axis (Euler degrees: X roll, Y pitch, Z yaw) comes from its
  own curve. An axis with no keys is 0, and the track's length covers every axis.
  - A sub-track with lookup keys, an unknown axis, or an axis given twice is refused.
  - The sub-track objects are loaded before they are read.
  - This is public UE3's rule (UNVERIFIED for BL2).
- **Look-at rotation.** `IMR_LookAtGroup` turns the actor to face the actor of the group named by
  `LookAtGroupName`: yaw and pitch toward its current location, no roll. With no such group the actor keeps its
  rotation. This is public UE3's rule (UNVERIFIED).
- **Behavior track.** Its `BehaviorEvents` keys are read by position: a name, then `KeyTime`. The cooked struct
  carries the name before the time, though the script declares only `KeyTime`.
  - The track's `BehaviorProviderDefinition` becomes a kernel provider (`ow_behavior::kernel::Provider`), with the
    group's actor as consumer, registered once.
  - A key crossed while playing forwards fires the provider event of the key's name. This reads the native
    `BehaviorKeyFrameEvent(GroupActor, SpecializedEventName, InConsumerHandle)` by its name and parameters only.
  - The provider's clock advances with the Matinee's forward position (for delayed links).
  - Behaviors run through the kernel's registry and the host's script-behavior fallback (decision 2026-12-05-61).
    UNVERIFIED.

**Verified.** In the host, Boss_Cliffs_P with `LaserTraps.SeqAct_Interp_0` and `BunkerTitleCard.SeqAct_Interp_2`
forced:
- no move track is refused any longer;
- 66 behavior keys fire with no error;
- the scene places 54 749 poses on 61 actors (31 685 on 37 before).

A unit test with invented curves covers the axes. `cargo test -p ow-host` passes. No halt.

**Not verified / open.**
- What the laser traps' behavior chains do on screen.
- `InterpTrackFloatParticleParam` (11) is not played yet.
- Light-shaft and camera post-process struct tracks are noted, not played.
- Nothing has been checked in the running game.
