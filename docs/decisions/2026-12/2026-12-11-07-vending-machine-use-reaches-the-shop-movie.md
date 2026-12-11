## 2026-12-11: Vending machine use reaches the shop movie

AI-assisted (Claude Code).

Using a vending machine did nothing visible. The machine's `OnUsedBy` chain runs
`Behavior_TriggerDialogEvent`, which stopped at its unbound native. Behind it is `Behavior_GFxMoviePlay`, which plays
the shop movie for the user. These changes let the chain reach the movie. Every rule is UNVERIFIED in the running game.

**What changed.**

- **Dialog behavior through the port.** The host world registers the dialog port (`ow_mission::dialog`,
  NATIVE_DIALOG.md) as the handler of `Behavior_TriggerDialogEvent`, in place of its script. No line player is set:
  a triggered line does not start, so the behavior's Finished output fires at once. That is the note's rule for a line
  that cannot play. The host has no dialog audio yet.
- **The user reaches the event.** `InteractiveObjectDefinition`'s `OnUsedBy`, `OnSecondaryUsedBy`, `OnTouch` and
  `OnUnTouch` natives now pass the arguments after the consumer handle (the user or toucher, then the component) as the
  event's payload. This is the payload rule `AIDefinition.OnUsed` already uses for Marcus (NATIVE_MARCUS_USE_CHAIN.md).
  The vending sequence's `PlayerWhoUsedMe` variable, the movie behavior's context, now holds the user.
- **`GearboxGFxMovie.GetInstanceContextObject()`** answers the movie's `ContextObject`, which `SetOtherObject` stores,
  following NATIVE_GFX_BRIDGE.md. The note's fallback through the movie's owners is not ported; it answers None.
- **`WillowVendingMachine.GetSellingPriceForInventory`** follows NATIVE_MISSION_VENDORS_AND_ATTR_RESOLVER_GAPS.md section
  3.2:
  - the fixed costs when they are not negative;
  - otherwise the commerce markup (featured or not, evaluated with the item as its source) times `MonetaryValue` times
    the quantity, truncated and capped at the currency's cap.
- **Host stand-ins.**
  - `GetCurrencyTypeInventoryIsSoldIn` answers Eridium for the Black Market and credits otherwise.
  - The countdown natives `UpdateTimeRemaining` and `SetTimeRemaining` are counted no-ops, so no countdown text is
    shown.

**What was seen.**

- Headless, at the Marcus weapons machine: the use ran `Behavior_GFxMoviePlay`, and the shop movie
  (`UI_VendingMachine.VendingMachineInterface`) was spawned.
- In a windowed run under xvfb, the movie started and its `extInitVendingMachine` and `extInitItemOfTheDayPanel` ran.
- The two-panel list (`extInitMainPanel`) did not come up in that run, and nothing of the shop showed in the
  screenshots. Buying is not reachable yet.
- The strongbox still opens and pays out.
