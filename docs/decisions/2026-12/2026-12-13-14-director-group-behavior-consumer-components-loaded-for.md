## 2026-12-13: Director-group behavior consumer, components loaded for Kismet handlers, dynamic population points in SetBase

AI-assisted (Claude Code).

**Context.** Director sweeps of FinalBossAscent_P and Interlude_P (decision 2026-12-13-10's method) found:
- in Interlude_P, a Matinee behavior track on a director group (no group actor) whose behaviors refused: "a script
  behavior on a provider with no consumer";
- in Interlude_P, a teleport whose target's components were lazy handles, which `GetBoundingCylinder` refuses rather
  than loads;
- in FinalBossAscent_P, an attach of a `WillowPopulationPoint_Dynamic` to a moving actor, refused by
  `SetBase`/`SetHardAttach`'s class lists.

**What changed (BL2_MMO fork; UNVERIFIED in the running game).**
1. **Director-group consumer.** In stock UE3 a director group's actor is the local player's controller. A behavior
   track on a director group takes that controller as its provider's consumer.
2. **Components loaded before handlers.** Before a generic Kismet action calls its handlers, the runner loads its
   targets, the objects of its linked variables, and each of their `Components`. In the game every placed actor's
   components are loaded; a lazy handle is the host's deferred load.
3. **`WillowPopulationPoint_Dynamic` in the class lists.** It joins `SetBase`'s and `SetHardAttach`'s class lists, on
   the footing of decision 2026-12-05-63. Its table was not read.

**Still open in Interlude_P:**
- the teleport now reaches refusal L of the bounding cylinder: a live component's bounds need the attach record,
  which the headless world does not build;
- an attach stops at `SetPhysics` of a `WillowWaypoint`, which is not read.

**Host results** (host runs only):
- FinalBossAscent_P: no op left unrun, no halt.
- Interlude_P: the behavior-track refusals are gone; the two items above remain.
- Sanctuary 20 s: 144 op runs (132 before this batch and decisions -11/-12), no halt.
- Tests: ow-host 720 and ow-world 935 passed.
