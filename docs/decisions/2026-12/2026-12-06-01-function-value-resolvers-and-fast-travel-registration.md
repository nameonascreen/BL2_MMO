## 2026-12-06: Function value resolvers and fast travel registration

AI-assisted (Claude Code). BL2_MMO fork.

**Why.** On Glacial_P, a `Behavior_Conditional` stopped on `GearboxFramework.ObjectFunctionAttributeValueResolver`. No
value resolver is registered for that class. Behind it was the fast-travel station's native `GetIsRegistered`.

**What.** Off only. Each rule below is UNVERIFIED in the running game.

1. **`ObjectFunctionAttributeValueResolver`** (`ow-attr` `value_resolvers/object_function.rs`, registered in
   `standard`).
   - The installed package holds `FunctionCall` as a string; a name is accepted too.
   - The resolver calls the function of that name on the context with no arguments, and its result is the value: a
     number as it is, a bool as 1 or 0.
   - No record reads this resolver. The rule is taken by analogy with `ObjectFunctionFlagValueResolver`, which
     NATIVE_FLAG_EXPRESSION_EVALUATE.md section 4.1 reads; that resolver's check rate and flag store have no
     counterpart here.
   - An empty `FunctionCall` gives 0.
   - The call goes through a new `AttrWorld::script_function_value`:
     - A world that runs no script answers `NotYet { LayerAbsent }`, the trait's default.
     - The VM's world finds the function by virtual lookup and calls it with zero-valued parameters. It may be a script
       function or a native the VM binds.
     - An unbound native, or no function at all, gives `NotRead`.
2. **Fast travel registration** (host, `actor_natives.rs`):
   - `WillowGameReplicationInfo.AddFastTravelLocation` appends the definition to `FastTravelLocations`, once.
   - `IsStationInList` tests the definition's membership in that list.
   - `FastTravelStation.GetIsRegistered` asks whether its `TravelDefinition` is in its world's `GRI` list.
   - The replicated `FastTravelLocationsBitfield` is not kept.

**Checks.**
- `cargo test --workspace`: the only failures are the 4 known numeric-oracle ones.
  - `ow-attr`'s test world declares the new class, so `standard_registers_every_value_resolver_class` covers it.
  - A new test, `object_function_asks_the_world_and_an_empty_call_is_zero`, checks the world's `LayerAbsent` and the
    empty call.
- Glacial_P headless, with a use at the exit: the `Behavior_Conditional` runs, and the travel is still asked for.
- Sanctuary_P bring-up stays at 0 failures.

**Not yet.**
- Registering a station from the player's save (its visited teleporters).
- `Behavior_GFxMovieRegister.AddToRoot`.
