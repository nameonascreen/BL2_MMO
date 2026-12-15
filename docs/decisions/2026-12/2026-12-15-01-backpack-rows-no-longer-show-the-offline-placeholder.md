## 2026-12-15: Backpack rows no longer show the OFFLINE placeholder

AI-assisted (Claude Code).

**What changed.** The backpack list stand-in (`inventory/list.rs`, `set_list`) no longer writes `bUnloadable: false`
on each row object. The other flags (`frozen`, `bEquipped`, `bSoldOut`) are still written false.

**Why.** Every storage row showed "(OFFLINE)" under its thumbnail. The list renderer's `setData` (the movie's
ActionScript, read under ignored `local/analysis/r10-inventory/`, nothing reproduced) checks only whether the row's
`bUnloadable` field is defined: any value, `false` included, calls the cell's `SetUnloadableCell(true)`, which shows
the empty label with the "(OFFLINE)" text. With the field absent, the cell takes its other branch and shows the empty
label only when the row's label is empty. So a stand-in row must leave the field out unless the item really cannot
be loaded.

**Verified (host only).** A windowed Sanctuary run with the inventory open: the five storage rows show their
thumbnails and no "(OFFLINE)" text; the equipped panel no longer shows a faint "(EMPTY)" under slot 2.

**UNVERIFIED / open.** What the game's native list filler writes for an unloadable item is not read; the stand-in never
marks one. Item thumbnails (shields, grenade mods) are drawn standing upright and class mods have none; the framing
is the host's, not the game's.
