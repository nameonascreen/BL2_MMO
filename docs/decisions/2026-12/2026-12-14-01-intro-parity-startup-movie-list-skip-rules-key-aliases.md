## 2026-12-14: Intro parity: startup movie list, skip rules, key aliases, stretched UI textures, fullscreen first start

AI-assisted (Claude Code).

The maintainer recorded the original game's start and ours side by side (2026-12-14) and asked for every difference
to be fixed. What the recording showed, and what changed:

- **A third logo movie.** Ours played `Loading` (an animated logo) after the Gearbox logo; the original goes from the
  Gearbox logo to the legal screen. The install's `DefaultEngine.ini` `[FullScreenMovie]` comment says the last
  `StartupMovies` entry is the generic looping movie shown while the game loads. The host's level is loaded before
  its window opens, so `bink::MovieConfig::logos` drops that last entry (a one-entry list plays as it is).
- **Skip keys.** `SkippableMovies` and `ConfirmSkipMovies` are now read: a key skips only a listed movie, and a
  confirmed one takes a second press (`bink::skip_rule`). With no list, every movie skips on one press, as before.
  UNVERIFIED: whatever the original draws between the two presses of a confirmed skip is not drawn.
- **Unresolved `<StringAliasMap:...>` texts** ("Press any key" and the save notice showed their markup). Two causes:
  the install writes each key alias as `+MenuInputMapArray=(...)`, which `movies::menu_input_aliases` skipped, so no
  alias resolved on a real install (the main menu's "[Enter] Select [Escape] Back" prompts lost their keys the same
  way); and markup set from a movie's script (`saving.text = "$<StringAliasMap:Term_SaveWarning>"`) or written
  HTML-escaped in a text field (`$&lt;StringAliasMap:title_ps&gt;`) was never resolved. `ow_ui::gfx::translate`
  now resolves a `$<...>` string whole and each `$&lt;...&gt;` run in HTML (unescaped, resolved, escaped again);
  a run that does not fully resolve is left as it is. Checked in a window run on the install: both texts read as in
  the recording.
- **Cut-off legal logos** (the NVIDIA word, "Scaleform", Wwise's "audio pipeline solution"). The movie's external
  images are smaller than their textures (700x394 against 1024x512, 256x87 against 256x128, 172x17 against 256x32,
  one 12x12 scope image against 16x16), and the textures hold the whole picture stretched, not padded (seen by
  dumping them). The converter cropped them to the tag's size; it now scales them back (`Rgba::resize`, bilinear in
  integer fixed point). Checked in a window run: every logo is whole.
- **A window with borders, and a white flash.** The original starts borderless fullscreen. A new settings file now
  seeds fullscreen at 1920x1080 (a monitor without that mode opens borderless); an existing file keeps its choice.
  The window opens hidden and is shown after its first black frame and its window mode, so no unpainted window
  shows before the first movie. Not seen on Windows by us; the maintainer's next run is the check.

Not changed: the fade timings of the legal and title screens, which the recording shows but no record measures.
