## 2026-12-11: Gun thumbnails in shop lists

AI-assisted (Claude Code).

A vending machine's lists showed the movie's "(OFFLINE)" placeholder in every cell. The game draws each listed item
into a render texture the cell shows (`InventoryListPanelGFxObject.extOnNewBackpackRenderer`: `SetExternalTexture`
and `GearboxRenderTextureManager.SetThumbnailMesh`, both native and not read). The fork already laid its own 3D
thumbnails over the StatusMenu's cells, but only there and only for the loadout's weapons (their first-person view
models).

**What changed.**
- The world reads the list cells (stage rectangle and weapon identity, the same `feed::backpack_cells`) every 5 world
  ticks while any movie's inventory list is open, not only the StatusMenu's. A panel the movie does not draw (it or a
  parent `_visible` false or `_alpha` 0) is skipped: the shop movie keeps a second, hidden copy of its panels
  (`two_panel_fixup`), whose cells lie over the player panel's.
- Each listed weapon's description (type, balance, manufacturer, parts, in the paths' own case) is published with
  its identity.
- A weapon that is not a loadout view model gets a gun-only thumbnail: `ViewModel::load_gun_only` reads the gun as
  `load` does but no animation sets for the arms or the gun (the thumbnail is a still of the gun alone,
  `encode_gun_alone`). One is made per frame, from its own package store, and kept by identity.
- Where a host thumbnail covers a cell, the cell's `thumbnail` clip (the placeholder) is hidden; where none does, it
  is shown again.

**Seen (host, windowed under xvfb, Sanctuary, Marcus's weapon machine).** The purchase list shows all 7 guns and the
sell list the player's 3; about 100-150 ms per gun-only thumbnail (about 560 ms for the first, which opens the store).
Not covered: items that are not weapons (no item thumbnail renderer), the item-of-the-day panel, and the gun's pose
and framing in the cell (the StatusMenu's camera, not the game's: UNVERIFIED). Two shop rows still showed a faint
placeholder in one shot.
