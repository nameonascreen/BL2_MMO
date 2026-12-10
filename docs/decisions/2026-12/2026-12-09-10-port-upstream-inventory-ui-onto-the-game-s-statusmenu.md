## 2026-12-09: Port upstream inventory UI onto the game's StatusMenu

AI-assisted (Claude Code). BL2_MMO fork. Lane R8-UPINV.

**Tools.** bl-sdk live reads and REA are not installed on this machine, and there is no Ghidra here: nothing was read
from the running game, decoded with REA or read from native code, and nothing stands in for them. The script was read
from the existing local disassembly (`research/script_disasm.py` output under ignored `local/analysis/`, none
reproduced). **Every rule here is UNVERIFIED in the running game.**

**Method.** As decision 2026-12-08-17 did for audio and doors: upstream BL2_ReBased (`upstream/main`, the same project
under the same MIT licence) is not merged whole. Upstream built its inventory as a host-side system: its own pure-Rust
SWF bundle loader, its own Ruffle driver that boots `UI_StatusMenu.StatusMenu` outside the game's script, its own
inventory state machine over its own rolled loadout, its own GPU thumbnail and glass renderers. The fork already runs
the game's movies through the game's script (`crate::world::movies`), so this lane opens the StatusMenu the game's way
and takes from upstream only what the fork lacked, credited by commit. Upstream's decision files are not copied
(`git show <hash>` reads them); its code was AI-assisted there ("Antigravity / Gemini 4 Neon" per its file headers,
kept in the credits of the new modules).

### What the fork now does

- **Opening, the game's way** (`crates/ow-host/src/inventory/status_menu.rs`). I (or Tab, or the bound `Inventory` /
  `StatusMenu` actions), a play script segment named `inventory`, or `OW_INVENTORY_AFTER_TICKS=N` run the game's
  `WillowPlayerController.ShowStatusMenu_Inventory` on the local controller after a world step. The script does the
  rest: `ShowStatusMenu` -> `CanShowModalMenu` -> `WillowUIInteraction.RunStatusMenu` -> `WillowHUD.RunStatusMenu`
  (closes the HUD movie, 0.1 s timer) -> `PlayStatusMovie` -> `WillowGFxUIManager.PlayMovie(StatusMenuDefinition)` ->
  the movie's own `Start` chain, which the fork's movie path converts and plays. The movie's own `HandleInputKey`
  closes it. What the open path met and how each gap is handled (all counted in the run's report):
  - `WillowGameViewportClient.ViewportUI` was None: the client's own `Init` sets it to its `UIController`, but the
    fork makes the client without running `Init`. Set here to the fork's `UIController` (that one line of `Init`; a
    stand-in, the rest of `Init` not run).
  - Void natives bound as counted no-ops (not read): `WillowHUD.HUDIsClosing`, `WillowGFxMovie.CleanupDestroyedMovies`,
    `Engine.LocalPlayer.OverridePostProcessSettings` and `ClearPostProcessSettingsOverride` (the menu's post-process
    look is not applied), and, listed ahead for the same path, `StatusMenuExGFxMovie.SortContainer`,
    `SetDissimilarCells`, `UpdateCardPanel`, `UpdateMissionTextList`, `WillowGFxThirdPersonMovie.SaveTabView`.
  - Natives with an answer, stand-ins from their names and script callers: `WillowGFxUIManager.ModalGameMenuCount`
    (the manager's `ScreenMovies` whose definition has `bIsModalGameMenu`), `WillowPlayerController.WantsThirdPersonMenu`
    (false: the fork has no third-person menu stage, so the movie's `Start` takes its suppress branch and lowers the
    first-person hands), `StatusMenuExGFxMovie.StaticFilterMissions` (filters nothing), and
    `WillowPlayerController.CanHoldWeapon` (true unless `bWeaponsRestricted`).
- **The items** (`inventory/model.rs`). The save's item serials are not decoded in the fork, so the inventory holds
  what the fork's loadout holds (`crate::loadout`, decision 2026-12-08-24): each weapon file in its quick slot, and a
  weapon given with no slot left is now the backpack (`loadout::Built::backpack`, evaluated like the slotted ones;
  before, it was only counted). Card rows ported from upstream `87c0a319` (INV2) / `eeec438b` (P2-CARDS-STATE),
  `weapon_card_view`, with its card rounding (`card_round_ceil` / `floor` / `half_up`) and compare arrows: Damage
  (pellets as `NxM`), Fire Rate (1 / fire interval), Reload Speed, Magazine Size. Accuracy is left out (the fork's
  evaluation reads no spread, and upstream's spread remap was its own invention); value and gear are not shown.
  Host stand-ins: the title (manufacturer and weapon type from the object names, not the game's localized part
  names), the rarity (the balance name's grade word) and upstream's host rarity palette.
- **The card and cells in the game's movie** (`inventory/feed.rs`). The game's script fills the card and cells from the
  inventory manager's items, which the fork's world does not hold; so, once the StatusMenu is open and its card
  functions exist (`typeof`), the selected item's card is written through the movie's own ItemCard functions upstream
  `9b067ee6` / `4e8f96b6` found (`SetTitle`, `TurnOffAllTopStats`, `SetTopStat`, `SetFunStats`,
  `SetLevelRequirement`, ...), again every 60 ready ticks. The equipped weapon cells have no setter functions in this
  movie (upstream's `SetSoldOut` / `SetEmptyCell` read back `undefined`), so their `soldOutLabel`, `favorite`,
  `trash`, `emptyLabel` and `equipped` clips' visibility is written instead. The cells' `thumbnail` clip bounds are
  read back each tick (`getBounds(_level0)`) for the thumbnails.
- **3D weapon thumbnails** (`inventory/thumbs.rs`, `inventory/layer.rs`, hooks in `weapon/view.rs`, `play.rs`,
  `app.rs`). From upstream `3c058ca2` (VP-INV2), `0921c439` (VP-INV3) and `73bff798` (P3): the idea and upstream's
  camera numbers (256 x 112 at 2x supersampling, vertical FOV 26 degrees, yaw 104, pitch -7, about 5.5 px margin),
  not the code. Upstream assembled the gun again through its own view model and material library; here each quick
  slot's gun is drawn by the fork's own `ViewModel` (its package mesh, drawn fragments, textures and weapon paint),
  alone, in its bind pose (`ViewModel::encode_gun_alone`), into an HDR target read back and encoded to sRGB (public
  transfer function; no exposure or grading). The camera distance is fitted so every corner of the gun's bounds stays
  inside the margin. The thumbnails are made once when the StatusMenu opens and drawn over the movies at the cells'
  thumbnail rectangles (window: a premultiplied overlay after the movie overlay; screenshots: painted the same way).
  Upstream's comic ink, drop shadow, LRU cache, occlusion compositor and Inspect turntable are not taken.

### Not ported, and why

- **INV1 `b9223f19`** (pure-Rust StatusMenu and SharedWillowInventory SWF bundle): the fork's movie path already
  converts a movie with its imported libraries (`ow_ui::gfx`, `world::movies::convert`), and the StatusMenu converted
  and played with it.
- **Upstream's movie driver and state machine** (`9b067ee6`, `4e8f96b6`, `eb49a1c5`, `fadd1268`, `23510815`): its
  boot, 1.09 composition scale, 11-degree tilt, panel placement, backpack rows (`owRows`), hit boxes, mouse, keybinds,
  ECHO glass backdrop, third-person Maya stage and Inspect. In the fork the game's script opens the movie, places its
  panels and takes its keys; the glass and stage are the game's third-person menu, which the fork does not have yet.
  **The backpack is in the model but not listed on screen**: the game's storage panel is filled by the script from
  the inventory manager, and upstream's own row clips were its driver's.
- **Equip, swap, drop and vendor integration (INV2's actions) and chests, loot beams and vending machines (I2
  `5b4bb28d`)**: in the game these run through the inventory manager and the world's interactive objects; upstream's
  are host stand-ins over its own loot and loadout. The fork's way is E running `WillowPlayerController.Use`
  (`world/touch.rs`). The world census this lane adds (`inventory (R8-UPINV) usable ...` lines) is the evidence of
  which interactive objects the world holds; see Evidence.

### What the save part still needs

The save's weapons, items and backpack are packed item serials (`ow_save`, `crate::world::saves`): decoding them
(the serial format and its part tables) and making the world's `WillowInventoryManager` hold real `WillowWeapon` /
`WillowItem` objects would let the game's own StatusMenu script fill the cells, backpack and cards itself, and retire
the feed's card writes.

### Evidence

On this machine (llvmpipe, the install copy without the texture caches), Sanctuary_P with the world, loadout
`local/weapons/r4/loadout.txt` (two pistols and an SMG; with no save the SMG's slot 3 is closed, so it is the backpack):
- Headless (`--play-script`, `OW_MENU_SHOTS` for the movies alone): world bring-up `failures 0`; the `inventory` segment
  ran `ShowStatusMenu_Inventory`, `myHUD.StatusMenuExMovie` was first seen at world tick 369, the movie converted
  (`UI_StatusMenu.StatusMenu`, 54 images, 52 missing on this copy) and showed its inventory screen; card and cells
  written (31 calls, 0 failed), again every 60 ready ticks.
- Window (`--play` under xvfb, the end screenshot): the StatusMenu over the scene with the Maliwan pistol's card
  (Uncommon, level 5: Damage 27, Fire Rate 2.5, Reload Speed 2.1, Magazine Size 6, arrows against the Dahl pistol),
  slots 1 and 2 marked equipped with their 3D thumbnails (5,318 and 5,944 of 28,672 pixels covered), slots 3 and 4
  empty.
- Chests and vending machines: the world census lists 86 interactive objects in Sanctuary (`WillowInteractiveObject`, 33 definitions,
  among them the bank, the bounty board and Claptrap's secret stash) and **no vending machine and no loot chest**:
  the machines (VENDORS.md) and lootables come from population opportunity points, which the fork's world does not
  spawn yet. A run placed next to Claptrap's secret stash pressed E (`OW_USE_AFTER_TICKS`) but touched nothing
  usable (`use: nothing usable touched`), so no use of a chest-like object was shown. Both stay open.

Nothing here was compared with the running game.
