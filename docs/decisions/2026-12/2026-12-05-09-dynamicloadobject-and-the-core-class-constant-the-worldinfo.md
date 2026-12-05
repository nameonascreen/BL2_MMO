## 2026-12-05: DynamicLoadObject and the Core.Class constant: the WorldInfo spawns its effect managers

AI-assisted (Claude Code). BL2_MMO fork (not upstream ReBased). Includes a parsing-behaviour change in `ow-object`.

**What was seen.** Every map's `WorldInfo.PreBeginPlay` stopped at "engine-native class Core.Class". Read with
`research/script_disasm.py` (output under ignored `local/analysis/`): it loads the classes named by
`EmitterPoolClassPath`, `DecalManagerClassPath` and `ParticleEventManagerClassPath` with
`DynamicLoadObject(Path, class'Class')`, and spawns each. The constant `class'Class'` names `Core.Class`, which the
installed Core does not export, and `Object.DynamicLoadObject` had no Rust binding.

**What changed.**
- `ValueCx::native_class` (`crates/ow-object/src/decode.rs`): `Core.Class` gets the no-field stand-in class in Off, as
  the Core property classes do (decision 2026-12-05-07). The constant then arrives as the object `Core.Class`, whose
  class is that stand-in.
- `Core.Object.DynamicLoadObject(ObjectName, ObjectClass, MayFail)` (`crates/ow-host/src/world/controller.rs`), in no
  record and read by its stock meaning and its callers:
  - the class argument is a class value, or a class object (an object of class `Core.Class`), taken as the class at
    its path;
  - asked for `Core.Class`, the answer is the class at `ObjectName` (`Vm::find_class_if_present`), as a class value;
  - otherwise it is the object the definition store holds at that path, when its class is the wanted class or a child;
  - anything else is None.
- `DecalManager.SetNumberOfDecals` is a counted host no-op (the host draws no decals).

**Seen headless (PandoraPark_P):** `DynamicLoadObject` is called twice (the particle event manager path is empty in
this data); the emitter pool and the decal manager are spawned; the WorldInfo's `PreBeginPlay` completes; 181 bring-up
failures remain. **UNVERIFIED:** the native's rules (no record; `MayFail`'s logging is not modelled), and the
stand-in's use beyond these calls. No synthetic test covers `DynamicLoadObject` yet.
