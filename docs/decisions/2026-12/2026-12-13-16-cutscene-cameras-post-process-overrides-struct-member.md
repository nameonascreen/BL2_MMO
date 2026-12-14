## 2026-12-13: Cutscene cameras' post-process overrides: struct-member property tracks and the director camera's CamOverridePostProcess

AI-assisted (Claude Code).

**Context.** Matinee property tracks on camera actors name members of the camera's post-process override struct
(`CamOverridePostProcess.DOF_FocusDistance`, `.DOF_FocusInnerRadius`, `.DOF_MaxFarBlurAmount`, `.Bloom_Scale`). The
runner noted them as "does not resolve", because its path walk follows object properties only. Nothing applied a
cutscene camera's override, so cutscenes showed the level's own depth of field and bloom.

**What changed (BL2_MMO fork; UNVERIFIED in the running game).**
1. **Struct-member property tracks.** A property-track path `Struct.Member`, where `Struct` is a struct property of the
   actor, writes the member: a float, or a vector/colour of floats. This is stock UE3's property track on a struct
   member. The struct's `bOverride_` flags are left as the data has them.
2. **The director camera's override.** While a Matinee director's camera is the view, that camera's
   `CamOverridePostProcess` is converted to the post chain's settings and published with `CamOverridePostProcessAlpha`
   (1 when not declared). This happens only when its `bCamOverridePostProcess` is set. The post chain lays it over the
   resolved settings (after the screen overlay) through the existing `apply_overlay` (decision of lane V5-SCREENFX):
   fields whose `bOverride_` flag is set move toward the camera's value by the alpha. This is public UE3's camera actor
   rule. The override goes when the Matinee stops or the level changes.
3. `OW_CAMERA_POST=0` turns the override off, for comparison shots.

**Host results** (host runs only):
- Frost_P's Bloodshot Stronghold intro (`BloodshotSlums.SeqAct_Interp_0`, forced): the camera property-track notes are
  gone. Windowed shots at 1280x720 with the override on and off differ over the whole frame (mean 2.7 levels). With it
  on, the scene is visibly softer (the camera's depth of field).
- Whether the amount matches the game is not checked.
- Tests: ow-host 720 passed.
