## 2026-12-18: Minimap objective icons
AI-assisted (Claude Code).

The tracked mission's objective markers were missing from the minimap. In the game, `HUDWidget_Minimap.Init` makes a
pool of six `objective clip` icons, and `Update` places one icon per point waypoint slot. The pool set-up and that
case of `Update` were read in the executable. The own-words rules are in `crates/ow-host/src/hud/minimap.rs`; in
short:

- **Pool:** `objective0` to `objective5`, each with its `edgeArrow` hidden.
- **Source:** each non-empty point slot of `ActiveWaypoints` (decision 2026-12-17-01). The HUD now refreshes the
  slots each tick, as the map page already did.
- **Placement:** an icon outside the box is pulled in to the box's edge.
- **Optional objectives:** the icon's `objective.optional` child shows when the objective is optional.
- **Scale:** the HUD definition's `CompassIconScaleMax`/`Min` are blended by the ground distance between
  `CompassIconScaleMinRange` and `...MaxRange` (in radii), then multiplied by 200.
- **Above/below:** the `above` or `below` child shows for a height difference over 300 units whose angle is wider
  than half the field of view. The host reads the controller's `FOVAngle` for this, but which field of view the
  executable reads was not identified (**UNVERIFIED**).

Not ported: the objective alpha (`AlphaForInWorldObjectives`, applied under a condition not read), area objectives,
threats, allies, vehicles and the custom waypoint.

Verified: unit tests for the scale and the above/below rule. In the host, the user's save tracks a mission with no
waypoint in Sanctuary, so no objective icon was seen. **UNVERIFIED** in play and against the running game.
