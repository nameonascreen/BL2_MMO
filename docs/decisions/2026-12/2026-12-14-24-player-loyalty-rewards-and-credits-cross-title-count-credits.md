## 2026-12-14: Player Loyalty Rewards and Credits: cross-title count, credits definition and textures
AI-assisted (Claude Code).

Continuing the headless sweep of the main menu (decision 2026-12-14-23), two Extras entries stopped on unbound
natives. Each native is written from our own reading of the executable (local Ghidra, listings under ignored
`local/`).

**A next-frame queue** (`crate::world::deferred`). Natives whose completion the engine delivers on a later frame
queue it, and the world's frame runs the queue once, just before the UI movies' tick.

**Player Loyalty Rewards** (`crate::world::steam_misc`).
`WillowSaveGameManager.BeginCountNumCrossTitleSaveGames(ControllerId, ...)` lists the controller's saves of the
other title (the first Borderlands), stores their number as that controller's count, and the manager calls its
`OnCountNumCrossTitleSaveGamesComplete` delegate on a later frame. The PC script sets that delegate to
`EndGetNumCrossTitleSaveGames` and opens a "reading saves" dialog after the call. How the listing finds those saves
was not traced, so the host counts 0 (UNVERIFIED stand-in) and calls the delegate on the next frame.
`Get`/`SetNumCrossTitleSaveGames` keep the count per controller. The screen now shows the game's own "Not Found"
dialog. A player who has first-Borderlands saves is wrongly told none were found (open).

**Credits** (`crate::world::movies`).
- `WillowGFxMovieCredits.GetNewCreditsDef()`: the loaded object named `Credits_DEF_New` of the credits definition
  class, in any package. The installed one is `UI_Credits_New.Credits_DEF_New`, looked up by that path.
- `LoadMiddlewareTexture()` / `LoadSplatTexture()`: with a credits definition set, each starts an async load of the
  package its definition names (`MiddlewareLogosPackageName` / `SplatPackageName`). When the load finishes, the
  callback sets `MiddlewareTexture` / `SplatTexture` to the texture at that package's `MiddlewareTexturePath` /
  `SplatTexturePath` and raises `OnMiddlewareTextureLoaded` / `OnSplatTextureLoaded`. The host does the same on the
  next frame. Which of the movie's two definition fields the native reads was not pinned down (`CreditsDef`, else
  `NewCreditsDef`; UNVERIFIED).
- **Open:** the credits now start with no script stop and show their starfield, but the movie never calls
  `extInitCredits`, so no credit text appears. The SWF's three images are reported missing by the converter. Why it
  waits was not traced.

**Verified, how.** Headless front-end runs on the maintainer's save (screenshots). `OW_MENU_TRACE` also traces the
queue and the credits events. `ow-host` library tests pass.
