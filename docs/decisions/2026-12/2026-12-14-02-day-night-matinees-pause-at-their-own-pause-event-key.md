## 2026-12-14: Day-night Matinees pause at their own Pause event key

AI-assisted (Claude Code).

The maintainer's screenshots of the main menu (2026-12-14) show the original's sky as clouded daytime. Ours had a flat
sky with no clouds, and the stream on the left reflected a red sunset. The cause is the host's day-night clock: Menumap's
`WillowSeqAct_DayNightCycle_0` plays `InterpData_0` (length 200) from position 0 at `DayNightCycleRate` 0.1. That
reaches the cloudless dusk part of the sky track about three minutes after the map starts. Captures at clock offsets
0, 60, ..., 300 s show the clouds fading and the sky turning pink.

What the data says (own words; `ow-package --properties` with an array schema; listings under ignored
`local/analysis/menubg/`):

- The day-night Matinee's event track has a key named `Pause` at 0.294 s and one named `Ep2_NightPause` at 82 s.
  `Glacial_Light` has the same two keys at the same times, and `Ep2_NightPause` is in every outdoor level's `_Light`
  package checked: it is the shared day-night template.
- On both maps the op's `Pause` output links to nothing, so stock UE3 (which only fires the output) would do nothing
  with that key. `WillowSeqAct_DayNightCycle.TogglePauseDayCycle` and `SetTimeOfDay` are native (no script). The
  executable holds the name `Pause` as a literal.
- Reading: the op pauses itself when it reaches its `Pause` key, so a level's sky holds at the start of the day
  template. This fits the original's menu frame.

What changed: `material::animated::Clock` has `pause_at`. A day-night op whose data has a `Pause` key stops there the
first time its clock reaches it (one loop later when it starts past it). The light and fog property tracks use the
same op clocks (`lighting::dynamic`), so they hold too. Checked in a window run on the install: the menu sky is the
same clouded daytime at 200 s and 300 s.

UNVERIFIED: that the native op pauses on the key name (not read in the executable), and what `Ep2_NightPause` does.
The camera circling the figure when idle was confirmed by the maintainer in the original and is unchanged.
