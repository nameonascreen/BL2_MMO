## 2026-12-14: The menu figure wears the save's head and skin
AI-assisted (Claude Code).

**What changed.** The main menu's stand-in figure now shows the head and skin the save has applied, instead of the
class's default head with no skin.

- `ow_save::model::APPLIED_CUSTOMIZATIONS` (field 35) reads the save's applied customizations: repeated text, one
  customization definition path per slot, `"0"` for an empty slot. Evidence: the maintainer's Siren save holds five
  entries, a head first and a skin last, and both name `CustomizationDefinition` exports of the installed packages.
  Which slot is which type is read from each definition's `CustomizationType`, not from the slot's position.
- The figure's save is the one the profile names as the last saved game (setting 116, the id that
  `ConditionalLoadDefaultSaveGame` loads; decision 2026-12-14-03), else the newest save, as before. The class comes
  from the same save.
- Each definition's data object is `<PackageName>.<CustomizationDataName>`, the route `default_head` already used. A
  head's `HeadMesh` replaces the default head. A skin's `BodyMaterial` and `HeadMaterial` are drawn on the slots
  whose own material draws the same `p_Diffuse` texture.
- The scene's definition store (`ow_assets::movement::sanctuary::installed_store`) and the capture's now list the
  install's DLC folders after the base game, as the world's store already did. A DLC head a save names (here
  `GD_AllCustoms_nasturtium.Siren.Head_SirenVday`, held in `Nasturtium_Startup_SF`) is otherwise not found. Base-game
  scan order and identities are unchanged; the Menumap load time was the same in both runs (6.5 s and 6.6 s).

**Why the skin rule.** A skin's materials name the textures of the mesh they were made for: `Mati_PurpleC_Head`
names the default Siren head's diffuse, normal and mask textures, and adds colour and decal parameters. Drawn whole
on the Valentine's head, it put the default head's textures on a mesh with other UVs. So a slot whose own material
draws a different diffuse keeps its own material. On the maintainer's save, the body material went into 1 of 1
slots and the head material into 0 of 1.

**Verified.**
- On the maintainer's save, cloud install, `--capture` of Menumap: the head is `Skel_SirenVday` (7 of 7 bones follow
  the body) and the skin is `Skin_PurpleC`.
- Unit test with invented values: `applied_customizations_skip_empty_slots`.

**UNVERIFIED.**
- How the native combines a skin with a head (`ApplyCustomizationToInstanceDataSet` was not read).
- That field 35 is `AppliedCustomizations`: the name is inferred from its contents.
- That the game shows the profile's last save, rather than the newest file, on the menu figure.
- The skin's colourize and decal parameters (`p_AColor*`, `p_BColor*`, `p_CColor*`, `p_Decal`) are not drawn by the
  host's renderer (`crate::material::params` counts them, never applies them). So the purple skin does not show its
  colours yet: that is the next difference.
- Licensing of the DLC folders is not read, as for the world's store.
