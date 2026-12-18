## 2026-12-18: HUD use prompt from the interaction icon natives
AI-assisted (Claude Code).

The host drew its own placeholder for the use prompt: a key cap with an "E" below the crosshair. The game shows the
prompt in the HUD movie instead: an icon (`p1.tools`, a hand for use, a speech bubble for talk, ...) and a text such
as "[E] USE", with a cost in brackets for something that costs to use. These come from two natives that were unbound:
`WillowPlayerController.UpdateInteractionIcon` (with the controller's per-use-type icon pick behind it) and
`WillowHUDGFxMovie.UpdateInteractionIcon`. Both were read in the executable. The own-words rules are in
`crates/ow-host/src/world/interaction_icon.rs`; listings stay under ignored `local/analysis/`.

- **Icon definition per use type** (primary, secondary): the object's `InteractionIconOverride[type]`. If that is
  empty, an interactive object's definition `HUDIconDef` / `HUDIconDefSecondary`, an AI pawn's mind's AI class
  `UsableIconDef` / `UsableIconDefSecondary`, or a trigger's `HUDIconDef` (primary only). With none of these, and the
  object usable that way, the globals' `InteractionIcon_Default_Use`. The usability flags are `bCanBeUsed[type]`
  (interactive objects) and `bUsable[type]` (AI pawns).
- **HUD writes:** `p1.tools` (primary) and `p1.toolsSecondary` (secondary) go to the frame for the definition's
  `Icon` (the switch is in the module; `none` hides the prompt). `desc.htmlText` gets `Text`, led by
  `[<StringAliasMap:Action.<Action>>] ` when `Action` is set and resolved like `ResolveDataStoreMarkup`. A cost adds
  ` (<symbol><amount>)`; when the player cannot pay, the same in a red `<font color = ...>` tag. The symbols are `$`,
  U+2030 (Eridium), U+00B6 (Seraph) and the localized Torgue token abbreviation. `desc._width` is set to 600.
- **Which object:** the engine's native pick (look-at trace and touch) was not read. The host's existing use rule picks
  it, now shared by the use key and the prompt (`touch::usable_target`): the nearest touched usable, else the one
  looked at. **UNVERIFIED.**
- The window's key-cap placeholder is now drawn only while no HUD movie is up (`hud::movie_shown`).

Not ported: per-component icon overrides from instance data, the objective icon for an object that is a tracked
waypoint, the "already discovered" icon, a vehicle seat's weapon text, the AI pawn's extra "can't use now" flag, the
`InWorld_Use_Over` sound and the gamepad mode (which drops the brackets around the key). Other usable classes
(vehicles, interaction proxies, switches) get the default icon when usable.

Verified only in the host: in a Sanctuary run, standing next to a usable object, the HUD shows the hand icon and
"[E] USE" to the right of the crosshair, and the placeholder is gone. Nothing was compared with the running game.
Unit tests cover the icon-to-frame switch and the text and cost format.
