## 2026-12-18: Minimap station and mission icons
AI-assisted (Claude Code).

After the minimap's map (decision 2026-12-18-02), the minimap still showed no icons. In the game, `HUDWidget_Minimap.Init`
attaches pools of icon clips to the minimap, and `Update` places one clip for each thing it shows. The pool set-up,
the station and mission parts of `Update`, and the per-icon placement were read in the executable. The own-words
rules are in `crates/ow-host/src/hud/minimap.rs`.

- **Pools:** 8 `icon_shop`, 4 each of the health station, catch-a-ride, travel station, level transition and
  customization icons, and 14 each of the new-mission and turn-in icons. They are attached to the minimap clip,
  hidden. After them, `MaskedClip` and then `DirArrow` move to the next free depths, so the player arrow draws over
  the icons.
- **Stations:** every interactive object whose `CompassIcon` is a shop, health, catch-a-ride, travel, customization or
  level-transition icon, not hidden and within the minimap's outer radius, takes the next clip of its pool. The game
  keeps these objects on the globals' list (`ConditionalAddToCompass` adds every one whose icon is not the bounty
  board's). The host reads every live interactive object instead (**UNVERIFIED** stand-in for that list).
- **Missions:** the tracker's `IconHelper_Directors` give a turn-in icon when `bEnds` is set, else a new-mission icon
  when `bBegins` is set.
- **Placement:** the offset from the player is turned by minus the player's yaw and divided by the radius, giving
  (u, v); the icon goes to x = 48 v, y = -48 u. A station icon outside the box (|v| > 1.2083 or |u| > 1) is hidden. A
  mission icon is pulled in to the box's edge instead.
- **Calling the movie:** the minimap's script class hides the movie clip methods: `attachMovie` reads undefined on the
  clip, while the game's native call does not go through it. So they are called as
  `MovieClip.prototype.<method>.call(clip, ...)` through the wrapper's existing "apply".
- **Depths:** the game asks for depth -1 (the next free one). With `getNextHighestDepth`'s depths, the map and the
  arrow stopped drawing in the host (not understood), so the icons take depths from 1000 up.
- **Timing:** the pools are made once per movie, after the tick's writes (the minimap exists only on the root's HUD
  frame). The driver's change cache is then cleared so every write is sent again.

Not ported: objective, area objective, threat, ally, vehicle and custom waypoint icons, and the merging of icons at
one place.

Verified only in the host: in Sanctuary, the minimap shows shop, health station, travel station and customization
icons around the player, turning with the view, under the player arrow. No mission icon showed in that run (why was not
checked). The placement math has a unit test. **UNVERIFIED** against the running game.
