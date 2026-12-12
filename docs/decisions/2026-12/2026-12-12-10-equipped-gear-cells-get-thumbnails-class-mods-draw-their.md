## 2026-12-12: Equipped gear cells get thumbnails; class mods draw their whole skeletal mesh

AI-assisted (Claude Code).

## Problem

The inventory's equipped panel showed the four gear slots (shield, grenade mod, class mod, relic) empty: the host drew
thumbnails only over the weapon cells and the list cells.

## Read (own words)

- The StatusMenu movie's ActionScript (local listing, not reproduced) fills `equippedPanel.cell1`..`cell4` with the
  weapons and `cell5`..`cell8` with the shield, grenade mod, class mod and relic, in that order.
- `GD_ClassMods.A_Item_Siren.ClassMod_Siren_Cat`: `bUseMeshCompositing` false, no `GestaltMesh`, a
  `NonCompositeSkeletalMesh`.

## Decision

- `feed::gear_cells`: for each gear cell, the local player's equipped item of that class (the inventory manager's
  `ItemChain`) is keyed as a list item is (a static mesh, else the item's definition and parts) and published with the
  list cells, so the same thumbnail drawer lays it over the cell. The cell's placeholder clip is hidden. The rectangle
  is the overlap of the cell's `thumbnail` clip and the cell.
- An item definition with no gestalt mesh but a `NonCompositeSkeletalMesh` is drawn whole (every section) through the
  gun-only loader (`ViewDefs::whole_mesh`), and `spec_of_item` accepts it.

## Verified (host)

Windowed Sanctuary run, R10 loadout: all four gear cells draw their item. The class mod and the shield reach a little
past their cell frames (the cell bounds read as wide as the thumbnail clip). The relic draws untextured grey (its
material is not resolved; open). `UIMeshRotation` is not applied.
