## 2026-12-09: Play hits reach the world pawns through their own script

AI-assisted (Claude Code). BL2_MMO fork. Lane R6-DAMAGE.

**Tools.** bl-sdk live reads and REA are not installed on this machine, and neither is the executable or Ghidra:
nothing here was read from the running game, decoded with REA or read from native code, and nothing stands in for
them. The script was read with `research/script_disasm.py` (listings under ignored `local/analysis/r6-damage/`, none
reproduced), the natives from the existing own-words notes, numbers from the installed packages (`ow-package
--def-dump`). **Every rule is UNVERIFIED in the running game.**

**Why.** Play fires guns, melees, throws grenades and casts Phaselock, but nothing it hit took damage: what a hit did to
a pawn was `weapon::target_damage()`, a `NotYet`, because the hit chain (`ow_combat::hit`) runs on a world's pawns and
play's hits never reached the world.

**What.**
1. **The hit chain is the game's script on the world VM** (`crates/ow-host/src/world/damage.rs`). Play sends each hit
   with the next world tick (`WorldTick::queue_hits`; the world thread applies them before it ticks and returns
   `WorldFrame::hit_outcomes`). Each hit runs the victim's installed `TakeDamage` through
   `ow_combat::hit::hit_placed` with the local player's controller as the instigator:
   `WillowAIPawn.TakeDamage` -> `WillowPawn.TakeDamage` -> `Pawn.TakeDamage` (preconditions, friendly fire through the
   game info, `ReduceDamage`, the pipeline's `AdjustDamage` with its level, source, element, hit-region, armour and
   surface stages and the shield first, `SetHealth`, `NotifyTakeHit`, `TookDamageFromEnemy`, then
   `HandleHealthDepleted` -> `Died` -> `PlayDying` at zero health or `HandleMomentum` and `PlayHit`), then
   `StartCringe`, `CheckInjured`, `PlayHardFlinch` (by the damage type's `bCauseHardFlinch` and `HardFlinchPercent`)
   and the mind's `NotifyAttackedBy`. Nothing of the arithmetic is play's.
2. **What each hit carries.** `ow_combat::hit::HitPlace` (new) fills `HitLocation`, `Momentum` and `HitInfo.BoneName`,
   which a plain hit leaves at zero. The gun: the play weapon is built again in the world VM from its weapon file (as
   `ow-package --combat-run weapon:` builds it; the loadout registers each file), then `shot::plan_shot` gives the
   pellet damage, `InstantHitDamageTypes[0]` (the source class), the damage type definition, the impact definition and
   the weapon as causer; one `TakeDamage` per pellet. Play has no spread, so every pellet meets the same pawn
   (UNVERIFIED); the bullet's momentum is not read (zero). The melee: the definition's evaluated `Damage`, its
   `DamageTypeDefinition` and `DamageSource`, the knockback momentum. The grenade: each victim's scaled damage and
   momentum, the explosion definition's `DamageTypeDef`; the definition declares no `DamageSource`, so the class is
   None and `Pawn.TakeDamage` takes its `DamageType` default (what the native `Behavior_Explode` passes is not read).
3. **Which pawns a gun hits.** A zero-extent line meets a pawn primitive with `BlockZeroExtent`
   (NATIVE_LINK7_LINE_CHECK.md section 4). The pawn's flags are read live each tick (`PawnVitals`): on the placed
   Sanctuary pawns the skeletal mesh blocks zero-extent lines and the cylinder does not, so the game tests the physics
   asset's bodies, posed. That test is not ported: such a pawn is tested against its collision cylinder
   (`ow_combat::pawn_shape`, new) and the hit is labelled `cylinder stand-in for the physics asset`, with no bone, so
   the body class's default hit region applies and no critical hit is possible. A pawn whose primitives block no line
   is not hit. The melee keeps R5's cone over the pawns' centres; the grenade keeps its radius over centres.
4. **Host harness settings** (Off only, each logged once when turned on, UNVERIFIED), where the chain met a native
   nobody has read:
   - `WillowCoopGameInfo.IsFriendlyFire` (NATIVE_LINK34_AFTER_MIND.md 4.1, four parts unnamed):
     `ow_combat::link34::CoopFriendlyFireReading` evaluates the outline with `T`'s targetable actor read as `T`, the
     actor query as "the actor as a pawn", K false and V's pawn query as "V is a Pawn"; `IsHumanControlled` (not read)
     is not called: the answer is worked out for both of its values and stays `NotRead` when they differ;
   - `BodyClassDefinition.GetKnockbackBody` (not read): the body, then `AnimationParentBody` while
     `bUseKnockbackParent`, by analogy with the stance source's recovered rule (`ow_combat::stance`);
   - `ow_combat::links1314::DamageStatsNotKept`: `UpdateTookDamageFromEnemyStats`' player statistics writes and
     `NotifyKilledEnemy`'s player-stats kill bookkeeping (both not read) are skipped and counted: the host keeps no
     player statistics;
   - the AI's senses on the world thread (`WorldAwarenessHost`): targetables and `bCanTarget` as the slice's host
     reads them; `TargetExposureToMe` from one line through a snapshot of play's level collision taken when the world
     joins the run (clear 1.0, blocked 0.0; the native's Half level and sampling are not read; doors and streamed levels
     switched later are not followed);
   - the slice gate's combat set-up steps, as hub-ruled there: the combat-music threat model no-op and its manager's
     inputs, the dialog globals, the mind, player pawn and `IBalancedActor` interface tables, the down telemetry no-op,
     and the headless XP presentation stand-in (decision 2026-12-04-26); the `ow_ai` awareness and action packs are
     bound (keep-existing), as `ow-package --combat-run`'s world binds them.
5. **A test enemy** (`OW_SPAWN_ENEMY=<kind>[@level]` or `<package>:<archetype>[@level]`), because Sanctuary's placed
   pawns are all friendly. The world's own `Spawn` with the archetype as template stops at begin play
   (`WillowPawn.InitializeRBPhysics` on a `BulletListenerComponent`, NATIVE_LINK1_RIGID_BODY_LAYER.md, not read), so the
   enemy is made by `ow_combat::hit::spawn_enemy`, the combat run's model of the stock spawn (a copy of the archetype,
   its pawn balance, a mind and a health pool by `adopt`), 250 uu ahead of the player, facing them. It is **not in the
   world's actor list**: the world does not tick it (no AI step, no movement), play reaches it through the damage
   module's own list. Its components are the archetype's shared templates, whose primitives block no zero-extent line
   (begin play, which sets them on a placed pawn, did not run), so the gun cannot hit it; melee and grenade can.
6. **Phaselock** sends no damage: the base skill lifts without damage, and a blocked target's `Phaselock_Impact`
   damage amount comes from a behaviour variable that is not decoded (PHASELOCK_STOCK_DATA.md). The target's world
   health is logged at the cast and the release.
7. **The HUD.** The HUD movie has no clip for a target's or enemy's health (HUD_PARITY.md lists the movie's top-level
   clips; the floating enemy bar is not in it). `bossModule` is the boss bar, which no pawn here is; it stays hidden.
   Nothing new is written to the movie.

**Checks** (headless `--play-script` on Sanctuary_P, the world on; numbers in `GATES.md`'s R6-DAMAGE row):
- melee and grenade on the test adult bullymong (level 5, health 614.08): melee 22.60 arriving, 15.82 applied, health
  614.08 -> 598.26; grenade 63.28 arriving, 44.30 applied, 598.26 -> 553.97; each chain ran to its end, with
  `StartCringe`, `CheckInjured`, `HandleMomentum`, `PlayHit` and `NotifyAttackedBy`; the AI component's `LastAttacker`
  became the player's pawn. No hard flinch at these percentages.
- a kill (test baby bullymong, level 1, health 29.10, the player at the save's level): one melee, 2655.63 applied,
  health 29.10 -> 0, state `Dying`, the chain through `HandleHealthDepleted`, `Died`, `PlayDying` and `PlayDeathAnim`;
  the body is kept; later hits pass `PawnCheckTakeDamagePreconditions` and apply 0.
- the gun on a placed Sanctuary pawn (a resistance fighter): the line meets it (cylinder stand-in), the weapon built in
  the world gives `WillowDmgSource_Pistol` and `DmgType_Normal`; the coop friendly-fire reading answers friendly fire,
  and the chain stops at `WillowDamagePipeline.ConvertDamageToHealing` (unbound, not read): health unchanged, 100.
- Phaselock: refused by the grade test (grade 0 in the saves used), so no cast was shown.
- world bring-up failures stay 0.

**Not yet.** The physics asset's posed bodies (crits by body part); the gun on an enemy (needs the test enemy's
components instanced, or a population spawn); `ConvertDamageToHealing`; the test enemy in the world's actor list (its
begin play); elemental status effects on these hits (the chain's status roll runs where ow-combat models it, not
checked here); the bullet's momentum; Phaselock's blocked damage.
