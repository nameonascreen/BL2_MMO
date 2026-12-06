## 2026-12-06: Normal maps from the material chain and the meshes' packed tangents

AI-assisted (Claude Code). BL2_MMO fork.

Lane V1-NORMAL of `docs/fork/VISUAL_PARITY_PLAN.md`. New module `crates/ow-host/src/material/normal.rs` (with its
tests), small marked hooks in `render.rs` (shader, material bind group binding 5, vertex buffer 3), `draw.rs`
(`channel_candidates`, the `DrawPlan::normals` field), `material.rs` (module declaration, two helpers made
crate-visible), `capture.rs` and `texture_census.rs` (one report each), `terrain/layers.rs` (one line, the shared
vertex attribute), and `ow-assets/src/mesh.rs` (the two packed words before a vertex's UVs are now kept as stored).

Tools: bl-sdk live reads and REA are not installed on this machine, and no real-game session was asked for; the
evidence is the installed Sanctuary packages read with this repository's readers, and the host's own tests.

### What the packages say (Sanctuary, `ow-host --texture-census Sanctuary_P`)

- Slots of the draw plan: 366. Normal by parameter name (`p_normal`, `normal`, `p_nrm`, `nrm`, `normalmap`): 231;
  by the cooked-list rule below: 13; by the unnamed-sample rule: 0; none: 122.
- Distinct normal textures those slots name: 19. 17 are PF_DXT1 `TC_Normalmap` (`SRGB` False); 1 is PF_DXT5
  `TC_NormalmapAlpha` (`Common_Textures.Stub.StubFlat_Nrm`, its red channel not constant, so not the swizzled form);
  1 is PF_DXT1 with no `CompressionSettings` or `SRGB` tag (`FX_GOR_Textures.Textures.Tex_Gore_256_Nrm`, uploaded
  linear anyway and counted). No swizzled DXT5 (X in alpha) and no two-channel BC5 or V8U8 texture is named; the
  host handles the swizzled form by a data test and would count a BC5 one as undecodable (`ow-assets` reads PF_DXT1,
  PF_DXT5, PF_A8R8G8B8 and PF_G8 only). 18 of the 19 decode from a lower resident mip here (no `Textures.tfc` on
  this machine).
- Mesh vertices: each static mesh vertex stores two 4-byte packed normals before its UVs. The C++ reader skipped the
  first and unpacked the second as the normal (TangentZ). Over the 418 plan meshes' 202,662 LOD 0 vertices:
  - the second word's fourth byte is 255 at 142,672 vertices and 0 at 59,990, nothing else;
  - the first word's fourth byte is 128 at 199,356 and 127 at 3,306 (zero when unpacked: unused);
  - the first word, unpacked, is perpendicular to the second (|cos| < 0.05) at 202,234 vertices, oblique at none,
    and one of the two has length under 0.5 at 428.

  These are the structural oracles for reading the first word as TangentX and the second word's fourth byte as the
  sign of the binormal, `TangentY = cross(TangentZ, TangentX) * sign` (the public UE3 `FPackedNormal` convention).
  The fit holds on every non-degenerate vertex; it is **UNVERIFIED** as BL2's own meaning.

### The rules

1. **Which texture.** The chain's normal-channel parameters through the tool's channel loop (the same dict and
   ranking as the diffuse); with no normal name, a sole unnamed sample parameter whose texture ends in `_Nrm` or
   `_Normal`; else the cooked list's sole `Texture2D` so named. Rules 2 and 3 are this lane's analogues of the tool's
   diffuse inferences (`prepare_level.py` takes normals only from names and inspected fallbacks): **UNVERIFIED** that
   the stripped graphs wire those textures to the normal input. Sky and unlit slots take none. A candidate that does
   not decode, or decodes to PF_G8, is skipped for the next.
2. **Decode.** Uploaded linear whatever the tags (lane V0-COLOUR's vector-compression rule). X and Y are
   `texel * 2 - 1` of red and green (alpha and green for the swizzled DXT5 form); Z is rebuilt as
   `sqrt(max(1 - x^2 - y^2, 0))`. Rebuilding Z rather than reading blue is a host choice, **UNVERIFIED** for BL2's
   DXT1 normal maps.
3. **Tangent basis.** Vertex buffer 3 holds TangentX's three bytes and the sign byte per vertex (`Unorm8x4`). Meshes
   with no packed tangents (10 on Sanctuary: the terrain and BSP meshes) get tangents derived per triangle from their
   first UV set (a host choice). The vertex shader takes TangentY in mesh space, then carries both through the model
   matrix's 3x3; the fragment shader removes their components along the normal and perturbs before the sun and sky
   terms. A back face flips only the normal. The green channel is read along +TangentY: **UNVERIFIED** (DirectX or
   OpenGL convention not checked against the game).
4. **To fit the vertex attribute limit** (16, all used), the UV set and the light-map UV set, adjacent in the vertex
   buffer, are now read as one `Float32x4` attribute (same bytes); location 10 holds the tangent.

### What is not done

- Texture light maps are applied as before (the host's fit reads no direction), so on light-mapped surfaces only the
  sun term shows the normal map.
- The terrain pass (`fs_terrain`) blends diffuse layer arrays and binds no normal textures: it is not perturbed
  (noted, not mirrored). The scene shader's terrain fallback slot would be.
- Pawns (their own pipeline) are not normal-mapped.

### Checks

- Tests on invented values: the source rules, packed tangents and their oracle counts, byte packing, derived
  tangents (UV-aligned quad, flipped V, degenerate UVs), the form test (A8R8G8B8, DXT1, swizzled and plain DXT5,
  G8), the uniform slot; and a drawn test (software adapter, `#[ignore]`d in the ordinary run) that a normal map
  tilted along the tangent brightens or darkens the sun term as expected and a zero tilt leaves it as drawn flat.
- Headless Sanctuary captures before and after are in ignored `local/visual/v1-normal/`. "The host drew this":
  no real-game reference was compared.
