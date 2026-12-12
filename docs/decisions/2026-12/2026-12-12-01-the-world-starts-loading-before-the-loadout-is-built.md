## 2026-12-12: The world starts loading before the loadout is built

AI-assisted (Claude Code).

A play run built the loadout (`loadout::build`: its own VM, the globals' packages, each weapon's evaluation; about
6.4 s for Sanctuary on the 2-core cloud machine) before `level_load::load` started the world thread and read the
scene. The world's build (`world::build_installed`) takes only the install and the map: it reads nothing the loadout
makes (the world gives the loadout when it starts ticking, `inventory::world_items::tick`).

**What changed.** `play` starts the map's world thread first (`level_load::prestart_world`), then builds the loadout;
`level_load::load` takes the started world over when the install and the resolved map match, and starts one itself
otherwise (a travel, a map that did not resolve).

**Seen (host, headless, Sanctuary, idle script, 2 runs).** The play digest (`fe3665593afcf7af`) and world digest
(`d9642f4b630277f5`) are unchanged. On this 2-core machine the run is no faster (27.9 s and 30.5 s against 26-29.7 s
before): the loadout and the world share the two cores, so the loadout took 9.7-11.2 s. The gain expected on a
machine with more cores (the loadout off the load's critical path) is not measured here: UNVERIFIED. Peak memory is
higher while both VMs are alive.
