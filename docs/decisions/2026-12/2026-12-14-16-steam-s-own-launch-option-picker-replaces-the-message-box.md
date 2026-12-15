## 2026-12-14: Steam's own launch-option picker replaces the message-box chooser
AI-assisted (Claude Code).

Supersedes the launch box of decision 2026-12-14-08 (the `"<this exe>" %command%` Launch Options and the Yes/No/Cancel
message box). The maintainer asked for Steam's own "Select launch option" dialog instead, as games with several launch
options show it, without replacing the original game's files.

**What changed.**

- `tools/steam_launch_option.py` (`apply`, `remove`, `show`) adds a second Windows launch entry to Borderlands 2 (app
  49520) in Steam's local app info cache, `<Steam>/appcache/appinfo.vdf`: "Play BL2_MMO", running
  `BL2_MMO\Borderlands2.exe` inside the game's install folder (type `option1`, os list `windows`, the next free entry
  number). The original "Launcher" entry is kept, and so are the game's own files. It writes a backup
  (`appinfo.vdf.bl2mmo-backup`) first, once.
- The file's layout, as read here (version 29): magic, universe, the offset of a string table that every key of
  the apps' binary key-value data indexes; per app its id, size, a 60-byte header (info state, last update, PICS
  token, the SHA-1 of the app's text form, change number, the SHA-1 of its binary key-value data), then the binary
  data. The binary SHA-1 is `sha1` of the binary data: it matches for every app of the maintainer's unmodified file
  (2,279 apps), and is recomputed after the change. The text SHA-1 could not be reproduced for most apps (the text
  form Steam hashes is not the one written here), so it and the change number are kept as they were. An unmodified
  file writes back byte for byte (checked), and `remove` restores the original bytes (checked).
- `ow_host::launch::steam_front`, `steam_original` and their test, `ow_steam::ask_launch` and `LaunchChoice` are
  removed. Steam starts the exe with no arguments, so it starts as a double-click does (decision 2026-12-13-20); the
  exe finds the install one folder up.

**Verified, how.** Applied on the maintainer's PC with Steam exited. The next start from Steam ran
`BL2_MMO\Borderlands2.exe` in the install (its log: the Steam client signed in, the install found, the title
screens, then Sanctuary). The dialog itself was not seen by the assistant. When Borderlands 2's app info changes on
Steam's side (an update), Steam replaces the cached entry and `apply` has to run again. UNVERIFIED on other Steam
clients and other versions of the file.

**Owed by the maintainer.** Clear the game's Launch Options in Steam if they still hold `"<exe>" %command%` from
decision 2026-12-14-08, or Steam keeps starting that program in front of the chosen option.
