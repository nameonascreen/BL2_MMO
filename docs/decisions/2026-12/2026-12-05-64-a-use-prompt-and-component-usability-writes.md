## 2026-12-05: A use prompt, and component usability writes

AI-assisted (Claude Code). BL2_MMO fork.

**Why.** Since decision 61, E uses whatever usable object the player touches. Nothing on screen showed when there was
such an object.

**What.** Host only (`crates/ow-host`).

1. **The use prompt.** `overlay::use_prompt` draws a key cap with an "E" just below the crosshair, while the last
   touch step found a touched actor that implements `WillowGame.IUsable` (`world::touch::usable_nearby`). It is
   drawn in the window and painted into screenshots, over the existing overlay.
   - `MAX_RECTS` is now 32, up from 16.
   - The prompt is the host's own placeholder, not the game's HUD prompt (its icon and text are not read).
   - It shows whether or not the object is currently usable: the object's own usability tests run only when E is
     pressed.
2. **`WillowInteractiveObject.SetUsabilityForComponent(bUsable, Component, UsabilityType)`** is the writing side of
   decision 61's `IsComponentUsable`. The instance-data entry whose `ComponentData.Component` is the component gets
   `bIsUsable` (primary) or `bIsSecondaryUsable` (secondary) set to `bUsable`. An entry that does not hold the
   component is left unchanged. UNVERIFIED: no record. On Glacial_P's headless run the native is not reached, so this
   binding is unexercised.

**Checks.**
- `cargo test -p ow-host`: 201 passed, including a new overlay test. The prompt is empty when not shown, and with it
  shown it stays inside the frame and under `MAX_RECTS`.
- A windowed headless screenshot on Glacial_P, with the player at the Southern Shelf exit, shows the prompt.

**Not yet.**
- The game's own prompt: its icon (`SetInteractionIcon`), text and cost.
- A prompt that follows the object's usability.
