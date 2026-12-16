## 2026-12-16: Map page header and frame natives
AI-assisted (Claude Code).

The Status menu's map page (M) stopped at `StatusMenuMapGFxObject.InitMapFrameVars`. Bound in
`crates/ow-host/src/world/map_screen.rs`, read in the executable (own words in the module notes; listings stay under
ignored `local/analysis/`; field offsets matched to the class's declaration):

- `InitMapFrameVars`: the `mask`, `mapPlaceholder` and `infoPanel` clips into `MaskClip`, `MapPlaceholderClip` and
  `InfoBoxClip`; `ViewSize`/`ViewOffset` from the mask, `ClipSize` from the placeholder, `CoordScale` 0.25 /
  `UnrealUnitsPerPixel`, `bDesiredCenterDirty` when `DesiredCenter` is (about) zero; the info panel made visible.
- `SetMapHeader`: the current map's `LevelName` from the globals' level dependency list into `header.mapName`
  (the executable's two error texts when the name is empty or not listed).
- `GetUnrealMapScale`: `CurrScaleVal` times 0.01.

Verified in the host only (Sanctuary, screenshot): the map page's header reads "Sanctuary". Not verified against the
running game. Not done (the page stops at the next one): `FindObjects` (landmarks, mission and area waypoints,
vehicles, mission givers), `FindPlayers`, `UpdateObjects`, `ApplyFlash`, the custom objective natives,
`QuickAccessInit`, `UpdateInfoBox`, and `StatusMenuExGFxMovie.UpdateMousePositionForMap` (it projects the mouse
through the 3D menu, which the host draws flat).
