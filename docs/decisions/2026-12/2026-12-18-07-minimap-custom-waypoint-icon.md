## 2026-12-18: Minimap custom waypoint icon
AI-assisted (Claude Code).

A waypoint placed on the map page (decision 2026-12-17-01, `PlaceCustomObjective`) showed on the map page only. Read in
the executable, `HUDWidget_Minimap.Init` also makes one `CustomObjective` icon (`customobjective0`), and `Update`
shows it at the controller's custom waypoint location when that is not zero. The icon is pulled in to the box's edge
and scaled 100 * the compass icon blend (the objective icons use 200). Own words in
`crates/ow-host/src/hud/minimap.rs`.

Verified only in the host: after placing a waypoint east of the player on the map page and closing it, the minimap
shows the waypoint's diamond above the player arrow while the player faces east. **UNVERIFIED** against the running
game.
