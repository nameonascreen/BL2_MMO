## 2026-12-05: Spawn events on the definitions' own providers, mission directors, and arriving by travel

AI-assisted (Claude Code). BL2_MMO fork.

**What.** All in `ParityMode::Off`; every rule is UNVERIFIED in the running game.

1. **Spawn events** (`ow-behavior` `kernel/natives.rs` `definition_on_spawned`):
   - `AIClassDefinition.OnSpawned(Consumer)` and `AIDefinition.OnSpawned(Consumer)` are bound by
     NATIVE_BEHAVIOR_POPULATION.md section F: the behavior event `OnSpawned` (filter -1, no payload) on that consumer,
     only on the provider the definition's `BehaviorProviderDefinition` names.
   - `InteractiveObjectDefinition.OnSpawn`, `ProjectileDefinition.OnSpawn` and `VehicleClassDefinition.OnSpawn`
     (each `(BehaviorConsumerHandle)`, no record) take the same rule by analogy.

   This **corrects decision 55**, which broadcast `OnSpawned` to every provider of the consumer by analogy with
   `WillowWeapon.OnCreate`. The AI definitions' record is the closer one.
2. **`MissionTracker.RegisterMissionDirector` / `UnregisterMissionDirector`** (`ow-host` `world/actor_natives.rs`).
   The director is added once to the tracker's `MissionDirectors`, or removed from it, as the array's element kind
   (an object argument becomes an interface value for an interface array).
3. **Arriving by travel** (`ow-assets` `scene.rs` `travel_stations`, `movement/sanctuary.rs` `travel_arrival`;
   `ow-host` `world/travel.rs`). The game's maps entered by travel have no player start (Frost_P stopped with "the
   scene has no player start").
   - The scene now collects its placed travel stations, each with the level a level-travel station leads to
     (`TravelDefinition.DestinationStationDefinition.StationLevelName`, read through the definition store).
   - With no player start, the spawn is in front of the station leading back to the map left (`OW_TRAVEL_FROM`, which
     the travel relaunch now sets), else the first level-travel station, else the first station: 300 uu along its
     facing, lifted out of solid as before.
   - The script world's own player start then decides where the pawn stands, as before. On Frost_P it chose a place of
     its own, and the host's mover followed it.

   Stand-in: the game's arrival point (the station's `TeleportDest` and its offset, and how the travel names the
   station) is not read.

**Checks.**
- `cargo test -p ow-assets -p ow-host -p ow-behavior`: all pass. New:
  `travel_arrival_tests::the_arrival_is_the_station_back_to_the_map_left`, with invented names and places.
- Headless bring-up failures:
  - Sanctuary_P with Save0006: 31;
  - Glacial_P as a new game: 8;
  - Ice_P: 54;
  - Frost_P (arriving from Ice_P) now loads, with 39.
