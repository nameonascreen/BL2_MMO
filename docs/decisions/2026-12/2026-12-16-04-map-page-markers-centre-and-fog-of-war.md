## 2026-12-16: Map page markers, centre and fog of war
AI-assisted (Claude Code).

The Status menu's map page went on to `FindObjects`, `FindPlayers`, `UpdateObjects`, `ApplyFlash` and
`QuickAccessInit`, all unbound. They are bound in `crates/ow-host/src/world/map_screen.rs`, read in the executable
(own words in the module notes; the listings stay under ignored `local/analysis/`). Offsets were matched to the class
declaration. The class sizes came from the executable's class registration (`Actor` 0x188, `Brush` 0x1ac), which
places the volume's `BrushComponent` and its bounds origin.

- **The map transform:** the inverse of the yaw (`MapYawOffset`) and of the centre of the `TacticalMapVolume`'s brush
  bounds, written to `Transform`. World to map: X = (y' + 0.5) * `CoordScale.X` * `CurrScaleVal` * 0.01, and
  Y = (0.5 - x') * `CoordScale.Y` * the same. Constants read: 0.01, 0.5, 360/65536 degrees a unit, and +90 for a
  vehicle's angle.
- **UpdateObjects / FindPlayers / ApplyFlash / QuickAccessInit:** as in the module notes. `addLandmark` and
  `updateLandmark` take the eight arguments the movie declares (`clip, x, y, r, scale, frame, innerFrame,
  bOptional`).
- **Fog of war:** the map's blobs are toggled by script from `WillowPlayerController.DiscoveredWorldAreas`. That list
  comes from `PlayerSaveGame.WorldDiscoveryList`, which the host now loads from save field 30
  (`ow_save::model::WORLD_DISCOVERY_LIST`; one message per area: 1 the name, 2 `HasBeenUncovered`). The field was read
  in the maintainer's save, where it holds names like `SANCTUARY_PWDA_0` and `HasBeenUncovered` is 0 everywhere. The
  host does not write the list back. Nothing in the host changes it yet, so the file's field is kept as it was.

Not ported, and counted in the saves report:
- `FindObjects`. Its sources (the HUD's compass targets, the tracker's waypoint and area-waypoint tables, its vehicles,
  its mission givers) are native tables the host does not keep yet, so it adds no entries.
- The tracker-waypoint branches of `UpdateObjects` and `QuickAccessInit` (for the same reason).
- `UpdateInfoBox` (the hover info box).
- The text of `SetPlayerInfo` for shown players.
- A remote player's replicated position.
- `StatusMenuExGFxMovie.UpdateMousePositionForMap`.

Verified in the host only (Sanctuary, screenshot): the whole Sanctuary map shows with its discovered areas uncovered.
The player's arrow sits on the town next to the fountain, centred, and points the way the pawn faces. The point checks
against the map art: the pawn's position put through the transform lands on the town in the movie's own bitmap.
Not verified against the running game.
