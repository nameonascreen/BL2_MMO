## 2026-12-13: Kismet: scripted AI actions with no holder finish, SeqCond_IsPIE

AI-assisted (Claude Code).

**What changed (BL2_MMO fork; UNVERIFIED in the running game).**
1. **Scripted AI actions with no holder.** A `WillowSeqAct_AIScripted` (or a class below it, such as `...Hold`) that no
   actor's handler took, because its target pawn is not there, now finishes on the next update ("Finished"). Stock UE3's
   latent update finds no latent actor and ends the op. Before, the runner noted it and fired nothing.
2. **`SeqCond_IsPIE`.** It fires "False": a shipped game is never play-in-editor.

**Host results** (director sweeps, host runs only):
- Luckys_P: the target-less scripted move now releases.
- Sanctuary_Hole_P: IsPIE goes on to its level streaming.
- Also swept clean (no op left unrun, no halt): Outwash_P, SanctuaryAir_P, HypInterlude_P, DamTop_P, TundraTrain_P,
  Ash_P, SouthpawFactory_P, ThresherRaid_P, Ice_P, Caverns_P, Stockade_P, Dam_P, Boss_Cliffs_P, Fridge_P,
  Boss_Volcano_P, CraterLake_P.
- Left:
  - `WillowSeqCond_AnyPlayerHasMarketingUnlock` (PandoraPark_P): it needs the player's entitlements, which are not
    read;
  - `WillowGameReplicationInfo.InitBossBar` (Cove_P): the boss bar, no record.
- Tests: ow-host 720 passed.
