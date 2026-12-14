## 2026-12-13: SeqCond_IncrementFloat and IncrementInt, SetPhysics Actor layer for non-pawn native classes

AI-assisted (Claude Code).

**Context.** Director sweeps of Grass_Cliffs_P, IceCanyon_P and Interlude_P (decision 2026-12-13-10's method) found:
- `SeqCond_IncrementFloat` not run (4 in Grass_Cliffs_P);
- `SeqAct_Destroy` and `SeqAct_AttachToActor` stopping at `Actor.SetPhysics` for interp, skeletal mesh, decal and
  waypoint actors, whose first native class has no layer in NATIVE_ACTOR_SET_PHYSICS.md.

**What changed (BL2_MMO fork; UNVERIFIED in the running game).**
1. **`SeqCond_IncrementFloat` and `SeqCond_IncrementInt`.** They take public UE3's reading:
   - A is the "Counter" link, else `ValueA`; B is the "Comparison" link, else `ValueB`;
   - A plus `IncrementAmount` is written back to the linked counter variables and to `ValueA`;
   - then "A <= B" or "A > B" fires.
2. **`SetPhysics` Actor layer for non-pawn native classes.** Under the fork switch (`SpawnFallbacks`), a first native
   class outside the `Pawn` subtree takes `SetPhysics`' Actor layer only. The record's layers above `Actor` are all
   pawns'. This widens decision 2026-12-05-63's pickup case. Those classes' tables were not read.

**What that exposes.** These ops now stop at the base search's floor trace: "the world has no collision service".
The host's level collision (player movement) is not offered to the world VM as a collision service. Offering it would
change spawn placement, `SetLocation` and the other trace-driven natives at once, so it is left for its own decision.

**Host results** (host runs only):
- Grass_Cliffs_P: IncrementFloat runs.
- The Destroy and Attach ops above now reach the floor-trace refusal. Before, they stopped at the class rule.
- Tests: ow-host 720 and ow-world 935 passed.
