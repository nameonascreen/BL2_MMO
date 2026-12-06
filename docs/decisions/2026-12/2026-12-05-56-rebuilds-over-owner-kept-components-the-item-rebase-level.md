## 2026-12-05: Rebuilds over owner-kept components, the item rebase, level transitions and CanBeFailed

AI-assisted (Claude Code). BL2_MMO fork.

**What.** All in `ParityMode::Off`; every rule is UNVERIFIED in the running game.

1. **Body-composition rebuild** (`ow-world` `body_composition.rs` `old_entries_hold_nothing`). Decision 15 let a
   rebuild go ahead when no old entry holds a component or an object. Counted headless on Sanctuary, the refused
   rebuilds' old entries that hold a component (11) all have `DeleteByOwner` clear, and the component's `Owner` is not
   the actor. Such an entry now counts as holding nothing to release: the entry goes when `Data` is emptied, and the
   component is left as it was. An entry whose component has `DeleteByOwner` set, or that holds an `Object`, keeps the
   refusal. The reading: the note says the per-entry step "involves the entry's component and its `DeleteByOwner`
   flag" (NATIVE_INITIALIZE_BODY_COMPOSITION.md section 2, step 2); with the flag clear, the owner does not delete
   the component.
2. **`WillowItem.RecomputeAttributeBaseValues()`** (`ow-inventory` `equip/rebase.rs`). The record reads it as a thin
   call through the item's virtual table, body not reached (NATIVE_RECOMPUTE_ATTRIBUTE_BASE_VALUES.md section 3). It
   is bound to the weapon's rule over the item's own stack attributes, with `ItemAttributeModifiers` (the counterpart
   of `WeaponAttributeModifiers`) as the array emptied after them. The weapon's plan is shared (`plan_with`); the
   weapon's behaviour is unchanged.
3. **`MissionTracker.RegisterLevelTransition(LevelTransition, TargetLevel)`** (`ow-host` `world/actor_natives.rs`).
   The pair is appended to the tracker's `LevelTransitions`, an array of `LevelTransitionData`, whose members are the
   native's two parameters by name. A pair already listed is not added again.
4. **`MissionDefinition.CanBeFailed()`** answers the mission's `bCanBeFailed`.

**Checks.**
- `cargo test -p ow-world -p ow-inventory -p ow-host`: 902 + 604 + 200 passed.
- The fork's refusal case in `the_named_refusals_are_write_free` now sets `DeleteByOwner`. The new test
  `a_rebuild_over_a_kept_component_replaces_the_entry_and_leaves_the_component` uses invented values.
- Headless bring-up failures:
  - Sanctuary_P with Save0006: 42 → 32;
  - Glacial_P as a new game: 30 → 9 (the 24 perches' rebuilds go through).

**Left reported, with no record to code from:**
- `WillowItem.BuildCompositeMesh` (the item parts' mesh rules);
- `BehaviorSequenceEnableByMultipleConditions` in pass 2 (an open question in NATIVE_BEHAVIOR_KERNEL_PASS2.md);
- per-instance objectives;
- `CopyAnimTree`'s link fix-up;
- `InitializeBodyComposition`'s object and template attachments;
- `SetBaseValue`'s unloaded-definition refusal (upstream's rule: its preflight loads nothing).
