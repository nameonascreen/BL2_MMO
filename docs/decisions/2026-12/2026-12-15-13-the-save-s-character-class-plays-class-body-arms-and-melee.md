## 2026-12-15: The save's character class plays: class, body, arms and melee from the save
AI-assisted (Claude Code).

**Context.** The maintainer said Maya does not have to be finished before other Vault Hunters, so this changes the
order AGENTS.md sets (Maya first), on the maintainer's word. Their save is a Mechromancer (Gaige), but the host always
started Maya: the script player, the movement numbers, the first-person arms, the holds, the melee and Phaselock were all
Maya's.

**Decision.**
- **Which class plays.** With no `OW_CHARACTER`, the class comes from the save handed over (its
  `PlayerClassDefinition`, field 1). Maya is used only when there is neither. This applies to the script player
  (`world::character`) and to the host's play side (`player_class`).
- **Body class.** The play side reads the class's body class from the class definition's `PawnArchetypePath` and that
  pawn's `BodyClass`. The arms, holds, melee and grenade throw follow from it.
- **DLC stores.** The melee/grenade read world, the loadout's store and the item drawer's store now open with the
  install's DLC folders (`installed_store`), as the world's store already did, so a DLC class reads.
- **Action skill.** Phaselock is Maya's. Another class has no action skill until its own is ported (Deathtrap for
  Gaige), rather than Maya's.

**Verified, host only.** A windowed run on a copy of the maintainer's save:
- the class chosen is `CharClass_Mechromancer`;
- the movement numbers come from it;
- the first-person arms are Gaige's;
- the melee is `BehaviorData_PlayerMeleeAttack_Mechro`.

`cargo test -p ow-host -p ow-assets` passes.

**UNVERIFIED and gaps**
- The skills page is still empty (`SkillTreeGFxObject` natives).
- Deathtrap is not ported.
- The third-person look of the menu figure and pawn layer is not checked for other classes.
