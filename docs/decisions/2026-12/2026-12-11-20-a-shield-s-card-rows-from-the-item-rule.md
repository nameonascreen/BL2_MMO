## 2026-12-11: A shield's card rows from the item rule

AI-assisted (Claude Code).

A shield's item card showed the movie's placeholder rows ("Core Stat +109.x5", seven times):
`WillowItem.GetInventoryStatNumberData` (native, no note) was a stand-in that gave no rows, and the card keeps its
design-time rows when it gets none.

**What changed.** For a `WillowShield` the native now answers three rows, Capacity, Recharge Rate and Recharge Delay
(`ow_items::stats::SHIELD_STATS`). Their values come from the fork's offline item rule (`ow_items::stats::item_rule`,
from `tools/prepare_stock_shield.py` and the script's `WillowItem.InitializeInternal` and
`ApplyAllExternalAttributeEffects`) run on the world's item (`crate::inventory::item_stats`): the definition's, the
item parts' and the name parts' `ExternalAttributeEffects`, then the activated external slots graded as the rule
grades them, folded over the shield pool's base 0. Every `AttributeInitializationData` is evaluated by `ow-attr` with
the item as the source. Compare arrows go against `CompareAgainst` when it is a shield too (a lower delay is the
better one). Other items keep the stand-in (no rows).

**Not read:** which rows the native shows, their localized labels and icons, and the game's rounding. The card shows
capacity and rate whole and the delay to two places, half up (host choice). UNVERIFIED in game.

**Seen (host, windowed under xvfb, Sanctuary, Zed's machine).** The Leaden Shield (level requirement 7) shows Capacity
218, Recharge Rate 18, Recharge Delay 5.88 (before rounding: 218.322, 18.113, 5.88). Not compared with the running
game.
