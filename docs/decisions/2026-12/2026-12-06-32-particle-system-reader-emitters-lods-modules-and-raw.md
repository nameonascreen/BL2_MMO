## 2026-12-06: Particle system reader: emitters, LODs, modules and raw distributions from the packages

AI-assisted (Claude Code). BL2_MMO fork.

Lane V4-PSYSREAD of the visual parity plan (`docs/fork/VISUAL_PARITY_PLAN.md`; the plan's row names
`crates/ow-host/src/particles/read.rs`, the lane brief moved the reader to `ow-assets` so the later particle lanes and
the tools share it). Code: `crates/ow-assets/src/particles.rs` (new; submodules `particles/tags.rs`,
`particles/distribution.rs`, `particles/census.rs`, `particles/tests.rs`), the command
`crates/ow-host/src/particle_census.rs` (new), and marked hooks in `ow-assets/src/lib.rs`, `ow-host/src/lib.rs`,
`args.rs` and `main.rs`. Nothing is drawn; no rendering path changed (the ten Sanctuary captures are byte-identical
before and after).

Tools: bl-sdk and REA were not available on this machine, so nothing here was read from the running game or decoded
with REA. The evidence is the installed packages, read with `ow_package::props`, and the project's own research
reader `research/particle_system.py` (`docs/verification/PHASELOCK_STOCK_DATA.md`, "Particle template reader"),
whose layout and resolution rules this ports. No listing, decompiler output or third-party code was used.

**What is read.** `ParticleSystem.Emitters[]`, each emitter's class, `EmitterName`, `bCookedOut` and other values,
its `LODLevels[]` (`Level`, `bEnabled`, `RequiredModule`, `SpawnModule`, `TypeDataModule`, `Modules[]`), and every
module's class and effective values. Typed model: `ParticleSystemDef { emitters: Vec<EmitterDef { lods: Vec<LodDef {
required, spawn, type_data, modules: Vec<ModuleDef> }> }> }`; each `RawDistributionFloat` / `RawDistributionVector`
becomes a `RawDistribution` (table header and floats, the kept distribution object typed by class).

**Rules, each FITTED or public UE3 behaviour, all UNVERIFIED against the running game:**
- Tag prefix: the first of 4, 8, 16, 12, 26 bytes whose tag stream ends exactly at the export's end (structural
  oracle). Over the three maps every export read fits one exactly (counts below); none needed a fallback.
- Effective values: own tags merged over the archetype chain (`ArchetypeIndex`, else the same-named child of the
  outer's archetype, else the class's `Default__` object). Tagged structs merge field by field; arrays are replaced
  whole. Script struct defaults are not applied. Fitted by the research reader; no archetype was missing in the
  census.
- Baked tables: two range floats, then entries of `NumElements x width` floats spaced `1 / TimeScale` from
  `StartTime`; constants and pairs are two entries with time scale 0. The layout check stops evaluation of a table
  that fails it; the range header check is reported only (the evaluator does not read it).
- Evaluation: entries lerped by time and clamped; a pair (`Op` 2) lerps low to high by a random fraction per axis;
  `Op` 3 picks low or high (UE3's "extreme"); with no usable table, the kept object is evaluated (constant, uniform,
  constant curve, uniform curve, float and vector; particle parameters give their `Constant`); curve modes constant,
  linear, and every `CIM_Curve*` mode as cubic Hermite with the stored tangents; vector axis locks applied to kept
  objects only. The table's `Type` byte (values 0, 1, 4, 128 seen on pair tables) is kept raw and not applied.
- `seeded_random` is the host's own deterministic stream, not the game's.

**Census** (`ow-host --game DIR --particles MAP`; this machine's install, 2026-12-06):

| | Sanctuary_P | Glacial_P | Frost_P |
|---|---|---|---|
| levels read | 10 | 8 | 6 |
| placed particle components (owner classes) | 188 (Emitter) | 77 (Emitter) | 166 (157 Emitter, 9 WillowBoundaryTurret) |
| without a template / unresolved template | 0 / 0 | 3 / 0 | 4 / 0 |
| distinct placed templates | 54 | 33 | 45 |
| `ParticleSystem` exports in the level packages | 202 | 148 | 309 |
| systems read / failed | 206 / 0 | 150 / 0 | 315 / 0 |
| emitters (all `ParticleSpriteEmitter`), cooked out | 1007, 27 | 782, 13 | 1333, 33 |
| LODs (disabled) | 1967 (72) | 1615 (92) | 2843 (129) |
| module classes / modules | 52 / 19,679 | 55 / 16,879 | 59 / 28,876 |
| baked tables, layout ok | 26,906 / 26,906 | 23,220 / 23,220 | 39,697 / 39,697 |
| range header ok | 26,906 | 23,220 | 39,692 (5 pair ranges wider than their entries) |
| exports read (particle objects, placed components, streaming objects) by tag prefix 4 / 8 / 16 bytes | 10,980 / 454 / 4 | 8,900 / 289 / 5 | 15,491 / 544 / 7 |

"Systems read" exceeds the level exports by the placed templates held in other packages (resolved through the
package store). Type-data classes seen: `TypeDataMesh`, `TypeDataMeshPhysX`, `TypeDataPhysX`, `TypeDataBeam2`,
`TypeDataTrail2`, `TypeDataRibbon`, `TypeDataAnimTrail`. Distribution kinds (Sanctuary, every LOD): 14,409 constant
tables, 6,848 random pairs, 5,261 curve tables, 359 extreme pairs, 29 random curves; kept objects: 497 particle
parameters, 100 `DistributionFloatUniform`, 22 `DistributionFloatConstant`, 9 `DistributionVectorConstantCurve`,
2 `DistributionVectorUniform`, none with a table (so the table-against-object oracle has no case in these maps; the
research reader's 171 Engine matches stand). The 2,377 distributions with neither table nor object (Sanctuary) are
all `BurstList[].CountDistribution` of `ParticleModuleSpawn` and `ParticleModuleRequired`: the bursts carry `Count`
and `CountLow`. Curve tables ending exactly at time 1: 4,286 of 5,290 (Sanctuary); the rest are on another time
base (emitter time or a shorter key range), not interpreted here. No module array is left raw.

**Verified:** the reader on synthetic packages (10 tests: model, prefix search, class-default header merge, kept
curve object, wrong class, census, table oracle, table and curve evaluation, vector pairs, random stream), and the
structural oracles above on the installed packages. **UNVERIFIED:** every rule listed above as a rule of the game;
what the prefix words hold; the meaning of `Type`; whether `Op` 3 picks as described; the time base of curve tables
that do not end at 1.
