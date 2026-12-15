## 2026-12-14: OnClosing, IsDaytime and TouchDenied from a Sanctuary session
AI-assisted (Claude Code).

The maintainer's log from a Sanctuary session (started from Steam) named natives the game reached and the host did
not bind. Three are now bound, each from our own reading of the executable (local Ghidra, listings under ignored
`local/`):

- `InteractiveObjectDefinition.OnClosing(Handle, Instigator)`: closing an interactive object's screen (the vending
  machine's, by a key or by its button) fires the definition's `OnClosing` behavior event on the object's consumer,
  as `OnUsedBy` and `OnTouch` do. It joins the kernel's definition-event table
  (`ow-behavior` `kernel::natives::DEFINITION_EVENTS`).
- `WillowGameReplicationInfo.IsDaytime()` (`crate::world::day_and_touch`): `TimeOfDay` against the globals'
  `DawnTime` and `DuskTime`, with wrap-around when dusk is at or before dawn. The offsets are read by property name;
  that those names are the fields the executable reads is fitted, UNVERIFIED. Two engine checks the executable
  makes first were not identified: the host treats them as passing (UNVERIFIED stand-in; with either failing the
  original answers night).
- `WillowInteractiveObject.TouchDenied(Other)` and `TravelStation`'s (the same code): the executable denies a touch
  from outside the collision component's larger radius on the horizontal plane. The host fires touches only on
  overlap, so it answers false (UNVERIFIED stand-in, right for overlap touches only).

`WillowHUDGFxMovie.extResAnimFinished()` is not in the executable's native table as read locally, so it stays
unbound and reported.

**Verified, how.** A synthetic test of the day rule. A headless Sanctuary run: the three are bound
(`OW_LIST_UNBOUND`), `Behavior_QueryDayNightCycle` runs where it stopped before, and the world does not halt. The
vending machine's closing was not driven in a run here: UNVERIFIED in the running game.
