## 2026-12-11: Backpack count set after the loadout is given

AI-assisted (Claude Code).

The shop's backpack card read -4/12. It shows `CountUnreadiedInventory`, which is the manager's stored
`BackpackInventoryCount`. The host gives the loadout through `ServerReadyWeaponFromBackpack` and
`ServerReadyItemFromBackpack`, and each takes one off that count, because in the game those items come from the
backpack. The loadout's items had never been counted in.

**What changed.** After the loadout and its gear are given, the host runs the manager's own
`UpdateBackpackInventoryCount()`, which sets the count to the backpack's length. The game's save-load path
(`WillowPlayerController.ApplyInventorySaveGameData`) ends the same way. Read with `research/script_disasm.py`; the
listing stays under ignored `local/`.

**Seen (host, headless, Sanctuary).** The call ran without a stop. The shop card's new reading was not looked at in
this run. UNVERIFIED in the game.
