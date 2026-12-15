## 2026-12-15: Inventory thumbnails are not laid over the status menu's other pages
AI-assisted (Claude Code).

**Context.** The host draws its own weapon and item thumbnails over the inventory page's cells, at the cell rectangles
that `inventory::feed` reads from the movie. Two cases left old rectangles in place:
- The status menu opened straight on another page (skills, mission log). The feed returned early because there was no
  inventory clip, and never cleared the rectangles.
- The inventory page's clip was hidden.

Either way the guns were drawn over the skills and mission pages, at the inventory's cell positions.

**Decision.** In both cases the feed now publishes no cell rectangles. A hidden page is checked on the `_level1` and
`_level1.inventory` clips. With `OW_CELL_TRACE` the feed prints those clips' visibility.

**Verified, host only.** A windowed run:
- open the inventory, close it, open the skills page, close it, open the inventory again;
- the skills page shows no gun;
- the inventory still shows every thumbnail.

This is a host drawing rule and has no game counterpart to verify. The game renders its cells natively.
