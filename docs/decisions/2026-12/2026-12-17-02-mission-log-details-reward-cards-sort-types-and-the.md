## 2026-12-17: Mission log details, reward cards, sort types and the objective set fix
AI-assisted (Claude Code).

The mission log's details pane stopped part way. `UpdateMissionDetails` reached `MissionDefinition.GetMissionRewardPresentation`
(unbound), so the description, the level bar and the footer never updated. The movie's placeholder text ("asdf") and a
stale "Level 68" bar showed instead. Read in the executable (own words in the modules; listings stay under ignored
`local/analysis/`):

- **`MissionDefinition.GetMissionRewardPresentation(out, bAlt)`** (`mission_rewards.rs`): one presentation and rarity
  per reward item balance, and per reward pool whose game stage window holds the mission's stage, through its first
  entries. The rarity rules are in the module notes. The balance's run-time part-list collection is the host's merge of
  the `BaseDefinition` chain (`ow_inventory::random_parts::merged_slots`; UNVERIFIED stand-in). The context a part's
  rarity is evaluated with is UNVERIFIED.
- **`MissionDefinition.GetObjectiveIndex`**: the index in `ObjectiveDefs`, -1 when absent.
- **`MissionTracker.GetCurrentObjectives(Mission, out Objectives, out SubObjectives)`** (`controller.rs`): the active
  set's `ObjectiveDefinitions`. The sub-objectives come from the record's `SubObjectiveSets` for a collection set, or
  from `BranchedObjectiveDefinitions` for a branching set.
- **`StatusMenuExGFxMovie.UpdateMissionTextList` sort types 2 and 4** (`text_list.rs`): difficulty and expansion, with
  their comparators and categories, as the module notes say. Cycling the sort with Q emptied the list before, because
  the next type after region is 4.
- **`GFxObject.SetColorTransform`** (`movies.rs`): the clip's `transform.colorTransform`, set through the movie bridge.
  It is a stand-in from the struct's documented meaning; the engine side was not read. The reward card's rarity tint
  uses it.

Two fixes:
- **`MissionObjectiveSetDefinition.ContainsObjective`** read `ObjectiveDefs`. The set does not declare that property (it
  is the mission's), so the answer was always false: no objective was ever "updatable" (`IsMissionObjectiveActive`),
  in the mission log or for waypoints. It now reads the set's `ObjectiveDefinitions`.
- **The playthrough of the region game stage and the mission XP reward** was read from the player replication info's
  `CurrentPlaythrough`, which no script sets. Both now ask the controller's `GetCurrentPlaythrough()`, which reads the
  world replication info. Since decision 2026-12-17-01 that holds the save's last playthrough. A True Vault Hunter Mode
  save's missions now show True Vault Hunter Mode levels and difficulty colours. UNVERIFIED: how the game keeps the
  player replication info's copy.

Verified in the host only (the maintainer's save, True Vault Hunter Mode, screenshots):
- An undiscovered mission shows its teaser text.
- The tracked mission shows its objective ("Deliver note"), its description with the place markup, "LEVEL 43" and
  "DIFFICULTY: HARD", "Story mission", its credits, two blue reward cards and its XP.
- The level bar reads the character's level and experience.
- The footer shows the keyboard prompts.
- All five sort types list and label their categories.

Not verified against the running game.
