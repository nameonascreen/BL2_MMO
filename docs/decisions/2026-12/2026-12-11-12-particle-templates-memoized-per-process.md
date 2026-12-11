## 2026-12-11: Particle templates memoized per process

AI-assisted (Claude Code).

**Why.** Reading the combat effects' particle systems (`particles::combat::read_templates`) took 2.4 s of Sanctuary's
windowed load on this machine. The step times are from decision 2026-12-11-10. Each call opens a package store of its
own and decodes the packages that hold the systems. The screen effects make the same kind of call, and every level
travel reads mostly the same weapon and status systems again.

**What changed.** `read_templates` keeps each system it reads in a process-wide memo keyed by the install folder and
the system's path, and answers later calls for those paths from it. Only paths not yet read open a store. A system is
a pure reading of the install's files, which do not change while the host runs. Refusals are not kept, so they are
tried again.

**Expected.** The first load is unchanged. A level travel skips the systems the previous level already read. Not
measured yet, because no travel was run for this change. Nothing the game does changed.
