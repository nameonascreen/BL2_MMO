## 2026-12-15: Markup that resolves to HTML goes to htmlText

AI-assisted (Claude Code).

**What changed** (`world/movies.rs`, `html_markup`, used by `SetVariable*` and `GFxObject.Set*`). A `$`-marked
data-store markup text given to a field's `text` whose full resolution contains HTML (the PC set's `Tab_Left` and
`Tab_Right` aliases are `<IMG ...>` tags) is now set, resolved, on `htmlText`. Before, the translator stand-in left
such a text unresolved because of the `<`, and the status menu header showed a cut-off "$<StringAlias" by its
left tab.

**Why this way.** Scaleform's translator can hand back an HTML result, which the field then shows as HTML; this is the
same idea for the one case the host meets (UNVERIFIED stand-in).

**Verified (host only).** The status menu's header now gets `htmlText` with the arrow image tag and the stray text is
gone (windowed Sanctuary run, inventory open).

**Open.** Ruffle parses `<img>` in HTML text but does not draw it, so the PC tab arrow images do not show; the game
shows small arrow pictures there.
