## 2026-12-06: The balance's definition for a manufacturer grade as a script native

AI-assisted (Claude Code). BL2_MMO fork.

**Why.** Sanctuary's `Behavior_SpawnItems` stopped because
`InventoryBalanceDefinition.GetInventoryDefinitionForManufacturerGrade` was unbound. NATIVE_LOOT.md already reads this
native, and `ow_combat::loot` already uses that rule inside its pool roll as `inventory_definition_for`. It was not
bound for script callers.

**What.** In `ow-combat` `loot.rs`, for `ParityMode::Off`, `loot::enable` now also binds
`WillowGame.InventoryBalanceDefinition.GetInventoryDefinitionForManufacturerGrade` over `inventory_definition_for`.
The rule:
- this balance's own manufacturer entry decides;
- an interpolating balance answers its own `InventoryDefinition`;
- otherwise the answer is the grade's `CustomInventoryDefinition`, or else the balance's `InventoryDefinition`;
- a definition with no `InventoryClass` is null;
- a null answer, or a manufacturer this balance does not list, defers to the base;
- the recursion guard is kept.

A None manufacturer answers None. The rule is UNVERIFIED in the running game, as the record says.

**Checks.**
- `cargo test --workspace`: 4517 passed. The only failures are the 4 known numeric-oracle ones.
- On Sanctuary_P with the save, the spawn behavior now passes this native. It then stops on
  `InventoryBalanceDefinition.GetInventoryPartListCollection`.

**Not yet.** `GetInventoryPartListCollection` has no record, so spawned items do not finish their set-up through
`Behavior_SpawnItems`.
