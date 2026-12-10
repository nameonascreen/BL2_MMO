## 2026-12-10: Walk bob moves the eye and weapon bob the arms

AI-assisted (Claude Code).

The maintainer asked for weapon sway and bob. The bob rules were already written in our own words in
`docs/verification/NATIVE_PLAYER_MOVEMENT.md` (section 15 step 5, the eye-height update's bob; section 16,
`WillowPawn.WeaponBob`); this change implements them. Sway (the view model's lead behind the camera) is not: how
`ViewModelRotationAmt`, `ViewModelTranslationAmt`, `LeadingSpeed`, `MaxPitchLead`/`MaxYawLead` and
`ViewModelRotationOriginOffset` combine was never read (`NATIVE_WEAPON_VISUALS.md` section 7). It waits for an analysis
of the executable on the maintainer's PC.

**What changed.**

- `ow_assets::movement::mover::Mover` keeps `BobTime` and `WalkBob` and runs section 15 step 5 every tick after the
  eye height:
  - Amplitude b = `Bob`, clamped to +-0.05, or `BobBaseValue` x the sprint definition's `BobScalar` while
    sprinting.
  - On the ground, `BobTime` advances by dt x (0.7 x horizontal speed / `GroundSpeed` + 0.3) at 10 uu/s or more,
    else by dt x 0.2.
  - Above 10 uu/s, `WalkBob` = right vector x b x speed x sin(8 BobTime) sideways, and b x 0.75 x speed x
    sin(16 BobTime) up.
  - Airborne, `BobTime` resets and `WalkBob` decays by (1 - min(1, 8 dt)).
- `Mover::eye` adds `WalkBob` (section 17, the pawn view location).
- `Mover::weapon_bob(damping)` is section 16.
- `pawn_data::read_player` reads `Bob` and `BobBaseValue` from the pawn archetype and `BobScalar` from the sprint
  definition. The fallbacks are 0.005, 0.005 and 1.
- The arms (`weapon::view`) are placed at the eye without `WalkBob`, plus `WeaponBob(BobDamping)`. `BobDamping` is
  the weapon type's, else 1, now kept in `ViewDefs.bob_damping`. `sim::ViewPose` carries the pawn's `WalkBob` and
  vertical velocity (`BobPose`); they are zero for the fly and menu cameras.

**Verified.** A synthetic test (`walking_bobs_the_eye_and_a_jump_lets_it_decay`): no bob standing still; running
peaks reach the documented amplitudes; `WeaponBob` scales `WalkBob`; `BobTime` resets in the air.
`cargo test -p ow-assets -p ow-host` passes.

**UNVERIFIED.**

- None of this has been compared with the running game.
- Where BL2 adds the weapon bob to the arms is the public UE3 weapon placement (the pawn eye plus the weapon bob),
  not read for BL2.
- The right vector is taken from the view's yaw only.
- The sprint scalar's size: section 15 notes it may shrink the amplitude a hundredfold; the value is read from the
  packages as it stands.
- Footsteps on the bob phase (section 15 step 6) are not wired; the host's footstep cues are unchanged.
