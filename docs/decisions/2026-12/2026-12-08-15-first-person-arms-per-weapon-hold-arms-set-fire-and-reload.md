## 2026-12-08: First-person arms per weapon hold: arms set, fire and reload moves, recoil scale, additive order

AI-assisted (Claude Code). BL2_MMO fork.

Code: `crates/ow-host/src/weapon/view.rs`, `anim/arms.rs`, `anim/tree/eval.rs` (with its tests), one marked line in
`anim/package_clips.rs`, `sim.rs`, `play.rs`, `capture.rs`. Tools: bl-sdk and REA are not installed here; nothing
was read from the running game or from native code. Evidence: the packages, read with `ow-package --object-dump`,
and host captures.

What the packages say (read 2026-12-08):

- A `WeaponTypeDefinition` names its first-person hold by `BodyWeaponHoldName` (`Pistol`, `Rifle`, `SMG`, `Shotgun`,
  `SniperRifle`, `RocketLauncher`). Maya's `BodyClass_Siren` lists no holds and points through
  `WeaponActionParentClass` to `GD_PlayerShared.Character.BodyClass_PlayerShared`, whose `FirstPersonWeaponHoldDefs`
  are `GD_PlayerShared.WeaponHolds1st.WeaponHold_Player_<Hold>`, with `DefaultFirstPersonWeaponHoldDef`
  `WeaponHold_Player_Default`.
- Each hold has an `AnimSetList` (the pistol's `Anim_1st_Person.1st_Person_Pistol`, the rifle's
  `1st_Person_AssaultRifle`, and so on) and `WeaponActions`: per posture, actions by code (1 fire, 3 reload, as the
  entries read), each a list of `SpecialMove_FirstPerson` objects, some gated by an `Expression`.
- The default hold's fire move is `WeaponAnim_Fire_Recoil`: clip `ADD_Fire_Recoil` on node `WeaponRecoil`, blend
  out 0.1 s, rate 1. `ADD_Fire_Recoil` has `bIsAdditive` true, `RateScale` 2, 17 frames. The pistol hold's own fire
  moves are both gated (revolver and fan-fire variants; `Fire_Fan_Recoil` is a full pose, not additive).
- The type's `RecoilAnimScaleCurve` (Maliwan pistol 0 to 0.5, 10 to 0.3; Bandit pistol 1.0 to 1.2; Bandit rifle
  0.5 to 0.8) and `ZoomedRecoilAnimScale`.
- The hold tables have `bLeftHandIKEnabled` false for the first-person rifle hold: the left hand is the clip's.

What the host does now:

- The arms play the hold's `AnimSetList` instead of always the pistol set.
- A shot plays the hold's first ungated fire move, or the default hold's when every entry is gated (gated entries
  are not evaluated: UNVERIFIED). An additive clip adds; a full-pose clip blends over the tree by the weight. The
  weight is the curve's value at 0 times the move's blend-in and blend-out envelope. What the game feeds the curve
  is not read; 0 stands for the first shot (UNVERIFIED).
- R plays the hold's reload move (play: `crate::sim::ArmsCues`; captures: a seventh `OW_CAPTURE_HANDS` field `R`). C
  or left Ctrl selects the tree's crouched posture, Shift held while moving forward the sprinting posture, and
  falling physics the falling node's idle. These drive animation only: crouch does not change movement yet, and the
  game's posture rules are not read.
- **Additive order changed for every bone:** the delta now applies after the base in the parent's frame
  (`delta * base`, UE3's public accumulate order). The earlier `base * delta` for non-root bones made the pistol's
  recoil throw the gun and hand across the screen; with `delta * base` the gun kicks up and back and settles by
  0.2 s (A/B captures of the Bandit pistol at 0.06 s and 0.2 s). This also changes the world pawns' additive nodes.
  Two synthetic tests now expect the new order. UNVERIFIED in the running game.

The gun mesh's own clips (added the same day): the type's `WeaponAnimSet` (the pistols' `Anim_1st_Person.Pistol`,
32 per-track sequences) is decoded onto the gestalt mesh, and the first ungated `AnimationName` of the type's
`WeaponIdleAnimations`, `WeaponFireAnimations` and `WeaponReloadAnimations` is sampled directly (fire while its clip
runs after a shot, else reload, else idle looping). The type's `WeaponAnimTree` is not run. The pistol hold's
reload moves are all gated, so R falls back to the type's reload animation (`Reload_BanditMade` for the Bandit
pistol) in the arms slot the type names (`AnimNodeSlotName`, `CustomAnimSlot`), when the arms sets hold a clip of
that name; blend times 0.2 s are host choices (UNVERIFIED).

Not done: ammo and reload timing are not hosted, so R only plays the moves; view-model sway and bob are not
applied; gated moves and animations are not evaluated.

Verification: `cargo test --release -p ow-host` 545 passed. Captures of six weapon types (Bandit pistol, rifle,
SMG, shotgun, launcher; Dahl sniper) at idle and two fire times were sent to the maintainer.
