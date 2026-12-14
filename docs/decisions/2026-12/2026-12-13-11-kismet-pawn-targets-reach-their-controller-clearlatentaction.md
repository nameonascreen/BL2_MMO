## 2026-12-13: Kismet: pawn targets reach their controller, ClearLatentAction, RandomSwitch auto-disable, lazy components in collision writes

AI-assisted (Claude Code).

**Context.** The director sweep on TundraExpress_P (decision 2026-12-13-10's method) left three gaps:
- `SeqAct_ChangeCollision` ×10 on `PlayerKillVolume` failed ("object has no slot 87", a component not yet loaded);
- `SeqAct_RandomSwitch`'s `bAutoDisableLinks` was not applied;
- `WillowSeqAct_AIScripted` reached no handler (the pawn has none) and its completion was not tracked.

**What changed (BL2_MMO fork; UNVERIFIED in the running game).**
1. **Lazy components in collision writes.** The actor natives' field write (`SetCollisionAndCollisionType`,
   `SetCollisionType`) loads a lazy handle before writing it.
2. **RandomSwitch auto-disable.** With `bAutoDisableLinks`, the output the switch picked gets `bDisabled` set, so each
   output is picked once (public UE3's meaning of the flag). The op's reset input is not handled.
3. **Pawn targets reach their controller.** On the generic action path, a pawn target's `Controller` is added after
   the targets and gets the handler too. This is stock UE3's Kismet rule. NATIVE_KISMET_MATINEE.md records that
   `WillowSeqAct_AIScripted` reaches each target pawn's mind (`WillowMind.OnAIScripted`).
4. **Latent bookkeeping.**
   - A latent op with no host rule of its own is put on the `LatentActions` of the actors whose handler took it.
   - `Actor.ClearLatentAction(class, optional bAborted, optional exceptionAction)` is bound. It removes the matching
     entries (that class or below, except the exception), sets their `bAborted` when aborted, and queues the release.
   - Once no actor holds the op, the runner fires "Aborted" (after an abort, when the op has that output), else the
     first output.
   - Only handling actors hold it, because a target with no handler would never release it. Which actors hold it in
     BL2's build is not read.

**Host results** (host runs only):
- TundraExpress_P, director sweep, 20 s: ChangeCollision 15 of 15 run (was 5 run, 10 failed); no halt. Both
  `AIScripted` activations are now handled by the mind.
- TundraExpress_P, 90 s: no `ClearLatentAction` call yet, so "Finished" did not fire. The host's walk of the mind's
  scripted move (the FollowMoveNodes loop) has not been followed; that is the next item.
- Sanctuary 20 s: unchanged (132 op runs, no halt).
- Tests: ow-host 720 passed.
