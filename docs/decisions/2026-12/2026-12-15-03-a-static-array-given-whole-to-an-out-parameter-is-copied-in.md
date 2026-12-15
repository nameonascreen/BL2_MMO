## 2026-12-15: A static array given whole to an out parameter is copied in and back

AI-assisted (Claude Code).

**What changed** (`crates/ow-vm/src/interp/eval.rs` `call_function`, `aggregate.rs` `static_out` and
`write_static_out`). A call whose `out` argument names a static array (a local, an instance variable, or a struct
member, also under `Context`) now passes the array's elements as one array value, as an `in` argument already did
(decision 2026-11-15-28), and after the call writes the callee's final value back into the caller's elements, one
by one. Before, `lval` on such an argument was `NotYet` ("a static-array variable used as a whole").
The `NotYet` messages from `local_place`, `property_place` and `member_place` now name the variable.

**Why.** The game's save path passes `PlayerSaveGame.CurrencyOnHand` whole to
`WillowPlayerReplicationInfo.GetAllCurrencyOnHand(out int[...])`; every save stopped there (`SaveGame`,
`SaveAtStationIfNecessary`, `RegisterStationForPlayer`).

**Difference from the C++.** The C++ passes the caller's array by reference, so a callee's write is seen at once;
here the caller sees it when the call returns. A callee that reads the caller's array through another path during
the call would see the old elements. No such case is known.

**Verified.** A synthetic test (`a_static_array_passes_whole_into_a_static_array_parameter`, extended): a script
passes an instance static array to a script `out` parameter that sets one element, and reads the new element after
the call. In the game, the save path now gets past the argument and stops at the unbound native.
