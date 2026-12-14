## 2026-12-13: A no-argument start launches the game: startup movies then the title screens, the install found automatically

AI-assisted (Claude Code).

**Context.** The maintainer asked that double-clicking the exe start the game as Borderlands 2 does. The exe is
delivered to them as `Borderlands2.exe`. The crate and binary stay `ow-host`, so the gate commands, scripts and docs
are unchanged. Started with no arguments, the host printed its usage and stopped.

**What changed.** With no arguments, `ow-host` runs `--game <install> --map Menumap --play` (`ow_host::launch`). That is
the play window, which already plays the install's startup movies (decision 2026-12-12-13) and then Menumap's title
screens.

The install is found in this order:
1. `OW_GAME`;
2. the first line of `game-path.txt` next to the exe;
3. the exe's own folder, or up to three folders above it, holding `WillowGame/CookedPCConsole`;
4. Steam:
   - the `path` entries of `steamapps/libraryfolders.vdf` in the usual Steam folders;
   - then the usual library folders (`Steam`, `SteamLibrary`, `Games\Steam`, `Games\SteamLibrary`, the Program Files
     Steam folders) on drives C to Z;
   - each with `steamapps/common/Borderlands 2`.

A Steam search that succeeds writes `game-path.txt`. If nothing is found, or the run stops with an error, the console
says so and waits for Enter. The original game stays required (AGENTS.md rule 11); nothing is read from the Windows
registry, and no dependency is added.

**Not done.** `Borderlands2.exe` must not be put in the install's `Binaries\Win32` folder, where it would replace the
real game's exe. The repository's real-game tools (`tools/real_game/`, bl-sdk) find the real game by that process name.

**Tests:** `library_paths_are_read_from_the_vdf_text`. A no-argument run with no install found prints the message and
exits 2.
