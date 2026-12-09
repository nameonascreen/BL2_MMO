//! Owner: lane R6-TRAVEL (BL2_MMO fork). The loading screen the play window shows while a level loads
//! (`crate::level_load`). AI-assisted (Claude Code).
//!
//! **What the game shows** (script and packages, `crate::level_load` module notes): its loading movie, played by
//! native code: the Bink movie `WillowPlayerController.BinkLoadingMovieName` ("Loading.bik") or, when the native
//! `UseScaleformLoadingMovie` says so, `ScaleformLoadingMovieName` ("Generic.swf"); a travel names the destination
//! level as the movie (`ClientFindPlayMovie`). Neither movie is a package object, so neither can go through the UI
//! movies' Ruffle overlay (which plays the packages' `SwfMovie`s), and the host has no Bink decoder (adding one is a
//! new dependency, a maintainer decision). Which file the native picks for a level name is not read. UNVERIFIED.
//!
//! **What this shows instead** (a host stand-in, not the game's art): black, the colour of the loader map's only
//! material (`Common_Materials.Environment.Master_Black`), with the install's own loading text
//! (`WillowGameViewportClient.LoadingMessage`, read from `WillowGame.int`) in a plain block letter face of the host's,
//! and a block that slides along a bar while the level loads (the host's; the load reports no fraction done). The
//! window draws it with an overlay pass ([`LoadingScreen`]); a screenshot paints the same rectangles ([`rgba`]).

use std::path::Path;
use std::time::Duration;

use crate::overlay::{Overlay, Rect, paint};

/// The loading screen's screenshot is taken after this many of its frames are presented.
pub const SHOT_FRAME: u64 = 10;

/// How many rectangles the screen may draw: the background, the bar, the block, and the text's runs.
const MAX_RECTS: usize = 512;
/// The text's height as a share of the screen's, and the gap between letters in letter cells.
const TEXT_HEIGHT: f32 = 0.05;
/// How long the sliding block takes to cross the bar.
const SLIDE_SECONDS: f64 = 2.0;

const BLACK: [u8; 4] = [0, 0, 0, 255];
const TEXT: [u8; 4] = [235, 235, 235, 255];
const BAR: [u8; 4] = [60, 60, 60, 255];

/// A 5 x 7 block letter face for A to Z, digits, and a few marks (the host's own; rows top first, `#` filled).
fn glyph(c: char) -> Option<[&'static str; 7]> {
    Some(match c.to_ascii_uppercase() {
        'A' => [" ### ", "#   #", "#   #", "#####", "#   #", "#   #", "#   #"],
        'B' => ["#### ", "#   #", "#   #", "#### ", "#   #", "#   #", "#### "],
        'C' => [" ### ", "#   #", "#    ", "#    ", "#    ", "#   #", " ### "],
        'D' => ["#### ", "#   #", "#   #", "#   #", "#   #", "#   #", "#### "],
        'E' => ["#####", "#    ", "#    ", "#### ", "#    ", "#    ", "#####"],
        'F' => ["#####", "#    ", "#    ", "#### ", "#    ", "#    ", "#    "],
        'G' => [" ### ", "#   #", "#    ", "# ###", "#   #", "#   #", " ####"],
        'H' => ["#   #", "#   #", "#   #", "#####", "#   #", "#   #", "#   #"],
        'I' => [" ### ", "  #  ", "  #  ", "  #  ", "  #  ", "  #  ", " ### "],
        'J' => ["  ###", "   # ", "   # ", "   # ", "   # ", "#  # ", " ##  "],
        'K' => ["#   #", "#  # ", "# #  ", "##   ", "# #  ", "#  # ", "#   #"],
        'L' => ["#    ", "#    ", "#    ", "#    ", "#    ", "#    ", "#####"],
        'M' => ["#   #", "## ##", "# # #", "# # #", "#   #", "#   #", "#   #"],
        'N' => ["#   #", "##  #", "# # #", "#  ##", "#   #", "#   #", "#   #"],
        'O' => [" ### ", "#   #", "#   #", "#   #", "#   #", "#   #", " ### "],
        'P' => ["#### ", "#   #", "#   #", "#### ", "#    ", "#    ", "#    "],
        'Q' => [" ### ", "#   #", "#   #", "#   #", "# # #", "#  # ", " ## #"],
        'R' => ["#### ", "#   #", "#   #", "#### ", "# #  ", "#  # ", "#   #"],
        'S' => [" ####", "#    ", "#    ", " ### ", "    #", "    #", "#### "],
        'T' => ["#####", "  #  ", "  #  ", "  #  ", "  #  ", "  #  ", "  #  "],
        'U' => ["#   #", "#   #", "#   #", "#   #", "#   #", "#   #", " ### "],
        'V' => ["#   #", "#   #", "#   #", "#   #", "#   #", " # # ", "  #  "],
        'W' => ["#   #", "#   #", "#   #", "# # #", "# # #", "# # #", " # # "],
        'X' => ["#   #", "#   #", " # # ", "  #  ", " # # ", "#   #", "#   #"],
        'Y' => ["#   #", "#   #", " # # ", "  #  ", "  #  ", "  #  ", "  #  "],
        'Z' => ["#####", "    #", "   # ", "  #  ", " #   ", "#    ", "#####"],
        '0' => [" ### ", "#   #", "#  ##", "# # #", "##  #", "#   #", " ### "],
        '1' => ["  #  ", " ##  ", "  #  ", "  #  ", "  #  ", "  #  ", " ### "],
        '2' => [" ### ", "#   #", "    #", "   # ", "  #  ", " #   ", "#####"],
        '3' => ["#####", "   # ", "  #  ", "   # ", "    #", "#   #", " ### "],
        '4' => ["   # ", "  ## ", " # # ", "#  # ", "#####", "   # ", "   # "],
        '5' => ["#####", "#    ", "#### ", "    #", "    #", "#   #", " ### "],
        '6' => ["  ## ", " #   ", "#    ", "#### ", "#   #", "#   #", " ### "],
        '7' => ["#####", "    #", "   # ", "  #  ", " #   ", " #   ", " #   "],
        '8' => [" ### ", "#   #", "#   #", " ### ", "#   #", "#   #", " ### "],
        '9' => [" ### ", "#   #", "#   #", " ####", "    #", "   # ", " ##  "],
        '.' => ["     ", "     ", "     ", "     ", "     ", " ##  ", " ##  "],
        '-' => ["     ", "     ", "     ", "#####", "     ", "     ", "     "],
        ' ' => ["     "; 7],
        _ => return None,
    })
}

/// The screen's rectangles for a `size` drawable: the background, `message` centred, and, while loading
/// (`elapsed`), the bar with its sliding block.
pub fn rects(size: (u32, u32), message: &str, elapsed: Option<Duration>) -> Vec<Rect> {
    let (w, h) = (size.0 as f32, size.1 as f32);
    let mut out = vec![Rect::new(0.0, 0.0, w, h, BLACK)];
    if size.0 == 0 || size.1 == 0 {
        return out;
    }
    let cell = (h * TEXT_HEIGHT / 7.0).max(1.0);
    let glyphs: Vec<[&str; 7]> = message.chars().filter_map(glyph).collect();
    let advance = 6.0 * cell;
    let width = advance * glyphs.len() as f32 - cell;
    let (x0, y0) = ((w - width) / 2.0, h * 0.5 - 3.5 * cell);
    for (i, g) in glyphs.iter().enumerate() {
        let gx = x0 + advance * i as f32;
        for (row, line) in g.iter().enumerate() {
            // One rectangle per run of filled cells in the row.
            let bytes = line.as_bytes();
            let mut col = 0;
            while col < bytes.len() {
                if bytes[col] != b'#' {
                    col += 1;
                    continue;
                }
                let start = col;
                while col < bytes.len() && bytes[col] == b'#' {
                    col += 1;
                }
                let y = y0 + row as f32 * cell;
                out.push(Rect::new(gx + start as f32 * cell, y, gx + col as f32 * cell, y + cell, TEXT));
            }
        }
    }
    if let Some(t) = elapsed {
        let (bx0, bx1) = (w * 0.3, w * 0.7);
        let (by0, by1) = (h * 0.5 + 6.0 * cell, h * 0.5 + 7.0 * cell);
        out.push(Rect::new(bx0, by0, bx1, by1, BAR));
        let block = (bx1 - bx0) * 0.15;
        let phase = (t.as_secs_f64() / SLIDE_SECONDS).fract() as f32;
        let x = bx0 + (bx1 - bx0 - block) * phase;
        out.push(Rect::new(x, by0, x + block, by1, TEXT));
    }
    out
}

/// The screen as RGBA pixels (sRGB, rows top first), for a screenshot: the same rectangles the window draws.
pub fn rgba(size: (u32, u32), message: &str, elapsed: Option<Duration>) -> Vec<u8> {
    let mut out = vec![0u8; size.0 as usize * size.1 as usize * 4];
    paint(&mut out, size.0, size.1, &rects(size, message, elapsed));
    out
}

/// The window's loading screen pass.
pub struct LoadingScreen {
    overlay: Overlay,
}

impl LoadingScreen {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> LoadingScreen {
        LoadingScreen { overlay: Overlay::with_capacity(device, format, MAX_RECTS) }
    }

    /// Draws the screen over `target` (`size` pixels).
    pub fn encode(
        &self,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        size: (u32, u32),
        message: &str,
        elapsed: Option<Duration>,
    ) {
        self.overlay.encode(queue, encoder, target, size, &rects(size, message, elapsed));
    }
}

/// The loading text: `LoadingMessage` of `[WillowGameViewportClient]` in the install's `WillowGame.int`, else of
/// `[GameViewportClient]` in `Engine.int`, quotes taken off; "LOADING" (the host's) when neither reads.
pub fn loading_message(cooked: &Path) -> String {
    let int = cooked.parent().map(|g| g.join("Localization").join("INT"));
    let read = |file: &str, section: &str| -> Option<String> {
        let bytes = std::fs::read(int.as_ref()?.join(file)).ok()?;
        ini_value(&decode_int(&bytes), section, "LoadingMessage")
    };
    read("WillowGame.int", "WillowGameViewportClient")
        .or_else(|| read("Engine.int", "GameViewportClient"))
        .unwrap_or_else(|| "LOADING".to_string())
}

/// A localization file's text: UTF-16 little-endian after its byte order mark, else UTF-8.
fn decode_int(bytes: &[u8]) -> String {
    match bytes {
        [0xFF, 0xFE, rest @ ..] => {
            let units: Vec<u16> = rest.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            String::from_utf16_lossy(&units)
        }
        _ => String::from_utf8_lossy(bytes).into_owned(),
    }
}

/// `key`'s value in `[section]` of ini text, surrounding quotes taken off; `None` when missing or empty.
fn ini_value(text: &str, section: &str, key: &str) -> Option<String> {
    let mut inside = false;
    for line in text.lines() {
        let line = line.trim();
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            inside = name.eq_ignore_ascii_case(section);
            continue;
        }
        if inside
            && let Some((k, v)) = line.split_once('=')
            && k.trim().eq_ignore_ascii_case(key)
        {
            let v = v.trim().trim_matches('"').trim();
            return (!v.is_empty()).then(|| v.to_string());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_message_is_read_from_its_section_only() {
        let text = "[Other]\nLoadingMessage=\"NO\"\n[WillowGameViewportClient]\nConnectingMessage=\"C\"\nLoadingMessage=\"WAIT\"\n";
        assert_eq!(ini_value(text, "WillowGameViewportClient", "LoadingMessage").as_deref(), Some("WAIT"));
        assert_eq!(ini_value(text, "Missing", "LoadingMessage"), None);
        assert_eq!(ini_value("[S]\nLoadingMessage=\"\"\n", "S", "LoadingMessage"), None);
    }

    #[test]
    fn utf16_files_decode() {
        let mut bytes = vec![0xFF, 0xFE];
        for u in "[S]\r\nK=V".encode_utf16() {
            bytes.extend_from_slice(&u.to_le_bytes());
        }
        assert_eq!(ini_value(&decode_int(&bytes), "S", "K").as_deref(), Some("V"));
    }

    #[test]
    fn the_screen_is_black_with_the_text_centred_and_the_bar_while_loading() {
        let r = rects((1280, 720), "AB", None);
        assert_eq!(r[0].srgb, BLACK);
        assert!(r.len() > 1 && r[1..].iter().all(|x| x.srgb == TEXT));
        let (min, max) = r[1..].iter().fold((f32::MAX, f32::MIN), |(a, b), x| (a.min(x.x0), b.max(x.x1)));
        assert!(((min + max) / 2.0 - 640.0).abs() < 1.0);
        let loading = rects((1280, 720), "AB", Some(Duration::from_millis(500)));
        assert_eq!(loading.len(), r.len() + 2);
        assert!(rects((1280, 720), "AB~", None).len() == r.len(), "unknown characters draw nothing");
        assert!(rects((1280, 720), "LOADING", Some(Duration::ZERO)).len() <= MAX_RECTS);
        let px = rgba((64, 36), "A", None);
        assert_eq!(&px[0..4], &BLACK);
    }
}
