## 2026-12-05: Body composition rebuild over old entries that hold nothing

AI-assisted (Claude Code). BL2_MMO fork (not upstream ReBased).

**What changed.** `InstanceDataHelper.InitializeBodyComposition` refused any call whose instance-data set already had
entries ("rebuilding an existing body composition"), because the per-entry teardown of old entries was not read in
full (NATIVE_INITIALIZE_BODY_COMPOSITION.md section 2, step 2, and open question 5). Many placed actors carry
entries saved in the map. Counted headless in PandoraPark_P, the old entries were:
- 323 component entries with no component;
- 84 switch entries;
- 3 other entries with no object;
- 60 component entries that do hold a component (`DeleteByOwner` clear).

Now the preflight lets a rebuild go ahead when no old entry holds a component (`ComponentData.Component`) or an
`Object`: there is nothing for the teardown to release. The writes start by emptying `Data`, as step 2 says, then
build as usual. An old entry that holds either keeps the refusal. UNVERIFIED in game.

**Seen headless (PandoraPark_P):** bring-up failures fall from 181 to 114 and PostBeginPlay completes for 2,186 actors
(2,119 before). Of the rebuild refusals, 46 remain (those holding a component). Newly reached:
`Actor.SetCollisionAndCollisionType` (32 interactive objects; not recorded) and an unloaded component template's mesh
(6 resurrect stations).

**Tests:** the refusal case of `the_named_refusals_are_write_free` now uses an old entry that holds a component, and
`a_rebuild_over_entries_that_hold_nothing_replaces_them` checks the new path (invented values).
