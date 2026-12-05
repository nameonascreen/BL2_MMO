## 2026-12-05: Case fall-through, routed movie calls, DLC packages, the game's own load backup

AI-assisted (Claude Code). BL2_MMO fork (not upstream ReBased).

Found while making the Load Character screen work (Up / Down, loading a character, DLC characters). Each item says what
was seen and what stays UNVERIFIED.

- **Switch fall-through (parsing / VM behaviour).** `WillowGFxLobbyLoadCharacter.HandleInputKey` has four labels for
  each key group (`Gamepad_LeftStick_Down`, `XboxTypeS_DPad_Down`, `Down`, `MouseScrollDown`) and one body. The
  bytecode has four consecutive `Case` statements and no jump between them (read with memory offsets: each `Case`'s
  next-case operand is the next `Case`). Comparing every `Case` meant only the last label of a group ever ran its body,
  so the keyboard's Down did nothing. Now (`ow_vm::interp::eval`, op `CASE`, and the same in `src/interp.cpp`) a `Case`
  compares only when reached from the `Switch` or from a label that did not match; reached by running on (from a
  matched label or a body) it falls through. Tested with a synthetic function (`PickPair`). **UNVERIFIED** against the
  game's VM: inferred from the bytecode and UnrealScript's documented fall-through. Seen headless: Down moves the
  lobby's selection 0 -> 1 -> 2.
- **The movies' own external calls reach the host routed.** Ruffle, like Flash Player, makes
  `ExternalInterface.call` read-only, so the wrapper's replacement (decision 2026-12-04-36) never took effect and every
  call arrived with its objects converted to nothing (`FocusOn(None)`). The wrapper now clears the flag
  (`ASSetPropFlags(ExternalInterface, "call", 0, 4)`) before the assignment; calls come as `owext(i)` and the host
  reads the arguments by path. Seen: the lobby's `FocusOn(slot)` now gives the slot's `slotIndex`.
- **Focus kept by a hidden object (UNVERIFIED stand-in).** Ruffle drops the focus when the focused clip is hidden.
  The lobby hides and shows every row on each refresh, so the CLIK handler cleared the row's `focused` flag each time
  and the movie, the script and the refresh looped every frame. The real game does not loop there, which suggests
  Scaleform keeps the focus. The wrapper wraps `Selection.addListener` so a listener's `onSetFocus(old, null)` is not
  passed on while `old` is hidden (`ow_ui::harness`, "Focus on hidden objects").
- **`WillowGFxMovie3D.FocusOn(Thing)` in the host** stores `Thing` in `FocusObject` and leaves `FocusOffset` zero
  (NATIVE_GFX_BRIDGE.md: a no-op is safe for the flat presentation). The front end's lists now pass real objects.
- **The game's own load backup.** `WillowPlayerController.OnLoadSaveGame` saves the loaded character to
  `LoadInfo.CharacterData.FilePath` + `".bak"` right after a load, and on a failed read loads that `.bak` instead: the
  game does not rewrite the loaded `.sav` on load (read from script). The host's `EndLoadGame` now fills the out
  `LoadInfo` (its `CharacterData` the list entry with the file's path); before, the path was empty and the backup went
  to a file named `.bak` in the save folder. Seen: `Save0006.sav.bak` written, `Save0006.sav` unchanged.
- **DLC packages (sensitive: `crates/ow-package/src/store.rs`).** `PackageStore::add_root` lists another package
  tree after the root's (the root's scan order unchanged; with no extra tree the store is as before; tested). In Off
  the host adds each `<game>/DLC/<name>` folder in name order. Seen: the Mechromancer save's class definition (a forced
  export of `Tulip_Startup_SF`) is found, the lobby lists that character and a "Create New MECHROMANCER" row, and
  loading it reaches the game's playthrough dialog. Licensing (`WillowDlc.ini`) is not read: the DLC natives answer
  "licensed" (UNVERIFIED).
- **The menu stand-in's body is not built** (`crates/ow-host/src/world/stand_in.rs`): `PlayerStandIn.Initialize` calls
  `InitializeBodyComposition` (mode 4 or 5), which `ow-world` refuses for script callers; that stopped every character
  load half way. For a stand-in owner the host builds nothing (`PlayerMeshComp` stays None, which `Initialize` tests
  for), counted. The host draws no 3D scene behind its menus; the real build needs an analyst note first. Port answer,
  UNVERIFIED.
