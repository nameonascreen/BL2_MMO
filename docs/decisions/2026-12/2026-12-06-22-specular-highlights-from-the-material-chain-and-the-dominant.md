## 2026-12-06: Specular highlights from the material chain and the dominant light

AI-assisted (Claude Code). BL2_MMO fork.

Lane V1-SPEC of `docs/fork/VISUAL_PARITY_PLAN.md`. Changed: a new `crates/ow-host/src/material/specular.rs` (tests in
`material/specular/tests.rs`), and small hooks marked "Lane V1-SPEC" in `material.rs` (`MaterialLibrary::specular`,
read after the parameters), `material/params.rs` (`walk` made `pub(crate)`), `draw.rs` (`MaterialSlot::specular`),
`render.rs` (the shader's `Globals.camera`, so `GLOBALS_BYTES` grows to 160; the `Material`'s `spec` and `spec_flags`
vec4s, kept last, so `MATERIAL_BYTES` grows by 32; group 1 binding 7 the specular texture, binding 6 being lane
V1-EMISSIVE's; a world position at `VertexOut` location 11; `fs_main` adds the term), `anim/gpu.rs`, `anim/pawns.rs`
and `anim/pawns/look.rs` (the skin shader's mirror: section `spec`, binding 3, `Globals.camera` solved from the
view-projection), `capture.rs` (census lines), and a `specular` line in the test `MaterialSlot` and `SectionLook`
literals. No sensitive file was touched and no dependency was added. Where V1-EMISSIVE's two vec4s are merged first,
the integration re-chains `specular::SPEC_OFFSET` after them (`Material.spec` stays last).

Tools: bl-sdk live reads and REA are not installed on this machine, and no real-game session was asked for. The
evidence is the installed packages, read with this repository's readers, and the host's own captures.

### What is read and how it decides

For each material: the base's `SpecularColor` and `SpecularPower` inputs, walked as V1-PARAMS walks `DiffuseColor`;
the chain's specular-named parameters and the `sw_specular` static switch (V1-PARAMS's drawn-permutation values); the
cooked texture list; the lighting model and blend. In order:

1. None for the sky dome, `MLM_Unlit`, `MLM_NonDirectional` and `MLM_Custom`, additive and modulate blends (host
   choice), and `sw_specular` off.
2. By the graph: a `Multiply` chain over at most one texture sample and parameter or constant terms on
   `SpecularColor` gives the texture and colour; `SpecularPower` a scalar parameter or constant, else 15.
3. By name (UNVERIFIED): texture from the specular channel (`p_specular`, `specular`, `tex_spec`), else a sole
   unnamed sample or sole cooked `Texture2D` ending `_Spec`/`_Specular`; colour from `p_SpecColor_SpecPow` RGB (else
   `p_SpecColor`, `SpecColor`); power from `p_SpecColor_SpecPow` A when in 1..512, else `Spec_Power`, else 15.

An input that names no expression is **not** taken as unconnected. On Sanctuary an input's link survives only to a
parameter node: `Master_WorldTranslucent`'s `SpecularColor` names its `sw_specular` switch, while `Master_World`'s
`DiffuseColor` walk ends at a switch whose texture-sample input, itself a parameter, is gone. `Master_World` names no
expression on `SpecularColor` yet carries `sw_specular` and `p_SpecColor_SpecPow`, so its input is read as wired to a
stripped node. A first version that took "names no expression while `DiffuseColor` is wired" as UE3's black default
removed the specular from every `sw_specular`-on chain; it was dropped for this reason.

The `_S` ending was considered and not taken: no Sanctuary cooked list holds a texture ending `_S` (or `_Spec`).

### Drawn

Blinn-Phong from the dominant directional light: `colour x mask x sun x shadow visibility x max(N.H, 0)^power` where
`N.L > 0`, `N` the normal-mapped normal, times the exposure, added after the diffuse. Light-mapped surfaces take the
dominant light's direction and its shadow map's visibility (UE3 keeps the dominant light out of the light map with its
own shadow map); the light map's baked light gives none, as the host's light-map fit reads no direction. The sky light
gives none (public UE3: a non-directional term). The skin shader adds the same term from the sun, with the section's
specular texture and no shadow. The terrain pass is not mirrored: 0 of Sanctuary's 31 terrain layers name a material
with specular (counted by the capture). UE3's `MLM_Phong` is a reflection-vector Phong; Blinn-Phong at the same power
has a wider lobe (open item).

### Sanctuary census (`--capture`, Sanctuary_P)

- 418 materials, 71 with specular: 1 by the graph (`Mati_Swaying_Chains`: `SpecularColor` is the `Tex_Spec` sample,
  power 15), 70 by name, all from `p_SpecColor_SpecPow` with no texture (68 with its A as the power, 2 out of range at
  15). Powers drawn: 15 (42), 20 (7), 25 (5), others 1 to 100.
- None: `sw_specular` off 148, no specular name 156, `MLM_Unlit` 38, `MLM_NonDirectional` 2, black colour 2, sky 1.
- `p_SpecColor_SpecPow` is in 219 chains; its most common value, the base default, is `[1, 1, 1, 15]` (177): A equals
  UE3's default `SpecularPower`, which supports, without proving, the reading of A as the power.
- Upload: 359 plan slots; 1 drawn with a specular texture, 67 with the colour alone, 291 without.
- Bring-up and captures: see the lane's report. Before and after captures are under ignored `local/visual/v1-spec/`.

### What is UNVERIFIED

- Every name mapping (`p_SpecColor_SpecPow` RGB colour and A power, `sw_specular`, the other names), and that
  `Master_World`'s `SpecularColor` is wired at all. Its mask, if it has one, is in the stripped graph: its 67 slots
  highlight their whole surface in white.
- UE3 behaviour relied on: default power 15, no specular for `MLM_NonDirectional` and the sky light, the dominant
  light outside the light map.
- The lobe shape (Blinn-Phong here) and the look as a whole: no real-game comparison was made.
