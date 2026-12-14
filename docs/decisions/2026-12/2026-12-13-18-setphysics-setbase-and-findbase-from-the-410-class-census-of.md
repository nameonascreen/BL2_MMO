## 2026-12-13: SetPhysics, SetBase and FindBase from the 410-class census of NATIVE_SET_PHYSICS_GAPS

AI-assisted (Claude Code).

**Context.** NATIVE_SET_PHYSICS_GAPS.md (decision 2026-12-05-27) records a census of all 410 `Engine.Actor` classes:
which native implementation of `SetPhysics`, `SetBase` and `FindBase` each class reaches. The port answered only
listed classes. Decisions 2026-12-13-10, -13, -14 and -15 widened those lists one sweep finding at a time, "on the
footing of" earlier fork decisions. The census records the general answer, so this decision applies it.

**What changed (`ParityMode::Off`; the census is UNVERIFIED in the running game).**
1. **`SetPhysics` (section 1).** An exact no-op for `ApexDestructibleActor` and below (item 7). The Actor layer for
   every other native class outside the `Pawn` subtree (item 1: 318 native classes). This replaces decision -15's
   switch-gated rule, which gave an APEX destructible the Actor layer wrongly. The pawn-side implementations not
   ported (`SVehicle`'s mode filter, `DeployableTurretActor`, `WillowAICranePawn`) stay refused.
2. **`FindBase` (section 4.1).** For a `NavigationPoint`, `TargetPoint` or `DynamicPylon` (and below), `FindBase` is an
   exact no-op once `WorldInfo.bBegunPlay` is set. So `SetPhysics` runs no base search for them, and does not take the
   base-search stand-in.
3. **The base-search fallback.** The fork's base-search fallback now uses `fork_spawn::take_for`, so an actor that
   blocks nothing and moves through nothing takes it as well as the pawns.
4. **`SetBase` (section 3.2).**
   - Every class whose chain reaches `Engine.Actor` is answered: all three recorded behaviours run `Actor`'s body. The
     class lists kept from decisions -10, -13 and -14 are now covered by this.
   - A pawn first writes `Pawn.Floor := NewFloor` (an omitted floor is (0, 0, 1)), even when the body then changes
     nothing.
   - A `WillowAIPawn` whose `AIClass.bIsCrawler` is set and whose previous floor was not zero gets that floor back.
   - The floor is written only after the preflight passes, so a refusal still writes nothing. `Actor.Destroy`'s own
     unbase uses the body without the pawn floor write.
5. **`SkeletalMeshComponent.SetEnableClothSimulation(bool)`** writes the component's `bEnableClothSimulation`. The host
   simulates no cloth.

**Tests.** New: `the_census_s_no_op_and_actor_layer_classes` (set_physics). Changed to the census's answers, each
commented:
- `set_base_not_reads_come_before_any_write` (an unlisted class is no longer refused);
- `destroy_unbase_refuses_non_read_classes_write_free_and_honors_early_delete_me` (a based pawn and an actor with an
  attached pawn are destroyed and unbased);
- `destroy_is_not_yet_where_this_world_cannot_run_the_routine` (the based-actor case removed);
- `set_hard_attach_refusals_and_the_prefix` (a Trigger's two SetBase calls run);
- ow-combat's `off_spawn_from_pool_rollback_cleans_base_and_attached_links_on_surviving_actors` (the rollback's
  destroy no longer refuses, so its cleanup succeeds).

ow-world 936, ow-combat 809 and ow-host 720 passed.

**Host results** (host runs only):
- Sanctuary 20 s: unchanged (144 op runs, no halt).
- Interlude_P's attaches now reach `SetHardAttach` on a mind and an AI pawn, which stays unresolved.
- IceCanyon_P's skeletal-mesh destroy gets past cloth.
- Destroys of interp actors still stop at the floor trace, which needs a collision service the host does not offer
  the world yet.
