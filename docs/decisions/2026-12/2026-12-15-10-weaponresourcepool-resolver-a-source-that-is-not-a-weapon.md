## 2026-12-15: WeaponResourcePool resolver: a source that is not a weapon takes the primary hand resource
AI-assisted (Claude Code).

**Context.** `ow-attr` refused `WeaponResourcePoolAttributeContextResolver` for a source that is not a weapon
(`NotYet { NotRead }`, NATIVE_ATTRIBUTES.md section 5). Loading a save stopped there: `ApplyAwesomeSkillSaveGameData`
applies the Badass Rank, and that rank's ammo bonuses go through this resolver with the controller as the source.

**Decision.** The resolver's `GetAttributeContext` override was read in the executable (own words; raw output stays in
`local/analysis/`). It casts the source to `Engine.Weapon`. Only when the cast succeeds and the weapon's off-hand flag is
set does it take `OffHandResource`. In every other case, including a source that is not a weapon, it takes
`PrimaryHandResource`. Then, exactly like `ResourcePoolAttributeContextResolver`, it asks that resource's own owner
resolver for the owner and returns the owner's pool for the resource. The port now does the same for a source that is not
a weapon; the weapon path is unchanged.

**Verified, host only.**
- `ow-attr` context resolver test `weapon_resource_pool`: a source that is not a weapon now resolves to its pool for the
  primary resource (synthetic objects).
- `ow-attr`: 307 passed. The 1 failure is the known float-oracle test `pow_forms_differ_next_to_a_midpoint`.
- `ow-world`: 936 passed.
- A windowed run on a copy of the maintainer's save: `LoadPlayerSaveGame` completes with no VM error, which no run did
  before.
- Save and Quit after that load writes a file that differs from the original only in `LastSavedDate`.

**UNVERIFIED.** The rule in the running game, and the Badass Rank's resulting values.
