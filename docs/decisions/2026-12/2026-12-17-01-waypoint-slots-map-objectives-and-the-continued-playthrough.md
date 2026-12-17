## 2026-12-17: Waypoint slots, map objectives and the continued playthrough
AI-assisted (Claude Code).

Three linked pieces, all read in the executable or the script (own words in the modules; listings stay under ignored
`local/analysis/`). Class sizes came from the executable's class registration (`GameReplicationInfo` 0x1ec,
`WillowGameReplicationInfo` 0x46c), which places the slot arrays. Field offsets were matched to the declarations.

**The waypoint slots** (`crates/ow-host/src/world/waypoint_slots.rs`). The map page reads
`WillowGameReplicationInfo.ActiveWaypoints[6]` and `ActiveAreaWaypoints[4]`. The game fills them from the waypoint
components registered for the tracked mission. It keeps the slots on `WillowGameInfo`, adding and removing them as the
components refresh.
- A `MissionObjectiveWaypointComponent` is shown by the rule already recorded in `NATIVE_OBJECTIVE_TRIGGERS.md`.
- A `MissionDirectiveWaypointComponent` (a mission director's turn-in marker) is shown while its mission's status is 2
  or 3 and its `BranchEnding` is 0.
- A point slot is per actor. An objective component with a radius takes an area slot.
- **Host stand-in (UNVERIFIED):** the host recomputes the slots from the same rules when the map page asks, instead of at
  the tracker's events.
- Not ported (counted): a branch-specific turn-in marker (`GetCompletedBranch`), and `bCanTransition`, which is left
  false.

**The map page:**
- `FindObjects` now adds the point slots (frame `objective`; the info box is `Title_Objective` and the objective's
  name, plus `bOptional`), the area slots (`areaWaypoint`, inner `1x`; `Title_AreaObjective`), the players' spawned
  vehicles (`Vehicle`), the tracker's mission director icons (`missionNew` / `missionComplete`, the mission's name,
  plus `AndMore` when there are more), and the owner's custom waypoint.
- A slot without an objective (a turn-in) gets the mission's name and `MissionTurnIn`. The game checks the turn-in
  against this level first, which is not ported (read as true, UNVERIFIED).
- `UpdateObjects` places waypoint entries from the slots. An area marker's scale is radius * `CoordScale.X` *
  `CurrScaleVal` * 0.01 * 2, and its inner frame is `1x` / `2x` / `3x` / `4x` past 100 / 200 / 300. The order of those
  four strings is UNVERIFIED.
- `QuickAccessInit` fits the zoom to the pawn and the slots.
- `GetCustomObjectiveIndex`, `HasCustomObjective`, `AddCustomObjective`, `RemoveCustomObjective` (`removeLandmark`) and
  `PlaceCustomObjective` (the inverse map transform, onto `WillowPlayerController.CustomWaypointLocation`) are bound.
- `MissionObjectiveDefinition.GetObjectiveName` is bound: `ProgressMessage` without its trailing punctuation.
- Still unported, and counted: the HUD's compass targets, a vehicle's info box text, `UpdateInfoBox`, and
  `UpdateMousePositionForMap`.

**The continued playthrough** (`saves.rs`).
- The save's field 49 is `LastPlaythroughNumber`. Read in the maintainer's save, it is 1, which is the playthrough whose
  mission record holds the tracked mission. Field 30 (the discovery list), field 46 (map names) and field 56 (a bank
  size) agree with that numbering.
- In the game, the main menu makes this the current playthrough, and the gameplay level copies it from the menu's
  replication info (`WillowGameInfo.PreBeginPlay`).
- **Host stand-in (UNVERIFIED):** the host has no menu, so the gameplay replication info takes it directly when the save
  is read, held to `PlaythroughsCompleted`, and only while it is still 0.
- **Effect:** the maintainer's save now loads in True Vault Hunter Mode with its tracked mission. Before, it loaded in
  the first playthrough, which has no tracked mission.

Verified in the host only. Sanctuary has no visible marker for the save's tracked mission, because its status is 1 and
its objective waypoints are in other levels. A 90-second run raised no VM errors. Nothing here is verified against the
running game.
