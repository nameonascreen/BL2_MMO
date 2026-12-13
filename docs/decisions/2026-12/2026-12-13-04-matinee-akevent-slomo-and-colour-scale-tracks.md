## 2026-12-13: Matinee AkEvent, slomo and colour-scale tracks

AI-assisted (Claude Code).

**Context.** After decision 2026-12-13-02, Glacial's director Matinees still had tracks the host did not play: AkEvent
(sound and voice), slomo and colour scale. Knuckledragger's intro (`InterpData_1`) uses all three.

**Decision (BL2_MMO fork; host code only).**

- **AkEvent track** (`AkAudio.InterpTrackAkEvent`).
  - Its `AkEvents` keys are read by position: a float time, then an AkEvent object. The struct's field names are not
    in the notes.
  - A key crossed while the Matinee plays forwards posts its event through the dialog audio queue (decision
    2026-12-12-15) as a 2D one-shot. Events with `_VO_` in the name play at the voice-over volume, which is a host
    reading of the naming; the rest play at the effects volume.
  - With no live audio bridge the event is dropped.
  - Not positioned on the group's actor, and backwards play posts nothing (UNVERIFIED).
- **Slomo track.** Its `FloatTrack` value is written to the WorldInfo's `TimeDilation`, which the world clock and
  Kismet already use. The value found when the track first plays is kept and written back when the op deactivates.
  This is public UE3's rule (UNVERIFIED for BL2).
- **Colour-scale track.** Its `VectorTrack` value multiplies the frame: a multiply-blend pass under the fade, and the
  same on screenshots.
  - It is released when the op deactivates or the level changes.
  - A factor above 1 cannot brighten here: the blend clamps the source to 0..1, whereas the game scales in its HDR
    post-process (UNVERIFIED).
- Under `OW_KISMET_TRACE`, a track class the host does not play is listed with its property names.

**Verified.** In the host:
- Knuckledragger's intro (forced with `OW_KISMET_ACTIVATE`) reports no track not played.
- It posts its 3 AkEvent keys, and its director cuts with a zoom from 50 to 28.7 degrees.
- Slomo slows it: 5.7 s of Matinee time after 16 s of world time.
- The window shows a low-angle shot of Knuckledragger at 3 s, and the warm-tinted boss-introduction shot at 12 s.
- The Bullymong scene posts `Ak_Play_Cin_Claptrap_Eye_Stolen` and its two voice lines.
- `cargo test -p ow-host`: 716 passed. Sanctuary_P headless is unchanged.

**Not verified / open.**
- The events' sound itself: the cloud test data has no Wwise banks.
- Property tracks on Knuckledragger's intro target a `DominantDirectionalLight` component that does not load (the
  sun's colour during the scene); they are noted, not played.
- Actor and script `PlayAkEvent` calls outside Matinee are still counted no-ops.
- Nothing has been checked in the running game.
