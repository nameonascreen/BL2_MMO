## 2026-12-12: Start at the saved travel station (default save and arrival stand-in)

AI-assisted (Claude Code).

## Problem

Since the class-route fix of 2026-12-12-03, the player's `RestartPlayer` runs on into `SpawningProcessComplete`,
whose first spawn calls `WillowPlayerPawn.ResurrectPlayer(0, True)`. `GetBestPlayerPlacementPoint` found no
checkpoint and no active station, so it took the nearest station that can resurrect here from the co-op player start:
the New-U outside Sanctuary's gate (-2427.61, -9872.83, 2708.17). Two causes:

- With no cached save, `LoadCachedSaveGame` calls the native `ReloadDefaultSaveGame`, which the host left as a no-op,
  so `ApplyVisitedTeleporterData` only ran later (`ReapplyVisitedTeleporterData`), after placement.
- Nothing activated the starting station. Observed live (SLICE_WORLD_PLACEMENT.md 1e, 2026-11-12): after a load the
  replication info's `ActiveRespawnCheckpointTeleportActor` was the saved station's destination, and Maya stood on its
  first exit point (8109.24, 2929.86, 3716.16). Which native does that is not read.

## Decision

- `WillowPlayerController.ReloadDefaultSaveGame` is bound: it runs `ApplyVisitedTeleporterData` with a
  `PlayerSaveGame` at its class defaults, as `LoadPlayerSaveGame` does for a real save before `ResurrectPlayer`. The
  rest of the default save (inventory, skills, missions) is not applied yet, because the host's loadout gives the
  inventory. UNVERIFIED beyond the station step.
- `FastTravelStationsLookup.GetStartingTravelStation` (host stand-in), with no station of the saved name, returns this
  level's fast-travel station's definition (as the retired UE5 host did).
- HOST STAND-IN for the arrival: whatever station definition that native returns, the level's station of it (else the
  level's fast-travel station, for a save from another map) gets `SetStationActivatedState(true, true, false)`,
  which makes it the checkpoint through the game's own `ReplacePreviouslyActivatedStation`. An active station is left
  alone. UNVERIFIED: what the game's native does at load.

Script functions cannot be bound in the VM (`hit::bind` skips them), so the arrival sits in the native both load
paths reach for the primary player, not in `WillowGameInfo.SetInitialTeleportDestination`.

## Verified

- Host, headless, empty save folder, Sanctuary_P: the pawn is placed at 8109.24, 2929.86, 3716.16, the first exit
  point the live session recorded; `play world halted: no`. A windowed screenshot shows the fast-travel hall.
- `cargo test -p ow-host -p ow-combat` green.

Not verified: a load with a real save naming another station; the real game's starting-station rule for a new
character.

`OW_STATION_TRACE=1` lists the level's stations at bring-up and logs the arrival.
