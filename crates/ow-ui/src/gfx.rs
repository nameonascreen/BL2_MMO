//! BL2_MMO fork (AI-assisted, Claude Code). Scaleform GFX movie to standard SWF, in memory: the Rust port of
//! `tools/gfx_to_swf.py` and `tools/gfx_compacted_font.py` (their docstrings and decision 2026-09-26 hold the layouts,
//! read from the installed movies' bytes; no Scaleform code or SDK was consulted). The host runs it on the player's own
//! install at start-up, so no converted movie is ever written into the repository or shipped.
//!
//! In: the movie's tag stream after the 8-byte header, already decompressed (the host inflates a `CFX` body). Out: an
//! uncompressed `FWS` SWF. The conversion, tag by tag:
//! - `DefineExternalImage2` (1009) becomes `DefineBitsLossless2` (36) from the image the caller supplies, cropped to
//!   the tag's target size; a record whose bytes 2-3 are `09 00` is a packed atlas (UNVERIFIED reading, consistent in
//!   every movie checked) and only feeds `DefineSubImage` (1008), each cut from its atlas. A missing image is a
//!   transparent rectangle (the game fills some at run time).
//! - `DefineCompactedFont` (1005) becomes `DefineFont3` (75), exported under each `$Alias` the movie's sample texts
//!   name (`$Alias = Font Name`).
//! - `$File.Section.Key` tokens are translated from the install's `.int` files, in `DefineEditText` initial text and in
//!   the strings of straight-line action streams (branch, function, `with` and `try` distances re-measured; a stream
//!   where a distance does not land on an action is left as it is and counted).
//! - `ImportAssets(2)` URLs get `/` for `\`; a font-only import of a library the caller already converted is replaced
//!   by the fonts themselves (Ruffle's nested-import limit; `gfx_to_swf.py` `inline_fonts`).
//! - Other Scaleform tags (>= 1000) are dropped and counted.
//! - Two fonts of one movie with the same name and style (an authoring tool's partial embed beside the full font the
//!   game ships): the edit texts of the one with fewer glyphs use the fuller one, and the smaller is renamed
//!   `<name> subset <id>` (its static texts keep it by id). Scaleform finds fonts by name through its font library;
//!   Ruffle takes the first font of a name, which was the partial one ("MAIN MENU" drawn with an 11-glyph font).
//!   UNVERIFIED stand-in for Scaleform's lookup.
//!
//! DefineBitsLossless2's pixels are zlib "stored" blocks (no compression): the SWF lives only in memory.

use std::collections::BTreeMap;

pub const EXTERNAL_IMAGE2: u16 = 1009;
pub const SUB_IMAGE: u16 = 1008;
pub const COMPACTED_FONT: u16 = 1005;
pub const EXPORT_ASSETS: u16 = 56;
pub const IMPORT_ASSETS: u16 = 57;
pub const IMPORT_ASSETS2: u16 = 71;
pub const DEFINE_FONT3: u16 = 75;
pub const EDIT_TEXT: u16 = 37;
pub const DO_ACTION: u16 = 12;
pub const DO_INIT_ACTION: u16 = 59;
pub const DEFINE_SPRITE: u16 = 39;
pub const BITS_LOSSLESS2: u16 = 36;
const ATLAS_MARKER: [u8; 2] = [9, 0];

/// A conversion error: the movie's bytes do not fit the layout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GfxError(pub String);

impl std::fmt::Display for GfxError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for GfxError {}

fn err(m: impl Into<String>) -> GfxError {
    GfxError(m.into())
}

fn u16_at(b: &[u8], p: usize) -> Result<u16, GfxError> {
    b.get(p..p + 2).map(|s| u16::from_le_bytes([s[0], s[1]])).ok_or_else(|| err(format!("u16 past the end at {p}")))
}

fn i16_at(b: &[u8], p: usize) -> Result<i16, GfxError> {
    u16_at(b, p).map(|v| v as i16)
}

fn u32_at(b: &[u8], p: usize) -> Result<u32, GfxError> {
    b.get(p..p + 4)
        .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
        .ok_or_else(|| err(format!("u32 past the end at {p}")))
}

/// The movie's signature, version and stream after the header, from raw `GFX`/`CFX`/`FWS`/`CWS` bytes, with a
/// compressed body inflated by `inflate`.
pub fn movie_body(raw: &[u8], inflate: &dyn Fn(&[u8]) -> Result<Vec<u8>, String>) -> Result<(u8, Vec<u8>), GfxError> {
    let sig = raw.get(..3).ok_or_else(|| err("shorter than a movie header"))?;
    let version = *raw.get(3).ok_or_else(|| err("no version byte"))?;
    let body = match sig {
        b"CFX" | b"CWS" => inflate(raw.get(8..).unwrap_or_default()).map_err(|e| err(format!("inflate: {e}")))?,
        b"GFX" | b"FWS" => raw.get(8..).unwrap_or_default().to_vec(),
        _ => return Err(err(format!("not a movie: {sig:?}"))),
    };
    Ok((version, body))
}

/// The byte where the tags start in a body: after the frame rect, frame rate and frame count.
pub fn header_end(body: &[u8]) -> Result<usize, GfxError> {
    let nbits = usize::from(*body.first().ok_or_else(|| err("empty body"))? >> 3);
    let end = (5 + 4 * nbits).div_ceil(8) + 4;
    if end > body.len() {
        return Err(err("header past the end"));
    }
    Ok(end)
}

/// The `(code, body)` tags of `data[pos..end]`, stopping after End.
pub fn read_tags(data: &[u8], mut pos: usize, end: usize) -> Result<Vec<(u16, &[u8])>, GfxError> {
    let mut out = Vec::new();
    while pos < end {
        let code_len = u16_at(data, pos)?;
        pos += 2;
        let (code, mut len) = (code_len >> 6, usize::from(code_len & 0x3F));
        if len == 0x3F {
            len = u32_at(data, pos)? as usize;
            pos += 4;
        }
        let body = data.get(pos..pos + len).ok_or_else(|| err(format!("tag {code} of {len} bytes past the end")))?;
        out.push((code, body));
        pos += len;
        if code == 0 {
            break;
        }
    }
    Ok(out)
}

/// One tag: the short form for short bodies, else the long form (always for DefineBitsLossless2).
pub fn write_tag(out: &mut Vec<u8>, code: u16, body: &[u8]) {
    if body.len() < 0x3F && code != BITS_LOSSLESS2 {
        out.extend_from_slice(&((code << 6) | body.len() as u16).to_le_bytes());
    } else {
        out.extend_from_slice(&((code << 6) | 0x3F).to_le_bytes());
        out.extend_from_slice(&(body.len() as u32).to_le_bytes());
    }
    out.extend_from_slice(body);
}

/// zlib bytes of `data` in stored (uncompressed) blocks.
pub fn zlib_stored(data: &[u8]) -> Vec<u8> {
    let mut out = vec![0x78, 0x01];
    let mut chunks = data.chunks(0xFFFF).peekable();
    if chunks.peek().is_none() {
        out.extend_from_slice(&[1, 0, 0, 0xFF, 0xFF]);
    }
    while let Some(c) = chunks.next() {
        out.push(u8::from(chunks.peek().is_none()));
        let n = c.len() as u16;
        out.extend_from_slice(&n.to_le_bytes());
        out.extend_from_slice(&(!n).to_le_bytes());
        out.extend_from_slice(c);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for &x in data {
        a = (a + u32::from(x)) % 65521;
        b = (b + a) % 65521;
    }
    out.extend_from_slice(&((b << 16) | a).to_be_bytes());
    out
}

/// An RGBA image, rows top first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rgba {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl Rgba {
    pub fn transparent(width: u32, height: u32) -> Rgba {
        let (w, h) = (width.max(1), height.max(1));
        Rgba { width: w, height: h, pixels: vec![0; w as usize * h as usize * 4] }
    }

    /// The `[x1, x2) x [y1, y2)` part; pixels outside the image are transparent (as an image library's crop pads).
    pub fn crop(&self, x1: u32, y1: u32, x2: u32, y2: u32) -> Rgba {
        let (w, h) = (x2.saturating_sub(x1).max(1), y2.saturating_sub(y1).max(1));
        let mut out = Rgba::transparent(w, h);
        for y in 0..h {
            for x in 0..w {
                let (sx, sy) = (x1 + x, y1 + y);
                if sx < self.width && sy < self.height {
                    let s = (sy as usize * self.width as usize + sx as usize) * 4;
                    let d = (y as usize * w as usize + x as usize) * 4;
                    if let (Some(src), Some(dst)) = (self.pixels.get(s..s + 4), out.pixels.get_mut(d..d + 4)) {
                        dst.copy_from_slice(src);
                    }
                }
            }
        }
        out
    }

    /// BL2_MMO fork (decision 2026-12-14-01): the image resampled to `w` x `h`, bilinear at pixel centres in 16.16
    /// fixed point (integer only, so every platform gives the same bytes), each channel separately.
    pub fn resize(&self, w: u32, h: u32) -> Rgba {
        let (w, h) = (w.max(1), h.max(1));
        if (w, h) == (self.width, self.height) || self.width == 0 || self.height == 0 {
            return if (w, h) == (self.width, self.height) { self.clone() } else { Rgba::transparent(w, h) };
        }
        let mut out = Rgba::transparent(w, h);
        let (sw, sh) = (i64::from(self.width), i64::from(self.height));
        // Source coordinate of a destination centre, 16.16: (d + 0.5) * s / dst - 0.5.
        let at = |d: u32, s: i64, dst: u32| -> (usize, usize, i64) {
            let v = ((2 * i64::from(d) + 1) * s * 65536 / (2 * i64::from(dst)) - 32768).clamp(0, (s - 1) * 65536);
            let i0 = (v >> 16) as usize;
            let i1 = (i0 + 1).min(s as usize - 1);
            (i0, i1, v & 0xFFFF)
        };
        let px = |x: usize, y: usize, c: usize| -> i64 {
            i64::from(self.pixels.get((y * self.width as usize + x) * 4 + c).copied().unwrap_or(0))
        };
        for y in 0..h {
            let (y0, y1, fy) = at(y, sh, h);
            for x in 0..w {
                let (x0, x1, fx) = at(x, sw, w);
                let d = (y as usize * w as usize + x as usize) * 4;
                for c in 0..4 {
                    let top = px(x0, y0, c) * (65536 - fx) + px(x1, y0, c) * fx;
                    let bottom = px(x0, y1, c) * (65536 - fx) + px(x1, y1, c) * fx;
                    let v = (top * (65536 - fy) + bottom * fy + (1 << 31)) >> 32;
                    if let Some(o) = out.pixels.get_mut(d + c) {
                        *o = v.clamp(0, 255) as u8;
                    }
                }
            }
        }
        out
    }
}

/// DefineBitsLossless2 format 5: zlib of premultiplied A, R, G, B bytes.
fn lossless2(character: u16, image: &Rgba) -> Vec<u8> {
    let mut px = Vec::with_capacity(image.pixels.len());
    for p in image.pixels.chunks_exact(4) {
        let (r, g, b, a) = (u32::from(p[0]), u32::from(p[1]), u32::from(p[2]), u32::from(p[3]));
        px.extend_from_slice(&[a as u8, (r * a / 255) as u8, (g * a / 255) as u8, (b * a / 255) as u8]);
    }
    let mut out = Vec::new();
    out.extend_from_slice(&character.to_le_bytes());
    out.push(5);
    out.extend_from_slice(&(image.width as u16).to_le_bytes());
    out.extend_from_slice(&(image.height as u16).to_le_bytes());
    out.extend_from_slice(&zlib_stored(&px));
    out
}

fn cstr(b: &[u8], from: usize) -> Result<(String, usize), GfxError> {
    let end = b.get(from..).and_then(|s| s.iter().position(|&c| c == 0)).ok_or_else(|| err("unterminated string"))? + from;
    Ok((b[from..end].iter().map(|&c| char::from(c)).collect(), end + 1))
}

/// `(url, [(id, name)])` of an ExportAssets / ImportAssets(2) tag (`url` empty for an export).
pub fn parse_assets(body: &[u8], code: u16) -> Result<(String, Vec<(u16, String)>), GfxError> {
    let (mut url, mut pos) = (String::new(), 0);
    if code != EXPORT_ASSETS {
        let (u, p) = cstr(body, 0)?;
        url = u;
        pos = p + if code == IMPORT_ASSETS2 { 2 } else { 0 };
    }
    let count = u16_at(body, pos)?;
    pos += 2;
    let mut items = Vec::new();
    for _ in 0..count {
        let id = u16_at(body, pos)?;
        let (name, next) = cstr(body, pos + 2)?;
        items.push((id, name));
        pos = next;
    }
    Ok((url, items))
}

/// An ImportAssets(2) body with `\` in its URL replaced by `/`.
fn normalize_import_url(body: &[u8]) -> Vec<u8> {
    let end = body.iter().position(|&c| c == 0).unwrap_or(body.len());
    let mut out: Vec<u8> = body[..end].iter().map(|&c| if c == b'\\' { b'/' } else { c }).collect();
    out.extend_from_slice(&body[end..]);
    out
}

/// A DefineExternalImage2 record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExternalImage {
    pub id: u32,
    pub format: u16,
    pub width: u16,
    pub height: u16,
    pub export: String,
    pub file: String,
}

impl ExternalImage {
    /// The file name's stem (no folder, no extension): the texture's name in the package.
    pub fn stem(&self) -> &str {
        let base = self.file.rsplit(['/', '\\']).next().unwrap_or(&self.file);
        base.rsplit_once('.').map_or(base, |(s, _)| s)
    }
}

pub fn parse_external(body: &[u8]) -> Result<ExternalImage, GfxError> {
    let id = u32_at(body, 0)?;
    let format = u16_at(body, 4)?;
    let width = u16_at(body, 6)?;
    let height = u16_at(body, 8)?;
    let mut pos = 10;
    let n = usize::from(*body.get(pos).ok_or_else(|| err("external image: no export length"))?);
    let export = body.get(pos + 1..pos + 1 + n).ok_or_else(|| err("external image: export past the end"))?;
    let export: String = export.iter().map(|&c| char::from(c)).collect();
    pos += 1 + n;
    let n = usize::from(*body.get(pos).ok_or_else(|| err("external image: no file length"))?);
    let file = body.get(pos + 1..pos + 1 + n).ok_or_else(|| err("external image: file past the end"))?;
    let file: String = file.iter().map(|&c| char::from(c)).collect();
    Ok(ExternalImage { id, format, width, height, export, file })
}

// ------------------------------------------------------------------------------------------------- localization

/// `{"file.section.key": text}` (keys lower case) from `(file stem, bytes)` of UE3 `.int` files, UTF-16 with a BOM
/// or Latin-1. `Patched<Name>.int` files are applied after their base file and override it.
pub fn load_localization(files: &[(String, Vec<u8>)]) -> BTreeMap<String, String> {
    let mut ordered: Vec<&(String, Vec<u8>)> = files.iter().collect();
    ordered.sort_by_key(|(stem, _)| stem.to_ascii_lowercase().starts_with("patched"));
    let mut table = BTreeMap::new();
    for (stem, raw) in ordered {
        let text = decode_int(raw);
        // Lane V7-OPTIONS: a patch file's keys are also kept under its own name, which script names directly
        // (`$PatchedWillowMenu.MenuOptionDisplayNames.TextureFade` on the video options page).
        let own = stem.to_ascii_lowercase().starts_with("patched").then(|| stem.clone());
        let stem = if stem.to_ascii_lowercase().starts_with("patched") { &stem[7..] } else { stem.as_str() };
        let mut section: Option<String> = None;
        for line in text.lines() {
            let line = line.trim();
            if line.starts_with('[') && line.ends_with(']') && line.len() >= 2 {
                section = Some(line[1..line.len() - 1].to_string());
            } else if let Some(sec) = &section
                && !line.starts_with(';')
                && let Some((k, v)) = line.split_once('=')
            {
                let v = v.trim();
                let v = v.strip_prefix('"').unwrap_or(v);
                let v = v.strip_suffix('"').unwrap_or(v);
                let v = v.trim_matches('"');
                table.insert(format!("{stem}.{sec}.{}", k.trim()).to_lowercase(), v.to_string());
                if let Some(own) = &own {
                    table.insert(format!("{own}.{sec}.{}", k.trim()).to_lowercase(), v.to_string());
                }
            }
        }
    }
    table
}

fn decode_int(raw: &[u8]) -> String {
    match raw {
        [0xFF, 0xFE, rest @ ..] => {
            String::from_utf16_lossy(&rest.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>())
        }
        [0xFE, 0xFF, rest @ ..] => {
            String::from_utf16_lossy(&rest.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect::<Vec<_>>())
        }
        _ => raw.iter().map(|&c| char::from(c)).collect(),
    }
}

/// What the translator did: tokens translated, left untranslated, and in streams left alone.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TextCounts {
    pub translated: usize,
    pub untranslated: usize,
    pub script_skipped: usize,
}

fn is_word(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

/// The `$A.B.C` tokens of `text` (each part `[A-Za-z0-9_]+`): `(start, end, key)` with `start` at the `$`.
fn tokens(text: &[u8]) -> Vec<(usize, usize, String)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < text.len() {
        if text[i] == b'$' {
            let mut j = i + 1;
            let mut parts = 0;
            let mut ok = true;
            loop {
                let s = j;
                while j < text.len() && is_word(text[j]) {
                    j += 1;
                }
                if j == s {
                    ok = false;
                    break;
                }
                parts += 1;
                if parts == 3 {
                    break;
                }
                if j < text.len() && text[j] == b'.' {
                    j += 1;
                } else {
                    ok = false;
                    break;
                }
            }
            if ok {
                out.push((i, j, String::from_utf8_lossy(&text[i + 1..j]).into_owned()));
                i = j;
                continue;
            }
        }
        i += 1;
    }
    out
}

thread_local! {
    /// BL2_MMO fork (decision 2026-12-14-01): the install's `<StringAliasMap:...>` texts while a movie converts
    /// ([`convert`]), for [`markup_runs`].
    static MARKUP: std::cell::RefCell<BTreeMap<String, String>> = const { std::cell::RefCell::new(BTreeMap::new()) };
}

/// BL2_MMO fork (decision 2026-12-14-01): data-store markup the movies' own strings carry, resolved as Scaleform's
/// translator does on a `$`-marked text (UNVERIFIED stand-in): a string that is `$<...>` markup (an ActionScript
/// constant such as the legal screen's `$<StringAliasMap:Term_SaveWarning>`) is resolved whole; in an HTML text, each
/// `$&lt;...&gt;` run (up to the next tag; the title's `$&lt;StringAliasMap:title_ps&gt;`) is unescaped, resolved and
/// escaped again. A run that does not fully resolve is left as it is. `None` when nothing changed.
fn markup_runs(text: &str, table: &BTreeMap<String, String>, counts: &mut TextCounts) -> Option<String> {
    let aliases = MARKUP.with(|m| m.borrow().clone());
    if let Some(markup) = text.strip_prefix('$')
        && markup.starts_with('<')
        && (markup.contains("<StringAliasMap:") || markup.contains("<Strings:"))
    {
        let r = resolve_markup(markup, &aliases, table);
        if r.contains('<') {
            counts.untranslated += 1;
            return None;
        }
        counts.translated += 1;
        return Some(r);
    }
    if !text.contains("$&lt;") {
        return None;
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    let mut changed = false;
    while let Some(at) = rest.find("$&lt;") {
        out.push_str(&rest[..at]);
        let run_start = at + 1;
        let run_end = rest[run_start..].find('<').map_or(rest.len(), |e| run_start + e);
        let run = &rest[run_start..run_end];
        let plain = run.replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&");
        let r = resolve_markup(&plain, &aliases, table);
        if r.contains('<') {
            counts.untranslated += 1;
            out.push_str(&rest[at..run_end]);
        } else {
            counts.translated += 1;
            changed = true;
            out.push_str(&r.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;"));
        }
        rest = &rest[run_end..];
    }
    out.push_str(rest);
    changed.then_some(out)
}

/// `$File.Section.Key` tokens in UTF-8 bytes replaced from `table` (and, BL2_MMO fork, `$`-marked data-store markup:
/// [`markup_runs`]).
fn translate(raw: &[u8], table: &BTreeMap<String, String>, counts: &mut TextCounts) -> Vec<u8> {
    let text = String::from_utf8_lossy(raw).into_owned();
    let text = markup_runs(&text, table, counts).unwrap_or(text);
    let b = text.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut last = 0;
    for (s, e, key) in tokens(b) {
        out.extend_from_slice(&b[last..s]);
        match table.get(&key.to_lowercase()) {
            Some(v) => {
                counts.translated += 1;
                out.extend_from_slice(v.as_bytes());
            }
            None => {
                counts.untranslated += 1;
                out.extend_from_slice(&b[s..e]);
            }
        }
        last = e;
    }
    out.extend_from_slice(&b[last..]);
    out
}

/// A text the game hands its movies at run time, as Scaleform's translator gives it (UNVERIFIED stand-in): a `$`
/// followed by data-store markup is resolved whole ([`resolve_markup`]); otherwise its `$File.Section.Key` tokens are
/// translated from `table`, an unknown token left as it is.
pub fn translate_text(text: &str, table: &BTreeMap<String, String>, aliases: &BTreeMap<String, String>) -> String {
    if let Some(markup) = text.strip_prefix('$')
        && (markup.contains("<StringAliasMap:") || markup.contains("<Strings:"))
    {
        let resolved = resolve_markup(markup, aliases, table);
        return if resolved.contains('<') { text.to_string() } else { resolved };
    }
    let mut counts = TextCounts::default();
    String::from_utf8_lossy(&translate(text.as_bytes(), table, &mut counts)).into_owned()
}

/// Data-store markup in `text` resolved: `<StringAliasMap:Name>` from `aliases` (the install's `MenuInputMapArray`,
/// PC set) and `<Strings:File.Section.Key>` from `table`, repeated while a pass changes something (an alias may name
/// another, at most four passes). A token neither names is left as it is.
pub fn resolve_markup(text: &str, aliases: &BTreeMap<String, String>, table: &BTreeMap<String, String>) -> String {
    let mut out = text.to_string();
    for _ in 0..4 {
        let mut next = String::with_capacity(out.len());
        let mut rest = out.as_str();
        while let Some(start) = rest.find('<') {
            next.push_str(&rest[..start]);
            let tail = &rest[start..];
            let Some(end) = tail.find('>') else {
                next.push_str(tail);
                rest = "";
                break;
            };
            let token = &tail[1..end];
            let resolved = if let Some(name) = token.strip_prefix("StringAliasMap:") {
                aliases.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.clone())
            } else if let Some(key) = token.strip_prefix("Strings:") {
                table.get(&key.to_lowercase()).cloned()
            } else {
                None
            };
            match resolved {
                Some(v) => next.push_str(&v),
                None => next.push_str(&tail[..=end]),
            }
            rest = &tail[end + 1..];
        }
        next.push_str(rest);
        if next == out {
            break;
        }
        out = next;
    }
    out
}

/// A DefineEditText with its initial text's tokens translated.
fn localize_edit_text(
    body: &[u8],
    table: &BTreeMap<String, String>,
    aliases: &BTreeMap<String, String>,
    counts: &mut TextCounts,
) -> Vec<u8> {
    if (table.is_empty() && aliases.is_empty()) || body.last() != Some(&0) || body.len() < 3 {
        return body.to_vec();
    }
    let rect_bits = usize::from(body[2] >> 3);
    let flags_at = 2 + (5 + 4 * rect_bits).div_ceil(8);
    if body.get(flags_at).is_none_or(|f| f & 0x80 == 0) {
        return body.to_vec();
    }
    let Some(start) = body[..body.len() - 1].iter().rposition(|&c| c == 0).map(|p| p + 1) else {
        return body.to_vec();
    };
    let mut out = body[..start].to_vec();
    let text = String::from_utf8_lossy(&body[start..body.len() - 1]).into_owned();
    // A text that is a `$` followed by data-store markup goes whole to the game's translator, which resolves the markup.
    if let Some(markup) = text.strip_prefix('$')
        && (markup.contains("<StringAliasMap:") || markup.contains("<Strings:"))
    {
        let resolved = resolve_markup(markup, aliases, table);
        if resolved.contains('<') {
            counts.untranslated += 1;
            out.extend_from_slice(text.as_bytes());
        } else {
            counts.translated += 1;
            out.extend_from_slice(resolved.as_bytes());
        }
    } else {
        out.extend(translate(&body[start..body.len() - 1], table, counts));
    }
    out.push(0);
    out
}

const PUSH_SIZES: [(u8, usize); 9] = [(1, 4), (2, 0), (3, 0), (4, 1), (5, 1), (6, 8), (7, 4), (8, 1), (9, 2)];

fn push_size(kind: u8) -> Option<usize> {
    PUSH_SIZES.iter().find(|(k, _)| *k == kind).map(|(_, s)| *s)
}

/// A ConstantPool (0x88) or Push (0x96) payload with its strings translated.
fn translate_strings(op: u8, data: &[u8], table: &BTreeMap<String, String>, c: &mut TextCounts) -> Option<Vec<u8>> {
    if op == 0x88 {
        let mut out = data.get(..2)?.to_vec();
        let rest = &data[2..];
        let mut parts: Vec<&[u8]> = rest.split(|&x| x == 0).collect();
        parts.pop();
        for s in parts {
            out.extend(translate(s, table, c));
            out.push(0);
        }
        return Some(out);
    }
    let (mut out, mut i) = (Vec::new(), 0);
    while i < data.len() {
        let kind = data[i];
        if kind == 0 {
            let end = data[i + 1..].iter().position(|&x| x == 0)? + i + 1;
            out.push(0);
            out.extend(translate(&data[i + 1..end], table, c));
            out.push(0);
            i = end + 1;
        } else {
            let n = push_size(kind)?;
            out.extend_from_slice(data.get(i..i + 1 + n)?);
            i += 1 + n;
        }
    }
    Some(out)
}

/// An action stream with its `$File.Section.Key` strings translated (`gfx_to_swf.py` `localize_actions`).
fn localize_actions(code: &[u8], table: &BTreeMap<String, String>, counts: &mut TextCounts) -> Vec<u8> {
    if (table.is_empty() && MARKUP.with(|m| m.borrow().is_empty())) || !code.contains(&b'$') {
        return code.to_vec();
    }
    match relocate(code, table) {
        Some((out, local)) => {
            if local.translated + local.untranslated == 0 {
                return code.to_vec();
            }
            counts.translated += local.translated;
            counts.untranslated += local.untranslated;
            out
        }
        None => {
            counts.script_skipped += tokens(code).len();
            code.to_vec()
        }
    }
}

fn relocate(code: &[u8], table: &BTreeMap<String, String>) -> Option<(Vec<u8>, TextCounts)> {
    let mut records: Vec<(usize, u8, Option<&[u8]>)> = Vec::new();
    let mut pos = 0;
    while pos < code.len() && code[pos] != 0 {
        let op = code[pos];
        if op >= 0x80 {
            let size = usize::from(u16::from_le_bytes([*code.get(pos + 1)?, *code.get(pos + 2)?]));
            records.push((pos, op, Some(code.get(pos + 3..pos + 3 + size)?)));
            pos += 3 + size;
        } else {
            records.push((pos, op, None));
            pos += 1;
        }
    }
    let tail = pos;
    let mut local = TextCounts::default();
    let mut payloads: Vec<Option<Vec<u8>>> = Vec::with_capacity(records.len());
    for (_, op, data) in &records {
        payloads.push(match (op, data) {
            (0x88 | 0x96, Some(d)) => Some(translate_strings(*op, d, table, &mut local)?),
            (_, d) => d.map(<[u8]>::to_vec),
        });
    }
    if local.translated + local.untranslated == 0 {
        return Some((code.to_vec(), local));
    }
    let mut moved = BTreeMap::new();
    let mut new_pos = 0usize;
    for ((old, _, _), data) in records.iter().zip(&payloads) {
        moved.insert(*old, new_pos);
        new_pos += data.as_ref().map_or(1, |d| 3 + d.len());
    }
    moved.insert(tail, new_pos);
    let dist = |old_to: usize, new_from: usize| -> Option<i64> { Some(*moved.get(&old_to)? as i64 - new_from as i64) };
    for (i, (old, op, data)) in records.iter().enumerate() {
        let end = old + 3 + data.map_or(0, <[u8]>::len);
        let new_len = payloads[i].as_ref().map_or(0, Vec::len);
        let new_end = moved[old] + 3 + new_len;
        match op {
            0x99 | 0x9D => {
                let d = (*data)?;
                let target = end as i64 + i64::from(i16::from_le_bytes([*d.first()?, *d.get(1)?]));
                let nd = dist(usize::try_from(target).ok()?, new_end)?;
                payloads[i] = Some(i16::try_from(nd).ok()?.to_le_bytes().to_vec());
            }
            0x9B | 0x8E | 0x94 => {
                let new = payloads[i].clone()?;
                let n = new.len();
                let size = usize::from(u16::from_le_bytes([*new.get(n.checked_sub(2)?)?, new[n - 1]]));
                let nd = dist(end + size, new_end)?;
                let mut fixed = new[..n - 2].to_vec();
                fixed.extend_from_slice(&u16::try_from(nd).ok()?.to_le_bytes());
                payloads[i] = Some(fixed);
            }
            0x8F => {
                let new = payloads[i].clone()?;
                let sizes = [
                    usize::from(u16::from_le_bytes([*new.get(1)?, *new.get(2)?])),
                    usize::from(u16::from_le_bytes([*new.get(3)?, *new.get(4)?])),
                    usize::from(u16::from_le_bytes([*new.get(5)?, *new.get(6)?])),
                ];
                let mut bounds = Vec::new();
                let mut at = end;
                for s in sizes {
                    bounds.push(at + s);
                    at += s;
                }
                let starts_new = [Some(new_end), moved.get(&bounds[0]).copied(), moved.get(&bounds[1]).copied()];
                let mut fixed = vec![new[0]];
                for k in 0..3 {
                    let nd = dist(bounds[k], starts_new[k]?)?;
                    fixed.extend_from_slice(&u16::try_from(nd).ok()?.to_le_bytes());
                }
                fixed.extend_from_slice(new.get(7..)?);
                payloads[i] = Some(fixed);
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    for ((_, op, _), data) in records.iter().zip(&payloads) {
        out.push(*op);
        if let Some(d) = data {
            out.extend_from_slice(&(d.len() as u16).to_le_bytes());
            out.extend_from_slice(d);
        }
    }
    out.extend_from_slice(&code[tail..]);
    Some((out, local))
}

/// `{font name: [alias]}` from the `$Alias = Font Name` sample edit texts.
pub fn font_aliases(tags: &[(u16, &[u8])]) -> BTreeMap<String, Vec<String>> {
    let mut aliases: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (code, body) in tags {
        if *code != EDIT_TEXT {
            continue;
        }
        let raw: String = body.iter().map(|&c| char::from(c)).collect();
        let mut text = String::new();
        let mut in_tag = false;
        for ch in raw.chars() {
            match ch {
                '<' => in_tag = true,
                '>' if in_tag => in_tag = false,
                _ if !in_tag => text.push(ch),
                _ => {}
            }
        }
        let text = text.replace("&nbsp;", " ");
        let b = text.as_bytes();
        let mut i = 0;
        while i < b.len() {
            if b[i] == b'$' {
                let s = i;
                let mut j = i + 1;
                while j < b.len() && is_word(b[j]) {
                    j += 1;
                }
                if j > s + 1 {
                    let alias = &text[s..j];
                    let mut k = j;
                    while k < b.len() && b[k].is_ascii_whitespace() {
                        k += 1;
                    }
                    if k < b.len() && b[k] == b'=' {
                        k += 1;
                        while k < b.len() && b[k].is_ascii_whitespace() {
                            k += 1;
                        }
                        let ns = k;
                        while k < b.len() && b[k] != 0 && b[k] != b'<' {
                            k += 1;
                        }
                        if k > ns {
                            aliases.entry(text[ns..k].trim().to_string()).or_default().push(alias.to_string());
                            i = k;
                            continue;
                        }
                    }
                }
                i = j.max(i + 1);
            } else {
                i += 1;
            }
        }
    }
    aliases
}

// ------------------------------------------------------------------------------------------------- compacted fonts

/// An edge of a compacted glyph: a line `(dx, dy)` or a quadratic curve `(cdx, cdy, adx, ady)`, in font units.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edge {
    Line(i32, i32),
    Curve(i32, i32, i32, i32),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Glyph {
    pub code: u16,
    pub advance: u16,
    pub contours: Vec<(i32, i32, Vec<Edge>)>,
    pub bounds: (i32, i32, i32, i32),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompactedFont {
    pub id: u16,
    pub name: String,
    pub ascent: u16,
    pub descent: u16,
    pub leading: i16,
    pub glyphs: Vec<Glyph>,
    pub kerning: Vec<(u16, u16, i16)>,
    /// Glyphs emitted empty (edge-word bit 0, unsupported).
    pub skipped: Vec<u16>,
}

struct Rd<'a> {
    d: &'a [u8],
    p: usize,
}

impl Rd<'_> {
    fn u8(&mut self) -> Option<u8> {
        let v = *self.d.get(self.p)?;
        self.p += 1;
        Some(v)
    }
    fn ui15(&mut self) -> Option<i32> {
        let f = i32::from(self.u8()?);
        Some(if f & 1 != 0 { (f | i32::from(self.u8()?) << 8) >> 1 } else { f >> 1 })
    }
    fn si15(&mut self) -> Option<i32> {
        let f = i32::from(self.u8()?);
        if f & 1 != 0 {
            let v = (f | i32::from(self.u8()?) << 8) >> 1;
            Some(if v & 0x4000 != 0 { v - 0x8000 } else { v })
        } else {
            let v = f >> 1;
            Some(if v & 0x40 != 0 { v - 0x80 } else { v })
        }
    }
}

fn signed(v: u64, bits: u32) -> i32 {
    let v = v as i64;
    (if v & (1 << (bits - 1)) != 0 { v - (1 << bits) } else { v }) as i32
}

fn line_bits(k: u8) -> Option<u32> {
    match k {
        4 => Some(6),
        5 => Some(10),
        6 => Some(14),
        7 => Some(18),
        _ => None,
    }
}

fn read_edges(r: &mut Rd<'_>, count: i32) -> Option<Vec<Edge>> {
    let mut edges = Vec::new();
    for _ in 0..count {
        let kind = *r.d.get(r.p)? & 15;
        let bits = if kind < 4 {
            if kind == 0 || kind == 2 { 12 } else { 20 }
        } else if let Some(b) = line_bits(kind) {
            2 * b
        } else {
            4 * (5 + 2 * u32::from(kind - 8))
        };
        let size = ((4 + bits) / 8) as usize;
        let mut word = 0u64;
        for (i, &b) in r.d.get(r.p..r.p + size)?.iter().enumerate() {
            word |= u64::from(b) << (8 * i);
        }
        word >>= 4;
        r.p += size;
        if kind < 4 {
            let v = signed(word, bits);
            edges.push(if kind < 2 { Edge::Line(v, 0) } else { Edge::Line(0, v) });
        } else if let Some(b) = line_bits(kind) {
            let m = (1u64 << b) - 1;
            edges.push(Edge::Line(signed(word & m, b), signed(word >> b, b)));
        } else {
            let b = 5 + 2 * u32::from(kind - 8);
            let m = (1u64 << b) - 1;
            edges.push(Edge::Curve(
                signed(word & m, b),
                signed((word >> b) & m, b),
                signed((word >> (2 * b)) & m, b),
                signed((word >> (3 * b)) & m, b),
            ));
        }
    }
    Some(edges)
}

/// A DefineCompactedFont tag body decoded (layout in the module notes of `gfx_compacted_font.py`).
pub fn decode_compacted_font(tag: &[u8]) -> Result<CompactedFont, GfxError> {
    let id = u16_at(tag, 0)?;
    let (name, after) = cstr(tag, 2)?;
    let ascent = u16_at(tag, after + 4)?;
    let descent = u16_at(tag, after + 6)?;
    let leading = i16_at(tag, after + 8)?;
    let count = u32_at(tag, after + 10)? as usize;
    let size = u32_at(tag, after + 14)? as usize;
    let table = after + 18 + size;
    let (mut glyphs, mut skipped) = (Vec::new(), Vec::new());
    for i in 0..count {
        let code = u16_at(tag, table + i * 8)?;
        let advance = u16_at(tag, table + i * 8 + 2)?;
        let offset = u32_at(tag, table + i * 8 + 4)? as usize;
        let mut r = Rd { d: tag, p: 2 + offset };
        let mut bounds = [0i32; 4];
        for b in &mut bounds {
            *b = r.si15().ok_or_else(|| err("glyph bounds past the end"))?;
        }
        let contours = (|| -> Option<Vec<(i32, i32, Vec<Edge>)>> {
            let mut cs = Vec::new();
            for _ in 0..r.ui15()? {
                let (x, y) = (r.si15()?, r.si15()?);
                let word = r.ui15()?;
                if word & 1 != 0 {
                    return None;
                }
                let edges = if word & 2 != 0 {
                    let mut shared = Rd { d: tag, p: 2 + (word >> 2) as usize };
                    let n = shared.ui15()? >> 2;
                    read_edges(&mut shared, n)?
                } else {
                    read_edges(&mut r, word >> 2)?
                };
                cs.push((x, y, edges));
            }
            Some(cs)
        })();
        let contours = contours.unwrap_or_else(|| {
            skipped.push(code);
            Vec::new()
        });
        let empty = bounds[0] > bounds[2];
        glyphs.push(Glyph {
            code,
            advance,
            contours,
            bounds: if empty { (0, 0, 0, 0) } else { (bounds[0], bounds[1], bounds[2], bounds[3]) },
        });
    }
    let rest = tag.get(table + count * 8..).unwrap_or_default();
    let usable = rest.len() - rest.len() % 6;
    let mut kerning = Vec::new();
    let mut i = rest.len() - usable;
    while i + 6 <= rest.len() {
        kerning.push((u16_at(rest, i)?, u16_at(rest, i + 2)?, i16_at(rest, i + 4)?));
        i += 6;
    }
    Ok(CompactedFont { id, name, ascent, descent, leading, glyphs, kerning, skipped })
}

/// DefineFont3's EM is 1024 twentieths; the compacted nominal size is 256: one font unit is 80 twentieths.
const EM: i32 = 80;

struct Bits {
    out: Vec<u8>,
    acc: u32,
    n: u32,
}

impl Bits {
    fn new() -> Bits {
        Bits { out: Vec::new(), acc: 0, n: 0 }
    }
    fn put(&mut self, value: u32, bits: u32) {
        for i in (0..bits).rev() {
            self.acc = (self.acc << 1) | ((value >> i) & 1);
            self.n += 1;
            if self.n == 8 {
                self.out.push(self.acc as u8);
                self.acc = 0;
                self.n = 0;
            }
        }
    }
    fn signed(&mut self, value: i32, n: u32) {
        self.put((value as u32) & ((1u32 << n) - 1), n);
    }
    fn flush(mut self) -> Vec<u8> {
        if self.n > 0 {
            self.out.push((self.acc << (8 - self.n)) as u8);
        }
        self.out
    }
}

fn bit_length(v: u32) -> u32 {
    32 - v.leading_zeros()
}

fn sbits(values: &[i32], min: u32) -> u32 {
    values
        .iter()
        .map(|&v| bit_length(v.unsigned_abs() * 2 + u32::from(v < 0)) + 1)
        .max()
        .unwrap_or(0)
        .max(min)
}

fn shape(contours: &[(i32, i32, Vec<Edge>)]) -> Vec<u8> {
    let mut b = Bits::new();
    b.put(1, 4);
    b.put(0, 4);
    let mut first = true;
    for (x, y, edges) in contours {
        let (mx, my) = (x * EM, y * EM);
        let n = sbits(&[mx, my], 2);
        b.put(0, 1);
        b.put(0, 1);
        b.put(0, 1);
        b.put(u32::from(first), 1);
        b.put(0, 1);
        b.put(1, 1);
        b.put(n, 5);
        b.signed(mx, n);
        b.signed(my, n);
        if first {
            b.put(1, 1);
        }
        first = false;
        for e in edges {
            match *e {
                Edge::Line(dx, dy) => {
                    let (dx, dy) = (dx * EM, dy * EM);
                    let n = sbits(&[dx, dy], 2);
                    b.put(1, 1);
                    b.put(1, 1);
                    b.put(n - 2, 4);
                    b.put(1, 1);
                    b.signed(dx, n);
                    b.signed(dy, n);
                }
                Edge::Curve(a, c, d, e2) => {
                    let v = [a * EM, c * EM, d * EM, e2 * EM];
                    let n = sbits(&v, 2);
                    b.put(1, 1);
                    b.put(0, 1);
                    b.put(n - 2, 4);
                    for x in v {
                        b.signed(x, n);
                    }
                }
            }
        }
    }
    b.put(0, 6);
    b.flush()
}

fn rect(x1: i32, y1: i32, x2: i32, y2: i32) -> Vec<u8> {
    let v = [x1, x2, y1, y2];
    let n = sbits(&v, 1);
    let mut b = Bits::new();
    b.put(n, 5);
    for x in v {
        b.signed(x, n);
    }
    b.flush()
}

/// A DefineFont3 body (layout and wide offsets/codes) for `font`.
pub fn define_font3(font: &CompactedFont) -> Vec<u8> {
    let mut glyphs: Vec<&Glyph> = font.glyphs.iter().collect();
    glyphs.sort_by_key(|g| g.code);
    let shapes: Vec<Vec<u8>> = glyphs.iter().map(|g| shape(&g.contours)).collect();
    let count = glyphs.len();
    let mut offsets = Vec::with_capacity(count);
    let mut pos = 4 * count + 4;
    for s in &shapes {
        offsets.push(pos as u32);
        pos += s.len();
    }
    let mut body = Vec::new();
    body.extend_from_slice(&font.id.to_le_bytes());
    body.extend_from_slice(&[0x8C, 1]);
    let name: Vec<u8> = font.name.chars().map(|c| c as u32 as u8).collect();
    body.push(name.len() as u8);
    body.extend_from_slice(&name);
    body.extend_from_slice(&(count as u16).to_le_bytes());
    for o in offsets {
        body.extend_from_slice(&o.to_le_bytes());
    }
    body.extend_from_slice(&(pos as u32).to_le_bytes());
    for s in &shapes {
        body.extend_from_slice(s);
    }
    for g in &glyphs {
        body.extend_from_slice(&g.code.to_le_bytes());
    }
    body.extend_from_slice(&((i32::from(font.ascent) * EM) as u16).to_le_bytes());
    body.extend_from_slice(&((i32::from(font.descent) * EM) as u16).to_le_bytes());
    body.extend_from_slice(&((i32::from(font.leading) * EM) as i16).to_le_bytes());
    for g in &glyphs {
        body.extend_from_slice(&((i32::from(g.advance) * EM).clamp(-32768, 32767) as i16).to_le_bytes());
    }
    for g in &glyphs {
        let (a, b, c, d) = g.bounds;
        body.extend(rect(a * EM, b * EM, c * EM, d * EM));
    }
    let codes: std::collections::BTreeSet<u16> = glyphs.iter().map(|g| g.code).collect();
    let kerning: Vec<_> = font.kerning.iter().filter(|(a, b, _)| codes.contains(a) && codes.contains(b)).collect();
    body.extend_from_slice(&(kerning.len() as u16).to_le_bytes());
    for (a, b, adj) in kerning {
        body.extend_from_slice(&a.to_le_bytes());
        body.extend_from_slice(&b.to_le_bytes());
        body.extend_from_slice(&((i32::from(*adj) * EM) as i16).to_le_bytes());
    }
    body
}

/// `{export name: DefineFont3 body}` of a converted SWF's stream (its fonts and exports).
pub fn exported_fonts(tags: &[(u16, &[u8])]) -> BTreeMap<String, Vec<u8>> {
    let mut fonts = BTreeMap::new();
    let mut exports = Vec::new();
    for (code, body) in tags {
        if *code == DEFINE_FONT3 && body.len() >= 2 {
            fonts.insert(u16::from_le_bytes([body[0], body[1]]), body.to_vec());
        } else if *code == EXPORT_ASSETS
            && let Ok((_, items)) = parse_assets(body, *code)
        {
            exports.extend(items);
        }
    }
    exports.into_iter().filter_map(|(i, n)| fonts.get(&i).map(|f| (n, f.clone()))).collect()
}

// ------------------------------------------------------------------------------------------------- the converter

/// What the conversion did, for the host's report.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    pub images: Vec<(ExternalImage, bool)>,
    pub sub_images: usize,
    pub fonts: Vec<(u16, String, usize, usize)>,
    pub inlined_fonts: Vec<(u16, String, String)>,
    /// Partial fonts whose edit texts now use the movie's fuller font of the same name: (partial id, fuller id, name).
    pub merged_fonts: Vec<(u16, u16, String)>,
    pub text: TextCounts,
    pub dropped: BTreeMap<u16, usize>,
}

/// What the conversion asks of its caller.
pub trait Sources {
    /// The image an external image names (its file stem and export name), or `None` for a transparent stand-in.
    fn image(&mut self, image: &ExternalImage) -> Option<Rgba>;
    /// The exported fonts of the already converted library an import names (its URL, `/`-separated), if any.
    fn library_fonts(&mut self, url: &str) -> Option<BTreeMap<String, Vec<u8>>>;
    /// The `<StringAliasMap:Name>` texts the install defines (none by default).
    fn aliases(&self) -> BTreeMap<String, String> {
        BTreeMap::new()
    }
}

struct Converter<'s> {
    sources: &'s mut dyn Sources,
    aliases: BTreeMap<String, Vec<String>>,
    table: &'s BTreeMap<String, String>,
    markup: BTreeMap<String, String>,
    atlases: BTreeMap<u16, Rgba>,
    report: Report,
}

impl Converter<'_> {
    fn load(&mut self, info: &ExternalImage) -> (Rgba, bool) {
        let (w, h) = (u32::from(info.width), u32::from(info.height));
        match self.sources.image(info) {
            // BL2_MMO fork (decision 2026-12-14-01): a texture of another size than the tag's is the image stretched
            // to it (seen on the install: the legal screen's 700x394 logo is a 1024x512 texture whose picture fills
            // it), so it is scaled back, not cropped (cropping cut off the logos' lower parts).
            Some(img) if (img.width, img.height) != (w, h) => (img.resize(w, h), true),
            Some(img) => (img, true),
            None => (Rgba::transparent(w, h), false),
        }
    }

    fn inline_fonts(&mut self, code: u16, body: &[u8], out: &mut Vec<u8>) -> Result<(), GfxError> {
        let (url, items) = parse_assets(body, code)?;
        let fonts = self.sources.library_fonts(&url).unwrap_or_default();
        if items.is_empty() || items.iter().any(|(_, n)| !fonts.contains_key(n)) {
            write_tag(out, code, body);
            return Ok(());
        }
        let mut exports = Vec::new();
        exports.extend_from_slice(&(items.len() as u16).to_le_bytes());
        for (id, name) in &items {
            let font = &fonts[name];
            let mut b = id.to_le_bytes().to_vec();
            b.extend_from_slice(font.get(2..).unwrap_or_default());
            write_tag(out, DEFINE_FONT3, &b);
            self.report.inlined_fonts.push((*id, name.clone(), url.clone()));
            exports.extend_from_slice(&id.to_le_bytes());
            exports.extend(name.chars().map(|c| c as u32 as u8));
            exports.push(0);
        }
        write_tag(out, EXPORT_ASSETS, &exports);
        Ok(())
    }

    fn convert(&mut self, tags: &[(u16, &[u8])]) -> Result<Vec<u8>, GfxError> {
        let mut out = Vec::new();
        for &(code, body) in tags {
            match code {
                EXTERNAL_IMAGE2 => {
                    let info = parse_external(body)?;
                    let (image, found) = self.load(&info);
                    if body.get(2..4) == Some(&ATLAS_MARKER[..]) {
                        self.atlases.insert(u16_at(body, 0)?, image);
                    } else {
                        write_tag(&mut out, BITS_LOSSLESS2, &lossless2(info.id as u16, &image));
                    }
                    self.report.images.push((info, found));
                }
                SUB_IMAGE => {
                    let v: Vec<u16> = (0..6).map(|i| u16_at(body, i * 2)).collect::<Result<_, _>>()?;
                    let atlas = self
                        .atlases
                        .get(&v[1])
                        .ok_or_else(|| err(format!("DefineSubImage {} names unknown atlas {}", v[0], v[1])))?;
                    let cut = atlas.crop(u32::from(v[2]), u32::from(v[3]), u32::from(v[4]), u32::from(v[5]));
                    write_tag(&mut out, BITS_LOSSLESS2, &lossless2(v[0], &cut));
                    self.report.sub_images += 1;
                }
                DEFINE_SPRITE => {
                    let header = body.get(..4).ok_or_else(|| err("sprite shorter than its header"))?;
                    let inner = read_tags(body, 4, body.len())?;
                    let mut b = header.to_vec();
                    b.extend(self.convert(&inner)?);
                    write_tag(&mut out, DEFINE_SPRITE, &b);
                }
                COMPACTED_FONT => {
                    let font = decode_compacted_font(body)?;
                    write_tag(&mut out, DEFINE_FONT3, &define_font3(&font));
                    let aliases = self.aliases.get(&font.name).cloned().unwrap_or_default();
                    if !aliases.is_empty() {
                        let mut e = (aliases.len() as u16).to_le_bytes().to_vec();
                        for a in &aliases {
                            e.extend_from_slice(&font.id.to_le_bytes());
                            e.extend(a.chars().map(|c| c as u32 as u8));
                            e.push(0);
                        }
                        write_tag(&mut out, EXPORT_ASSETS, &e);
                    }
                    self.report.fonts.push((font.id, font.name.clone(), font.glyphs.len(), font.skipped.len()));
                }
                EDIT_TEXT => {
                    write_tag(&mut out, code, &localize_edit_text(body, self.table, &self.markup, &mut self.report.text))
                }
                DO_ACTION => write_tag(&mut out, code, &localize_actions(body, self.table, &mut self.report.text)),
                DO_INIT_ACTION => {
                    let mut b = body.get(..2).unwrap_or_default().to_vec();
                    b.extend(localize_actions(body.get(2..).unwrap_or_default(), self.table, &mut self.report.text));
                    write_tag(&mut out, code, &b);
                }
                IMPORT_ASSETS | IMPORT_ASSETS2 => {
                    let b = normalize_import_url(body);
                    self.inline_fonts(code, &b, &mut out)?;
                }
                c if c >= 1000 => *self.report.dropped.entry(c).or_default() += 1,
                _ => write_tag(&mut out, code, body),
            }
        }
        Ok(out)
    }
}

/// `(id, name, bold, italic, glyph count, name range)` of a DefineFont2 / DefineFont3 body.
fn font_header(body: &[u8]) -> Option<(u16, String, bool, bool, u16, std::ops::Range<usize>)> {
    let id = u16::from_le_bytes([*body.first()?, *body.get(1)?]);
    let flags = *body.get(2)?;
    let len = usize::from(*body.get(4)?);
    let name_at = 5..5 + len;
    let name: String = body.get(name_at.clone())?.iter().take_while(|&&c| c != 0).map(|&c| char::from(c)).collect();
    let glyphs = u16::from_le_bytes([*body.get(5 + len)?, *body.get(6 + len)?]);
    Some((id, name, flags & 0x01 != 0, flags & 0x02 != 0, glyphs, name_at))
}

/// The offset of a DefineEditText body's font id, when it has one (`HasFont` without `HasFontClass`).
fn edit_text_font_at(body: &[u8]) -> Option<usize> {
    let rect_bits = usize::from(*body.get(2)? >> 3);
    let flags_at = 2 + (5 + 4 * rect_bits).div_ceil(8);
    let (f1, _) = (*body.get(flags_at)?, *body.get(flags_at + 1)?);
    (f1 & 0x01 != 0 && body.len() >= flags_at + 4).then_some(flags_at + 2)
}

/// Module notes, "Two fonts of one movie with the same name": top-level tags of a converted stream.
pub fn merge_subset_fonts(stream: &[u8]) -> Result<(Vec<u8>, Vec<(u16, u16, String)>), GfxError> {
    let tags = read_tags(stream, 0, stream.len())?;
    let mut best: BTreeMap<(String, bool, bool), (u16, u16)> = BTreeMap::new();
    for &(code, body) in &tags {
        if (code == 48 || code == DEFINE_FONT3)
            && let Some((id, name, bold, italic, glyphs, _)) = font_header(body)
        {
            let e = best.entry((name.to_lowercase(), bold, italic)).or_insert((id, glyphs));
            if glyphs > e.1 {
                *e = (id, glyphs);
            }
        }
    }
    let mut map: BTreeMap<u16, (u16, String)> = BTreeMap::new();
    for &(code, body) in &tags {
        if (code == 48 || code == DEFINE_FONT3)
            && let Some((id, name, bold, italic, _, _)) = font_header(body)
            && let Some(&(full, _)) = best.get(&(name.to_lowercase(), bold, italic))
            && full != id
        {
            map.insert(id, (full, name));
        }
    }
    if map.is_empty() {
        return Ok((stream.to_vec(), Vec::new()));
    }
    let mut out = Vec::with_capacity(stream.len());
    for &(code, body) in &tags {
        if (code == 48 || code == DEFINE_FONT3)
            && let Some((id, name, _, _, _, at)) = font_header(body)
            && map.contains_key(&id)
        {
            let renamed = format!("{name} subset {id}");
            let mut b = body[..4].to_vec();
            b.push(renamed.len().min(255) as u8);
            b.extend(renamed.bytes().take(255));
            b.extend_from_slice(&body[at.end..]);
            write_tag(&mut out, code, &b);
        } else if code == EDIT_TEXT
            && let Some(at) = edit_text_font_at(body)
            && let Some((full, _)) = map.get(&u16::from_le_bytes([body[at], body[at + 1]]))
        {
            let mut b = body.to_vec();
            b[at..at + 2].copy_from_slice(&full.to_le_bytes());
            write_tag(&mut out, code, &b);
        } else {
            write_tag(&mut out, code, body);
        }
    }
    Ok((out, map.into_iter().map(|(id, (full, name))| (id, full, name)).collect()))
}

/// Converts a movie's decompressed stream (`version` from its header) into `FWS` SWF bytes.
pub fn convert(
    version: u8,
    body: &[u8],
    table: &BTreeMap<String, String>,
    sources: &mut dyn Sources,
) -> Result<(Vec<u8>, Report), GfxError> {
    let start = header_end(body)?;
    let tags = read_tags(body, start, body.len())?;
    let markup = sources.aliases();
    MARKUP.with(|m| *m.borrow_mut() = markup.clone());
    let mut c = Converter {
        sources,
        aliases: font_aliases(&tags),
        table,
        markup,
        atlases: BTreeMap::new(),
        report: Report::default(),
    };
    let converted = c.convert(&tags);
    MARKUP.with(|m| m.borrow_mut().clear());
    let converted = converted?;
    let (converted, merged) = merge_subset_fonts(&converted)?;
    c.report.merged_fonts = merged;
    let mut swf_body = body[..start].to_vec();
    swf_body.extend(converted);
    let mut out = b"FWS".to_vec();
    out.push(version);
    out.extend_from_slice(&((8 + swf_body.len()) as u32).to_le_bytes());
    out.extend(swf_body);
    Ok((out, c.report))
}

/// Lane R10-INVENTORY (BL2_MMO fork): a library movie's `ImportAssets(2)` tags, moved to the end of its top-level
/// stream (before `End`), the tags of one code and URL merged into one, in the order of their first appearance.
///
/// Why: Ruffle (THIRD_PARTY.md "Ruffle crates", read in its `MovieClip::preload` and `LoadManager::load_asset_movie`)
/// preloads an imported library once, and that preload stops at the library's first `ImportAssets` tag (it waits for
/// the nested import and is never resumed: only the root movie's preload is). So every export after a library's first
/// import was never registered: `SharedWillowInventory`'s `inventory - storage panel`, which the StatusMenu places as
/// `storagePanel`, is one, and the backpack panel was never made. With the imports last, every export registers first;
/// the import itself then registers its names, and the nested library fills them in when it loads (`export_assets`
/// registers into the importer by name). Only the first import tag of a library is still reached (each import ends
/// that preload): the count of later ones is returned, for the host's report. Not a game rule; Scaleform resolves
/// nested imports itself.
pub fn defer_library_imports(swf: &[u8]) -> Result<(Vec<u8>, usize, usize), GfxError> {
    let body = swf.get(8..).ok_or_else(|| err("SWF shorter than its header"))?;
    let start = header_end(body)?;
    let tags = read_tags(body, start, body.len())?;
    let mut merged: Vec<(u16, String, Vec<u8>, Vec<u8>)> = Vec::new(); // (code, url, prefix up to the count, entries)
    let mut rest = Vec::new();
    let mut moved = 0;
    for &(code, b) in &tags {
        if code == IMPORT_ASSETS || code == IMPORT_ASSETS2 {
            moved += 1;
            let url_end = b.iter().position(|&c| c == 0).ok_or_else(|| err("import URL not terminated"))?;
            let count_at = url_end + 1 + if code == IMPORT_ASSETS2 { 2 } else { 0 };
            let count = usize::from(u16_at(b, count_at)?);
            let entries = b.get(count_at + 2..).ok_or_else(|| err("import shorter than its count"))?;
            let url = String::from_utf8_lossy(&b[..url_end]).into_owned();
            // Each entry is a u16 id and a terminated name: checked, so a merge never misreads.
            let mut at = 0;
            for _ in 0..count {
                let n = entries.get(at + 2..).and_then(|r| r.iter().position(|&c| c == 0)).ok_or_else(|| err("import entry not terminated"))?;
                at += 2 + n + 1;
            }
            match merged.iter_mut().find(|m| m.0 == code && m.1 == url) {
                Some(m) => {
                    let c = u16::from_le_bytes([m.2[m.2.len() - 2], m.2[m.2.len() - 1]]) + count as u16;
                    let l = m.2.len();
                    m.2[l - 2..].copy_from_slice(&c.to_le_bytes());
                    m.3.extend_from_slice(&entries[..at]);
                }
                None => merged.push((code, url, b[..count_at + 2].to_vec(), entries[..at].to_vec())),
            }
        } else if code != 0 {
            rest.push((code, b));
        }
    }
    if moved == 0 {
        return Ok((swf.to_vec(), 0, 0));
    }
    let mut out_body = body[..start].to_vec();
    for (code, b) in rest {
        write_tag(&mut out_body, code, b);
    }
    let unreached = merged.len().saturating_sub(1);
    for (code, _, prefix, entries) in &merged {
        let mut b = prefix.clone();
        b.extend_from_slice(entries);
        write_tag(&mut out_body, *code, &b);
    }
    write_tag(&mut out_body, 0, &[]);
    let mut out = swf[..4].to_vec();
    out.extend_from_slice(&((8 + out_body.len()) as u32).to_le_bytes());
    out.extend(out_body);
    Ok((out, moved, unreached))
}

#[cfg(test)]
#[path = "gfx_tests.rs"]
mod tests;
