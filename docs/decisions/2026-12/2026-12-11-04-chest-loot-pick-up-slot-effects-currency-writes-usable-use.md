## 2026-12-11: Chest loot pick-up: slot effects, currency writes, usable use

AI-assisted (Claude Code).

This change lets the player take the loot a strongbox drops. Before it, a second use on an opened strongbox hit the
box again, and a pick-up of its loot stopped on four rules that were missing. Every rule below is UNVERIFIED in the
running game. bl-sdk, REA and Ghidra were not available for this work, and nothing stood in for them.

**What changed.**

- **The host's use (`world/touch.rs`, `perform_use`, a stand-in).** The looked-at usable now records its real squared
  distance. A pickup the crosshair sees wins over it when the pickup is no farther away than the usable. Loot lies
  exactly at the box's location, so the comparison is `<=`. The native that picks between them is not read.
- **`GetInventorySpaceRequirement` (`ow_inventory::definition::space_requirement_of`).** The rule now follows
  NATIVE_INVENTORY_DEFINITION_GAPS.md section 4:
  - no definition: 1;
  - a `MissionItemDefinition`: 0;
  - a `UsableItemDefinition`: 0 when `bPlayerUseItemOnPickup` or `bAIUseItemOnPickup` is set, else 1. A definition
    the store has not loaded is refused, because hydrating it is the caller's write;
  - any other inventory definition, or a subclass of the two default classes: 1;
  - anything else: a data error.

  These checks are subclass checks. The earlier exact-class `NotRead` refusals are gone, and their test was rewritten
  on invented classes.
- **`AttributeSlotEffectAttributeValueResolver` in Off (`ow_attr`).** This follows NATIVE_ATTR_RESOLVER_GAPS.md section
  3.3. The definition data object is the `WeaponTypeDefinition` on a weapon and the `ItemDefinition` on an item.
  `AttributeSlotMaxActivated` is read and kept to 1..=19 (19 otherwise). The resolver walks the fixed `AttributeSlots`
  static array element by element and answers the first activated slot whose name matches. With no context it answers
  0.0. Reference keeps its `NotRead`.
- **`CurrencyAttributeValueResolver` writes in Off (`ow_attr`, new `Storage::Currency`).** These follow
  NATIVE_MISSION_VENDORS_AND_ATTR_RESOLVER_GAPS.md section 4.2:
  - add reads the amount on hand, edits it by the modifier's type, and sets it back (true);
  - set-base sets the truncated value (true);
  - remove answers false;
  - a context that is not a `WillowPlayerReplicationInfo` answers false for all three.

  Writes go through the new `AttrWorld::set_currency_on_hand`. The VM world calls the info's `SetCurrencyOnHand`.
  `ow_combat::down` binds that native. A type outside the table, or golden keys, changes nothing. Otherwise the amount
  is capped above, not raised to 0, then `NotifyCurrencyDelegates` fires. Reference stays `NotPorted`.
- **`WillowUsableItem.OnUsed` (`world/actor_natives.rs`).** It fires "OnUsed" by decision 2026-12-05-63's item-event
  rule, on each definition the item's `DefinitionData` names. This follows NATIVE_INVENTORY_EQUIP.md ("Ammo pools and
  money": the effect is in the definition's behavior data). The user argument is not passed as the event's
  instigator.

**What was seen (host, headless, Sanctuary, standing at the strongbox).**

- The first use opens the box and its loot pickup sits at the box.
- The second use runs `PickupSomething` on that pickup without a stop. "OnUsed" fires on a provider that has it, and
  the pickup is destroyed, so the last pickup census no longer lists it.
- Which item it was, and whether money or ammo changed, was not seen. No currency note appeared.
- One vending pool roll still stops, on the unbound `SkeletalMeshComponent.MatchRefBone`.

**Not verified.** None of these rules has been checked against the running game. The host's choice between pickup and
usable is a stand-in.
