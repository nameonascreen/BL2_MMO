## 2026-12-05: Body composition from script for spawners, perches, vehicles and interactive objects

AI-assisted (Claude Code). BL2_MMO fork (not upstream ReBased).

**What changed.** `InstanceDataHelper.InitializeBodyComposition` called from script was `NotYet { NotPorted }` for
every caller (the hub's ruling in NATIVE_INITIALIZE_BODY_COMPOSITION.md section 7: "its destinations", because the
script passes the instance-data set and the replicated state as out arguments that may be nested or local). The
record's section 1 names the callers. For four of them the destinations are fields of the owner itself:
- `WillowPopulationPoint.PostBeginPlay` and `Perch.InitBody` (their own `InstanceState` and
  `ReplicatedInstanceDataState`);
- `WillowVehicle.PostBeginPlay`, taken to be the same shape (UNVERIFIED);
- `WillowInteractiveObject.InitializeFromDefinition`, whose replicated state is the `ReplicatedInstanceDataState`
  member of its `ReplicatedState` struct.

For those owners, in mode 0, the native now checks that the two arguments equal the owner's fields. It then runs the
pawn wrapper's build (`ow_world::world::body_composition::build`) with those fields as the destinations, and sets the
two out arguments from the fields afterwards, so the VM's copy back writes what the build wrote. `Inputs` names the set
field and where the replicated state lives. The menu stand-ins and any other caller keep the ruling's `NotYet`.

**The replayer.** The record (section 2, step 4) runs the pawn's `PostInitBodyComposition` steps only for an owner that
implements `IBodyCompositionInstance`. The plan applied them to every owner, since the pawn was its only owner. Now an
owner gets them only when it is a `WillowPawn` or implements that interface (looked for in WillowGame,
GearboxFramework and Engine). The pawn path is unchanged.

**Physics.** `WillowPopulationPoint.InitializeRBPhys`, `Perch.InitializeRBPhys` and
`WillowInteractiveObject.TerminateRBPhys` are counted host no-ops (`crates/ow-host/src/world/host_noops.rs`). The host
keeps no rigid-body physics layer. This is the same reasoning as upstream's ruling R3 for dropped pickups
(NATIVE_L5_LOOT_TOSS_AND_PICKUP_SPAWN.md section 5), widened by the fork; every call shows in the run report.

**Seen headless (PandoraPark_P with Save0006):** PostBeginPlay completes for 1,766 actors (1,614 before) and the
bring-up failures fall from 1,369 to 1,217. 138 population points and 14 perches build their bodies. 153 actors (111
population points and the 42 interactive objects) whose map data already holds instance entries now stop at the
rebuild refusal: the teardown of old entries was never read (record, open question 5). Nothing here is checked
against the running game.
