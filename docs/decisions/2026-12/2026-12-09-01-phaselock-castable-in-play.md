## 2026-12-09: Phaselock castable in play

AI-assisted (Claude Code). BL2_MMO fork. Lane R5-PHASELOCK.

**Tools.** bl-sdk live reads and REA are not installed on this machine; nothing was read from the running game or
decoded with REA, and nothing stands in for them. The script was read with `research/script_disasm.py` (listings
under ignored `local/analysis/r5-phaselock/`, none reproduced here); package values through the repo's definition
store (`ow-package --def-dump`, and the reader in `crates/ow-host/src/action_skill.rs`). Upstream's host cast
(dbc32426 and the lanes before it) was read only to see what it did; nothing was taken from it (it fixed the cooldown,
cone and aim offset as constants; this lane reads them).

### What changed

- New `crates/ow-host/src/action_skill.rs`: reads Phaselock from the packages and runs the cast in play.
  - **Read:** the action name (`InputAction_ActionSkill.ActionName` = `ActionSkill`); `Skill_Phaselock` through
    `ow_skills::skills::read_skill` (grade rules on, not toggled off, three constraints); the archetype's
    `LiftDuration` 0.7, `LockFadeOutTime` 1.1, `ReleaseBufferTime` 1, bob 30 / 0.5, snap 0.5 / 0.5, the lock duration
    5 (`Att_Phaselock_Duration`); `PhaseLockDef_Default` (200 uu, drop 0.5 s, `PhaseLock_Lift` / `_Loop` / `_Fall`)
    and the four body-map definitions; the hit and miss moves' first-person clips (`Phase_Lock_Lift` 0.867 s,
    `Phase_Lock_Fail` 0.533 s, node `WeaponAction`, both block weapon actions); the pool (13 s, rate 1); the cooldown
    manager's effect on the pool's consumption rate (PreAdd -1, chosen by the attribute's own resolvers: a
    `ResourcePoolAttributeContextResolver` of the pool's resource and an `ObjectPropertyAttributeValueResolver` of
    `ConsumptionRate`; its other effect, on `Att_EnemyIsPhaseLocked`, is left out); diminishing returns (Scale -0.4 on
    `LockDurationScaleFormula`'s attribute, 25 s); `GD_Autoaim.Default`; Maya's allegiance; `CanLiftTargetIf`'s
    shape (it needs `Flag_Skills_DisablePhaseLock`, `Flag_Skills_PhaseLockOnHold` and `Flag_IsPlayer` false); and per
    world pawn archetype its allegiance, `bAutoAimTarget`, collision and eye heights, Phaselock definition and the AI
    class's `DesignerFlagStartingValues`. Every number above agrees with PHASELOCK_STOCK_DATA.md and
    NATIVE_ACTION_SKILL.md. A value that does not read leaves the skill not castable, with the reason printed.
  - **Rules** (script read here plus the records): the target is the auto-aim strategy's best this frame
    (`ow_skills::phaselock::score`); `ServerStartActionSkill`'s refusals in order (cooldown, active, grade test,
    activation constraints); `CanPhaseLockTarget` = not friendly to Maya (`Pawn.IsFriendly`, the caster's opinion of
    the target, read from the script), alive and well, not already locked; `SelectTarget`: lift, blocked or fizzle;
    the pool refilled after activation, held by the cooldown manager until the release, zeroed after a fizzle;
    `BeginLifting`'s end point (floor trace, collision height plus `HeightFromGround`, ceiling trace),
    `GetLiftLocation`'s two eases, `GetBobLocation` with `VInterpTo`; the timers (lock, outro, release, end); the
    drop; the cast move only when a target exists, blocking weapons for its clip length (a reload is aborted).
  - The skill tree: the save's `SkillData` grades (the save the loadout reads); every effect of a graded skill on the
    lock duration's attribute or on the pool maximum's attribute is applied by the attribute stack rule. Phaselock's
    own grade comes from the save, else `OW_PHASELOCK_GRADE` (a labelled test input; a new character's grade 0 is
    refused by the grade test).
- Hooks (marked R5-PHASELOCK): `lib.rs` (module); `sim.rs` (`PlayInput.action_skill`, `ArmsCues.action_skill_casts`
  / `action_skill_hit`, `Snapshot.lifted`); `play.rs` (the bound action and F without bindings, the step hook, the
  segment `phaselock`, the lifted pawn in the snapshots, stats lines, `run_headless_skill`, the drawer's
  `TargetAnimator`); `main.rs` (build and hand over); `hud.rs` (`p1.character.cooldown` frame, `p1.activeAbility`
  frame 3 / 1 and its `bar`); `weapon/view.rs` (`cast_move`); `anim/pawns.rs` (a pawn's pending special moves,
  `play_world`, `clip_seconds_world`: needed to play the lifted pawn's moves; not in the lane's listed files);
  `capture.rs` (`OW_CAPTURE_PHASELOCK=view:hit|miss`).

### Verified, and how

- 16 synthetic tests in `action_skill/tests.rs` (opinion rule, lift eases, bob, hit schedule, cooldown refusal and
  return, fizzle, friendly fizzle, class-blocked target, grade refusal, cone, skill-tree and diminishing modifiers,
  weapon hold, no-target cast, HUD frames and the HUD plan) plus one ignored installed check (the target dummy is
  blocked by its class flag; an adult bullymong is an enemy that can be lifted).
- The binding: a world run's bindings report the devices bind `ActionSkill` to `XboxTypeS_LeftShoulder` and `F`; the
  key works through `crate::settings::bindings` (F is also the host's key when the bindings are not read).
- Headless runs: no world (a fizzle with no target; such a cast plays no move and leaves a reload running, as the
  script plays the move only with a target; with a target the move aborts it, covered by the tests); a Sanctuary world run aimed at the resistance fighter near the start: the cast fizzles,
  "friendly to Maya". Every Sanctuary pawn at start is friendly (allegiance `Allegiance_MissionNPC`), so nothing in
  Sanctuary is lifted: none was shown lifted in a world run. That is the rule's answer, not a fault.
- A view-model capture of the cast pose (`Phase_Lock_Lift` 0.45 s in).

### UNVERIFIED

Every rule above in the running game, except what the records confirmed live earlier (the bob, 2026-10-02; the base
first-lock release and end times and the fizzle's 1 s, 2026-11-12; the reload abort, 2026-10-02). Also: the target's
auto-aim radius and centre (`Mesh.Bounds`) are not read, the "no mesh" branch (radius 0, location) is used; the line
of sight goes to `Location + BaseEyeHeight` against play collision only; the world's pawn state (dead, injured,
driven, charmed, the mind's run-time flags) is not handed to play; the vertical field of view is used for the score's
`tan(FOV / 2)`; the blocked target's skill end is taken at the longest provider delay (3.2 s); the drop falls at the
play mover's gravity; the pool starts at 0; the target's lift moves play on its tree's first special-move node when
the move names none; the HUD frames are the 2026-10-22 bench and live readings, not the native. Not done: the
provider's behaviours (sounds, dialog, AI provoke and hold, the bubble, hand orb and screen particles, the blocked
target's damage); play does not move the world's own copy of the pawn. The hand orb was not drawn: the particle
system draws world particles before the view model and has no foreground pass for an arms-socket emitter.
