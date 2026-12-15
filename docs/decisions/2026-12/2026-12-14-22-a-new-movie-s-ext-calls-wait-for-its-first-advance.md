## 2026-12-14: A new movie's ext calls wait for its first Advance
AI-assisted (Claude Code).

**The bug.** Main menu → Select Character opened the Load Character panel empty, though the host listed the
player's two saves. `WillowGFxLobbyLoadCharacter.Start` calls `WillowGFxMovie.Start` (which loads the movie), then
creates its save helper (`WillowGFxMenuHelperSaveGame`), then calls `Advance(0.0)`. The movie's first frame raises
`extLoadCharacterLobbyReady`, whose `SetupCharacterMenu` asks the helper for the save list. In the host the call
was dispatched at the first movie call made inside `WillowGFxMovie.Start`, before the helper existed, so
`GetSaveList` found no helper and the list was never filled.

**What changed** (`crate::world::movies`). Each movie slot records whether it has been advanced: by the script's
`GFxMoviePlayer.Advance`, or by the host's frame tick for playing movies. Until then the `ext*` calls the movie
raised stay queued; the other movies' calls go on as before. This matches what the existing comment in `start_loaded`
already said the host intended: in Scaleform the first frame's actions run at the movie's first `Advance`, which the
script's `Start` runs after its own set-up. UNVERIFIED as a general Scaleform rule beyond these scripts.

`OW_MENU_TRACE` now also prints the values an `ext*` call's parameters were read as.

**Verified, how.** Headless front-end runs on the maintainer's save: Select Character lists "Hiyo" (level 19 Siren)
and "Rage" (level 40 Mechromancer), the "Create New" entries and the details panel (screenshot sent to the
maintainer). The title screen, main menu, Options (open and Escape), Social and Matchmaking open and close with no
script stop. `ow-host` library tests pass.
