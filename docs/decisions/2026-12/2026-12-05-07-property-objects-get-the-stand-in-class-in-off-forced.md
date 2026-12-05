## 2026-12-05: Property objects get the stand-in class in Off; forced initial replication is a standalone no-op

AI-assisted (Claude Code). BL2_MMO fork (not upstream ReBased). A parsing-behaviour change in `ow-object`'s decoder.

**What was seen.** Every `Emitter` in a map stopped in `PostBeginPlay` with "engine-native class Core.BoolProperty: no
installed package exports it". Read with `research/script_disasm.py` (output kept under ignored `local/analysis/`), the
function's last call passes a property object as an object constant: `Actor.SetForcedInitialReplicatedProperty` with
the `Emitter.bCurrentlyActive` property and True. The decoder makes such an object only with its class, and the
installed Core does not export the property classes (they are built into the engine). Decision 2026-11-15-08 defines a
stand-in class (no properties, under `Core.Object`) for an engine-native class only under `ParityMode::Reference`.

**What changed.**
- `ValueCx::native_class` (`crates/ow-object/src/decode.rs`): a class path `Core.<Name>Property` gets the same stand-in
  in Off too. Every other engine-native class keeps the Off `NotYet`. The stand-in declares nothing, so no field of a
  property object can be read with an invented value; such a read fails as an undeclared property.
- `Actor.SetForcedInitialReplicatedProperty` is a counted host no-op under the standalone guard
  (`crates/ow-host/src/world/host_noops.rs`). Read by its name and its callers: it asks the server to send the
  property's value on the actor's first replication; a standalone world replicates nothing. Outside a standalone world
  it stays `NotYet`.

**Seen headless (PandoraPark_P with Save0006):** the 167 Emitters finish `PostBeginPlay`; bring-up failures fall from
374 to 207. **UNVERIFIED:** the native's effect (a name reading), and that nothing else on these paths reads a property
object's fields.

**Test:** `a_property_object_gets_the_stand_in_class_in_off` (ow-object, synthetic fixture): in Off an export of class
`Core.BoolProperty` decodes to the stand-in class with no declarations, and the fixture's `Engine.StaticMesh` object
still refuses.

**Later the same day: navigation and cloth.** Three more counted host no-ops, read by their names:
`Pylon.OnPylonStatusChange` and `GBXNavMesh.FixupOldVersions` (the host's path query reads the navigation mesh from
the package data and keeps no engine-side network or copy) and `SkeletalMeshComponent.SetClothFrozen` (the host
simulates no cloth). `WorldInfo.AddNavMeshToList` returns a bool, so it is not stood in for and stays unbound. A host
no-op refused at bind time now also prints its name to stderr: before, the refusal ended the registration of every
native bound after it without saying which entry was wrong. Bring-up failures in PandoraPark_P: 182. The WorldInfo's
`PreBeginPlay` still stops at `DynamicLoadObject(..., class'Class')` (no Rust binding, and `Core.Class` is not
exported); it would spawn the emitter pool, the decal manager and the particle event manager.

**Then: `WorldInfo.AddNavMeshToList`.** A counted host answer (true) rather than a no-op, since it returns a bool.
Read with `research/script_disasm.py`, its one script caller, `GBXNavMesh.PostBeginPlay`, discards the answer, so the
value is never read; the effect (the engine's list of loaded meshes) is a layer the host does not keep. Bring-up
failures in PandoraPark_P: 110.
