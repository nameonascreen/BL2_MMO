## 2026-12-11: Item thumbnails from an item's static mesh

AI-assisted (Claude Code).

Follows decision 2026-12-11-18 (gun thumbnails in shop lists), which left items that are not weapons with the movie's
placeholder.

**What changed.** A listed item that is not a weapon and whose `Mesh` component holds a static mesh (what
`WillowItem.InitMeshes` sets for a definition without mesh compositing: `ItemDefinition.NonCompositeStaticMesh`) is
drawn from that mesh: the item drawer's store and mesh cache (`item_draw::thumbnail`), placed at the origin as a
pickup's mesh is, framed by its bounds with the inventory thumbnails' camera. The cell's key is `mesh:<path>`. The
thumbnail render's read-back was split out (`thumbs::render_with`) so guns and items share it.

**Not covered.** Items built by mesh compositing (shields, grenade mods and the like:
`WillowItem.BuildCompositeMesh`, native, not read) have no mesh until that is ported, so they keep the placeholder;
the run report counts them ("listed item with no static mesh").

**Seen (host, windowed under xvfb, Sanctuary, Zed's health machine).** The health vial's cell shows its mesh (36 ms);
the composite items show the placeholder. Framing and lighting are the host's (UNVERIFIED against the game's).
