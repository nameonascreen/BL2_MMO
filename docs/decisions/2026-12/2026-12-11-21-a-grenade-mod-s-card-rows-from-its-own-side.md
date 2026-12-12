## 2026-12-11: A grenade mod's card rows from its own side

AI-assisted (Claude Code).

Follows decision 2026-12-11-20 (a shield's card rows). A grenade mod's card still showed the movie's placeholder
rows.

**What changed.** `WillowItem.GetInventoryStatNumberData` answers rows for a `WillowGrenadeMod` too: Damage, Blast
Radius and Fuse Time, the mod's own attributes `D_Attributes.GrenadeMod.GrenadeDamage`, `BlastRadius` and
`FuseTime` (the ones its definition's `ItemAttributeEffects` and internal slots modify, read from the packages with
`--def-dump`). The rule is the shield's, on the item's own side: the holders' `ItemAttributeEffects` and the internal
slots (`bExternalSlot` false), graded the same way and folded over 0. A row that comes to exactly 0 is left out (the
attributes' own bases are not read, so 0 means nothing modified it). Compare arrows: a shorter fuse is the better one.

**Not read:** the rows and labels the game's card shows, the mod attributes' bases, the rounding (Damage and Blast
Radius whole, Fuse Time to two places: host choice). UNVERIFIED in game.

**Seen (host, windowed under xvfb, Sanctuary, Marcus's machine, sell side).** The loadout's level-1 Tediore grenade
mod shows Damage 113 and Blast Radius 506; Fuse Time came to 0 (now left out). The card's title is empty for this
grenade (a separate gap, not looked at).
