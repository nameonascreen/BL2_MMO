## 2026-12-18: The vending Item of the Day shows its item's thumbnail

AI-assisted (Claude Code).

**What was wrong.** With featured items rolling (decision 2026-12-18-13), the vending screen's Item of the Day panel
showed an empty cell. `ItemOfTheDayPanelGFxObject.SetItemOfTheDayItem` points the render texture manager at the
featured item (`GearboxRenderTextureManager.SetThumbnailMesh`, native, not read). The panel's `cell.thumbnail` clip
shows that texture (the movie's `PrepareCell` attaches it, read from `VendingMachineInterface.swf`'s actions). The fork
has no render-texture path into the movie (Ruffle).

**Change.** `crates/ow-host/src/inventory/feed.rs` lays a host thumbnail over that clip, as it already does for the
list cells (lane R11-INVENTORY). For each movie behind a listed panel that is a `VendingMachineExGFxMovie`, it reads
`ItemOfTheDayPanel` and `ItemOfTheDayData.Item`. When the panel is drawn, it lays the item over the panel's
`cell.thumbnail` bounds and hides the clip's placeholder. The item is drawn the way the list draws its things: a weapon
as a gun, an item from its static mesh, else from its gestalt mesh.

**Seen in the host** (Sanctuary, a grenade vending machine): the panel shows the featured grenade mod.

**UNVERIFIED** in the running game: the framing, angle and lighting are the host thumbnail's, not the game's render
texture.
