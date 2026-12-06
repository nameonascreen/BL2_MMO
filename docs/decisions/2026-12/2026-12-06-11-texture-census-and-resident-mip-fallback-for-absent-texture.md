## 2026-12-06: Texture census and resident-mip fallback for absent texture caches

AI-assisted (Claude Code). BL2_MMO fork.

Lane V0-TEXFMT of `docs/fork/VISUAL_PARITY_PLAN.md`. Changed: `crates/ow-assets/src/texture.rs` (a reader option and
a format peek), `crates/ow-assets/src/scene.rs` and `crates/ow-host/src/material.rs` (the two decode paths the
renderer uses take the option), a new `crates/ow-host/src/texture_census.rs` (`ow-host --texture-census`), and small
marked hooks in `args.rs`, `main.rs`, `lib.rs`, `render.rs` (one counter) and `capture.rs` (that counter printed).
No sensitive file (`crates/ow-package/`, `crates/ow-container/`) was touched.

Tools: bl-sdk live reads and REA are not installed on this machine, and no real-game session was asked for. The
evidence is the installed packages, read with this repository's readers, and the host's own runs. No layout was
re-derived: the mip records, tags and TFC reads are the existing reader's (rule 4).

### Why 247 candidate textures failed on Sanctuary

`ow-host --texture-census Sanctuary_P` decodes every texture the scene and its material library name through the
renderer's own decode path and gives each failure its reason. Before this change every one of the 247 draw-plan
candidates that failed (the number `--capture` printed, "206 textures (247 failed), 311 materials grey") failed with
"cannot open texture cache": its top mips are streamed from `Textures.tfc` (236 candidates) or `CharTextures.tfc`
(11), and this machine's copy of the install holds only `Lighting.tfc` and `Lighting_physx.tfc` in
`CookedPCConsole`. The strict reader (the C++ importer's behaviour) fails the whole texture on the first mip it cannot
read, although the lower mips are stored inline in the package.

No other cause was found on the three maps censused:

- **Pixel formats.** Only PF_DXT1, PF_DXT5, PF_A8R8G8B8 and PF_G8 occur among the `Texture2D` and lighting textures of
  Sanctuary_P, Glacial_P and Frost_P, and all four were already decoded (DXT1/DXT5 from the public S3TC block format,
  as before). No new format decoder was needed, so none was added.
- **TFC reads.** Every lighting texture (201 on Sanctuary_P, 205 on Glacial_P, 358 on Frost_P; DXT1 light maps and G8
  shadow maps) decodes at its top mip, and 76, 82 and 198 of them read that top mip from `Lighting.tfc`, so the TFC
  path itself reads wherever the cache file is present. No material texture on these maps has its top mip in
  `Lighting.tfc`.
- **Bulk flags, missing mips.** No texture failed on an unknown bulk flag, a decoded-size mismatch or a missing mip.
- **Classes.** 3 (Sanctuary_P), 2 (Glacial_P) and 4 (Frost_P) `TextureCube` objects are named by materials; none is a
  draw-plan candidate. They stay "a texture class ow-assets does not read".

### The rule

`ow_assets::texture::read_texture_with(.., Missing::Skip)` leaves out a streamed mip whose cache bytes cannot be had
(the cache name refused, the file absent, the range outside it, the read failing, too large), lists it with its
reason in `TextureAsset::unavailable`, and keeps the mips it could read. A payload that was had and does not decode
still fails the texture (that would mean a misread layout), and a texture with no readable mip still fails with "no
resident texture mip". `read_texture` and `read_lighting_texture` keep the strict C++ behaviour (`Missing::Fail`), so
`ow-package --texture` is unchanged. `Scene::decode_texture` and `ow-host`'s `material::decode_texture` use
`Missing::Skip`, so the renderer draws a texture whose top mips are absent from its largest resident mip.

That the game itself draws from the resident mips until the streamed ones arrive is the usual UE3 streaming design
and is **UNVERIFIED** here as to the game's own choice of mip; on an install with all caches present the fallback does
not trigger and the top mip is read as before.

### Census after the change (this machine's install copy)

Columns: decoded at the top mip / at a lower mip only / failed, for every named texture and (after `|`) for the
draw-plan candidates.

| Map | Named | Top | Lower | Failed | Candidates: top / lower / failed | Lighting: top / failed |
|---|---|---|---|---|---|---|
| Sanctuary_P | 433 | 27 | 403 | 3 (cubes) | 8 / 247 / 0 | 201 / 0 |
| Glacial_P | 284 | 21 | 261 | 2 (cubes) | 4 / 124 / 0 | 205 / 0 |
| Frost_P | 406 | 25 | 377 | 4 (cubes) | 5 / 198 / 0 | 358 / 0 |

Every "lower" row's reason is "streamed top mip(s) from Textures.tfc / CharTextures.tfc: cannot open texture cache";
on Sanctuary_P they lose 1 to 5 top mips. Before the change the 247 Sanctuary candidates counted as failed.

`ow-host --capture tools/visual/views_sanctuary.toml` on Sanctuary_P (llvmpipe), upload line before: "206 textures
(247 failed), 311 materials grey"; after: "451 textures (0 failed, 245 from a lower mip), 0 materials grey". The
headless world bring-up still reports 0 "world bring-up failure" lines.

### What is verified and what is not

- Verified (host): the census numbers above, the upload counts of `--capture`, synthetic unit tests of the option
  (`a_missing_cache_leaves_the_streamed_mips_out_when_asked`, `the_format_tag_reads_without_decoding`) and of the
  census table.
- Not verified here: full-resolution decode of the material textures, which needs `Textures.tfc` and
  `CharTextures.tfc`; nothing in this change touches the read of a present cache, which the lighting textures
  exercise. **UNVERIFIED** against the game: which mip the game shows, and how any of these textures look.
- Open: a `TextureCube` reader (no consumer in the renderer yet).
