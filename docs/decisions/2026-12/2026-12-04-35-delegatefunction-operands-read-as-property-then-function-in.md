## 2026-12-04: DelegateFunction's operands read as property, then function, in Off

AI-assisted (Claude Code). BL2_MMO fork (not upstream ReBased).

- **What the bytecode shows:** in `DelegateFunction` (`0x42`, layout `brnP`: a local byte, a reference, a name, the
  arguments) the reference resolves to the delegate's *property* export and the name is the delegate's *function*,
  in every call checked in the installed packages: `WillowGFxUIManager.PlayMovie` calls
  `DelegateFunction(0, WillowGFxUIManager.__OnMovieSpawned__Delegate, OnMovieSpawned, ...)` (the reference is the
  instance property, the name the delegate function), and `WillowPlayerController.DownloadPatcherFilesComplete` calls
  `DelegateFunction(1, <its local DownloadPatchFilesComplete>, OnDownloadPatcherFilesComplete, ...)` (the reference is
  a local variable of the function). Read with `research/script_disasm.py`, which prints each reference's path.
- **The old reading** (`src/interp.cpp` `callDelegate`, ported as `ow_vm::interp::delegate::call`) takes the
  reference as the delegate's function and the name as its property: it looks for a property named after the
  function, finds none, then asks for a function at the property's export, finds none, and logs
  `delegate <name> is not bound`. So every delegate call was silently skipped. A bound delegate held in a local was
  `NotYet` in Off (decision 2026-11-15-20).
- **Change, `ParityMode::Off` only** (`delegate::call_off`): the property named by the reference is read (the running
  function's local when the byte is set, else the context object's property); a bound delegate calls its function
  on its object, a local one included; an unbound one calls the declaration, the function named by the name operand
  as the context object sees it. `ParityMode::Reference` keeps the C++ reading unchanged.
- **Verified:** structurally (the references resolve to property exports, never function exports, in the calls
  above), and by its effect: the press-start movie's startup steps (DLC, patcher files, Spark) now reach their
  completion callbacks in the host, where before they stopped at step 2. **Not verified:** nothing here was checked
  in the running game; the order in which the game calls through a local is still UNVERIFIED.
- **Tests:** `ow-vm`'s two delegate tests now drive Off through fixture scripts in the bytecode's operand order
  (`CallHitOff`, `CallLocalOff`); the Reference assertions keep the old scripts. `cargo test -p ow-vm`: 244 passed.
