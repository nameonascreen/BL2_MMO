## 2026-12-18: Talking to an NPC runs its OnUsed behaviors
AI-assisted (Claude Code).

Pressing use on an NPC (Claptrap in Sanctuary, "[E] TALK") stopped in the game's script. First
`WillowAIPawn.IsComponentUsable` was unbound; once it was bound, `AIClassDefinition.OnUsed` and then
`AIDefinition.OnUsed` were unbound too. All three were read in the executable.

- `WillowAIPawn.IsComponentUsable(Component, UseType)` follows the interactive object's rule: the instance-data
  entry holding the component, and its usable (primary) or secondary-usable flag. The host binds both classes with
  one body and reads the pawn's `InstanceDataState` where the object has `InstanceState`.
- `AIClassDefinition.OnUsed(Handle, UseType, User, Instigator)` fires the behavior event `OnUsed` on the
  definition's provider for the handle, with the two objects as variables. `AIDefinition.OnUsed` does the same, and
  `OnSecondaryUsed` is the secondary counterpart. They join the kernel's definition events (`DEFINITION_EVENTS`).
  Their user and instigator go out as the event's payload, user first. The use type, a byte argument, is skipped
  when the payload is gathered, and is not used as a link filter (the executable passes it to the event lookup;
  **UNVERIFIED** what it selects).

Verified in the host: spawned at Claptrap (`OW_SPAWN_AT`) and pressing E, the use runs with no VM error through
`FireOnUsedBehaviors`, and Claptrap's use sequence runs (`CountMyMissionsByState`, `GetEligibleMissions`). No mission
offer appears: the host's mission tracker keeps one mission (the slice), and `CanStartMission` refuses any other.
That limit is unchanged here. **UNVERIFIED** against the running game.
