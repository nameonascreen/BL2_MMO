## 2026-12-16: Mission reward natives for the mission log
AI-assisted (Claude Code).

The mission log's details panel stopped at `MissionDefinition.GetCurrencyRewardType`: upstream's mission bridge binds
the reward natives only for the mission whose script it runs, and the live world has no bridge. They are now bound
for any mission in `crates/ow-host/src/world/mission_rewards.rs`, read in the executable (own words in the module
notes; listings stay under ignored `local/analysis/`):

- `GetGameStage`: `GameStage` when `bGameStageLocked`; else 0 without a `GameStageRegion`; else the region's
  `GetRegionGameStage` writes the mission's `GameStage` and `AwesomeLevel`.
- `GetCurrencyRewardType(bAlt)`: the reward's `CurrencyRewardType`.
- `GetCurrencyReward(WPC, bAlt)`: credits are the globals' `MissionCreditRewardFormula` times the reward's
  `CreditRewardMultiplier` (each evaluated with the controller and the mission), another currency its
  `OtherCurrencyReward`; truncated; plus complete optional objectives' terms of the same currency; 0 for a mission
  with objectives when there is no mission tracker. This settles the bridge's open "formula x multiplier" question
  for this binding (read in the executable, not confirmed in game).
- `GetExperienceReward(WPC, bAlt)`: upstream's `ow_balance::xp::mission_xp` at the stage above, with the complete
  optional objectives' percentages.
- An optional objective is complete when the tracker's record of the mission has status 0 to 5 and its
  `ObjectivesProgress` at the objective's index equals `ObjectiveCount`. An objective that is
  `bRememberItemsWithinObjective` counts as not complete here (the executable's progress translation for it is not
  read; logged).

Verified in the host only (Sanctuary, Gaige's save, screenshots): the panel shows "LEVEL: 30", $1,348 and 7,890 XP
for the first listed mission and "LEVEL: 29", $601 and 7,430 XP for the next. Not verified against the running
game. Not done: `GetMissionRewardPresentation` (the reward cards; it computes each reward item's rarity from its
balance and part lists) stays unbound, so the panel's reward card shows its placeholder and the call stops the rest
of `UpdateMissionDetails` after the numbers.
