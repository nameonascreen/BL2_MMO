## 2026-12-05: Multi-condition sequences and objectives of missions not started

AI-assisted (Claude Code). BL2_MMO fork.

**Why.** Pass 2 of the behavior kernel stopped every provider whose sequences carry a
`GearboxFramework.BehaviorSequenceEnableByMultipleConditions` (Southern Shelf's four fast-travel stations among them)
or a mission condition on a per-instance objective (`bRememberItemsWithinObjective`). Both left the object's set-up
unfinished in `PostBeginPlay`.

**What.** Only in `ParityMode::Off` (`ow-behavior` `kernel/natives/pass2.rs`). Every rule here is UNVERIFIED in the
running game.

1. **A multi-condition is a stand-in.** The class has no script, and its natives are not read. Only its two fields
   are read: `EnableConditions` (an array of objects) and `Operator` (enum `EMultiConditionOperator`). Its value is
   decided by name, `_AND` or `_OR` at the end, and never by number. NATIVE_BEHAVIOR_POPULATION.md section B describes
   the class only as "an array of conditions plus an all/any mode".
   - **Members.** Each member must be resident and either a mission condition (its fields declared as pass 2 requires)
     or a multi-condition. Nesting stops at depth 8. An empty list is `NotRead`, and so is any other member class.
   - **Verdict.** The members' verdicts are combined with "and" or "or". A mission-condition member uses the existing
     verdict.
   - **Plan.** It follows the mission condition's steps, in order:
     1. A client world does nothing.
     2. The sequence is only linked when there is no tracker, when the tracker lacks authority, or when no member
        names a mission.
     3. Otherwise the sequence is linked and the combined verdict is applied. The multi-condition is stored under every
        mission its members name, so a status change re-evaluates it.
   - **Not handled.** A member's own `bInstanced` is not read. The waypoint test is skipped.
   - **Preload.** It loads the members, and the missions and objectives they name, recursively.
2. **Per-instance objectives of a mission that has not started.**
   - **The new question.** The mission-condition answers now have `may_have_started(mission)`. It defaults to true.
   - **Who answers false.**
     - The fork's no-mission answers return false for every mission.
     - The bridge's answers return false for every mission except its own.
   - **The rule.** A mission with no record is NotStarted, so every one of its objectives is NotStarted, whatever the
     per-instance key. When `may_have_started` is false, the per-instance refusal is skipped and the verdict decides.
   - **Unchanged.** A mission that may have started is still refused.

**Checks.**
- Three new tests in `tests/pass2.rs`:
  - "and" and "or" over a true member and a false member, with the condition stored under both missions and
    re-evaluated after a notification;
  - another member class refused;
  - a per-instance objective of an unstarted mission taking the verdict.
- The existing per-instance refusal test still passes, because its toy answers may have started.
- `cargo test --workspace`: 4515 passed, plus the 4 known numeric-oracle failures.
- Headless bring-up failures:

  | Map | Before | After |
  |---|---|---|
  | Sanctuary_P (save) | 31 | 27 |
  | SouthernShelf_P | 14 | 9 |
  | Glacial_P | 3 | 1 |
  | Dam_P | 10 | 0 |
  | Frost_P | 19 | 10 |

**Not yet.**
- The multi-condition's real natives: its link and unlink hooks, and what it does with a member's `bInstanced`.
- Per-instance objective keys for a mission that is in progress.
- The placed actors' component instancing. Sanctuary's placed `WillowAIPawn`s name their archetype's components, so
  `InitializeRBPhysics` finds them outside the attach record (7 failures). A stand-in was tried and set aside: the
  spawn's own plan refuses that archetype's inherited components.
