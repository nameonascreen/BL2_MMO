## 2026-12-18: Loaded character starts with a full shield
AI-assisted (Claude Code).

A character loaded from a save started with an empty shield and recharged from 0 over the first minute. In the game,
the item save load (`WillowPlayerController.ApplyItemSaveGameData`, script) ends with `ServerItemSaveGameDataCompleted`
(script, read with `research/script_disasm.py`). That function recalculates the shield and health pools'
base values and sets each pool's current value to its maximum, so the character starts full.

In the host, the script call does run, but from the DLC inventory path, before the host has given the saved gear: no
shield is equipped yet, its maximum is 0 and it is "filled" to 0. The host now calls
`ServerItemSaveGameDataCompleted` again once the saved gear is given and the backpack count updated
(`inventory::world_items`, only when the loadout was built from a save).

Verified only in the host: in the user's save, the HUD shows the shield full (6773) and health full at the first
frames of play, where before it showed the shield climbing from 0. That the game calls this function only once, after
all items, is from the script's order and was not checked in the running game.
