## 2026-12-08: Polar rotation keys decode w directly, matching UModel's decode

AI-assisted (Claude Code). BL2_MMO fork.

The maintainer's real-game screenshots (2026-12-08) showed the pistol held low on the right with the left hand on the
grip; the host drew it high in the middle with the left hand off the grip. The hands tree was ruled out first: the
top `WillowAnimNode_AddCameraBone` (an `AnimNodeBlend`) has `Child2Weight` 1.0, so the pose is the `Add` branch's
`Idle`, and the tree has no skeletal controls.

**Oracle.** UE Viewer (umodel), built locally from its public source (https://github.com/gildor2/UEViewer, MIT,
already listed in `THIRD_PARTY.md` as a run-only oracle), exported `GD_Siren_Streaming_SF` `1st_Person_Pistol` to a
`.psa` under ignored `local/umodel_hands/`. A capture fed that export (`OW_CAPTURE_ARMS_ROOT`, a fork diagnostic)
drew the gun and hands as in the real frames. `OW_DIAG_CLIPCMP` compares, per clip and bone, our decode with the
export: translations agreed exactly, rotations differed by up to 7.6 degrees in every clip.

**Cause and change** (`crates/ow-assets/src/anim_sequence.rs`, `polar`): the low field `d` of an
`ACF_PolarEncoded32` / `ACF_PolarEncoded48` key gives `w = 1 - d * d`, and the vector part has length
`sqrt(1 - w * w)`. Our reading took `d` as an angle over pi (`w = cos(d * pi / 2)`). The ring and step angles scale
by 1.5717963 rad, a little over pi / 2 (`POLAR_ANGLE_SCALE`). Both were learned by reading UE Viewer's decoder as a
format reference; no code was copied or translated, and the implementation is our own. Whether reading UE Viewer's
source this way needs its own provenance entry is the maintainer's call (rule 3).

**Verification.** After the change, all 44 clips of the set agree with the UModel export to 0.1 degrees on `Idle` and
at most 2.5 degrees anywhere (`Incap_F`'s hands; not chased). The idle, walk and strafe captures now match the
maintainer's real-game frame by eye (a different gun in the real frame). The same decoder serves every constant-key
polar sequence (the world pawns' 879), so their poses change too; none were re-checked. `cargo test -p ow-assets`
passes with three synthetic fixtures updated to the new rule. The fire recoil (`ADD_Fire_Recoil` applied at weight 1)
still swings the left hand up and the gun left: how the game's `WeaponRecoil` node scales and applies it is not read,
`UNVERIFIED`.
