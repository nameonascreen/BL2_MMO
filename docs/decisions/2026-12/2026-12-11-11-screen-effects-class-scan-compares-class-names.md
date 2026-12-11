## 2026-12-11: Screen effects class scan compares class names

AI-assisted (Claude Code).

**Why.** In the windowed load's "materials and lights" step, the screen effects took 3.0 to 3.5 s on Sanctuary, timed
with the step lines of decision 2026-12-11-10. Most of that went into `post::screen::paths_of_class`, which looks
for the status effect and player class definitions in the store's loaded packages. For every export of every loaded
package, it built the class reference's whole path just to compare its last part.

**What changed.** The scan now compares the class reference's own name with the class's short name, which is the same
test: an object's name is the last part of its path. The definitions it finds are the same.

**Measured (this machine, windowed under xvfb, Sanctuary).** Screen effects took 3,487 ms before and 481 ms after. The
`screen fx` census lines are identical before and after (compared with `diff`). Nothing the game does changed.

**Also tried and dropped.** The combat particle templates (2.4 s) were read on worker threads, each with a store of
its own. That took 4.1 s on this two-core machine, because each store decoded the same packages again, so the change
was not kept.
