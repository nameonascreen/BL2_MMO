## 2026-12-15: Mission log list: GFxTextListContainer natives and UpdateMissionTextList
AI-assisted (Claude Code).

**Context.** The status menu's mission log stopped at the first `GFxTextListContainer` native (`EmptyData`), so the list
stayed empty. The same container is behind the challenge list, the mission-accept screen and the hash displays.

**Decision.** Bind every native the container declares, plus `StatusMenuExGFxMovie.UpdateMissionTextList`, each read in
the executable. The rules are in own words in `crates/ow-host/src/world/text_list.rs`; raw output stays under `local/`.
Summary:

**The container's natives**
- The container keeps its state in its own script arrays: `OneTimeArray`, `SortableArray`, `CategoryLabelsArray` and
  `TextEntries`.
- Rows are drawn through the list definition's movie functions: `ClearAllEntries`, `SetTextEntry`, `MoveHighlightBar`
  and `SetMoreBars`.
- A data row is drawn as `<font color='#rrggbb'>text</font>`. A category row is drawn as prefix + label + postfix.

**UpdateMissionTextList**
- It sorts the entries and gives each a category, depending on `MissionSortType`:
  - region (0, the default): rank, then region, then status order;
  - status (1): rank, then status order;
  - all (3): plot-critical missions of the base game first, then the DLC ones, then the rest; then by `MissionNumber`.
- A mission's region comes from a station. That is its travel station or turn-in station, or the `StationOverride` of
  the objective sets up to the active one, depending on the mission's status. The station's `StationLevelName` is
  looked up in the level dependency list's `LevelName`.
- Category names are the `CategoryLabels` localization keys (`mlogcompleted`, `mlogaccepted` and so on). The region's
  own name is used too.
- The difficulty (2) and expansion (4) sort types are not ported. They refuse with `NotYet`.

**Also bound**
- `WillowPlayerController.SystemIsSetToKOROrJPNLocale`. In the executable it checks the OS user language for Korean,
  Japanese or Chinese Traditional. The host answers false: it runs INT and reads no system language.
- A `GFxMoviePlayer.Invoke` helper for host code (`movies::invoke`).

**Verified, host only.** A windowed run on a copy of the maintainer's save:
- the mission log lists the missions under region headings, including undiscovered missions (the controller's
  `PostBeginPlay` turns those on), with a "Completed" heading above the completed ones;
- the highlight bar and the more-bars move with Up and Down;
- the selected mission's title shows.

`cargo test -p ow-host` passes, with a new category test.

**UNVERIFIED and gaps**
- All of the above has not been checked in the running game.
- Ties in the sort keep their list order. The executable's sort is not stable.
- The details panel still stops at `MissionDefinition.GetCurrencyRewardType`. The reward natives are bound only inside
  the single-mission bridge, so the description and rewards stay as the movie's placeholders.
- The host's tracker plays playthrough 0. This save's playthrough 1 is not chosen, because the host has no front-end
  choice yet.
