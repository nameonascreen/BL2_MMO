## 2026-12-18: Rolled gear loads the meshes, materials and effects its parts name, so every vending shelf stocks

AI-assisted (Claude Code).

**What was wrong.** In Sanctuary both weapon vending machines stocked 0 items, and 8 of the 9 machines' featured
rolls (Item of the Day) gave nothing, so the panel read "SOLD OUT". Each pool roll stopped part way through the new
item's initialization, on a native that refuses an unloaded handle because a lazy load counts as a write there:
`SetSkeletalMesh` (an item's composite mesh), then for weapons in turn `GetParticleEffect` (the collection, then an
entry's expression and the attributes it reads), `BuildCompositeMesh` (the type's gestalt definition),
`BuildWeaponMaterial` (the parent material) and `GetScalarParameterValue` (the material's parent chain and the base
material's expressions). In the game every object a cooked part names is resident.

**Change (host preparation, not a game rule).** `ow_inventory::random_parts::preload_resources` runs after
`ChooseRandomParts`, next to the existing `preload_slot_data`. Over the definition and the chosen parts it loads:
- a definition's `GestaltMesh` and that mesh's `GestaltSkeletalMesh`;
- the skeletal meshes, static meshes, effect collections and materials they name directly (their own properties,
  struct fields and array elements; one level);
- a named effect collection's `ParticleEffects` entries, and the attribute handles their expressions reach (walked as
  the slot data's are);
- a named material's `Parent` chain (at most 8), the base material's `Expressions` (at most 1024), and a named
  skeletal mesh's own `Materials`.

`WillowItem.BuildCompositeMesh` (`crates/ow-host/src/world/actor_natives.rs`) also loads the mesh it answers before
handing it back, as it already loads the definition and parts it reads. No native's refusal rule changed.

**Seen in the host** (Sanctuary, `R14-LOOT` counts): shelves of 8, 9, 12 and 7 items with no roll stopped, and
"featured item set" for all 8 machines that have a featured configuration (was 0). A grenade machine's card shows the
rolled grenade's name, manufacturer, stats and price. Still open: the Item of the Day card's thumbnail is blank, and
the 21 attachments gated by `Att_AmmoStorageDeckUpgradesShouldBeStocked` (evaluates 0) do not fire, which is likely
right (UNVERIFIED).

**Verified:** `cargo test -p ow-inventory` (640 passed). **UNVERIFIED** in the running game: what stock and featured
items the game rolls; the order and number of loads are a host choice.
