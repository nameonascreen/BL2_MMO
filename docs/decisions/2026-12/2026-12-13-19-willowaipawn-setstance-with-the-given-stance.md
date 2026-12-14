## 2026-12-13: WillowAIPawn.SetStance with the given stance

AI-assisted (Claude Code).

**Context.** The Glacial_P intro's behaviors call `WillowAIPawn.SetStance(NewStance)` (a native returning bool), which
was unbound. The AI body's stance transition is already ported for `SetDefaultStance` (`ow-combat` `stance.rs`, from
`NATIVE_STAGE15_ARM_AND_TECH_DEATH.md` §5 and `NATIVE_STANCE_AND_DEATH_TOSS_GAPS.md` §2.3). There the stance is
picked; here it is given.

**What changed (BL2_MMO fork; UNVERIFIED in the running game).** `WillowAIPawn.SetStance` is bound in Off. It runs
`ai_set_default_stance`'s steps 3 and 4 with `NewStance` in place of the pick:
- the early-exit gates answer false with no write: no `Mesh` or stance, not the authority, the stance already current,
  or a non-override stance under a held override;
- otherwise it runs the base `WillowPawn::SetStance` transition and the four post-base AI hooks, and answers true;
- the stance source (`BodyClass`, then its parents while `bUseParentStances`) decides which stances are the five
  non-override ones. With no source, nothing changes and the answer is false.

**Tests:** new `willow_ai_pawn_set_stance_takes_the_given_stance`. ow-combat stance tests: 25 passed.

**Host results:** the Glacial_P sweep has no SetStance refusal left. Its only remaining op is `SeqAct_ModifyHealth` on
an APEX destructible (`ApexDestructibleActor.TakeDamage`, unbound).
