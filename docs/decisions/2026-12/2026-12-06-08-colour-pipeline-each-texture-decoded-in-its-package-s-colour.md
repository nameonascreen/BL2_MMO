## 2026-12-06: Colour pipeline: each texture decoded in its package's colour space, one output encode

AI-assisted (Claude Code). BL2_MMO fork.

Lane V0-COLOUR of `docs/fork/VISUAL_PARITY_PLAN.md`. New module `crates/ow-host/src/colour.rs`, with small marked
hooks in `render.rs` (shader prelude, vertex-light decode, output encode, per-texture upload space, clear colour,
census, staging flush), `main.rs` (one census line), `lightmap.rs` (a doc note) and `ow-assets/src/texture.rs`
(three more tags read in the existing tag walk).

Tools: bl-sdk live reads and REA are not installed on this machine, and no real-game session was asked for; the
evidence is the installed packages, read with this repository's readers (`ow-package --properties`, the definition
store), and the host's own drawn tests.

### What the packages say

A census of the texture exports in Sanctuary's ten level files (`ow-package --properties-batch`, kept under ignored
`/tmp`, not in the tree) shows which colour tags they serialize:

- 136 of 136 `LightMapTexture2D`: no `SRGB` tag. The class has no class object or default object in any package (an
  intrinsic class); its exports read as a `Texture2D`'s plus one word.
- 65 of 65 `ShadowMapTexture2D` and 31 of 31 `TerrainWeightMapTexture`: `SRGB` False.
- `Texture2D`: most carry no `SRGB` tag; `SRGB` False on the `_Nrm` normal maps (`TC_Normalmap`), most `_Comp`
  masks and the UI textures; 4 `TC_Normalmap` and 1 `TC_NormalmapAlpha` textures carry no `SRGB` tag.
- `Engine.upk`: `Default__Texture` sets `SRGB` True; `Default__Texture2D`, `Default__ShadowMapTexture2D` and
  `Default__TerrainWeightMapTexture` do not set it, so they inherit True.

### The rule (`colour::decode_space`)

1. A vector `CompressionSettings` (`TC_Normalmap`, `TC_NormalmapAlpha`, `TC_NormalmapUncompressed`,
   `TC_NormalmapBC5`, `TC_Displacementmap`, `TC_VectorDisplacementmap`) decodes linear. **UNVERIFIED**: public UE3
   behaviour; it decides only the 5 normal maps above, none of which the host samples yet.
2. Else the texture's own `SRGB` tag.
3. Else the class default: True for every class the host reads. For `LightMapTexture2D` that is an inheritance
   from `Texture`, **UNVERIFIED** (a native constructor could set another value; not read).

Per-vertex light map samples are decoded in the texture light maps' space (sRGB). **UNVERIFIED**: no package flag
covers vertex data.

The shader works in linear colour. On an sRGB target the hardware encodes; on a plain 8-bit target the shader now
applies the sRGB curve itself and the clear colour is encoded the same way (before, a plain target received linear
values as is). Blending on a plain target works on encoded values (an approximation).

Light map coefficient scales, the atlas UV scale and bias, and the shadow maps' `CoordinateScale` and
`CoordinateBias` were already applied as stored (lane H9); no other scale or bias is serialized. Light colours were
already linear (`lighting::linear_color`, UNVERIFIED for BL2).

### What changed in what the host draws

- Texture light maps: uploaded linear before, sRGB now (the indirect light of a mid texel drops from 0.50 to 0.22
  linear before its scale).
- Per-vertex light maps: decoded as sRGB now.
- The sky's `Clouds_01`: linear before (the retired UE5 host's sky record chose "linear data", itself UNVERIFIED),
  sRGB now, as its package says; cloud coverage is thinner.
- A diffuse candidate whose package says `SRGB` False is now uploaded linear.
- Diffuse textures with no tag stay sRGB and shadow maps stay linear, now because their packages say so.
- One texture is uploaded once, in one space (the upload cache was keyed by path and requested space).
- `render.rs` submits after every 256 MiB of staged texture bytes, so wgpu can free the staging copies during the
  upload instead of keeping every one until the first frame. Not a colour rule; it was needed to take the captures
  on this machine's software adapter.

### Evidence

- Tests on invented packages through the real readers (`colour::tests`): the tags as serialized, each class's
  decode space and role (diffuse, emissive or other colour, mask or data, normal maps with and without the tag, a
  vector compression over an explicit True, light maps, shadow maps, weight maps), the census, the curves, the output
  transform for sRGB and plain targets.
- Drawn test (`a_textures_space_and_the_target_give_one_encode`, ignored by default, run on lavapipe here): an sRGB
  texture of byte 128 comes back as 128 and an `SRGB` False one as 188, on RGBA and BGRA targets, sRGB or plain; a
  per-vertex sample of 128 comes back as 128.
- Installed test (`class_defaults_match_the_installed_engine_package`, ignored by default, run here): the definition
  store's class defaults for `Engine.Texture2D`, `Engine.ShadowMapTexture2D` and `Engine.TerrainWeightMapTexture`
  read `SRGB` True, and no package defines `Engine.LightMapTexture2D`.
- `render::tests::light_maps_and_shadow_maps_light_the_surface_as_the_fit_says`: expectations moved for sRGB light
  maps (128 at scale 1 instead of 188; 92 at scale 0.5 instead of 137; vertex red 128 instead of 188).
- Host capture of Sanctuary's start view (viewer mode, 1280x720, kept under ignored `local/visual/v0-colour/`):
  pixels with luma of 240 or more go from 13.5% to 3.9% of the frame, luma of 16 or less from 0.9% to 1.0%; mean luma
  162.5 to 140.2. Upload census: 144 textures decoded sRGB, 62 linear (136 light maps, 62 shadow maps, 8 other sRGB).
  This is what the host drew, not a comparison with the game: no real-game reference capture exists yet (lane
  V0-DIFF).

### Not done here

- Pawn and first-person arm shaders (`anim/`) write linear colour without an encode on a plain target; the window
  and captures use sRGB targets, where they are right.
- How the game combines the light map coefficients, its exposure and any tonemap or grading stay as before
  (UNVERIFIED; lanes V3 and V5).
