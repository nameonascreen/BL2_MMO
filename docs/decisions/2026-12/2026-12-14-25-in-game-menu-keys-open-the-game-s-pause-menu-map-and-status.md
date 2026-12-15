## 2026-12-14: In-game menu keys open the game's pause menu, map and status screens

AI-assisted (Claude Code).

**What changed.** In play with the game's bindings read, the actions bound to the status menu's keys now run the
controller's own script entries instead of always the inventory: `StatusMenu` runs `ShowStatusMenu`, `Skills`
`ShowStatusMenu_Skills`, `Logs` `ShowStatusMenu_Logs`, `Map` `ShowMap`, `Challenges` `ShowStatusMenu_Challenges`, and
`Inventory` still `ShowStatusMenu_Inventory` (`inventory/status_menu.rs`, `SCREENS`). Escape, bound to `SkipCinematic`
and `PauseMenu` by the PC defaults, now also asks for the controller's `ShowPauseMenu` when no menu movie takes the
keys; the host still releases the cursor on Escape as before. The pause request is dropped while the status menu is
open. `EchoVersionGFxMovie` joins the HUD and the scope as movies that never take the keys: it was the movie that
kept `captures_input` true in play and swallowed the keys.

**Why.** Escape released the cursor and nothing else, and M, K and L did nothing. The script for `ShowMap` sets
`QuickAccessScreen` and calls `ShowStatusMenu`, and `ShowPauseMenu` checks `CanShowPauseMenu` and the loading movie
before `GFxPauseMenu`, so running the game's entries keeps its own rules.

**Verified (host only).** A windowed Sanctuary run (Xvfb, `local/bl2_overlay`): Escape opened the pause menu (Resume,
Network Mode, Social, Options, Achievements, Quit, and the party list), a second Escape closed it, and M opened the
status menu on its map page. Trace lines confirmed `PauseGFxMovie` and `StatusMenuExGFxMovie` took the keys while open.

**UNVERIFIED / open.** Not compared with the real game side by side. The pause menu shows a gamepad button glyph and an
"INITIALIZING..." line, and the map page shows a placeholder title and an unresolved `StringAliasMap` alias; those are
separate gaps. Whether the original skips the pause menu in the same cases (for example during a cinematic, where
`SkipCinematic` comes first) is not checked.
