## 2026-12-11: Shop screen: two-panel library loaded on its own

AI-assisted (Claude Code).

After decision 2026-12-11-07 the shop movie started, but its lists never came up.

**Why.** The shop movie imports `two panel interface` from `UI_TwoPanelInterface.TwoPanelInterface`, and that library
itself imports the list panel, the item card and the button glyphs from three more libraries. Ruffle preloads an
imported library once and stops at its first import (`ow_ui::gfx::defer_library_imports`, lane R10-INVENTORY).
So the shop's copy lacked the panels, and its class never ran the `onLoad` that sends `extInitMainPanel`.

**What changed.**

- **A Ruffle workaround, not a game rule** (`world::movies::two_panel_fixup`). This is the retired vending page's
  approach (VENDORS.md section 10). When the shop movie is up and its copy exists:
  - the host makes a clip of its own beside the copy and `loadMovie`s the library into it (a loaded movie preloads
    through all its imports);
  - it attaches `two panel interface` from that library under the same instance name, at the copy's position, scale
    and rotation;
  - it hides the copy.

  The attached panel's own `onLoad` then sends `extInitMainPanel` with its path, as the game's does. Scaleform resolves
  nested imports itself.
- **`Engine.WillowInventory.GetCappedCurrencyAmount(FormOfCurrency, Amount)`** follows
  NATIVE_INVENTORY_DEFINITION_GAPS.md section 3: 0 for a byte of 13 or above, else the smaller of the amount and the
  type's cap. A negative amount is returned unchanged.
- **`WillowPlayerController.GetMaximumPossiblePlayerLevelCap()`** answers the static 80 that
  NATIVE_LOOT_MAYA9_EQUIP_LOCALIZE_AND_BMU_GAPS.md section 2 reads.

**What was seen (windowed host under xvfb, Sanctuary, the Marcus weapons machine, after one use).**

- The script received `extInitMainPanel`, `extInitLeftPanel` and `extInitRightPanel`, and the list rendered its rows
  (98 `extSetRendererInfo` calls).
- The end-of-run screenshot shows the shop's own movie:
  - the PURCHASE header;
  - the storage list with seven cells;
  - the item card of the selected gun (name, manufacturer, price, level requirement);
  - the item of the day with Marcus and the countdown;
  - the credits and the backpack counter.
- **Not right yet:**
  - The cells show the movie's "(OFFLINE)" in place of thumbnails (the host renders none).
  - The card's stat lines show the movie's placeholder.
  - The backpack counter reads -4/12.
  - Part of a second panel shows at the right edge (the 3D placement is drawn flat).
- Buying was not tried.
- The timed screenshots taken during play did not show the movie; only the end-of-run one did. Why is not known.
