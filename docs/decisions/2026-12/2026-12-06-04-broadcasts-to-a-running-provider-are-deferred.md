## 2026-12-06: Broadcasts to a running provider are deferred

AI-assisted (Claude Code). BL2_MMO fork.

**Why.** On Sanctuary, the six `Behavior_CustomEvent` runs stopped on the kernel's re-entrancy refusal. A custom event
on its own consumer calls `BehaviorKernel.BroadcastBehaviorEventFromScript`, which fires the event on every provider
of the consumer. That includes the provider whose sequence is running the behavior, and that provider is lent out of
its slot at that moment.

**What.** `ow-behavior` `kernel/natives.rs` `broadcast_every_provider`, in `ParityMode::Off`. The same step serves
`WillowWeapon.OnCreate`.

When a provider is lent out, its event is no longer refused. It joins the deferred queue that decision
2026-12-05-61 made for sequence changes, as action `fire_event`. `drain_deferred` fires it once the provider is back
in its slot, through `apply_change`. That happens after `lend` returns and after pass 1. The other providers get the
event at once, in registration order, as before.

UNVERIFIED in the running game. The game's own handling of a broadcast that reaches the running provider is not read.

**Checks.**
- `cargo test --workspace`: the only failures are the 4 known numeric-oracle ones.
- Sanctuary_P with the save: the six `Behavior_CustomEvent` runs complete, and bring-up failures stay at 0.

**Not yet.** These Sanctuary stops remain:
- `WillowAIComponent.Hold` and `Release`;
- `WillowAnimNode_Simple.PlayingSimpleAnim`;
- `InventoryBalanceDefinition.GetInventoryPartListCollection`.
