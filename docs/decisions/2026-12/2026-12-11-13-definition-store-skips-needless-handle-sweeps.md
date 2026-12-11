## 2026-12-11: Definition store skips needless handle sweeps

AI-assisted (Claude Code).

**Why.** The world build's bring-up took about 9 s on this machine, most of it in begin play. New step lines,
`bring-up steps (ms, end times)`, show this. A stack sample with gdb (seven samples, headless Sanctuary) put two of them
in `HashMap::retain` under the definition store's `Handles::prune`. That function sweeps every identity entry for
objects that are no longer live, and the store calls it after every failed load and every discarded class-default read.
Most calls find nothing to remove, because nothing was freed since the previous sweep.

**What changed.**

- `ow_object::heap::Heap` counts the objects it has ever freed (`freed_total`; it only grows).
- `Handles::prune` remembers the count at its last sweep and skips the sweep while the count is unchanged. An entry
  can only go stale when its object is freed, so a skipped sweep would have removed nothing.
- New `bring-up steps (ms, end times)` and finer `world <map> phases` lines, for diagnosing loads.

**Measured (this machine, headless, Sanctuary).** Begin play took 9.3 s before and 8.0 s after. The play run's digest
is the same. The `ow-defs` and `ow-object` tests pass. Nothing the game does changed.
