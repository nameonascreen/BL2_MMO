## 2026-12-13: Natives from the Opportunity and Vault chamber sweeps: persistent WorldInfo, sockets by name, actor deaths, movie texture state

AI-assisted (Claude Code).

**Context.** Director sweeps (decision 2026-12-13-10's method) of HyperionCity_P and VOGChamber_P stopped at these
unbound natives:
- `TextureMovie.Play` and `Stop` (33 ops);
- `WorldInfo.GetStreamingPersistentWorldInfo` (a teleport);
- `MissionTracker.NotifyActorDied` (a destroy);
- `SkeletalMeshComponent.GetSocketByName` and then `SetHardAttach` on an `InterpActor` (an attach).

**What changed (BL2_MMO fork; UNVERIFIED in the running game).**
1. `WorldInfo.GetStreamingPersistentWorldInfo()` answers the world's WorldInfo. The host loads one world, whose
   WorldInfo is the persistent level's.
2. `SkeletalMeshComponent.GetSocketByName(name)` answers the first socket object of the component's
   `SkeletalMesh.Sockets` with that `SocketName`, else None. It is the same walk as `skeletal::find_socket`.
3. `MissionTracker.NotifyActorDied(DeadActor)` follows NATIVE_COMBAT_GROUNDWORK.md section 4.1:
   - with no `DefendMissions` entry targeting the dead actor, nothing happens, as recorded;
   - a matching entry stays `NotPorted`, as in `ow-mission`'s kill credit.
4. `TextureMovie.Play`, `Pause` and `Stop` write the movie's `Paused` and `Stopped` flags (stock UE3's meaning). The
   host decodes no movie textures, so the in-world screens show their texture, not the video.
5. `Engine.InterpActor` joins `SetBase`'s and `SetHardAttach`'s class lists, on the footing of decisions
   2026-12-05-63 and 2026-12-13-10. Its table was not read.

**Still open:**
- In VOGChamber_P, one `SeqAct_AttachToActor` stops at `SkeletalMeshComponent.GetBoneQuaternion`. It needs the
  bone's current animated pose, which the world side does not hold.
- In HyperionCity_P, `Behavior_ActivateInstancedMissionBehaviorSequence.ApplyBehaviorToContext` is a native with no
  record. It was not read, so it is left.

**Host results** (host runs only):
- HyperionCity_P: no op left unrun, no halt.
- VOGChamber_P: only the attach above left, no halt.
- Tests: ow-host and ow-world pass.
