## 2026-12-13: Scripted AI walks as a host stand-in, latent release by LatentActions, ActivateEventClass

AI-assisted (Claude Code).

**Context.** With decision 2026-12-13-11, `WillowSeqAct_AIScripted` reached the AI mind, but nothing walked the pawn:
the Rust host runs no AI (ROADMAP: "No AI runs"). So a cutscene move (Marcus in Sanctuary, Tiny Tina on Tundra
Express) never happened, and its "Finished" never fired.

**Correction to 2026-12-13-11.** That decision bound `Actor.ClearLatentAction` as a native. In BL2 it is a script
function (the function table marks it not native), so the binding was never installed. The native is removed.

**What changed (BL2_MMO fork; UNVERIFIED in the running game).**
1. **Latent release by `LatentActions`.** The script `ClearLatentAction` works like this, in own words:
   - it walks the actor's `LatentActions`;
   - it drops None entries;
   - for an entry of the given class (except the given exception) it calls `AbortFor(self)` when aborting, then
     removes the entry.

   The runner therefore releases a held op once no holder's `LatentActions` still lists it. It is aborted when its
   `bAborted` is set. On activation the runner clears `bAborted` and sets the op's own `LatentActors` to its holders,
   which the existing native `AbortFor` checks before setting `bAborted` (stock UE3's activation).
2. **`Actor.ActivateEventClass` bound** (native; stock UE3's documented meaning). It runs the runner's `CheckActivate`
   on each event of the given list of that class or below, with the receiver as originator. The events that activated
   go to the out list, and the result is true when any did. `Actor.TriggerEventClass` (script) calls it with the
   actor's `GeneratedEvents`.
3. **Scripted walk stand-in** (`ow-host` `world::scripted_walk`). For each mind holding a `WillowSeqAct_AIScripted`
   with a `ScriptedMoveTarget`, it follows NATIVE_KISMET_MATINEE.md's FollowMoveNodes loop in order:
   - a straight-line walk of the mind's `Pawn` at its `GroundSpeed` (times the node's `AISpeedPercentageHere` when
     above 0), facing the way;
   - arrival within `PawnArrivalRadius`, or 128 (the recorded actor-path default);
   - the node's `SeqEvent_ArrivedAtMoveNode` events;
   - its `HoldTime`;
   - its `SeqEvent_LeavingMoveNode` events;
   - a weighted random next node among the enabled `NextNodes` (NATIVE_AMBIENT_NPC.md's reading of the unread
     `GetNextMoveNode`).

   With no next node it calls the mind's `ClearScriptedMove(false)`, which releases the action ("Finished").
4. **Node events through an originator index.** The walk fires the node's events through `CheckActivate`, from an
   index of the map's events by `Originator`. `GeneratedEvents` is not filled, because ow-world's `Destroy` refuses
   any actor whose `GeneratedEvents` is set. Filling it would make every actor with Kismet events undestroyable in
   the host.

**Not done:** the nav mesh and collision (the walk is a straight line), stance speeds, the node's `Behaviors`,
special moves and perches, and `bFaceNodeDirection`'s turn.

**Host results** (host runs only; nothing checked in the real game):
- Sanctuary headless 60 s: 41 node arrivals, 1 node event fired, 3 walks ended.
- Sanctuary latent ops: 7 released, 3 finished and 4 aborted by a newer move, as NATIVE_KISMET_MATINEE.md's item (f)
  says a new scripted move aborts the previous one.
- Sanctuary run: 149 op runs, no halt.
- TundraExpress_P: Tiny Tina walks her node network. It loops, so per the recorded loop it never finishes.
- Tests: ow-host 720 passed. The stand-in has no unit test of its own: its steps read a live map's actors.
