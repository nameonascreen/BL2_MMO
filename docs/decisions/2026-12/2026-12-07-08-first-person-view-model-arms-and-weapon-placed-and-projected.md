## 2026-12-07: First-person view model: arms and weapon placed and projected by the weapon type, muzzle socket and tracer beam ends

AI-assisted (Claude Code). BL2_MMO fork.

Lane V2-VIEWMODEL of `docs/fork/VISUAL_PARITY_PLAN.md`. New module `crates/ow-host/src/weapon/view.rs` (with
`view_tests.rs`); small marked hooks in `weapon.rs` (the module), `anim/arms.rs` (`from_parts`, `Arms::reset`),
`render.rs` (`SceneRenderer::encode_with_foreground`), `particles/types.rs` (`BeamEnds`, `set_beam_ends`, the beam
path taking them), `particles/combat.rs` (`CombatFx::muzzle`, `CombatDefs::plan_at`, the tracer's beam ends, three
census counters), `capture.rs` (`OW_CAPTURE_VIEWMODEL`, `OW_CAPTURE_WEAPON`, the view model in the frame), `play.rs`
(`PlayDrawer::with_view_model`, drawn in `draw_world`, its muzzle given to the combat effects) and `main.rs` (loaded
when a weapon type is named).

Tools: bl-sdk live reads and REA are not installed on this machine, and no real-game session was asked for. The
evidence is the installed packages read with `ow-package --def-dump` and this repository's readers, the earlier live
reads recorded in `docs/verification/WEAPON_VISUALS.md` (sections 2, 8 and 10) and
`NATIVE_PHASELOCK_PRESENTATION.md`, and public UE3 behaviour (named below). **Everything is UNVERIFIED against the
running game** ("the host drew this").

### What the packages say

- `WeaponTypeDefinition` (Maliwan pistol type): `PlayerViewOffset` (15, 4, 2), `FirstPersonMeshFOV` 45,
  `AttachmentData.FirstPersonAttachmentSocket` `Weapon`, `MuzzleFlashSocket` `Muzzle`, `BoneToHideOnMesh` None,
  `GestaltMesh` `Weap_Pistol.GestaltDef_Pistol`; it also sets `ViewModelRotationAmt`, `ViewModelTranslationAmt`,
  `ViewModelLeadPivotName`, `ViewModelRotationOriginOffset` and `BobDamping`. Its part lists are empty: parts come
  from a balance's `WeaponPartListCollection`.
- `GestaltSkeletalMeshDefinition`: one `GestaltSkeletalMesh` holding every pistol part variant (59 fragments,
  22854 triangles), `GestaltInfos[0].Parts` (name, material slot, first index, triangle count) and
  `GestaltSocketMappings` (a fragment's `Muzzle` to `Pistol_Barrel_<M>_Muzzle` and so on). The mesh carries 60
  sockets.
- Maya's `BodyClassDefinition.FirstPersonHands`: a `GearboxSkeletalMeshComponent` with mesh `Char_Siren.Hands_Siren`,
  three AnimSets, the hands AnimTree, translation and rotation 0, scale 1, `CastShadow` false, `FOV` 0. The mesh has
  2 sockets; `Weapon` is on `R_Weapon_Bone`.

### What the host does

- **Placement:** the arms are turned with the view; their pose's `Camera` bone is put at the eye plus
  `PlayerViewOffset` plus the idle clip's `Camera` offset (9.42, -2.15, -0.36), both along the view's forward, right
  and up axes. In the idle pose that is the live rule recorded in WEAPON_VISUALS.md section 10 (arms origin = eye +
  `PlayerViewOffset`), and it is the retired host's rule (bone positions matched the live ones to about 0.1 cm). That
  the arms take the view's rotation unchanged is UNVERIFIED. The gun hangs from the arms socket the type names
  (socket offset, then the bone's pose, then the arms' placement: UE3's socket rule, public, UNVERIFIED for BL2), in
  its bind pose, its hidden bones collapsed to zero scale (UE3 `HideBone`, public, UNVERIFIED).
- **Parts:** a weapon file's (`--weapon`, `OW_CAPTURE_WEAPON`), else for captures the first weighted part of each
  enabled slot of `GD_Weap_Pistol.A_Weapons.Pistol_Maliwan` (elemental left out): a labelled stand-in, not a roll.
  Each part draws its gestalt fragment name and the non-`None` additional names; a `*_None` part draws nothing
  (WEAPON_VISUALS.md section 2). The material part's `Material` replaces the mesh's slot 0 (a host reading). The
  capture's combat table now gets the same parts.
- **Projection:** `FirstPersonMeshFOV` as a horizontal angle at the frame's aspect (the reading six real frames fit,
  WEAPON_VISUALS.md section 10), near plane 1 uu, its own cleared depth buffer, so walls never cut it (the effect of
  UE3's foreground depth priority group, which BL2's script uses for first-person hand effects). Sway and bob are not
  applied: the fields exist, the native rule that uses them is not read.
- **Lighting:** sun, sky and the camera's run-time light list (the skin shader). No dynamic shadow map: the host's map
  is fitted to world casters near the eye, the view model's true position is inside the player's capsule and drawn
  with another projection, the hands component does not cast (`CastShadow` false), and UE3 games normally keep the
  foreground group out of world shadows. The game's `ArmsDynamicLightEnvironment` is not wired (a gap: the sun is
  unshadowed on the view model indoors).
- **Order:** the view model is drawn into the HDR scene image after the world (ink, translucency, particles) and
  before the after-scene chain entries. The packages give `UberPostProcessEffect` (bloom, grade, tone map) and
  `FXAAEffect` `SceneDPG` `SDPG_PostProcess`, which public UE3 runs after the foreground group, so BL2 grades the view
  model; before this lane the arms were drawn after the chain onto the output. The edge detection is
  `SDPG_WorldPreAlphaPostProcess` and stays on the world only; the real game shows ink on guns (WEAPON_VISUALS.md
  section 8), an open gap.
- **Muzzle:** the type's `MuzzleFlashSocket` mapped through the first drawn fragment that maps it, the socket's pose
  on the gun each frame. The flash and tracer are world particles drawn with the world projection, so the combat
  effects get the muzzle moved, at its own view depth, to where the world projection shows the foreground muzzle on
  screen (a host rule). From there the flash and tracer face the shot's end. The world's particles draw before the
  view model, so the gun covers the part of a flash that overlaps it.
- **Tracer:** `particles::types::set_beam_ends` sets a beam emitter instance's source and target (as UE3's
  `SetBeamSourcePoint` / `SetBeamTargetPoint` do for script; BL2's native use is not read). The tracer's beams run
  from its spawn point to the fire event's `end` whatever the template's `BeamMethod` (a host reading).

### Census (Sanctuary `start_street`, `OW_CAPTURE_FX=fire@start_street`)

View model pieces: the arms (47 bones, 1 textured section, 3692 triangles) and the gun (3 of 59 fragments drawn:
`Pistol_Body_Maliwan`, `Pistol_Grip_Bandit`, `Pistol_Barrel_Bandit`; 1471 triangles; 3 textured sections). FOV used
45 degrees horizontal (26.2 vertical at 16:9). Attach socket `Weapon` found on `R_Weapon_Bone`; muzzle `Muzzle` mapped
to `Pistol_Barrel_Bandit_Muzzle`, found on bone `Barrel`, on 3 of 3 frames. Combat: muzzle 1 and tracer 1 spawned,
tracer beams set 1, tracers with no beam emitter 0, shots from the drawn muzzle 1.

**The pose:** the hands' clips read from the packages decode 4 sequences and refuse 59 (`AKF_PerTrackCompression`,
which lane V2-ANIMSEQ's decoder refuses by name), so the tree falls back to the reference pose: arms hanging, the gun
about 80 uu below the eye and outside the 26-degree foreground view. The game-FOV capture therefore shows no view model
(its muzzle flash and tracer start below the frame). A debugging switch, `OW_VIEWMODEL_FOV=<horizontal degrees>`,
widens the foreground view; at 150 the capture shows the arms (reference pose), the gun in the right hand, and the
flash and tracer starting at the gun (labelled in the census; not the game's look). With the idle clip (a `.psa`
export under `--arms`, or a decoder for per-track keys) the anchor puts the arms where the live read did.

UNVERIFIED: every rule above in the running game; the arms' rotation; the gun's material slot rule; the
screen-matched muzzle; drawing the tracer to a set target for any `BeamMethod`; the post order beyond the packages'
`SceneDPG` values and public UE3.
