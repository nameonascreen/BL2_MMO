## 2026-12-18: Minimap map movie placed under the player
AI-assisted (Claude Code).

The HUD's minimap was an empty box: only its compass (the map clip's rotation and the "N" marker) was driven. In the
game, `HUDWidget_Minimap`'s natives load the level's tactical map movie into it and place it under the player every
tick. `Init`, `InitOverheadMapVolume`, `SetMapMovie` and the map part of `Update` were read in the executable. The
own-words rules are in `crates/ow-host/src/hud/minimap.rs`; listings stay under ignored `local/analysis/`.

- **Set-up:** the world radius is the HUD movie definition's `MinimapRadius`, and the map is player relative unless
  `bAbsoluteMinimap` is set. `WorldInfo.GetMapInfo` gives `TacticalMapVolume` and `TacticalMapMovie`. Units per pixel
  are the configured `WillowTacticalMapVolume.UnrealUnitsPerPixel` times 4. The yaw offset is
  `NorthOffsetInDegreesClockwise` * 65536 / 360. The minimap clip's `setMapMovie` gets the movie's
  `GetPathForLoadMovie`.
- **Each update:** `d` is the pawn's location minus the volume's brush bounds centre, and `k` = 48 / radius. With the
  table sine and cosine `(s, c)` of the player's yaw (player relative), `mapPlaceholder` goes to
  x = k (s dx - c dy), y = k (c dx + s dy). Its rotation is minus the yaw, and its scale is
  100 * units per pixel * 48 / radius percent. The north marker uses the yaw minus the map's offset.
- **Fog of war:** the HUD movie's `MyMinimapWidget` (made by a native set-up that was not read) is now a
  `HUDWidget_Minimap` standing for the minimap clip. So the clip's own `extInitMinimapFogOfWar` call runs the game's
  `InitFogOfWarBlobs` script, which clears the fog over the discovered areas.
- **Loading the map info:** the level's map info is a definition handle until something loads it, and reading it
  before then failed in the heap. The set-up now loads it first (`DefStore::ensure_loaded`), as the map page's script
  reads do.

Not ported: the minimap's icons (the rest of `Update`: objectives, enemies, allies, vehicles, stations), the radius
lerp in vehicles (`UpdateTargetRadius`) and the absolute mode's direction arrow.

Verified only in the host: in Sanctuary at 70 s, the minimap shows the town's map with the fog cleared and the player
arrow in the town, turned with the view ("N" on the left while facing east). The placement math has a unit test.
**UNVERIFIED** against a frame of the running game.
