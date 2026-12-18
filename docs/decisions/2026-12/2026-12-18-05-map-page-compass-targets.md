## 2026-12-18: Map page compass targets
AI-assisted (Claude Code).

The map page showed no vendors or stations: the first source of `StatusMenuMapGFxObject.FindObjects`, the compass
targets, was left out (noted as `map: FindObjects compass targets not kept`). That part of the native was read in the
executable, with the interactive object's `IMapDisplayInfo` slots. Own words in `crates/ow-host/src/world/map_screen.rs`
(`add_compass_targets`):

- Every interactive object on the globals' compass list gets an entry when it is not hidden, its `CompassIcon` is
  below 17, and its `CompassIconFrames` entry (the page's string per icon type) is not empty. The host reads every
  live `WillowInteractiveObject` in place of the list (**UNVERIFIED** stand-in, as in decision 2026-12-18-03).
- An object with an `AssociatedStationDefinitionName` that is not in the owner's `ActivatedTeleportersList` shows
  the frame `questionmark` instead.
- The entry gets `ClientInteractiveObject`, `AS_IconClipPath` `landmarks`, the frame, and an info box. The box's
  title is the object's `GetMapDisplayHeader()` and its text is `GetMapDisplayName()`. Both are script functions
  reading the definition's `StatusMenuMapInfoBoxHeader` and `StatusMenuMapInfoBoxDescription`; the pairing of the
  two slots was confirmed from the names their thunks call.

Verified only in the host: in Sanctuary, the map page shows the shop, health, travel, customization and level-exit
icons alongside the mission markers. The info box texts were not looked at. **UNVERIFIED** against the running game.
