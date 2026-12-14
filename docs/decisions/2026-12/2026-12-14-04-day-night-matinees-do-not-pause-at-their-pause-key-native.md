## 2026-12-14: Day-night Matinees do not pause at their Pause key (native read)

AI-assisted (Claude Code).

Supersedes the rule of 2026-12-14-02 (a day-night Matinee pauses itself at its own `Pause` event key). That rule was
read from data alone and marked UNVERIFIED. The executable now says otherwise. It was analysed with Ghidra 12.2 on the
maintainer's machine, with the repository's `OwNativeQuery`/`OwNativeTables` scripts and a vtable listing; the raw
output stays in the maintainer's `bl2-analysis` folder and under ignored `local/analysis/pc_ghidra/`. In own words:

- `WillowSeqAct_DayNightCycle` overrides few of `SeqAct_Interp`'s virtual functions: its destructor, a load-time
  class-reference fixup, and the per-frame Matinee update. **None handles event keys.** Event keys go through stock
  Matinee, which fires the output link of that name, and the `Pause` output is linked to nothing.
- The per-frame override runs the stock update, then writes the op's position into
  `WillowGameReplicationInfo.TimeOfDay` (offset 0x318). On anything but a network client it then sets the op's play
  rate from `WillowGameReplicationInfo.DayNightCycleRate` (offset 0x31c, clamped to 0 or more), every frame. So the
  rate wired to the op in Kismet is overwritten. The offsets were checked against `tools/ghidra/class_layout.py`.
- That property's class default is 0.1 (`DayNightCycleRateBaseValue` 0.1 too), the same value the host already used
  through `GlobalsDefinition.DayNightCycleRate`.
- The searches covered every function referencing the string "Pause" (the Willow name-table setup, which creates the
  name, one caller of it, and the keyboard key table), the day-night natives `TogglePauseDayCycle` (toggles the op's
  stock paused bit) and `SetTimeOfDay` (sets its position), and the op's vtable. None pauses the cycle at a key.

What changed: the `pause_at` clock rule of 2026-12-14-02 is removed. The day-night clock runs from position 0 at 0.1,
as before that decision. On the menu the sky therefore passes from clouded day to dusk after about three minutes,
which by this reading the original does too.

UNVERIFIED: what modifies `DayNightCycleRate` at run time (it is an attribute with a modifier stack), and the
replication info's starting `TimeOfDay`. One observation would settle the question: the original's menu left alone
for five minutes or more.
