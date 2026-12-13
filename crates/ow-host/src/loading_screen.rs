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
//!
//! **Lane R7-POLISH: the level's own loading art and tips** ([`level_art`]). The install holds a loading picture per
//! level: `LT_<level>_SF.upk`, one `Texture2D` (2048 x 1024, its top mip resident), and `LT_Generic_SF` besides; and
//! a tip list per level next to the cooked folder, `Movies/<level>.txt` (a first line `1`, then `0,0,TIP_<n>` lines;
//! `Loading_Generic.txt` the fallback), whose texts are `TIP_<n>` of `[Subtitles]` in `Localization/INT/Subtitles.int`.
//! Which picture and list the native loading movie takes for a level is chosen natively and not read: the package
//! (or list) named after the level is taken, else one whose name matches with the underscores and case ignored
//! (`LT_Sanctuary_Hole_P` for `SanctuaryHole_P`, `LT_SanctuaryAir_P` for `Sanctuary_Air_P`), else the generic one.
//! UNVERIFIED. The picture is decoded with the host's texture reader (`ow_assets::texture`), fitted whole into the
//! window (its aspect kept, centred, black around it), and one tip of the list (chosen by the level's name and the
//! travel count, the host's choice; the game's is not read) is drawn with the loading text, in the host's block
//! letters, over the picture's black lower part. The game's layout (where the tip and text sit, their font, any
//! fade) is not readable here: UNVERIFIED. The stand-in above is drawn only when no picture reads.

use std::path::Path;
use std::time::Duration;

use crate::overlay::{Overlay, Rect, paint};

/// The loading screen's screenshot is taken after this many of its frames are presented.
pub const SHOT_FRAME: u64 = 10;

/// How many rectangles the screen may draw: the background, the bar, the block, and the text's runs.
const MAX_RECTS: usize = 4096; // Lane R7-POLISH: room for a tip's letters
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
        // Lane R7-POLISH: the marks the tips use.
        ',' => ["     ", "     ", "     ", "     ", "     ", " ##  ", "  #  "],
        '!' => ["  #  ", "  #  ", "  #  ", "  #  ", "  #  ", "     ", "  #  "],
        '?' => [" ### ", "#   #", "    #", "   # ", "  #  ", "     ", "  #  "],
        '\'' => ["  #  ", "  #  ", "     ", "     ", "     ", "     ", "     "],
        ':' => ["     ", " ##  ", " ##  ", "     ", " ##  ", " ##  ", "     "],
        ';' => ["     ", " ##  ", " ##  ", "     ", " ##  ", "  #  ", " #   "],
        '(' => ["   # ", "  #  ", " #   ", " #   ", " #   ", "  #  ", "   # "],
        ')' => [" #   ", "  #  ", "   # ", "   # ", "   # ", "  #  ", " #   "],
        '[' => [" ### ", " #   ", " #   ", " #   ", " #   ", " #   ", " ### "],
        ']' => [" ### ", "   # ", "   # ", "   # ", "   # ", "   # ", " ### "],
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
    text_line(&mut out, w, h * 0.5 - 3.5 * cell, cell, message);
    bar(&mut out, w, h * 0.5 + 6.0 * cell, cell, elapsed);
    out
}

/// One centred line of `text` in the block letters, its top at `y0`, cells of `cell` pixels.
fn text_line(out: &mut Vec<Rect>, w: f32, y0: f32, cell: f32, text: &str) {
    let glyphs: Vec<[&str; 7]> = text.chars().filter_map(glyph).collect();
    let advance = 6.0 * cell;
    let width = advance * glyphs.len() as f32 - cell;
    let x0 = (w - width) / 2.0;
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
}

/// The bar with its sliding block, its top at `by0`, while loading (`elapsed`).
fn bar(out: &mut Vec<Rect>, w: f32, by0: f32, cell: f32, elapsed: Option<Duration>) {
    if let Some(t) = elapsed {
        let (bx0, bx1) = (w * 0.3, w * 0.7);
        let by1 = by0 + cell;
        out.push(Rect::new(bx0, by0, bx1, by1, BAR));
        let block = (bx1 - bx0) * 0.15;
        let phase = (t.as_secs_f64() / SLIDE_SECONDS).fract() as f32;
        let x = bx0 + (bx1 - bx0 - block) * phase;
        out.push(Rect::new(x, by0, x + block, by1, TEXT));
    }
}

// ------------------------------------------------------------------------------------- level art (R7-POLISH)

/// Lane R7-POLISH: a level's loading picture and tip, as read ([`level_art`]).
#[derive(Debug, Clone, PartialEq)]
pub struct LevelArt {
    pub width: u32,
    pub height: u32,
    /// RGBA, rows top first, as decoded (sRGB bytes).
    pub rgba: Vec<u8>,
    /// The package it came from.
    pub source: String,
    /// The tip drawn, and where it came from.
    pub tip: Option<String>,
    pub tip_source: String,
}

/// The tip text's height as a share of the screen's (the host's).
const TIP_HEIGHT: f32 = 0.022;
/// A tip line's widest share of the screen.
const TIP_WIDTH: f32 = 0.8;

/// A name with its underscores taken out, lower case: the loose match of the module notes.
fn loose(name: &str) -> String {
    name.chars().filter(|c| *c != '_').flat_map(char::to_lowercase).collect()
}

/// The file of `dir` named `<prefix><map><suffix>`, else one whose middle matches `map` loosely; `None` when neither.
pub fn match_file(names: &[String], prefix: &str, map: &str, suffix: &str) -> Option<String> {
    let exact = format!("{prefix}{map}{suffix}");
    if let Some(n) = names.iter().find(|n| n.eq_ignore_ascii_case(&exact)) {
        return Some(n.clone());
    }
    let want = loose(map);
    names
        .iter()
        .find(|n| {
            n.len() > prefix.len() + suffix.len()
                && n[..prefix.len()].eq_ignore_ascii_case(prefix)
                && n[n.len() - suffix.len()..].eq_ignore_ascii_case(suffix)
                && loose(&n[prefix.len()..n.len() - suffix.len()]) == want
        })
        .cloned()
}

/// The `TIP_<n>` keys of a tip list's text (`0,0,TIP_<n>` lines; the first line and anything else skipped).
pub fn tip_keys(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|l| {
            let mut f = l.trim().split(',');
            let (_, _, k) = (f.next()?, f.next()?, f.next()?);
            let k = k.trim();
            k.starts_with("TIP_").then(|| k.to_string())
        })
        .collect()
}

/// `text` broken into lines of at most `max` characters at spaces (a longer word stands alone).
pub fn wrap(text: &str, max: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        if !line.is_empty() && line.chars().count() + 1 + word.chars().count() > max {
            lines.push(std::mem::take(&mut line));
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

/// The first `Texture2D` export of the package at `path`, decoded (its largest mip with data).
fn package_picture(path: &Path) -> Result<(u32, u32, Vec<u8>), String> {
    let pkg = ow_package::package::Package::load(path).map_err(|e| format!("{e:?}"))?;
    let tfc = path.parent().unwrap_or(Path::new("."));
    let mut last = "no Texture2D export".to_string();
    for i in 1..=pkg.exports.len() as i32 {
        match ow_assets::texture::read_texture(
            &pkg,
            i,
            ow_object::prefix::PropertyPrefix::Ordinary.bytes(),
            &ow_package::props::NoArrayTypes,
            tfc,
        ) {
            Ok(t) => {
                let m = t.mips.first().ok_or("the texture has no mip with data")?;
                return Ok((m.width, m.height, m.rgba.clone()));
            }
            Err(e) => last = format!("export {i}: {e:?}"),
        }
    }
    Err(last)
}

/// Lane R7-POLISH: `map`'s loading picture and one tip (module notes); `pick` chooses the tip (the host's). `None`
/// when no picture reads; the lines say what was read.
pub fn level_art(cooked: &Path, map: &str, pick: u64) -> (Option<LevelArt>, Vec<String>) {
    let mut lines = Vec::new();
    let names = |dir: &Path| -> Vec<String> {
        std::fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|e| e.file_name().into_string().ok()).collect()
    };
    let cooked_names = names(cooked);
    let package = match_file(&cooked_names, "LT_", map, "_SF.upk").or_else(|| match_file(&cooked_names, "LT_", "Generic", "_SF.upk"));
    let Some(package) = package else {
        lines.push(format!("loading art (R7-POLISH): no LT_ package for {map} and no LT_Generic_SF: the stand-in"));
        return (None, lines);
    };
    let (width, height, rgba) = match package_picture(&cooked.join(&package)) {
        Ok(p) => p,
        Err(e) => {
            lines.push(format!("loading art (R7-POLISH): {package} did not read ({e}): the stand-in"));
            return (None, lines);
        }
    };
    // The tip list and the tips' texts.
    let game = cooked.parent().unwrap_or(Path::new("."));
    let movies = game.join("Movies");
    let movie_names = names(&movies);
    let list = match_file(&movie_names, "", map, ".txt").or_else(|| match_file(&movie_names, "", "Loading_Generic", ".txt"));
    let keys = list.as_ref().and_then(|l| std::fs::read(movies.join(l)).ok()).map(|b| tip_keys(&decode_int(&b))).unwrap_or_default();
    let subtitles = std::fs::read(game.join("Localization").join("INT").join("Subtitles.int")).ok().map(|b| decode_int(&b));
    let (tip, tip_source) = match (keys.is_empty(), &subtitles) {
        (false, Some(text)) => {
            let key = &keys[(pick % keys.len() as u64) as usize];
            match ini_value(text, "Subtitles", key) {
                Some(t) => (Some(t), format!("{key} of {} ({} tips)", list.clone().unwrap_or_default(), keys.len())),
                None => (None, format!("{key} is not in Subtitles.int")),
            }
        }
        (true, _) => (None, format!("no tip list for {map} under {}", movies.display())),
        (false, None) => (None, "Subtitles.int did not read".to_string()),
    };
    lines.push(format!("loading art (R7-POLISH): {package} {width} x {height}; tip: {tip_source}"));
    (Some(LevelArt { width, height, rgba, source: package, tip, tip_source }), lines)
}

/// Lane R7-POLISH: where a `w` x `h` picture sits fitted whole in `size`, aspect kept and centred: x0, y0, x1, y1.
pub fn fit(size: (u32, u32), w: u32, h: u32) -> (f32, f32, f32, f32) {
    let (sw, sh) = (size.0 as f32, size.1 as f32);
    if w == 0 || h == 0 {
        return (0.0, 0.0, sw, sh);
    }
    let scale = (sw / w as f32).min(sh / h as f32);
    let (dw, dh) = (w as f32 * scale, h as f32 * scale);
    let (x0, y0) = ((sw - dw) / 2.0, (sh - dh) / 2.0);
    (x0, y0, x0 + dw, y0 + dh)
}

/// Lane R7-POLISH: the rectangles drawn over the picture: the loading text, the tip's lines and the bar, in the lower
/// part of the screen (the host's layout, module notes). No background: the picture is under them.
pub fn art_rects(size: (u32, u32), message: &str, tip: Option<&str>, elapsed: Option<Duration>) -> Vec<Rect> {
    let (w, h) = (size.0 as f32, size.1 as f32);
    let mut out = Vec::new();
    if size.0 == 0 || size.1 == 0 {
        return out;
    }
    let cell = (h * TEXT_HEIGHT * 0.6 / 7.0).max(1.0);
    text_line(&mut out, w, h * 0.80, cell, message);
    let tcell = (h * TIP_HEIGHT / 7.0).max(1.0);
    let max = ((w * TIP_WIDTH) / (6.0 * tcell)).floor().max(8.0) as usize;
    let mut y = h * 0.80 + 10.0 * cell;
    for line in tip.map(|t| wrap(t, max)).unwrap_or_default().iter().take(4) {
        text_line(&mut out, w, y, tcell, line);
        y += 10.0 * tcell;
    }
    bar(&mut out, w, h * 0.96, cell * 0.5, elapsed);
    out
}

/// Lane R7-POLISH: the screen with the level's picture, as RGBA pixels (for a screenshot): black, the picture fitted
/// (nearest sample), then [`art_rects`].
pub fn rgba_art(size: (u32, u32), message: &str, art: &LevelArt, elapsed: Option<Duration>) -> Vec<u8> {
    let (sw, sh) = (size.0 as usize, size.1 as usize);
    let mut out = vec![0u8; sw * sh * 4];
    for px in out.chunks_exact_mut(4) {
        px[3] = 255;
    }
    let (x0, y0, x1, y1) = fit(size, art.width, art.height);
    let (aw, ah) = (art.width as usize, art.height as usize);
    if art.rgba.len() >= aw * ah * 4 && x1 > x0 && y1 > y0 {
        for y in (y0.max(0.0) as usize)..(y1.min(sh as f32) as usize) {
            let v = (((y as f32 + 0.5 - y0) / (y1 - y0)) * ah as f32) as usize;
            for x in (x0.max(0.0) as usize)..(x1.min(sw as f32) as usize) {
                let u = (((x as f32 + 0.5 - x0) / (x1 - x0)) * aw as f32) as usize;
                let (u, v) = (u.min(aw - 1), v.min(ah - 1));
                let s = (v * aw + u) * 4;
                let d = (y * sw + x) * 4;
                out[d..d + 3].copy_from_slice(&art.rgba[s..s + 3]);
            }
        }
    }
    paint(&mut out, size.0, size.1, &art_rects(size, message, art.tip.as_deref(), elapsed));
    out
}

const IMAGE_SHADER: &str = "
struct Out { @builtin(position) position: vec4<f32>, @location(0) uv: vec2<f32> };
@group(0) @binding(0) var picture: texture_2d<f32>;
@group(0) @binding(1) var picture_sampler: sampler;
@group(0) @binding(2) var<uniform> place: vec4<f32>;
@vertex fn vs_main(@builtin(vertex_index) i: u32) -> Out {
    var corners = array<vec2<f32>, 6>(vec2(0.0, 0.0), vec2(1.0, 0.0), vec2(1.0, 1.0), vec2(0.0, 0.0), vec2(1.0, 1.0), vec2(0.0, 1.0));
    let c = corners[i];
    var o: Out;
    o.position = vec4<f32>(mix(place.x, place.z, c.x), mix(place.y, place.w, c.y), 0.0, 1.0);
    o.uv = c;
    return o;
}
@fragment fn fs_main(i: Out) -> @location(0) vec4<f32> { return vec4<f32>(textureSample(picture, picture_sampler, i.uv).rgb, 1.0); }
";

/// Lane R7-POLISH: the picture's GPU side: its texture's bind group and the place uniform. BL2_MMO fork (decision
/// 2026-12-12-13): also the movie player's ([`crate::bink`]), which rewrites the same texture each frame
/// ([`ImagePass::set_rgba`]).
pub(crate) struct ImagePass {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    place: wgpu::Buffer,
    srgb_target: bool,
    picture: Option<(wgpu::BindGroup, u32, u32)>,
    texture: Option<wgpu::Texture>,
}

impl ImagePass {
    pub(crate) fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> ImagePass {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("loading picture shader"),
            source: wgpu::ShaderSource::Wgsl(IMAGE_SHADER.into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("loading picture"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                    count: None,
                },
            ],
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("loading picture"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("loading picture"),
            layout: Some(&pl),
            vertex: wgpu::VertexState { module: &shader, entry_point: Some("vs_main"), compilation_options: Default::default(), buffers: &[] },
            primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleList, cull_mode: None, ..Default::default() },
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format, blend: Some(wgpu::BlendState::REPLACE), write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("loading picture"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let place = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("loading picture place"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        ImagePass { pipeline, layout, sampler, place, srgb_target: format.is_srgb(), picture: None, texture: None }
    }

    fn set(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, art: Option<&LevelArt>) {
        self.picture = None;
        self.texture = None;
        let Some(a) = art else { return };
        self.set_rgba(device, queue, a.width, a.height, &a.rgba);
    }

    /// The picture: `w` x `h` RGBA (sRGB bytes, rows top first). The texture is rewritten in place when the size is
    /// the one already held (a movie's frames), else made anew. A short or empty picture clears it.
    pub(crate) fn set_rgba(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, w: u32, h: u32, rgba: &[u8]) {
        if w == 0 || h == 0 || rgba.len() < w as usize * h as usize * 4 {
            self.picture = None;
            self.texture = None;
            return;
        }
        let size = wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 };
        let layout = wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4 * w), rows_per_image: Some(h) };
        let bytes = &rgba[..w as usize * h as usize * 4];
        if let (Some(t), Some((_, pw, ph))) = (&self.texture, &self.picture)
            && (*pw, *ph) == (w, h)
        {
            queue.write_texture(
                wgpu::TexelCopyTextureInfo { texture: t, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                bytes,
                layout,
                size,
            );
            return;
        }
        // The bytes are sRGB: an sRGB view decodes them for an sRGB target, which encodes them again.
        let format = if self.srgb_target { wgpu::TextureFormat::Rgba8UnormSrgb } else { wgpu::TextureFormat::Rgba8Unorm };
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("loading picture"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            bytes,
            layout,
            size,
        );
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("loading picture"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                wgpu::BindGroupEntry { binding: 2, resource: self.place.as_entire_binding() },
            ],
        });
        self.picture = Some((group, w, h));
        self.texture = Some(texture);
    }

    /// Clears `target` to black and draws the picture fitted; false when there is no picture.
    pub(crate) fn encode(&self, queue: &wgpu::Queue, encoder: &mut wgpu::CommandEncoder, target: &wgpu::TextureView, size: (u32, u32)) -> bool {
        let Some((group, w, h)) = &self.picture else { return false };
        if size.0 == 0 || size.1 == 0 {
            return false;
        }
        let (x0, y0, x1, y1) = fit(size, *w, *h);
        let (sw, sh) = (size.0 as f32, size.1 as f32);
        let place = [x0 / sw * 2.0 - 1.0, 1.0 - y0 / sh * 2.0, x1 / sw * 2.0 - 1.0, 1.0 - y1 / sh * 2.0];
        let bytes: Vec<u8> = place.iter().flat_map(|v| v.to_le_bytes()).collect();
        queue.write_buffer(&self.place, 0, &bytes);
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("loading picture"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, group, &[]);
        pass.draw(0..6, 0..1);
        true
    }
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
    /// Lane R7-POLISH: the level's picture, and its tip.
    image: ImagePass,
    tip: Option<String>,
}

impl LoadingScreen {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> LoadingScreen {
        LoadingScreen { overlay: Overlay::with_capacity(device, format, MAX_RECTS), image: ImagePass::new(device, format), tip: None }
    }

    /// Lane R7-POLISH: the picture and tip of the travel now loading (`None`: the stand-in).
    pub fn set_art(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, art: Option<&LevelArt>) {
        self.image.set(device, queue, art);
        self.tip = art.and_then(|a| a.tip.clone());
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
        // Lane R7-POLISH: the level's picture when one read, else the stand-in.
        if self.image.encode(queue, encoder, target, size) {
            self.overlay.encode(queue, encoder, target, size, &art_rects(size, message, self.tip.as_deref(), elapsed));
        } else {
            self.overlay.encode(queue, encoder, target, size, &rects(size, message, elapsed));
        }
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

    // Lane R7-POLISH: the level art's name rules, tip lists and layout (invented names and texts).
    #[test]
    fn the_level_package_matches_exactly_then_loosely() {
        let names: Vec<String> = ["LT_Sanctuary_P_SF.upk", "LT_Sanctuary_Hole_P_SF.upk", "LT_SanctuaryAir_P_SF.upk", "LT_Generic_SF.upk"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(match_file(&names, "LT_", "Sanctuary_P", "_SF.upk").as_deref(), Some("LT_Sanctuary_P_SF.upk"));
        assert_eq!(match_file(&names, "LT_", "SanctuaryHole_P", "_SF.upk").as_deref(), Some("LT_Sanctuary_Hole_P_SF.upk"));
        assert_eq!(match_file(&names, "LT_", "Sanctuary_Air_P", "_SF.upk").as_deref(), Some("LT_SanctuaryAir_P_SF.upk"));
        assert_eq!(match_file(&names, "LT_", "Nowhere_P", "_SF.upk"), None);
    }

    #[test]
    fn tip_lists_and_wrapping() {
        assert_eq!(tip_keys("1\r\n0,0,TIP_3\r\n0,0,TIP_10\r\nnoise\r\n"), vec!["TIP_3".to_string(), "TIP_10".to_string()]);
        assert_eq!(wrap("aa bb cc dd", 5), vec!["aa bb", "cc dd"]);
        assert_eq!(wrap("toolongword x", 4), vec!["toolongword", "x"]);
    }

    #[test]
    fn the_picture_fits_whole_and_centred() {
        assert_eq!(fit((1280, 720), 2048, 1024), (0.0, 40.0, 1280.0, 680.0));
        assert_eq!(fit((1000, 1000), 100, 100), (0.0, 0.0, 1000.0, 1000.0));
        let art = LevelArt { width: 2, height: 1, rgba: vec![255, 0, 0, 255, 0, 255, 0, 255], source: "x".into(), tip: Some("A TIP".into()), tip_source: String::new() };
        let px = rgba_art((40, 40), "AB", &art, None);
        let at = |x: usize, y: usize| px[(y * 40 + x) * 4..(y * 40 + x) * 4 + 4].to_vec();
        assert_eq!(at(0, 0), vec![0, 0, 0, 255]);
        assert_eq!(at(5, 15)[..3], [255, 0, 0]);
        assert_eq!(at(35, 15)[..3], [0, 255, 0]);
        assert!(!art_rects((1280, 720), "LOADING", art.tip.as_deref(), Some(Duration::ZERO)).is_empty());
        let long = "word ".repeat(60);
        assert!(art_rects((1280, 720), "LOADING", Some(&long), Some(Duration::ZERO)).len() <= MAX_RECTS);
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
