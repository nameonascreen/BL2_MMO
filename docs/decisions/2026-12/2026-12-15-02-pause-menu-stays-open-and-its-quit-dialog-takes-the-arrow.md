## 2026-12-15: Pause menu stays open and its Quit dialog takes the arrow keys

AI-assisted (Claude Code).

**What changed.**

1. **Key releases** (`play.rs`): a key pressed while no movie took the keys does not send its release to a movie
   that opened in between. Escape opened the pause menu on its press, then its release reached the new menu as a
   cancel; the menu's script closed itself (`OnClose`, which clears `WPCOwner`) but stopped on an unbound native, so
   the menu stayed on screen with no owner and its Quit did nothing. UNVERIFIED stand-in for how the engine routes a
   release whose press it did not give the movie.
2. **`WillowPlayerController.SetGFxPauseMenuOpenState(bool)`** (`inventory/status_menu.rs`), read in the executable
   (Ghidra, listing under ignored `local/analysis/`): the native sets or clears one flag bit on an engine-wide object
   (not on the controller) and does nothing else. The host keeps the bool in `PAUSE_MENU_OPEN`; nothing reads it yet.
3. **Dialog arrow keys** (`world/movies.rs`, `dialog_step`): Up and Down in a `WillowGFxDialogBox` make the button
   nearest above or below the selected one (by its movie clip's `_y`) the dialog's `CurrentSelection` and run the
   dialog's own `ApplySelection`. The dialog's ActionScript moves focus through CLIK, which asks Scaleform's
   `Selection.findFocus`; Ruffle has no such function, so the arrows did nothing. No wrap at either end. UNVERIFIED
   stand-in for Scaleform's directional focus.

**Verified (host only).** Windowed Sanctuary runs: Escape opens the pause menu and it stays open; Down five times
reaches Quit; Enter shows the game's "Quit Game?" dialog (Save and Quit, Cancel, Cancel selected); Up moves to Save
and Quit and Enter runs `PromptQuit_Ok`.

**Open.** Save and Quit stops in the save path: `WillowPlayerController.GeneratePlayerSaveGame` calls the unbound
native `WillowPlayerReplicationInfo.GetAllCurrencyOnHand`, and the save manager's natives that write a save are not
ported, so nothing is written and the game does not return to the title screen. Writing the player's save is left for
a deliberate change (a wrong writer could damage a real save). With the dialog closed by Cancel, the HUD shows under
the pause menu; not checked against the game.
