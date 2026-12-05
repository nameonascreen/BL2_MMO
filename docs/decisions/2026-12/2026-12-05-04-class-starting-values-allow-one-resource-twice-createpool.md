## 2026-12-05: Class starting values allow one resource twice: CreatePool keeps the first pool

AI-assisted (Claude Code). BL2_MMO fork (not upstream ReBased).

**What changed.** `Controller.ApplyCharacterClassStartingValues` (and the player controller's override,
`ow_combat::hit::pools`) refused with `NotYet { NotRead }` before any change when two of the pools it makes name the same
`Resource`, because the reinitialise flag the native passes to `CreatePool` is not read. The refusal is gone: each pool is
made through `CreatePool` with the flag false (what the code already passed), and the record of `CreatePool`
(NATIVE_COMBAT_GROUNDWORK.md 1.3, step 4) then keeps the first pool and answers the invalid reference, which the
reference field holds.

**Why it is a small step.** With the flag true, step 5 of the same record answers a reference with a fresh GUID that does
not validate against the pool, so the field reads invalid in both readings. They differ only in whether the first pool's
script `Reinitialize` runs (on a pool made moments before) and whether `NextPoolGUID` advances once, which shifts the GUIDs
of later pools by one. The flag itself stays **UNVERIFIED**; reading the native's call settles it.

**Where it shows.** The Mechromancer's class data: her action-skill cooldown pool and her melee cooldown pool share one
resource (found headless; the data is not recorded here). Her save now gets past the pools in class set-up. Seen headless:
the next stop is `WillowPawn.InitializeRBPhysics` on a `StaticMeshComponent` of her pawn (the rigid-body record's
table has no row for that class; not read).

**Tests.** Two upstream tests changed with it (`ow-combat` `run::tests`): one resource twice now keeps the first pool (the
base, and across the base and the override, where the class event still runs once); the toy accuracy case now reaches the
earlier bad-data check (the toy mind declares no `AccuracyPool`), refused before the delete.
