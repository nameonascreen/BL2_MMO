## 2026-12-04: GFx to SWF converter ported to Rust in ow-ui

AI-assisted (Claude Code). BL2_MMO fork (not upstream ReBased).

- **What:** `crates/ow-ui/src/gfx.rs` ports `tools/gfx_to_swf.py` and `tools/gfx_compacted_font.py` to Rust, in
  memory: a movie's decompressed tag stream in, `FWS` SWF bytes out, with images and converted font libraries asked of
  the caller (`gfx::Sources`). It is the first step of showing the game's own menus in the Rust host under Ruffle
  (maintainer, chat, 2026-12-04): the host will convert the player's own movies at start-up, so no converted movie is
  written into the repository or shipped.
- **Layouts:** unchanged from decision 2026-09-26 and the two Python modules' notes (external images and packed
  atlases, sub-images, compacted fonts, `$File.Section.Key` translation, font-only import inlining). The atlas marker
  and edge-word bit 0 stay **UNVERIFIED** as before; a glyph using bit 0 is still emitted empty and counted.
- **One difference by design:** DefineBitsLossless2 pixels are written as zlib stored blocks instead of level-9
  compression (the SWF lives only in memory), so `ow-ui` needs no compression crate.
- **Verified:** the five front-end movies (`UI_FontsEn.FontsEn`, `SharedComponents.ConsoleComponents`,
  `SharedWillowFrontEnd`, `UI_Frontend_Legal.FrontEnd_Legal`, `UI_FrontEnd_TitleMenusClik.TitleMenusClik`) convert to
  output identical to the Python converter's, tag for tag (image pixels compared after decompression), with a local
  harness (`crates/ow-ui/examples/gfx_parity.rs`, data under ignored `local/`). 15 synthetic tests in
  `crates/ow-ui/src/gfx_tests.rs`. **Not verified:** nothing here was checked in the running game; that the converted
  movies behave like Scaleform's is Ruffle's question, not this port's.
