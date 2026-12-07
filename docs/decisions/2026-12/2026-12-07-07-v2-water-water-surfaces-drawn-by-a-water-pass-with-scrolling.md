## 2026-12-07: V2-WATER: water surfaces drawn by a water pass with scrolling normals, cube or sky reflection, fresnel and depth fade

AI-assisted (Claude Code). BL2_MMO fork.

Lane V2-WATER of `docs/fork/VISUAL_PARITY_PLAN.md`. New module `crates/ow-host/src/water.rs` (with its tests), a
`TextureCube` face reader in `crates/ow-assets/src/texture.rs` (`texture_cube_faces`, `check_cube_faces`, three new
`AssetError` variants, tests), and small marked hooks in `render.rs` (the `water` field, its construction, the draw
closure's pipeline and group 3 for a water slot, the per-frame prepare, the upload's no-alpha skip not applied to a
water slot), `render/translucent.rs` (`SlotTranslucent::water`, the census label), `draw.rs` (a water slot with no
diffuse stays in the plan), `material.rs` (`MaterialLibrary::water`, the cube faces added to the library's textures,
the day-night drivers attached), `capture.rs` (the census), `args.rs` / `main.rs` (`--water-census`), `lib.rs`.

Tools: bl-sdk live reads and REA are not installed on this machine, and no real-game session was asked for; the
evidence is the installed packages read with this repository's readers (`--masters-census`, the new
`--water-census`), and the host's own tests.

### What the packages hold (the eight test maps)

- **No fluid surfaces or water volumes.** No `FluidSurfaceActor`, `FluidSurfaceComponent` or water volume export in
  any level of the eight maps. Exports whose class names `Water` or `Fluid`: `WillowGame.WillowWaterSMActor` only
  (Dam 14, Frost 5, Ice 3, Glacial 1, SouthernShelf 1; Sanctuary, Grass, Interlude none). Water is static meshes with
  translucent water materials.
- **Three water master families**, told apart by their parameter sets (cooked graphs keep only parameter
  expressions):
  - puddle (`Mat_SanctuaryWater` and its instances, `Mat_DamWaterPuddle`, `Mat_GlacierWater`): `Mask`,
    `p_WaterColorB`, a `TextureSampleParameterCube` `CubeMap`, `CubeLerpAlpha`, `Desaturation`, `wavescale`, `Speed`,
    `Opacity`, `DepthBias` behind static switch `DepthBiasSwitch` (off in every chain), cooked `Water_Nrm`;
  - open water (`Master_Water`: `Mati_GlacialWater_DNC` on Sanctuary, `Mati_DistantWater`, `Mati_IceWater_DNC`,
    `Mati_GrassShallowRiver`; `Master_WaterShallow`): `WaterA_NRM` sampled three times, `p_WaveScale`,
    `p_WaveSpeed`, `p_WaterFlowing`, `p_WaterDirection`, `s_DepthBiasScale`, `Opacity`, `p_DeepWaterColor`,
    `p_SkyColor`, a 2D `P_SimpleReflect`, `Transition_Track` / `Time_of_Day`, `p_HorizonShift`, `p_FogColor` /
    `p_FogOpacity` / `p_FogHeight`;
  - river (`Mat_RiverSmall`, `Mati_FallsTall*`): `p_WaterNormal` sampled twice, `p_RiverSpeed`, `p_TexCoordScale`,
    `WaveB_Intensity`, `p_ShadowColor`, `p_SpecColor`, `p_FoamColor_ReflScale`, 2D `P_SimpleReflect(Spec)`, foam.
- **Cube maps.** A cooked `TextureCube` reads as a tagged object whose `FacePosX` .. `FaceNegZ` tags each name a
  `Texture2D` export; the tag stream ends exactly at the export's end (0 trailing bytes on all three cubes:
  `Sanctuary_Cube`, `DamCubeMap_Tex`, `R2Tex_SnowTempCubeStatic`). Structural oracles: all six tags present and
  non-null and resolving to `Texture2D` exports; the six decoded faces share a format (PF_DXT1) and a square mip
  (256, 256, 128), with the top mip resident on every face here. The face order is UE3's public property list; the
  upload uses the D3D / wgpu layer order +X, -X, +Y, -Y, +Z, -Z.

### Counts

Plan water slots (start visibility) and instances, all drawn by the water pass: Sanctuary 3 / 47 (puddles 2 / 45,
open water 1 / 2), Dam 4 / 22 (river 2 / 20, open water 1 / 1, puddle 1 / 1), Grass 8 / 122 (river 4 / 117, open
water 4 / 5), Ice 2 / 3, Frost 1 / 15, Glacial, SouthernShelf, Interlude 0. Not drawn as water: `Mat_Whirlpool` (Dam,
no family's parameters, 0 placed instances) and Sanctuary's `Dmat_WaterTank_Burst_Decal` (a decal, counted only).
Frozen lakes and frozen waterfalls are opaque ice materials, not water. On Sanctuary the capture's translucency
census moves the open water (2 instances) from "translucent texture with no alpha, not drawn" to drawn, and the two
puddle slots from "colour with a mask texture" to "water pass"; normal maps decoded 3 of 3, cube maps 2 of 2 puddle
slots, fog parameters driven by the day-night Matinee 1 slot.

### The rules (every one a reading of names: UNVERIFIED)

1. Two normal-map samples scrolled at the speed parameter (texture units per second, the renderer's clock): opposite
   diagonals for still water, along V for a river or a flowing open water. Puddle: `wavescale` X / Y as world-space
   scales per uu, Z as the strength. Open water: `p_WaveScale` times the mesh UV (the census's spans: the planes'
   UVs run 0..1 or 0..2 over 11,000 to 1,500,000 uu, so this gives ripple periods of about 1,000 to 25,000 uu; read as
   a world scale it would give 13 uu on Dam), second layer at 0.37 of it (host choice). River: UV times
   `p_TexCoordScale`, second layer weighted by `WaveB_Intensity`.
2. Reflection: the material's cube sampled with the reflected view vector in world space (UE3 axes taken as the
   cube's, UNVERIFIED), desaturated by `Desaturation` / `p_ReflectDesat`; with no cube, the host sky's colour at the
   reflected direction's height. `P_SimpleReflect` (2D) is not sampled: its mapping is in the stripped graph.
3. Fresnel: Schlick with F0 = 0.02 (water, public optics; host choice). The reflection's weight goes from the
   material's weight at normal incidence (`CubeLerpAlpha`; a river's `p_FoamColor_ReflScale` W; else F0) to 1 at
   grazing; the alpha from the opacity toward 1 inside the mask.
4. Body: a puddle keeps lane V1-TRANSLUCENT's mask-and-colour source; open water `p_SkyColor` (else the host sky's
   horizon colour) times `p_DeepWaterColor` at `Opacity`; a river `p_ShadowColor` at full opacity. Lit by the host's
   sun-and-sky rule and the slot's baked light, plus a sun glint (power 256, host choice).
5. Depth fade: `s_DepthBiasScale` as UE3's public `DepthBiasedAlpha` bias scale, the alpha times
   `saturate(thickness / scale)`, thickness along the view ray to the opaque depth behind the surface (read in the
   translucent pass, whose depth attachment is read-only, as the decals read it). No puddle fades (switch off).
6. `p_FogColor` mixed in by `p_FogOpacity`, following lane V1-ANIM's day-night drivers where they exist (static 0 on
   every chain); `p_FogHeight` counted, not applied. The scene's height fog follows, as on every translucent draw.

Not ported: foam, `P_SimpleReflect`, the time-of-day strip on water, `p_WaterDirection`, the puddles' `DepthBias`,
refraction. The translucent pass's order is kept: a water instance is sorted and drawn in place; only its pipeline
and group 3 differ.

### Verified and not

- Verified: the census reads and counts above on the installed packages; the cube reader's oracles on the three
  cubes; synthetic tests of the families, each family's reading, the uniform layout, the cube reader and the face
  oracle, and the census flags. Captures of four Sanctuary views before and after under
  `local/visual/v2-water/` ("the host drew this"; no real-game reference was compared): pixels changed by more
  than 8 of 255 in `start_street` 9188, `town_square` 2155, `skyline` 19610, `overview` 0 (the puddles now show the
  town cube map's reflection; the open water lies under the overview's snow and fog).
- Checks: `cargo test --workspace --release --no-fail-fast`: 5169 passed, 4 failed (the known numeric-oracle
  failures), 75 ignored. Sanctuary bring-up: 0 failures (the process was killed for memory after bring-up, exit 137,
  the known limit).
- **UNVERIFIED:** every look and every name reading above; the cube's axis convention; the public UE3 definitions
  (DepthBiasedAlpha, fresnel) for BL2.
