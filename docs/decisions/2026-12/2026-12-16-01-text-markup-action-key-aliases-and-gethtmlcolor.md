## 2026-12-16: Text markup, action key aliases and GetHTMLColor
AI-assisted (Claude Code).

The skills page's info box showed the game's raw markup (`[skill]Deathtrap[-skill]`,
`<StringAliasMap:Action.ActionSkill>`), and moving between skills stopped at the unbound `Object.GetHTMLColor`. Read in
the executable (own words; listings stay under ignored `local/analysis/`):

- **`[tag]...[-tag]` markup** (`TextMarkupDictionary`): when a text has a `[` with a `]` after it, each `Dictionary`
  entry of the globals' `TheTextMarkupDictionary` replaces `[MarkupTag]` with `HTMLMarkupBeginText` and
  `[-MarkupTag]` with `HTMLMarkupEndText`, in entry order. `GFxMoviePlayer.ResolveDataStoreMarkup` runs it after the
  data-store pass, and `WillowGlobals.ResolveCustomMarkupString` is it (was a stand-in answering the text unchanged).
  Here: `world::movies::resolve_custom_markup`. UNVERIFIED that the engine's replace ignores case (it does here).
- **`<StringAliasMap:Action.Name>`** (`WillowUIDataStore_StringAliasMap`): names the key bound to input action `Name`;
  it becomes `<Strings:WillowGame.GameMappedStrings.GMS_<Key>>` (the key's display text, `F`), or
  `<StringAliasMap:<Key>>` for a gamepad key. The executable asks the player input for the current device's key; the
  host plays with keyboard and mouse, so it takes the action's first keyboard or mouse key from the bindings
  (`settings::bindings::keys_for_action`, new), else its first key (UNVERIFIED that the game gives the keyboard key).
- **`Object.GetHTMLColor(Color)`**: six lower-case hex digits, red, green, blue (`%02x%02x%02x`).

Verified in the host only (Sanctuary, Gaige's save, screenshots): the info box reads "Action Skill. Press F to summon
Deathtrap to fight for you." with the markup's colours; Down, Down, Right move the selection (More Pep, Shock Storm,
The Stare) and the info box follows with its "Next Level" text; no VM error on the page. Not verified against the
running game.
