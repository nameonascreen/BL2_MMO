## 2026-12-05: AI pawns finish begin-play: their providers, physics and mind set-up

AI-assisted (Claude Code). BL2_MMO fork.

**Why.** Sanctuary's 11 `WillowAIPawn`s (its NPCs) stopped in `PostBeginPlay`. Each fix uncovered the next stop:
- the rigid-body walk;
- their behavior providers;
- the mind's navigation handle, focal point and AI factory;
- the default physics;
- the attribute recalculation;
- cloaking and secondary collision.

**What.** Every rule is `ParityMode::Off` only and UNVERIFIED in the running game. Where a shared crate changes, the
change applies only in a fork host (its spawn-fallback service installed), unless noted.

1. **`WillowAIPawn.InitializeBehaviorProviders`** (`ow-behavior` `pawn_providers::native_ai`) is coded from
   NATIVE_BEHAVIOR_POPULATION.md section F. It is bound in Off in every host.
   - A pawn with no `Controller` gets nothing.
   - Otherwise the `WillowPawn` part comes first. The record leaves its contents open, so it is taken as the pawn
     rule: the body class first, as the record orders it.
   - Then the provider of `AIClass.BehaviorProviderDefinition` is registered, then that of
     `AIClass.AIDef.BehaviorProviderDefinition`.
   - The AI class, its AI definition, their providers and those providers' conditions are loaded first.
2. **`InitializeRBPhysics`** (`player_pawn_tail.rs`):
   - A live entry outside the attach record is taken as not attached and skipped, not refused. The placed pawns' entries
     are their archetype's components.
   - A non-primitive component makes no body. Neither does a `SocketComponent` or a `ParticleSystemComponent`.
3. **Hook 3 of the body composition** takes a made `StaticMeshComponent` to hold no first-LOD lightmap. It goes on to
   the light-environment planner.
4. **`SetDefaultPhysics`**: a pawn with no archetype record stands for its own archetype. Its collision flags are kept
   and its own `bCollideWorld` is written back.
5. **`Actor.SetPhysics`**: the nav-mesh walking check is not made, and `PHYS_NavMeshWalking` goes on by the
   transitions.
6. **`RecalculateAttributeInitializedState`'s mind part and `SetBaseValue`** load what they reach before checking
   residency (`levelup::fork_load`). `SetBaseValue` also skips its load-free preflight; the evaluation loads instead.
7. **Host natives** (`actor_natives.rs`):
   - `WillowMind.InitNavigationHandle`: nothing (no engine nav-mesh pathing in the host).
   - `Controller.SetFocalPoint` (stock UE3): `FocalPosition.Position` set to FP, and `Base` to None. The base-relative
     case is taken as world space.
   - `GearboxGlobals.GetGearboxAIFactory`: answers `TheAIFactory` as it stands. With none, `GearboxMind.Possess`
     makes no rule engine, so these NPCs stand without their AI rules.
   - `WillowPawn.ShouldCloak`: false.
   - `WillowAIPawn.SetSecondaryCollisionEnabled`: sets `CollideActors` on each of `SecondaryCylinders`.

**Checks.**
- `cargo test --workspace`: 4516 passed, plus the 4 known numeric-oracle failures.
- No new unit test. `native_ai` is checked by headless bring-up only.
- Headless bring-up failures:

  | Map | Before | After |
  |---|---|---|
  | Sanctuary_P (save) | 12 | 0 |
  | Glacial_P | 1 | 0 |
  | SouthernShelf_P | 2 | 0 |
  | Dam_P | 0 | 0 |
  | Frost_P | 0 | 0 |
  | Grass_P | 0 | 0 |
  | Ice_P | 4 | 4 |
  | Interlude_P | 5 | 3 |

**Not yet.**
- The AI factory and rule engines: NPC behavior.
- Engine nav-mesh pathing.
- Cloaking.
- The placed pawns' own component copies.
- Ice_P's two `DynamicBlockingVolume`s ("has no slot 120").
- Object and template attachments, and hit-region registration, in the body composition.
- `AnimNodeBlendPerBone.SetBlendTarget`.
