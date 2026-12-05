## 2026-12-05: The map load's physics level filter uses the engine's PhysX level

AI-assisted (Claude Code). BL2_MMO fork (not upstream ReBased).

**What changed.** The bring-up's init pass (`ow_world::world::mapload::bringup`, `init_actor`) refused every actor with
any of `bLoadIfPhysXLevel0`, `1` or `2` clear, because which level the engine runs at was not read. NATIVE_MAP_LOAD.md
section 2.2 states the rule: an actor whose flag for the *current* level is clear is removed (destroyed when it is not
`bStatic`; hidden through the actor's hide virtual when static, plus one further engine call that was not read). The
level now comes from the engine object's `PhysXLevel`
(`ow_world::world::physx_level::current_level`). That is the existing harness setting (`HARNESS_PHYSX_LEVEL`, 0, the
install's shipped default; decision of lane SOCKETS-PUBLISH-AND-PHYSX-LEVEL), which the host sets on its worlds. With it:
- only the current level's flag is tested; an actor whose clear flags are all for other levels initialises as usual;
- a movable actor is destroyed (`actors::destroy`);
- a static actor gets `SetHidden(true)` (its `bHidden` written directly when the class has no `SetHidden`) and then the
  rest of the init pass; the record's further engine call is not made.

With no engine object, or no int `PhysXLevel`, the old refusal stands.

**UNVERIFIED:** the player's own PhysX setting is not read (the harness value 0 stands in for it), the static actor's
unread engine call, and the rule itself in the running game.

**Seen headless (PandoraPark_P with Save0006):** the init pass covers 2,988 actors (2,305 before); 674 static actors
hidden and 160 movable ones destroyed at level 0 (two counted lines in the run report); bring-up failures fall from
1,217 to 374. The renderer reads its scene from the packages' serialized flags, not from runtime `bHidden`, so the drawn
scene does not change yet: the 674 hidden actors' meshes are still drawn.

**Test:** `the_physics_level_filter_uses_the_engine_level` (ow-world, synthetic): at level 1, a static actor with the
level-1 flag clear is hidden, a movable one destroyed, and one with only level 0's flag clear routed as usual.
