## 2026-12-08: View model hands react to movement and firing

AI-assisted (Claude Code). BL2_MMO fork.

The maintainer reported (video, 2026-12-08) that the pistol had no animations and looked held wrong. Code:
`crates/ow-host/src/weapon/view.rs`, `anim/arms.rs`, `anim/tree/eval.rs`, `anim/package_clips.rs`, `capture.rs`,
`play.rs`, `main.rs`.

Tools: bl-sdk and REA are not installed on this machine and no real-game session was run, so everything below is
`UNVERIFIED` against the running game. Evidence: the hands AnimTree's node list and the pistol AnimSet's clip names,
read locally from the packages, and the host's own census lines.

What changed:

- **Hands inputs.** The arms tree's `MoveAnim` (BlendBySpeed) and `RunSet` (directional) now get a speed and
  direction from the eye's horizontal motion between frames (skipped while flying). Before, they always got zero, so
  only `Idle` played. The census confirms `Run_F` and `Run_R` get weight while walking and strafing. Speeds over
  3000 uu/s (teleports) are ignored; the cap is a stand-in, not a game value.
- **Fire recoil.** A shot this frame starts the pistol set's `ADD_Fire_Recoil` additive clip, applied at weight 1
  over the tree's pose for the clip's length. The tree's own `WeaponRecoil` node is still not implemented; which
  clip the game picks per weapon, and at what weight, is `UNVERIFIED`.
- **Additive clips keep no bind translations.** `package_clips` filled the tracks an additive sequence lacks with the
  bind pose's translations, which added the bind offset a second time and threw the arms off screen. Additive
  sequences now skip that fill. This is a fix to our own clip assembly, not to package parsing.
- **Framed placement, tried and removed.** Turning the arms by the `Camera` bone's rotation as well as placing its
  position moved the gun about 5 uu left of the maintainer's real-game frames and is not what the live read measured,
  so the host keeps the recorded position-only rule.
- **Captures and timed shots (fork tools).** `OW_CAPTURE_HANDS="view:speed:dir_deg:shot_s:t_s;..."` forces the hands
  inputs, a shot time and a clock offset per capture view; `OW_PLAY_SHOTS` (seconds, comma-separated) writes timed
  screenshots in play. Both are stand-ins for checking poses without a live session.

Still wrong, against the maintainer's real-game screenshots (2026-12-08, a different gun) and the host's own captures: the
idle gun is drawn larger and further left than the real one and the bare left hand is in view (none is in the real frames); the recoil pose lifts the off hand in front of the gun at 0.03 s and
displaces the gun at 0.12 s, and the grip sits a few units left of the right hand's finger curl. Suspects: the
additive delta's composition against the base pose, the decoded `R_Weapon_Bone` track, and the unimplemented
`WeaponRecoil`, `AddCameraBone` and `AimState` nodes. A real-game reference of the idle hold and one shot is needed
before calling either right.

Verification: `cargo test --release -p ow-host -p ow-assets` passes (141 and 535); captures of idle, walk, strafe
and fire were taken on the cloud machine and sent to the maintainer. No real-game check.
