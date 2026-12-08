## 2026-12-08: Weapon materials on the view model

AI-assisted (Claude Code). BL2_MMO fork.

Lane V1-WEAPMAT of `docs/fork/VISUAL_PARITY_PLAN.md`. New module `crates/ow-host/src/weapon/material.rs` (with
`material_tests.rs`); small marked hooks in `weapon.rs` (the module), `weapon/view.rs` (part vector parameters, the
paint built at load, its pipeline at attach and drawn after the gun's generic sections, census lines), `anim/gpu.rs`
(`skin_shader_source`, `SkinnedMesh::draw_parts`), `anim/pawns/look.rs` (`TextureCache::fetch` made `pub(crate)`),
`anim/pawns/mesh.rs` (UV set 1 carried to the mesh), `material/params.rs` (`static_parameter_set`, which also returns
the static component masks; `static_switches` unchanged), `args.rs` / `main.rs` (`--weapon-material-census`), and in
`ow-assets` `skeletal_lods.rs` / `skeletal.rs` (UV set 1 kept as `LodGeometry::uv1` / `SkeletalMesh::uv1`; no check
changed). No bl-sdk live read and no REA decode were available (neither is installed here).

**Decision.** The first-person gun's fragments of gestalt material slot 0 are drawn with the weapon material
`WillowWeapon.BuildWeaponMaterial` builds (NATIVE_WEAPON_VISUALS.md section 1: parent = the Material part's
`Material`, the parts' `MaterialVectorParameterValues` applied in the native slot order, the one instance set on mesh
slot 0), painted by a gun pipeline whose fragment shader follows the recorded `Master_Gun` reading
(`tools/weapon_paint_model.py`): `p_Masks` light/dark map and zone mask, zone tones over `p_DColor`, pattern and decal
on UV set 1 with their squared mask weights and multiply/replace, the `p_Diffuse` detail channel picked by the static
mask `p_WeapClassSelect`, the `P_SimpleReflect` environment term, times 0.4, no material specular, and
`p_EmissiveColor` times the normal texture's blue channel after lighting, clamped to 4. Fragments of another slot keep
the generic look.

**Why the gun was a rainbow.** The generic rule's pick on every `Master_Gun` chain censused is `p_Diffuse`, the shared
detail atlas (`Weap_LauncherShotgunPistol_Comp` or `Weap_AssaultSubSniper_Comp`), whose red, green and blue are three
weapon classes' detail maps: drawn as colour it is the rainbow. That is a wrong pick, not the missing `Textures.tfc`:
the textures here decode from their resident mips (largest 64x64; 5 or 6 of 12 or 13 mips not available), so they are
small, not different.

**Evidence.** `ow-host --weapon-material-census` on six stand-in guns (Maliwan, Jakobs and Vladof pistols, Bandit
assault rifle, Hyperion SMG, Bandit shotgun) plus a Maliwan pistol with a fire elemental part and one with a rare
material part: every chain ends at `Common_Materials.Weapons.Master_Gun` through a manufacturer master; every drawn
fragment is slot 0 (the pistol gestalt has one slot 1 fragment of 59, not drawn by these parts); every material part's
instance holds a static permutation whose parameter set decodes with exact consumption; `p_WeapClassSelect` is B on
the pistols, R on the rifle, G on the SMG and shotgun, which agrees with the record's name table on all six; the fire
part's `p_EmissiveColor` is applied over the chain's. The pattern and decal texture address modes are read from the
textures' `AddressX` / `AddressY`.

**UNVERIFIED.** The whole paint reading (a structural reading of compiled shaders, never checked against the running
game); the slot-0-only rule as drawn (the native reading, not a live read); UV set 1 as the pattern and decal coordinate;
the per-pixel tangent frame from screen derivatives and the DirectX green convention; the environment lookup at the
reflection's tangent-space x and y with no per-object offset; the 0.4 factor against this host's light levels;
`TextureAddress` as UE3's public order; the emissive term's clamp and that `p_EmissiveScale` (1 on every chain seen) is
not in it; the chain's base `p_EmissiveColor` glowing on non-elemental guns. Not modelled: digistruct, the selection
tint, glow scale after shots, the ink on the gun. No real-game reference capture of these frames exists: "the host drew
this".
