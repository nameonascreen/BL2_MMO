## 2026-12-11: Pickup set-up before begin play

AI-assisted (Claude Code).

**Why.** Five `Behavior_SpawnItems` runs in Sanctuary stopped at `WillowPickup.SpawnPickupParticles` ("the particle
component class, not preloaded"). They left five Echo pickups unplaced at the world origin: the news Echo and four
level-challenge Echoes. Since decision 2026-12-11-05 the item drawer drew them there. The preload comes from the pickup
world set-up (lane R11-INVENTORY's harness inputs, `inventory::natives_r11::pickup_world_setup`). That ran when the
population started (decision 2026-12-11-03), which is after the levels' own begin-play and load-time behaviors had
already spawned those items.

**What changed.** The host bring-up runs the same set-up before begin play. The later calls find it done and do
nothing. The set-up's inputs are unchanged, and each is still an UNVERIFIED harness input.

**Seen (host, headless, Sanctuary).**

- All five `Behavior_SpawnItems` runs complete.
- The five Echo pickups lie at real places in the town, for example (10875, 3892, 3715) and (3898, 4491, 3705), each
  with a floor found below it.
- Whether the game shows those challenge Echoes at this point of the story is the population's and missions'
  question, not checked here.
