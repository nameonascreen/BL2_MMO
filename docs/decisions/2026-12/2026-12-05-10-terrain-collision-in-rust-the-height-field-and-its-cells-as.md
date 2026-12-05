## 2026-12-05: Terrain collision in Rust: the height field and its cells as prisms

AI-assisted (Claude Code). BL2_MMO fork (not upstream ReBased). A new package reader in `ow-assets` (parsing behaviour).

**Why.** The host's collision census listed "terrain collision (tools/terrain_decode.py): not ported", and the Rust host
neither drew nor collided with terrain. Maps other than Sanctuary (PandoraPark_P, Grass_Cliffs_P, the two save
stations) are mostly terrain.

**What changed.**
- `crates/ow-assets/src/terrain.rs` (new): a port of `tools/terrain_decode.py` `decode_terrain`. A placed
  `Engine.Terrain` actor's tags start at the placed-actor prefix (26); right after the `None` tag come a count and that
  many `u16` heights, then a count and that many flag bytes. Both counts must equal
  `(NumPatchesX + 1) x (NumPatchesY + 1)`, and the arrays must fit the export; anything else is refused (the tool's
  checks, and its 4,000,000-sample budget). No offset is new: the tool's reading, fitted to the installed Sanctuary
  terrains, which `prepare_terrain.py` checked against the native index strips and the component bounds.
- The cell rule, from the tool's checks: cell `(x, y)` takes sample `(x, y)`'s flag; bit 0 is a hole, bit 1 a flipped
  diagonal. A sample sits at `(x, y, (h - 32768) / 128)` in the actor's space; the actor's pose places it.
- `crates/ow-assets/src/movement/level.rs`: each cell's two triangles become convex prisms reaching
  `TERRAIN_DEPTH` (64 uu, the host's own value) below the top face, in the existing brush world. The census gains the
  terrain actors read, the cells placed and the actors refused (printed as "terrain (BL2_MMO fork)"); the terrain
  `NotYet` line is gone. BSP, blocking volumes and per-polygon mesh collision stay `NotYet`.

**UNVERIFIED:** the layout beyond the Sanctuary terrains; the flag bits beyond them; cells outside every component's
section (they are placed); the prism shape (a stand-in, like the host's sweep: the game's terrain collision is not read).

**Seen headless (PandoraPark_P):** 16 terrain actors read, 17,083 cells placed (about 34,000 of 40,533 brushes);
none refused. Walking the scripted path, the pawn's height changes smoothly (-1624 to -1545 uu), consistent with
following the ground. No side-by-side run with the old build was made. The host still does not draw terrain.

**Tests:** `terrain::tests` (ow-assets, invented values): sample placement, cells from the first corner's flag (holes,
last-column flags), and the diagonal per bit 1.
