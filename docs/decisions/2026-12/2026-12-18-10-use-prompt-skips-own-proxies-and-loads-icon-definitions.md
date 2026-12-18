## 2026-12-18: Use prompt skips own proxies and loads icon definitions
AI-assisted (Claude Code).

Two faults in the use prompt of decision 2026-12-18-01.

**The prompt was the player's own proxy.** The "[E] USE" seen after that decision, in Sanctuary and at Three Horns'
spawn, was not a nearby object: it was the player pawn's own `PawnInteractionProxy` (its trade or revive proxy).
The pawn's touch cylinder always overlaps that proxy. The host now leaves such proxies out of the use target, for
both the prompt and the E key: a proxy whose `Base` or `Owner` is the player's pawn, or one whose
`AllowUseEvent(primary)` is false. The engine's pick was not read, so this exclusion is an **UNVERIFIED** stand-in.
`AllowUseEvent`, the proxy's `IUsable` icon and its usability were read in the executable:

- A plain proxy allows use when its definition has `bSupportsUseEvents` and its `Owner` is none or not hidden.
- A pawn's proxy allows use when it has a `Base`, its definition has `bSupportsUseEvents`, and either the base pawn
  is alive or the definition has `bSupportsUseEventsWhenDead`. The pawn's own check is a virtual that was not read;
  the host stands in health above 0.
- Secondary use also needs `bSecondaryUsable`.
- A proxy's icons are its definition's `HUDIconDef` and `HUDIconDefSecondary`.

**Icon definitions were not loaded.** An icon definition can still be an unloaded definition handle when the prompt
reads it. Its `Icon` then read as 0, and no prompt showed (a vending machine's `Icon_DefaultShop`). The prompt now loads
the definition first.

Verified only in the host: at the spawns, no prompt shows. Spawned next to a Sanctuary ammo vending machine
(`OW_SPAWN_AT`), the HUD shows the shop icon and "[E] SHOP". **UNVERIFIED** against the running game.
