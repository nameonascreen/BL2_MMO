## 2026-12-09: Melee and grenade throwing in play, read from the script and the packages

AI-assisted (Claude Code). BL2_MMO fork.

Lane R5-MELEE-GRENADE of the visual parity plan, round 5 (dated 2026-12-09). Before it, play had no melee and no
grenades, and nothing in play called the reload cancel rule of R3-AMMO.

**Tools.** bl-sdk live reads and REA are not installed on this machine: nothing was read from the running game or
decoded with REA, and nothing was substituted for them. The executable was not analysed. Evidence: the installed
script, read locally with `research/script_disasm.py` (listings under ignored `local/analysis/r5-melee-grenade/` and
`local/analysis/r4-loadout/`, none reproduced); the own-words notes `NATIVE_AI_MELEE.md` (`MeleeDefinition.MeleeAttack`,
its cone trace and hit application) and `NATIVE_WEAPON_FIRING.md` section 2.1 (projectile actors); the retired host's
live frag throws in `WEAPON_PROJECTILES.md` sections 3, 12 and 14; data read with `ow-package --def-dump` and
`--behavior-dump` and the host's own readers. **Every rule below is UNVERIFIED in the running game** unless it names
the live record it agrees with.

**What is read** (`crates/ow-host/src/melee.rs`, `grenade.rs`):
- The binding action names: `Melee` and `Grenade` (the `ActionName`s of `GD_Input.Actions.InputAction_Melee` and
  `InputAction_ThrowGrenade`, whose `OnBegin` behaviours call `Behavior_Melee` and `Behavior_ThrowGrenade`). V and G
  without the bindings.
- The hold tables' action codes by name from `BodyWeaponHoldDefinition.EBodyWeaponAction`: `BWA_Melee` and
  `BWA_ThrowGrenade` (the enum also names `BWA_FireRecoil`, the code the fire entries use).
- Melee timing: the first-person move of the hold (`WeaponHold_Player_Default`'s `WeaponAnim_Melee`, clip `Melee`)
  gives the shared action's length: its clip's `SequenceLength` over `RateScale` x `PlayRate`, searched in the arms'
  sets as the view model searches them (0.7 s for the Siren arms). The hit lands at the third-person move's
  `SMNotifies` entry that runs a `Behavior_MeleeAttack` (0.3 s). That behaviour names the melee definition
  (`BehaviorData_PlayerMeleeAttack_Siren`: `bUseTargetCone`, `TraceDistance` 330, `ConeAngle` 40, `HitStartOffset`
  X -30, `Knockback` 0.1, all three allegiance flags, `Damage` `Init_PlayerMeleeDamage`).
- Melee damage: `Damage` evaluated by `ow-attr` with a `WillowPlayerReplicationInfo` from its class defaults as the
  context, its `ExpLevel` the player's level (the formula's `PlayerExperienceLevel` is an `ExpLevel` property read on
  the replication info): 22.6 at level 1, 2,655.6 at level 40 (2.5 x 8 x 1.13^level). The player's skills, gear and
  `InstigatedMeleeDamageAddedBuff` are not in that context: UNVERIFIED.
- Grenade: the save's equipped mod is not read (packed item serials). `--grenade FILE` (the weapon files' format) or,
  as a labelled stand-in, the stock `GD_GrenadeMods.A_Item.GrenadeMod_Standard`, its `DefaultProjectileDefinition`
  (`Grenade_DefaultFrag`): `SpeedFormula` 1700, `UpwardVelocityBonus` 270, `GravityScaling` 0.8, `AtRestSpeedThreshold`
  20, `MaxLifespan` 14, `Resource` and `ResourceCost` 1, its `Damage` evaluated with a projectile context at the
  grenade's level (63.28 at level 1, the value the live session confirmed, section 14), the mod's constant
  `ProjectileBaseValues` (momentum 10,000), and its behaviour graph decoded by `ow_behavior` (spawn: a 6 s timer; a
  world contact: bounce at 0.4, then through a gate of one a 1.8 s timer; either timer detonates; the explosion: radius
  500, `bDisableRadiusDamageFalloff`, `Explosion_ExplosiveMaster`). Timer ids and operations are read by enum name
  (`BTIMER_<n>`, `BETF_Start`). The throw's length is the first-person `grenade_throw` clip (1.03 s with the pistol set,
  last searched first); the release is the third-person throw move's notify (0.5 s) whose behaviour collection holds
  `PlayerBehavior_SpawnCurrentProjectile` (`bConsumeResource`, `bSpawnFromLeftHand`).
- The grenade pool: the save's `ResourceData` entry for the projectile's resource (definition, `UpgradeLevel`,
  `Amount`), else its default pool definition, through R4-LOADOUT's pool reader. Neither the maintainer's save nor a
  new character holds a grenade (amount 0, `StartingValue` 0), so scripted runs set the pool with the host test input
  `OW_GRENADE_COUNT` (labelled in the log; not a game value).

**The rules** (each from the script unless said):
- A shared weapon action (`PerformSharedWeaponActions`, `WeaponActionComplete`, `WillowWeapon.WeaponBusy`): starts only
  when no action runs and the weapon is not putting down (`WeaponPuttingDown.CanPerformAction` is false); a length of
  0 or less is 1 s; it stops a reload (the refill not yet done stays undone: R3-AMMO's cancel rule, now called) and
  leaves the firing state; while it runs the trigger, R, weapon switches and a second melee or throw are refused; at
  its end the weapon returns to the state it left, an interrupted equip starts again from its full time (UNVERIFIED that
  `WeaponEquipping.BeginState` restarts its timer), and `CheckReload` reloads an empty magazine. A trigger held from
  before the action fires again after it; one pressed during it does not until pressed again (public UE3 pending-fire
  behaviour, UNVERIFIED).
- Melee: `MeleeSelfChance` reads 0, so the self-melee branch never runs; no action skill overrides it in this lane.
  The hit is the note's cone trace (low confidence there): from the eye and view (the native trace source is not read),
  shifted by `HitStartOffset`; the pawn within `TraceDistance` (3D, UNVERIFIED) whose direction is nearest the forward
  line within `ConeAngle` (the angle whole, as the note reads the cone), with a clear line through the collision. The
  momentum is the note's knockback rule (direction x `Knockback` x 100,000). A direct hit of the forward trace on a
  pawn is not tested (no pawn shapes in the play collision).
- Grenade: `CanThrowGrenade` needs the pool to hold the cost (else "out of grenades"); the release spends it; the
  grenade starts at the retired host's live offset (80 ahead, 20 left of the eye; read with another grenade mod:
  UNVERIFIED for this one), with the forward speed plus the upward bonus in world Z (inferred live, section 14), and
  falls at `GravityScaling` x -1000 (the live base; the `DefaultGravityZ` class default reads -500 and does not explain
  it). Bounces reflect the velocity about the normal and scale it by the elasticity (UNVERIFIED reflection; the live
  speed losses agree with the elasticities). A contact below `AtRestSpeedThreshold` on a floor (normal Z of 0.7 or
  more, a host limit) rests it and raises `OnComeToRest`. Explosion victims are the pawns within the radius by centre
  distance (as the live session measured), damage by `ow_combat::firing::radius_damage_scale`, momentum
  `MomentumFormula` x the radius scale.
- Both hits go through play's combat path as the gun's shots do: victim, damage number and momentum are logged; what the
  number does to a pawn is `weapon::target_damage()` (no hit chain on world pawns in play yet). The explosion's
  particles are a `CombatEvent::Explosion` of the definition's element, drawn where the combat table holds that
  element's explosion (it does for a Maliwan pistol).
- The arms play the hold's melee and throw moves on their node at their `PlayRate`. The weapon type lists no
  weapon-mesh melee animation (equip, fire, idle, put-down and reload lists only), so the gun keeps its idle.

**Not modelled, each named in the run's report:** the mod's attribute-based `ProjectileBaseValues` (`GrenadeDamage`,
radius, fuse, children, status) and its parts' slot effects; `OnHitDamagableObject` (pawns have no collision);
`Behavior_ChangeSpin` and `ProjectileBehavior_TagPayloadType` (counted, not run); the grenade's mesh and trail; the
melee definition's `OnHitEnemy` behaviours and the camera animations; the instigator's self damage; the HUD's grenade
count and out-of-grenades notice.

**Play scripts:** a segment whose name's first word is `melee` or `grenade` presses the key on its first tick, as
`reload` and `switch` do. **Captures:** the seventh `OW_CAPTURE_HANDS` field takes `M` (melee) and `G` (throw) beside
`R`; the fifth field is how far into the move the first frame is.

**Files:** new `crates/ow-host/src/melee.rs`, `grenade.rs` (with their tests), `crates/ow-combat/src/melee_cone.rs`;
marked hooks in `play.rs`, `sim.rs`, `loadout.rs`, `ammo.rs`, `weapon/view.rs`, `capture.rs`, `args.rs`, `main.rs`,
`lib.rs` and `ow-combat/src/lib.rs`. No sensitive file, no new dependency.
