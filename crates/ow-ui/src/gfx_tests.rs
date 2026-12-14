//! Synthetic fixtures only (rule 9): every byte here is invented.

use super::*;

fn tag(code: u16, body: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    write_tag(&mut out, code, body);
    out
}

/// A movie body: a 1-bit-wide frame rect (one byte: nbits 0 -> 5 bits, padded), frame rate and count, then `tags`.
fn body(tags: &[Vec<u8>]) -> Vec<u8> {
    let mut b = vec![0x00, 0x00, 0x18, 0x01, 0x00];
    for t in tags {
        b.extend_from_slice(t);
    }
    b.extend(tag(0, &[]));
    b
}

struct NoSources;
impl Sources for NoSources {
    fn image(&mut self, _: &ExternalImage) -> Option<Rgba> {
        None
    }
    fn library_fonts(&mut self, _: &str) -> Option<BTreeMap<String, Vec<u8>>> {
        None
    }
}

#[test]
fn tags_round_trip_short_and_long() {
    let long = vec![7u8; 100];
    let mut stream = tag(9, &[1, 2, 3]);
    stream.extend(tag(26, &long));
    stream.extend(tag(0, &[]));
    let tags = read_tags(&stream, 0, stream.len()).unwrap();
    assert_eq!(tags.len(), 3);
    assert_eq!(tags[0], (9, &[1u8, 2, 3][..]));
    assert_eq!(tags[1].1.len(), 100);
}

#[test]
fn a_tag_past_the_end_is_an_error() {
    let mut stream = tag(9, &[1, 2, 3]);
    stream.truncate(4);
    assert!(read_tags(&stream, 0, stream.len()).is_err());
}

#[test]
fn zlib_stored_has_header_blocks_and_adler() {
    let z = zlib_stored(b"abc");
    assert_eq!(&z[..2], &[0x78, 0x01]);
    assert_eq!(&z[2..7], &[1, 3, 0, 0xFC, 0xFF]);
    assert_eq!(&z[7..10], b"abc");
    // adler32("abc") = 0x024d0127
    assert_eq!(&z[10..], &[0x02, 0x4d, 0x01, 0x27]);
}

#[test]
fn scaleform_tags_are_dropped_and_counted_and_others_kept() {
    let b = body(&[tag(1000, &[0; 4]), tag(9, &[1, 2, 3])]);
    let (swf, report) = convert(8, &b, &BTreeMap::new(), &mut NoSources).unwrap();
    assert_eq!(&swf[..4], b"FWS\x08");
    assert_eq!(u32::from_le_bytes([swf[4], swf[5], swf[6], swf[7]]) as usize, swf.len());
    assert_eq!(report.dropped.get(&1000), Some(&1));
    let tags = read_tags(&swf[8..], header_end(&swf[8..]).unwrap(), swf.len() - 8).unwrap();
    assert_eq!(tags.iter().map(|t| t.0).collect::<Vec<_>>(), vec![9, 0]);
}

fn external(id: u32, w: u16, h: u16, file: &str) -> Vec<u8> {
    let mut b = id.to_le_bytes().to_vec();
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&w.to_le_bytes());
    b.extend_from_slice(&h.to_le_bytes());
    b.push(0);
    b.push(file.len() as u8);
    b.extend_from_slice(file.as_bytes());
    b
}

struct OneImage;
impl Sources for OneImage {
    fn image(&mut self, i: &ExternalImage) -> Option<Rgba> {
        (i.stem() == "Pic").then(|| Rgba { width: 4, height: 4, pixels: [200u8, 100, 50, 255].repeat(16) })
    }
    fn library_fonts(&mut self, _: &str) -> Option<BTreeMap<String, Vec<u8>>> {
        None
    }
}

#[test]
fn an_external_image_becomes_lossless2_cropped_and_premultiplied() {
    let b = body(&[tag(EXTERNAL_IMAGE2, &external(5, 2, 3, "dir\\Pic.tga"))]);
    let (swf, report) = convert(8, &b, &BTreeMap::new(), &mut OneImage).unwrap();
    assert!(report.images[0].1);
    let tags = read_tags(&swf[8..], header_end(&swf[8..]).unwrap(), swf.len() - 8).unwrap();
    let (code, l) = tags[0];
    assert_eq!(code, BITS_LOSSLESS2);
    assert_eq!(&l[..7], &[5, 0, 5, 2, 0, 3, 0]);
    // first stored block's data: A, R, G, B (alpha 255 leaves the colour as it is)
    assert_eq!(&l[7 + 7..7 + 11], &[255, 200, 100, 50]);
}

#[test]
fn an_atlas_feeds_sub_images_only() {
    let mut atlas = external(0, 4, 4, "Pic.png");
    atlas[0..4].copy_from_slice(&[1, 0, 9, 0]); // atlas index 1 with the marker
    let mut sub = Vec::new();
    for v in [7u16, 1, 1, 1, 3, 2] {
        sub.extend_from_slice(&v.to_le_bytes());
    }
    let b = body(&[tag(EXTERNAL_IMAGE2, &atlas), tag(SUB_IMAGE, &sub)]);
    let (swf, report) = convert(8, &b, &BTreeMap::new(), &mut OneImage).unwrap();
    assert_eq!(report.sub_images, 1);
    let tags = read_tags(&swf[8..], header_end(&swf[8..]).unwrap(), swf.len() - 8).unwrap();
    assert_eq!(tags.len(), 2);
    assert_eq!(&tags[0].1[..7], &[7, 0, 5, 2, 0, 1, 0]);
}

#[test]
fn a_sub_image_of_an_unknown_atlas_is_an_error() {
    let mut sub = Vec::new();
    for v in [7u16, 3, 0, 0, 1, 1] {
        sub.extend_from_slice(&v.to_le_bytes());
    }
    assert!(convert(8, &body(&[tag(SUB_IMAGE, &sub)]), &BTreeMap::new(), &mut NoSources).is_err());
}

fn table() -> BTreeMap<String, String> {
    load_localization(&[
        ("Menu".into(), b"[Title]\nStart=\"Press Any Key\"\n; Skip=no\n".to_vec()),
        ("PatchedMenu".into(), b"[Title]\nQuit=Leave\n".to_vec()),
    ])
}

#[test]
fn localization_reads_sections_quotes_and_patched_files() {
    let t = table();
    assert_eq!(t.get("menu.title.start").map(String::as_str), Some("Press Any Key"));
    assert_eq!(t.get("menu.title.quit").map(String::as_str), Some("Leave"));
    assert!(!t.contains_key("menu.title.skip"));
    // Lane V7-OPTIONS: a patch file's keys are also under its own name.
    assert_eq!(t.get("patchedmenu.title.quit").map(String::as_str), Some("Leave"));
    let mut utf16 = vec![0xFF, 0xFE];
    for u in "[S]\nK=Vé\n".encode_utf16() {
        utf16.extend_from_slice(&u.to_le_bytes());
    }
    let t2 = load_localization(&[("F".into(), utf16)]);
    assert_eq!(t2.get("f.s.k").map(String::as_str), Some("Vé"));
}

#[test]
fn tokens_in_push_strings_translate_and_jumps_are_re_measured() {
    // Push "$Menu.Title.Start"; Jump +1 over one byte action (0x07 Stop); End.
    let s = b"$Menu.Title.Start";
    let mut push = vec![0u8];
    push.extend_from_slice(s);
    push.push(0);
    let mut code = vec![0x96];
    code.extend_from_slice(&(push.len() as u16).to_le_bytes());
    code.extend_from_slice(&push);
    code.extend_from_slice(&[0x99, 2, 0, 1, 0, 0x07, 0x06, 0x00]);
    let mut counts = TextCounts::default();
    let out = localize_actions(&code, &table(), &mut counts);
    assert_eq!(counts.translated, 1);
    let new_len = u16::from_le_bytes([out[1], out[2]]) as usize;
    assert_eq!(&out[4..4 + 13], b"Press Any Key");
    let jump = 3 + new_len;
    assert_eq!(&out[jump..jump + 5], &[0x99, 2, 0, 1, 0]);
}

#[test]
fn a_jump_into_the_middle_of_an_action_leaves_the_stream_alone() {
    let s = b"$Menu.Title.Start";
    let mut push = vec![0u8];
    push.extend_from_slice(s);
    push.push(0);
    let mut code = vec![0x96];
    code.extend_from_slice(&(push.len() as u16).to_le_bytes());
    code.extend_from_slice(&push);
    code.extend_from_slice(&[0x99, 2, 0, 2, 0, 0x96, 1, 0, 2, 0x00]);
    let mut counts = TextCounts::default();
    assert_eq!(localize_actions(&code, &table(), &mut counts), code);
    assert_eq!(counts.script_skipped, 1);
}

#[test]
fn aliases_come_from_sample_texts() {
    let text = b"\0\0<p>$Body = My Font</p>\0";
    let tags = vec![(EDIT_TEXT, &text[..])];
    let a = font_aliases(&tags);
    assert_eq!(a.get("My Font"), Some(&vec!["$Body".to_string()]));
}

/// A compacted font: one glyph 'A' with one contour of a horizontal line (kind 0, 12 bits) of +3.
fn compacted() -> Vec<u8> {
    let mut t = 9u16.to_le_bytes().to_vec();
    t.extend_from_slice(b"Fnt\0");
    let base_after_name = t.len();
    // flags, nominal, ascent, descent, leading, count, size
    for v in [0u16, 256, 10, 2] {
        t.extend_from_slice(&v.to_le_bytes());
    }
    t.extend_from_slice(&(-1i16).to_le_bytes());
    t.extend_from_slice(&1u32.to_le_bytes());
    // glyph data: bounds 0,0,3,0 (si15 one byte each: v<<1), contours 1, move 0,0, edge word (1 edge)<<2, edge
    let glyph = [0u8, 0, 6, 0, 2, 0, 0, 4 << 1, 0x30, 0x00];
    t.extend_from_slice(&(glyph.len() as u32).to_le_bytes());
    let data_at = t.len();
    t.extend_from_slice(&glyph);
    assert_eq!(data_at, base_after_name + 18);
    t.extend_from_slice(&u16::from(b'A').to_le_bytes());
    t.extend_from_slice(&5u16.to_le_bytes());
    t.extend_from_slice(&((data_at - 2) as u32).to_le_bytes());
    t
}

#[test]
fn a_compacted_font_decodes_and_re_encodes() {
    let f = decode_compacted_font(&compacted()).unwrap();
    assert_eq!((f.id, f.name.as_str(), f.ascent, f.descent, f.leading), (9, "Fnt", 10, 2, -1));
    assert_eq!(f.glyphs.len(), 1);
    assert_eq!(f.glyphs[0].contours, vec![(0, 0, vec![Edge::Line(3, 0)])]);
    assert_eq!(f.glyphs[0].bounds, (0, 0, 3, 0));
    let d = define_font3(&f);
    assert_eq!(&d[..4], &[9, 0, 0x8C, 1]);
    assert_eq!(&d[4..8], b"\x03Fnt");
    assert_eq!(u16::from_le_bytes([d[8], d[9]]), 1);
}

#[test]
fn edge_word_bit_zero_is_skipped_not_guessed() {
    let mut t = compacted();
    let n = t.len();
    // the edge word byte (8 with bit 0 set means a two-byte ui15; use a one-byte word with bit 0: 0b1)
    let word_at = n - 8 - 3;
    t[word_at] = 0x01 << 1 | 0; // keep a valid one-byte ui15 ...
    t[word_at] = 0b0000_0010; // ui15 value 1: bit 0 of the value set
    let f = decode_compacted_font(&t).unwrap();
    assert_eq!(f.skipped, vec![u16::from(b'A')]);
    assert!(f.glyphs[0].contours.is_empty());
}

struct FontLib;
impl Sources for FontLib {
    fn image(&mut self, _: &ExternalImage) -> Option<Rgba> {
        None
    }
    fn library_fonts(&mut self, url: &str) -> Option<BTreeMap<String, Vec<u8>>> {
        (url == "../lib.swf").then(|| BTreeMap::from([("$Body".to_string(), vec![1, 0, 0xAA, 0xBB])]))
    }
}

#[test]
fn a_font_only_import_is_inlined_with_its_name_exported() {
    let mut imp = b"..\\lib.swf\0".to_vec();
    imp.extend_from_slice(&[1, 0]);
    imp.extend_from_slice(&1u16.to_le_bytes());
    imp.extend_from_slice(&4u16.to_le_bytes());
    imp.extend_from_slice(b"$Body\0");
    let (swf, report) = convert(8, &body(&[tag(IMPORT_ASSETS2, &imp)]), &BTreeMap::new(), &mut FontLib).unwrap();
    assert_eq!(report.inlined_fonts, vec![(4, "$Body".to_string(), "../lib.swf".to_string())]);
    let tags = read_tags(&swf[8..], header_end(&swf[8..]).unwrap(), swf.len() - 8).unwrap();
    assert_eq!(tags[0], (DEFINE_FONT3, &[4u8, 0, 0xAA, 0xBB][..]));
    assert_eq!(tags[1].0, EXPORT_ASSETS);
}

#[test]
fn an_import_the_caller_cannot_supply_is_kept_with_slashes() {
    let mut imp = b"a\\b.swf\0".to_vec();
    imp.extend_from_slice(&1u16.to_le_bytes());
    imp.extend_from_slice(&4u16.to_le_bytes());
    imp.extend_from_slice(b"X\0");
    let (swf, _) = convert(8, &body(&[tag(IMPORT_ASSETS, &imp)]), &BTreeMap::new(), &mut NoSources).unwrap();
    let tags = read_tags(&swf[8..], header_end(&swf[8..]).unwrap(), swf.len() - 8).unwrap();
    assert!(tags[0].1.starts_with(b"a/b.swf\0"));
}

#[test]
fn markup_resolves_aliases_strings_and_nested_aliases() {
    let aliases = BTreeMap::from([
        ("Accept".to_string(), "<Strings:Menu.Keys.Enter>".to_string()),
        ("Hint".to_string(), "Press <StringAliasMap:Accept>".to_string()),
    ]);
    let table = BTreeMap::from([("menu.keys.enter".to_string(), "[Enter]".to_string())]);
    assert_eq!(resolve_markup("<StringAliasMap:hint> now", &aliases, &table), "Press [Enter] now");
    // Unknown tokens stay as they are.
    assert_eq!(resolve_markup("<StringAliasMap:Nope> <Other:x>", &aliases, &table), "<StringAliasMap:Nope> <Other:x>");
}

struct WithAliases;
impl Sources for WithAliases {
    fn image(&mut self, _: &ExternalImage) -> Option<Rgba> {
        None
    }
    fn library_fonts(&mut self, _: &str) -> Option<BTreeMap<String, Vec<u8>>> {
        None
    }
    fn aliases(&self) -> BTreeMap<String, String> {
        BTreeMap::from([("Go".to_string(), "Any Key".to_string())])
    }
}

/// A DefineEditText with initial text `text`: id, a one-byte rect (nbits 0), flags with HasText, then the text.
fn edit_text(text: &str) -> Vec<u8> {
    let mut b = vec![1, 0, 0x00, 0x80, 0x00];
    b.extend_from_slice(text.as_bytes());
    b.push(0);
    b
}

#[test]
fn a_dollar_markup_text_is_resolved_whole_in_the_converter() {
    let b = body(&[tag(EDIT_TEXT, &edit_text("$<StringAliasMap:Go>"))]);
    let (swf, report) = convert(8, &b, &BTreeMap::new(), &mut WithAliases).unwrap();
    assert_eq!(report.text.translated, 1);
    let tags = read_tags(&swf[8..], header_end(&swf[8..]).unwrap(), swf.len() - 8).unwrap();
    assert!(tags[0].1.ends_with(b"Any Key\0"));
    // Without the alias it is left as it is and counted.
    let (swf, report) = convert(8, &b, &BTreeMap::new(), &mut NoSources).unwrap();
    assert_eq!(report.text.untranslated, 0, "no aliases and no table: the text is not looked at");
    let tags = read_tags(&swf[8..], header_end(&swf[8..]).unwrap(), swf.len() - 8).unwrap();
    assert!(tags[0].1.ends_with(b"$<StringAliasMap:Go>\0"));
}

/// An invented DefineFont3 body: id, flags, name and glyph count (the rest of the font left out).
fn font3(id: u16, name: &str, glyphs: u16) -> Vec<u8> {
    let mut b = id.to_le_bytes().to_vec();
    b.extend_from_slice(&[0x80, 0, name.len() as u8]);
    b.extend(name.bytes());
    b.extend_from_slice(&glyphs.to_le_bytes());
    b
}

/// An invented DefineEditText body with a 1-bit-wide (all zero) rect and the font `font`.
fn edit_text_with_font(id: u16, font: u16) -> Vec<u8> {
    let mut b = id.to_le_bytes().to_vec();
    b.extend_from_slice(&[0x08, 0x00]); // rect: 1 bit per field, all zero (2 bytes)
    b.extend_from_slice(&[0x01, 0x00]); // HasFont
    b.extend_from_slice(&font.to_le_bytes());
    b.extend_from_slice(&240u16.to_le_bytes());
    b.push(0);
    b
}

#[test]
fn a_partial_font_is_renamed_and_its_edit_texts_use_the_fuller_one() {
    let mut stream = Vec::new();
    for t in [tag(DEFINE_FONT3, &font3(6, "Body", 11)), tag(DEFINE_FONT3, &font3(65, "Body", 293)), tag(EDIT_TEXT, &edit_text_with_font(7, 6))] {
        stream.extend(t);
    }
    let (out, merged) = merge_subset_fonts(&stream).unwrap();
    assert_eq!(merged, vec![(6, 65, "Body".to_string())]);
    let tags = read_tags(&out, 0, out.len()).unwrap();
    assert_eq!(font_header(tags[0].1).unwrap().1, "Body subset 6");
    assert_eq!(font_header(tags[1].1).unwrap().1, "Body");
    let at = edit_text_font_at(tags[2].1).unwrap();
    assert_eq!(&tags[2].1[at..at + 2], &65u16.to_le_bytes());
    // a movie with one font of each name is left byte for byte
    let one = tag(DEFINE_FONT3, &font3(1, "Solo", 3));
    assert_eq!(merge_subset_fonts(&one).unwrap(), (one.clone(), Vec::new()));
}

/// An invented ImportAssets2 body: URL, the two reserved bytes, then `(id, name)` entries.
fn import2(url: &str, entries: &[(u16, &str)]) -> Vec<u8> {
    let mut b = url.as_bytes().to_vec();
    b.extend_from_slice(&[0, 1, 0]);
    b.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    for (id, n) in entries {
        b.extend_from_slice(&id.to_le_bytes());
        b.extend_from_slice(n.as_bytes());
        b.push(0);
    }
    b
}

// Lane R10-INVENTORY: a library's imports move after its exports, merged by URL.
#[test]
fn a_librarys_imports_move_to_its_end_merged_by_url() {
    let mut stream = vec![0x00, 0x00, 0x18, 0x01, 0x00]; // a zero-bit rect, rate 24, one frame
    for t in [
        tag(EXPORT_ASSETS, &[1, 0, 6, 0, b'a', 0]),
        tag(IMPORT_ASSETS2, &import2("../Lib/A.swf", &[(80, "button")])),
        tag(IMPORT_ASSETS2, &import2("../Lib/B.swf", &[(90, "rt")])),
        tag(EXPORT_ASSETS, &[1, 0, 88, 0, b'p', 0]),
        tag(IMPORT_ASSETS2, &import2("../Lib/B.swf", &[(96, "lt")])),
        tag(0, &[]),
    ] {
        stream.extend(t);
    }
    let mut swf = b"FWS\x08".to_vec();
    swf.extend_from_slice(&((8 + stream.len()) as u32).to_le_bytes());
    swf.extend(stream);
    let (out, moved, unreached) = defer_library_imports(&swf).unwrap();
    assert_eq!((moved, unreached), (3, 1));
    assert_eq!(u32::from_le_bytes(out[4..8].try_into().unwrap()) as usize, out.len());
    let b = &out[8..];
    let tags = read_tags(b, header_end(b).unwrap(), b.len()).unwrap();
    let codes: Vec<u16> = tags.iter().map(|t| t.0).collect();
    assert_eq!(codes, vec![EXPORT_ASSETS, EXPORT_ASSETS, IMPORT_ASSETS2, IMPORT_ASSETS2, 0]);
    assert_eq!(parse_assets(tags[2].1, IMPORT_ASSETS2).unwrap(), ("../Lib/A.swf".to_string(), vec![(80, "button".to_string())]));
    assert_eq!(
        parse_assets(tags[3].1, IMPORT_ASSETS2).unwrap(),
        ("../Lib/B.swf".to_string(), vec![(90, "rt".to_string()), (96, "lt".to_string())])
    );
    // a movie with no import is unchanged
    let mut plain = b"FWS\x08".to_vec();
    let s2 = [vec![0x00, 0x00, 0x18, 0x01, 0x00], tag(0, &[])].concat();
    plain.extend_from_slice(&((8 + s2.len()) as u32).to_le_bytes());
    plain.extend(s2);
    assert_eq!(defer_library_imports(&plain).unwrap(), (plain.clone(), 0, 0));
}

/// BL2_MMO fork (decision 2026-12-14-01), invented names: a `$<...>` constant resolves whole, an HTML text's
/// `$&lt;...&gt;` run resolves and is escaped again, an unknown alias stays as it is.
#[test]
fn dollar_marked_markup_in_strings_and_html_resolves() {
    let aliases: BTreeMap<String, String> =
        [("Save".to_string(), "<Strings:F.S.K>".to_string()), ("Go".to_string(), "[Enter]".to_string())].into();
    let table: BTreeMap<String, String> = [("f.s.k".to_string(), "Saved & sound".to_string())].into();
    MARKUP.with(|m| *m.borrow_mut() = aliases.clone());
    let mut c = TextCounts::default();
    assert_eq!(translate(b"$<StringAliasMap:Save>", &table, &mut c), b"Saved & sound".to_vec());
    let html = b"<p><font>$&lt;StringAliasMap:Go&gt; Select</font></p>";
    assert_eq!(String::from_utf8(translate(html, &table, &mut c)).unwrap(), "<p><font>[Enter] Select</font></p>");
    assert_eq!(translate(b"$<StringAliasMap:Nope>", &table, &mut c), b"$<StringAliasMap:Nope>".to_vec());
    MARKUP.with(|m| m.borrow_mut().clear());
}

/// BL2_MMO fork (decision 2026-12-14-01): an image of another size is scaled to the tag's size (invented pixels).
#[test]
fn a_stretched_texture_is_scaled_back_to_the_tag_size() {
    let mut img = Rgba::transparent(4, 2);
    for (i, p) in img.pixels.chunks_mut(4).enumerate() {
        let v = if i % 4 < 2 { 0 } else { 200 };
        p.copy_from_slice(&[v, v, v, 255]);
    }
    let r = img.resize(2, 1);
    assert_eq!((r.width, r.height), (2, 1));
    assert_eq!(&r.pixels[..4], &[0, 0, 0, 255]);
    assert_eq!(&r.pixels[4..], &[200, 200, 200, 255]);
    assert_eq!(img.resize(4, 2), img);
}
