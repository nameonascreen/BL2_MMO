## 2026-12-18: Map page info box
AI-assisted (Claude Code).

The map page's info box (the title and text popup for the icon under the cursor) never showed. The page called
`UpdateInfoBox()`, which was unbound, and its own call after a re-centre was only noted. The native was read in the
executable; the own-words rule is at `update_info_box` in `crates/ow-host/src/world/map_screen.rs`. In short:

- **Which icon:** with the cursor (`CursorPos`, relative to the view's centre) inside the view, the page takes the
  nearest entry that has `bShowInfoBox` and lies within `InfoBoxDistance`. For an area waypoint the reach is its
  slot's radius as drawn, when that is larger. An entry with a custom location, or any entry after an area pick,
  replaces the pick.
- **No icon:** the box plays `out`.
- **An icon:** the box plays `in`. For a newly picked icon, the box's title text and description are set (markup
  resolved), and the background's height becomes the description's text height + 58. The box is then placed beside
  the icon with the ±0.55 width/height offsets the executable uses.
- The script-callable `UpdateInfoBox` is bound too.

Not ported: the movie flag that stops the search, the `InfoboxPopup` sound, and the gamepad case. How
`CursorPos` follows the mouse (`UpdateMousePositionForMap`) is not read; it stays where the page's script leaves it.

Verified only in the host: on opening the map, the box plays in over the centred player with "Player" and the
character's name. Whether its position beside the icon matches the game was not checked. **UNVERIFIED**.
