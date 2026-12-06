## 2026-12-05: Behavior context interfaces and the installed AI hold entry

AI-assisted (Claude Code). BL2_MMO fork.

**Why.** Two stops were left in Glacial_P's script-behavior run:
- `Behavior_SetAnimSwitchNode` stopped on the unbound `BehaviorBase.GetBehaviorContextInterface`;
- `Behavior_AIHold` refused, because the `GodHolds` entries had no `HoldName` and `Tag`.

**What.** Both changes are in `ParityMode::Off` and UNVERIFIED in the running game.

1. **`BehaviorBase.GetBehaviorContextInterface`** (host, `movies.rs`), coded from NATIVE_BEHAVIOR_CONTEXT.md
   ("Siblings sharing the resolver"). It resolves the first object the way the host's `GetBehaviorContext` already
   does (the same selector rule), with the arguments one place later.
   - If that object's class implements `InterfaceClass`: the out `ContextObject` is that object, and the answer is
     that object as the interface.
   - Otherwise, both are empty.
   - The named instance-data path is still not ported, as in `GetBehaviorContext`.
2. **The AI hold entry's tag field** (`ow-combat` `holds.rs`, `ow-ai` `awareness/actions.rs`). NATIVE_AI_HOLDS.md names
   the `AIHoldData` fields `HoldName` and `Tag`, after the native's parameters. The installed
   `GearboxFramework.AIComponent.AIHoldData` declares `HoldName` and `HoldTag`; the export list shows them.
   - Each read and write of the tag uses `Tag` when the struct declares it, else `HoldTag`.
   - `WillowAIComponent`'s list check accepts either.
   - The test fixtures, which declare `Tag`, are unchanged.

   This change applies in every host, not only fork hosts. It reads the installed data's own field name.

**Checks.**
- `cargo test --workspace`: 4516 passed. The only failures are the 4 known numeric-oracle ones.
- Glacial_P headless, with a use at the exit:
  - `Behavior_SetAnimSwitchNode` and `Behavior_AIHold` now run;
  - the travel to SouthernShelf_P is still asked for.
- Sanctuary_P bring-up stays at 0 failures.

**Not yet.** These stops remain:
- `ObjectFunctionAttributeValueResolver`, a function call from an attribute evaluation;
- `Behavior_GFxMovieRegister.AddToRoot`.
