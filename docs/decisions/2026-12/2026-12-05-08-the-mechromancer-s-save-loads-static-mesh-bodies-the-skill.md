## 2026-12-05: The Mechromancer's save loads: static mesh bodies, the skill resolver, pets, overflow markers

AI-assisted (Claude Code). BL2_MMO fork (not upstream ReBased).

After decision 2026-12-05-04, the level-40 Mechromancer save (Save0007) stopped in her class set-up three more times,
and in the lobby once. Each step, and what stays UNVERIFIED:

- **`WillowPawn.InitializeRBPhysics` on a `StaticMeshComponent`** (`crates/ow-world/src/world/player_pawn_tail.rs`).
  The rigid-body record's class table (NATIVE_LINK1_RIGID_BODY_LAYER.md 3.1) has no row for it. Its set-up would make a
  rigid body in a physics layer the host does not keep. Any script-visible write it also makes is not read. It is now
  taken as making nothing ([`SET_UP_STATIC_MESH`]). UNVERIFIED; the walk is write-free, so this is not logged per call.
- **`SkillAttributeContextResolver`** (`crates/ow-attr/src/context_resolvers/pending.rs`) was `NotYet` for a source,
  because "its script body is not read". Read with `research/script_disasm.py`: the class declares no
  `GetAttributeContext`; it inherits `Engine.AttributeContextResolver.GetAttributeContext`, a script body that returns its
  zero value. The resolver now answers None (does not resolve) for every source. `Skill.GetAttributeContexts`'
  shortcut (the context is the skill) is unchanged. Two upstream tests changed with it.
- **Skill effects that target pets** (`TARGET_Pets`, `crates/ow-host/src/world/skill_effects.rs`).
  `WillowPawn.GetPetActors` is native and not read. This host spawns no pets (no Deathtrap, no turret), so none is
  gathered. Counted in the run report on every call; this must become the game's gathering once pets exist.
- **`AddExpansionSavedataToUnloadableItemData` / `ExtractExpansionSavedataFromUnloadableItemData`**
  (`crates/ow-host/src/world/saves.rs`). These are the overflow markers of NATIVE_SAVE_LOAD.md. The record leaves one
  marker's condition unread (code 3), so a faithful save side is not possible yet. This host loads the save's fields raw
  and writes back only the lists it models, and only when they changed, so the clamped fields and the markers keep the
  file's values. Both are a counted pass-through. Once the host changes a clamped value (Eridium above 99, overpower
  levels), this must become the real pair.
- **The travel's character** (`crates/ow-host/src/world/travel.rs`): with a loaded save, the new process is started with
  the save's class (`saves::class_of_file`), not the menu controller's default. Before, the Mechromancer was spawned as
  the Siren and switched by the save load.

**Seen headless.** Save0007 in Sanctuary or Grass_Cliffs_P: the class switch applies; level 40; the skill tree holds
36 points (the save's skill data: 35 outside the action skill, 1 in it); 94 missions restored. Through the lobby: load
her, pick True Vault Hunter Mode in the playthrough dialog, Continue: travel to Grass_Cliffs_P as the Mechromancer. The
game rewrote `Save0007.sav` after the playthrough choice. The rewritten file's message is byte-identical to the
original's (only the container's compression differs), and the host's `.owbak` copy holds the original.
