## 2026-12-04: Two bytecode layouts fitted by the census: InsertItem skip word and the sized switch

AI-assisted (Claude Code). BL2_MMO fork (not upstream ReBased).

- **Sources:** the installed packages only, through `research/script_disasm.py --check` (the nine code packages) and
  the decoder's structural oracles: every jump lands on a statement start, and the decoded size meets the header's
  `ScriptBytecodeSize`. No executable analysis, no game session.
- **What changed** (the three decoders together: `research/script_disasm.py`, `crates/ow-script/src/ops.rs`,
  `src/script.cpp`):
  1. `0x57` `DynArrayInsertItem`: `EP` becomes `EwP`, a skip word after the array, as `0x55` `AddItem` and `0x56`
     `RemoveItem` already have. Found in `WillowGFxUIManager.PlayMovie`, where the old layout read the skip word
     `07 00` as a `JumpIfNot` to 9472 in a 600-byte function. The interpreters index the op's children (array, index,
     item) as before: a skip word is not a child.
  2. `0x03`: `StateVariable` with a reference operand becomes a sized switch, `SwitchSized`, `Ei`: the switched
     expression, then its size as an int (4 for an int). Found in `WillowPlayerController.InnerSetOnlineStatus`, whose
     two switches read as a state variable and a local variable each and overran the header size by 16 bytes. The
     interpreters run it as `0x05` `Switch` at statement level (its first child is the switched value). The old reading
     (`0x03` as a state variable) decoded no function exactly.
- **The census:** before, 12,968 of 12,978 script functions decode exactly (10 fail). With (1), 12,972 (6 fail; `0x57`
  now seen 4 times). With (1) and (2), 12,977 (1 fail, in `Engine.upk`; `0x03` seen 8 times).
- **Verified:** the structural oracles above, on every function using either op. **Not verified:** the name and the
  meaning of `0x03`'s int (read as the switched value's size by fit, as `0x05`'s byte); nothing here was checked in the
  running game. **UNVERIFIED** as to semantics beyond "decodes exactly".
- **Tests:** the synthetic insert-item bytecode in `ow-vm`'s aggregate tests now writes the skip word; the synthetic
  state-variable read (`ReadStateVariable`, `0x03` with a reference) left the interpreter test, since `0x03` no longer
  decodes that way. `cargo test -p ow-script -p ow-vm` pass.
