## 2026-12-18: A pool's state resolver reads the pool, so the vending list fills

AI-assisted (Claude Code).

**What was wrong.** Opening a vending machine showed an empty middle panel and a card with the movie's template
text. The script's `VendingMachineExGFxMovie.GetStoragePanelItems` stopped part way: an item's usability check
evaluates an attribute whose value resolver is `ResourcePoolStateAttributeValueResolver` (is a pool full?), and the
fork's resolver answered `NotYet { NotRead }` for every state. The error unwound the panel fill, so the list stayed
empty.

**The rule.** `NATIVE_ATTR_RESOLVER_GAPS.md` section 4.1 already records the native `IsResourcePoolInState`. It was
read again here from the executable (listings under ignored `local/analysis/`), with the same result:
- the context must be a `ResourcePool` (else 0);
- `RPS_Filled`: `|CurrentValue - max| < 0.0001` in double precision, where `max` is `MaxValue` truncated toward zero
  when the pool definition's resource has `bIntegerOnlyUpdates`;
- `RPS_Depleted`: `|CurrentValue - MinValue| < 0.0001` and `CurrentValue < MaxValue` (raw);
- `RPS_Regenerating`: `IsRegenerating != 0`;
- any other byte: 0 (ruling R1 of the gaps note).

**Change.** `crates/ow-attr/src/value_resolvers/resource_pool_state.rs` implements this in `ParityMode::Off`, with
unit tests on invented values. `ParityMode::Reference` keeps the C++ reference's refusal. The shared resolver test
now expects 0.0 without a pool and for a byte outside the enum, in Off.

**Seen in the host** (Sanctuary, at the ammo vending machine): the list holds the machine's items, and the card shows
the selected item's name and price. Still wrong: the card's stat lines are the movie's template text, the item of the
day reads "SOLD OUT", and a second panel shows at the right edge.

**Verified:** `cargo test -p ow-attr` (the one failure is the known pre-existing
`pow_forms_differ_next_to_a_midpoint`); the host screenshot above. **UNVERIFIED** in the running game: the field
identities behind the offsets (`MinValue`, `MaxValue`, `CurrentValue`, `Definition.Resource.bIntegerOnlyUpdates`) are
fitted, as the gaps note says.
