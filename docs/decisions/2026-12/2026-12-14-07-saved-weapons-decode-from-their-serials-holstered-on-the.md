## 2026-12-14: Saved weapons decode from their serials, holstered on the menu figure
AI-assisted (Claude Code).

**What changed.** The host reads a save's weapons for the first time, and the main menu's figure wears two of them
as holstered gear (decision 2026-12-14-05 named the weapon on the figure's back as an open difference). Items are
recognised but not decoded yet, and nothing is loaded into the in-game inventory yet.

**Evidence.** Everything here was read locally with Ghidra 12.1.4 in the cloud copy of the workspace. The executable
was imported without auto-analysis, and the project's `OwNativeTables` and `OwNativeQuery` scripts were used, plus a
local helper that walks direct calls; listings stay under ignored `local/analysis/ghidra2/`. Package data was read
with `ow-package`. In our words:

- **Serials** (`ow_save::sav::serial`; module notes give the full rule):
  - A save's fields 54 and 53 hold the packed weapons and items: a serial, a quick slot and a mark.
  - A serial is checked and unscrambled as `WillowWeapon/WillowItem.UnpackSerialNumber` do: an XOR stream and a
    rotation keyed by bytes 1-4, then a CRC-32 check of the 40-byte buffer.
  - It is then read least-significant-bit first: version 7, a weapon/item bit, id, checksum, set, then
    asset-library indices in `WeaponDefinitionData` order.
  - Fitted: the buffer past a serial's length is `0xFF`. With that fill the check holds for 23 of 23 serials of one
    of the maintainer's saves, against 3 of 23 with zeros; then for all 42 (18 weapons, 24 items) of both saves.
- **Asset libraries** (`crate::world::serials`):
  - The bit widths are `AssetLibraryManager.LibraryConfigs`, package data.
  - An index's sublibrary picks `Sublibraries[i]` of the set's library for its type. Its asset picks
    `AssetPaths[j]`, the path components after the sublibrary's package. Both are bounds-checked as the native does.
  - Set 0 is the `GD_AssetLibraries` package's libraries, matched by `LibraryType`: fitted, UNVERIFIED.
  - Other sets are a DLC's `DownloadableAssetLibraryDefinition` by `PackageDef.PackageId`: fitted, UNVERIFIED, and
    unused by the maintainer's saves.
  - The maintainer's quick slots 1 and 2 resolve to a Torgue shotgun and a Vladof pistol (balance, type,
    manufacturer and every part found).
- **Holstered gear:**
  - `PlayerStandIn` in Menumap has `bDisplayGear`.
  - The Siren body composition has seven `GearLikenessMeshComponent`s, each with a `LikenessOf`
    (`EGearLikenessSource`) at a bone: `Spine3` (large and medium weapons), `R_Thigh` (small), `Launcher`,
    `Shield`, `ClassMod`, `Hips`.
  - `WeaponTypeDefinition.GetHolsteredGearLikenessType` (its virtual, found through the class's vtable) maps
    `WeaponType`: pistol small, SMG medium, rocket launcher extra large, every other type large.

**Host changes.**

- `ow_save::model::packed`, `PACKED_WEAPONS` and `PACKED_ITEMS`.
- `ow_save::sav::serial`: decode to library indices.
- `world::serials::Libraries`: indices to object paths.
- `weapon::view::ThirdPerson` and `mesh_sockets`.
- `anim::pawns::ExtraMesh.rigid` (fixed to a body bone) and `sections_only` (a gestalt gun's chosen fragments), with
  `rigid_extra`.
- `menu::scene::stand_in_weapons`: quick slots 1 and 2, each on the gear component of its holster size, at the
  component's own placement on its bone. A composition name that is not a socket of the body mesh is taken as a bone
  of that name.

**Verified.**

- Menumap capture on the maintainer's save (cloud install): the shotgun hangs across the back at `Spine3` and the
  pistol at the right thigh.
- Unit tests with invented values:
  - an invented weapon serial round-trips;
  - a changed byte fails the check, and an item stops at its kind;
  - the CRC is the common one (`123456789` gives `0xcbf43926`);
  - the holster sizes.
- The ignored real-save test passes on both of the maintainer's saves.
- ow-save lib tests: 13 passed. ow-host lib tests: 724 passed.

**UNVERIFIED.**

- That the stand-in's `Weapon1Data`/`Weapon2Data` are quick slots 1 and 2 (a native fills them; its consumer
  interface was not read).
- That a second weapon of the same size is left off.
- That gear uses the component's scale without the type's `ThirdPersonMeshScale`.
- That the composite mesh is the first-person view's fragments (`BuildCompositeMesh` not read).
- The weapon paint: `Master_Gun` is drawn by the pawn shader here, not the weapon material, so the colours differ.
- The item serial layout.
- The quick-slot and mark field names.
- Loading the decoded weapons into the play inventory is next, not done.
