## 2026-12-11: Pawn body loads skip dialog and other objects' definitions

AI-assisted (Claude Code).

Begin play was the longest step of Sanctuary's world bring-up (6.9 s of a 14.9 s world load on the cloud machine).
gdb stack samples put most of it in `pawn_meshes::initialize_pawn_meshes`, where the fork's spawn switch loads
everything a pawn's `BodyClass` reaches (`class_route::load_reachable`, up to 50,000 objects) before the mesh checks.
Two bodies reached far more than a character: the generic NPC male's 32,380 objects (31,207 of them through
`GD_Dialog_NPC.Groups.DialogGroup_NPC`, all NPC dialog) and Claptrap's 27,084 (24,586 through an interactive
object's definition, a mission's high-five detector, and its graph).

**What changed.** `load_reachable` loads an object of a class whose path ends in `DialogGroup` or
`InteractiveObjectDefinition` but does not walk what it references. The world loads those objects when they are
used, as it loads everything else on demand. Behavior providers stay walked: leaving them out too took begin play to
3.6 s but changed the run (the player's end position, the play and world digests), so that cut was dropped.
`OW_LOAD_TRACE=1` prints each body's walk (objects, time).

**Seen (host, headless, Sanctuary, idle script).** The play digest (`fe3665593afcf7af`) and world digest
(`d9642f4b630277f5`) are the same as before; begin play 6.9 s to 3.9 s, world load 14.9 s to 13.1 s on a run whose
loadout step was about 13% slower than the baseline's (machine noise). The pawns' total body walks fell from 7.2 s
(dialog cut alone) to 3.1 s. Host choice: when the game loads dialog and other objects' definitions is not read.
`ow-world` tests: 933 passed.
