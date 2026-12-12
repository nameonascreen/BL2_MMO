## 2026-12-12: GetDefinition keeps a definition of a derived class

AI-assisted (Claude Code).

`GBXDefinition.GetDefinition(Name, Class)` (the fork's port, `ow_world::world::class_route`) refused an object
whose class derives from the requested one, because the native lookup's class filter has not been read. That stopped
the local player's `GameInfo.RestartPlayer` partway: its HUD asks for `UI_HUD_EchoVersion.EchoVersion_DEF` as a
`GFxMovieDefinition`, and the export is a `WillowGFxMovie3DDefinition`. Everything after it never ran, among it
`WillowGameInfo.SetPlayerDefaults`, which calls the player controller's `ApplyCharacterClassDefaults` (the shield
pool, the class's health and the rest of the class defaults).

**What changed.** The lookup keeps an object whose class is the requested class or derives from it: before a load,
the holder's class must have the requested class in its parent chain (`CodeIndex::super_chain`), and a found object
must be an instance of it (`is_child_of`). An unrelated class is still refused, before anything loads. This is UE3's
rule for class-filtered loads (an object that `IsA` the class is kept); the Gearbox native's own filter is still not
read, UNVERIFIED. Two tests that pinned the refusal now expect the object.

**Seen (host, headless, Sanctuary).** `RestartPlayer` reaches `SetPlayerDefaults`; the player gets a shield pool
(max 53.18, the equipped level-1 shield) and the class's health (90.4). `RestartPlayer` then stops at
`Actor.SetRotation` (attached actors or encroacher collision, not read), after the defaults. The play digest is
unchanged; the world digest changes (more state). `ow-world` class_route tests: 9 passed.
