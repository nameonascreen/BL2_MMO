## 2026-12-12: Composite item thumbnails; a gestalt part draws by bIsGestaltMode

AI-assisted (Claude Code).

## Problem

Inventory list cells drew thumbnails for weapons and for items with a static mesh only. Shields and the other
composite items (`bUseMeshCompositing`, a `GestaltMesh` on the item definition) drew nothing. A first attempt (not
shipped, 2026-12-11) drew their fragments but they looked scattered, because the body was missing: the weapons'
rule "a part named `*_None` draws nothing" left out the shield's `Accessory0_None`, which names the body fragment.

## Read from the packages (own words)

- `GD_Shields.Accessory.Accessory0_None`: `bIsGestaltMode` true, fragment `Shield_Body_Tediore`.
  `GD_Shields.Body.Body1_Tediore`: `bIsGestaltMode` false. `Body2_Bandit`: true, fragment `Shield_Accessory_Bandit`.
- Weapons: `Pistol_Accessory_None` and `SMG_Accessory_None` have `bIsGestaltMode` false; `Pistol_Body_Maliwan` true.
- The shield gestalt mesh has two bones (`Root`, `Point02`) and no sockets, and `GestaltSocketMappings` is empty. The
  fragments' `GestaltPartBounds` sit around one body, so the reference pose is already assembled.

## Decision

- `drawn_fragments`: a part draws its fragments when its `bIsGestaltMode` is set, whatever its name. The name rule
  stays only for a part whose flag does not read. On the three guns of the R10 loadout the drawn fragment lists are
  unchanged (compared before and after). UNVERIFIED: the compositing native is not read.
- `world_items::spec_of_item`: a composite item's definition stands in the weapon type's place (both name the
  `GestaltMesh`), with the item's part slots. Backpack cells with such an item get a thumbnail through the gun-only
  loader, keyed `item|<definition>|<parts>`.

## Verified (host)

Windowed Sanctuary run, R10 loadout: the backpack's Bandit shield draws as one piece (body, battery, capacitor,
accessory). `UIMeshRotation` is not applied (the thumbnail uses the guns' camera). Equipped gear slots are not
covered here.
