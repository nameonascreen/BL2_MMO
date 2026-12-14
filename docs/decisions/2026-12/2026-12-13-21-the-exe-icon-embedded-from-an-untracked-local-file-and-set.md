## 2026-12-13: The exe icon: embedded from an untracked local file, and set on the window

AI-assisted (Claude Code).

**What changed.**
- `crates/ow-host/build.rs` (new) embeds an icon as Windows resource 1 on Windows GNU builds. It writes a one-line
  `.rc`, runs `windres` (`WINDRES`, else `x86_64-w64-mingw32-windres`, else `windres`) and links the object. The icon
  is `OW_ICON`, else `local/branding/icon.ico`. With no icon file, no `windres`, or another target, nothing is
  embedded. No crate is added.
- `app.rs` gives the window and the taskbar that resource's icon on Windows, when the exe has one.

**The icon file is not in the repository.** The maintainer's emblem ("2 MMO" over a vault-style symbol) is kept under
ignored `local/branding/`. It resembles the game's Vault symbol, and AGENTS.md rule 1 keeps game-derived art out of
tracked files. Committing it, or another icon, is the maintainer's call.

**Checked:**
- the Windows GNU build's exe has a `.rsrc` section;
- the Linux build is unchanged.

Whether Explorer and the taskbar show the icon was not seen.
