## 2026-12-18: Mission director icons for the minimap and map
AI-assisted (Claude Code).

The minimap's new-mission and turn-in icons (decision 2026-12-18-03) and the map page's mission markers (decision
2026-12-17-01) both read the mission tracker's `IconHelper_Directors`. Nothing filled it: the game's tracker updates
it natively. The directors' `GetAllDirectorData` and `GetMissionDirectorLocation` natives were unbound as well. The
tracker's per-director icon update and the interactive object's and AI pawn's director sides were read in the
executable. The own-words rules are in `crates/ow-host/src/world/director_icons.rs`. In short:

- A director's data is its directives definition's `MissionDirectives`. That definition is an interactive object's
  `Directives` or an AI pawn's `MissionDirectives`. The director's location is its `Location`.
- A mission **begins** when its status is NotStarted, Failed, or Complete and repeatable, its dependencies are met
  and it is not blocked.
- A mission **ends** when its status is 2 or 3, it is not blocked and the branch ending matches.
- "Blocked" means the tracker's `GlobalMissionBlocker` is set to another mission, or the mission is in
  `BlockedMissions`.
- The first actionable mission is kept, and later ones set `bHasMoreActionableMissions`. A mission that ends takes
  the place of one that only begins.
- A director that ends the tracked mission, while that mission is at status 2 or 3, gets no icon: the turn-in shows
  as that mission's waypoint.

Host stand-ins (**UNVERIFIED**): the entries are rebuilt in `MissionDirectors` order whenever the HUD or the map page
reads them, not at the tracker's events. An objective dependency counts as not met. A branch-specific ending counts
as not matching, because `GetCompletedBranch` is not ported. The fold of the per-mission results has a unit test.

Verified only in the host: in the user's TVHM Sanctuary save, the minimap now shows "!" new-mission icons around the
player, some pulled to the box's edge. Which side missions those are, and whether the real game shows the same
ones, was not checked.
