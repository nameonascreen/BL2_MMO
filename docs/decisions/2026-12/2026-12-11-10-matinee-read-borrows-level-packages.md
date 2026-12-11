## 2026-12-11: Matinee read borrows level packages

AI-assisted (Claude Code).

**Why.** The windowed load's "materials and lights" step took 15.9 s on this machine for Sanctuary, and on the
maintainer's machine it took 30.1 s for Glacial_P (decision 2026-12-09-08). Per-step times, printed by this change,
showed two steps costing most of it:

- the material library, 4.3 s;
- the dynamic lights, 5.5 s.

Each of these reads the levels' Matinee ops (`material::animated::read_matinee`), and each read took 3.5 to 4.9 s. That
function copied each level's whole decoded package (tens of megabytes) so that it could also read two op classes'
defaults through the store inside its loop.

**What changed.**

- `read_matinee` reads those defaults (`bLooping`, `bForceStartPos`, `ForceStartPosition`, `PlayRate` of
  `SeqAct_Interp` and `WillowSeqAct_DayNightCycle`) once, before the loop. It does this only when some level holds
  such an op. The loop then borrows each level's package and no longer copies it. The values it falls back to are the
  same class defaults as before.
- The dynamic lights' track read builds each package's export rows once instead of once per op.
- New report lines give each step's time: `materials and lights steps (ms)` and `dynamic lights steps (ms, end times)`.
  They are for diagnosing loads on the maintainer's machine.

**Measured (this machine, windowed under xvfb, Sanctuary).**

| | before | after |
|---|---|---|
| Matinee read (Sanctuary scene) | 3.5 to 4.9 s | about 0.2 s |
| material library | 4.3 s | 0.7 s |
| dynamic lights | 5.5 s | 0.7 s |
| whole step | 15.9 s | about 7 s |

The Matinee material lines and the track census are the same before and after (compared with `diff`). Nothing the
game does changed.
