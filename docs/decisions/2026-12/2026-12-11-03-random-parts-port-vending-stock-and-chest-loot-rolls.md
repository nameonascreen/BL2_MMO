## 2026-12-11: Random parts port, vending stock and chest loot rolls

AI-assisted (Claude Code).

The lane R14-LOOT agent wrote the first two modules. It was stopped by a server restart before building them; the
maintainer then asked for the work to continue without agents. The coordinator built them, fixed the pickup set-up's
timing, ran them and wrote this record. Every rule is UNVERIFIED in the running game. bl-sdk, REA and Ghidra were not
available; nothing stood in for them.

**What changed.**

- `ow_inventory::random_parts` (new): `WillowItem.ChooseRandomParts` and `WillowWeapon.ChooseRandomParts`, coded from
  the own-words notes (NATIVE_WEAPON_RULES.md section 3, NATIVE_LOOT.md, NATIVE_ITEM_RULES.md section 1):
  - the merged part lists along the balance chain, by `ow_items::registry`'s rule;
  - per slot: manufacturer or default weight index, the game-stage window and the relic hook;
  - the weighted pick through `ow_items::pick`, from the VM's item-roll stream (the game's own random sequence is
    not reproduced).

  The module's documentation lists every rule and stand-in.
- `population::vending` (new): `WillowVendingMachine.GenerateInventory` from NATIVE_MISSION_VENDORS_AND_ATTR_RESOLVER_GAPS.md
  section 3.1, in place of R12-POPULATION's empty-shelf stand-in. It covers the stock configuration, the attachment
  roll, a shelf of up to 30 items and the featured item. The completed-mission filter is not applied (counted).
- `population::loot`:
  - The pool roll moved into `spawn_from_pool`, shared with the vending fill.
  - New `GetCommonGearDropWeightBaseValue` stand-in (NATIVE_LOOT.md's "same shape" reading, first playthrough only).
  - The inventory lanes' item-construction stand-ins are bound at population registration, because the population
    rolls loot before the first inventory tick.
- The pickup set-up of R11-INVENTORY (`pickup_world_setup`) now also runs at the population's start, after begin play,
  so a chest's loot pickups get it before any object is used. It also loads the pickup class default's
  `PickupParticles` template when one is set; in Sanctuary none is.

**Seen (headless Sanctuary_P with the world, `OW_SPAWN_AT=5993,-5528,2900`, `OW_SPAWN_YAW=-32768`, one `inv use`).**

- Vending machines stocked: shelves of 6 to 8 items (counts "shelf stocked with 8 items: 3", "with 6 items: 3",
  "with 7 items: 2"). Weapons got 5 to 8 of 9 slots filled, items 5 to 8.
- The strong box opened (`ChestOpened`). `GetAttachedLoot` drew configuration 1 of 3 and its item pool roll made 1
  inventory, where R13 got 0.
- `cargo test -p ow-inventory -p ow-host` passes.

**Not yet.**

- One `Behavior_SpawnItems` stops early in the play world at the particle component class not being preloaded.
  It comes from something that fires before the population starts; not traced.
- One vending pool roll stops at an unread attribute-slot resolver (`AttributeSlotEffectAttributeValueResolver`, 6
  times).
- The chest's loot lying out, the lid's visible pose, the vending movie and buying were not reached or not seen. The
  play capture at the chest is too dark indoors to judge.
- No synthetic test covers `random_parts` beyond the existing `ow_items::pick` tests; the per-slot rules are
  exercised only by the runs above.
