## 2026-12-12: Loadout gear gets name parts as loadout weapons do

AI-assisted (Claude Code).

## Problem

The loadout's gear files name no `Prefix` / `Title` parts, so `WillowItem.GenerateHumanReadableNameFromDefinitionParts`
(script) built an empty name, and the grenade mod's and relic's cards had a blank title. The loadout's weapons had
the same gap and are named by `name_unnamed_weapons` (Lane R10: `ChooseRandomNameParts`, no random draw).

## Decision

`world_items::name_unnamed_items` runs after the loadout's gear is given. For each item the manager holds
(`ItemChain`, then the backpack) that has neither `PrefixItemNamePartDefinition` nor `TitleItemNamePartDefinition`, it
calls `WillowItem.ChooseRandomNameParts`, which is the bound item form of the native (Lane R11 stand-in, the weapon
rule over the item's fields; UNVERIFIED). It then drops the cached name (`bItemNameGenerated` false). The name parts'
attribute effects are not applied, as for the weapons. A save's items keep their own name parts.

## Verified (host)

Sanctuary, R10 loadout: the relic is named "Aggression Relic" and the grenade mod "Lobbed Grenade" (windowed: the
grenade's card shows the title). The shield's card reads "Shield", as before this change.
