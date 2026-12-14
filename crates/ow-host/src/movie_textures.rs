//! BL2_MMO fork (decision 2026-12-13-20): in-world movie textures (`Engine.TextureMovie`): Angel's monitors, the
//! echo holo-videos, the Vault chamber's screens. AI-assisted (Claude Code).
//!
//! A `TextureMovie` export holds no picture data in BL2's packages. It names a Bink file (`MovieName`, else the
//! export's own name) that streams from the install's `Movies` folder, and gives the texture's size (`SizeX`,
//! `SizeY`). The host decodes Bink through FFmpeg (`crate::bink`). Here:
//! 1. **Decode side.** The texture decode registers the movie ([`note_export`]) and refuses the texture, so the
//!    renderer's fetch falls through to [`create`].
//! 2. **Render side.** [`create`] makes a writable sRGB RGBA texture of that size, black until the first picture, and
//!    keeps it as a feed.
//! 3. **Playing.** Each frame ([`update`]), a feed whose movie plays starts a silent playback of its file, and each new
//!    picture is written into the texture, resampled to the texture's size when the two differ.
//! 4. **Ending.** At the end a `Looping` movie starts again; one that does not loop keeps its last picture.
//! 5. **Play state.** A movie plays from the start when `AutoPlay` is set. The world's `TextureMovie.Play`, `Pause` and
//!    `Stop` natives ([`set_state`]) change that, keyed by the movie's object name.
//!
//! `Looping` and `AutoPlay` default to true when the tags leave them out (stock UE3's class defaults, UNVERIFIED for
//! BL2). Sound is not played: the in-world movies' own audio tracks are not heard. A movie whose file the install does
//! not have stays black (reported once). `OW_MOVIE_TEXTURE_FILE=<bik name>` plays that file on every movie texture
//! (a test override). Every rule here is UNVERIFIED in the running game.

use std::cell::RefCell;
use std::sync::Mutex;

/// What the decode side learned of a movie texture.
#[derive(Debug, Clone, PartialEq)]
pub struct MovieInfo {
    pub path: String,
    pub movie: String,
    pub size: (u32, u32),
    pub looping: bool,
    pub autoplay: bool,
}

static REGISTRY: Mutex<Vec<MovieInfo>> = Mutex::new(Vec::new());
/// The world's play state by the movie's object name (lower case): true playing, false stopped or paused.
static STATE: Mutex<Vec<(String, bool)>> = Mutex::new(Vec::new());

fn leaf(path: &str) -> String {
    path.rsplit('.').next().unwrap_or(path).to_ascii_lowercase()
}

/// Reads movie texture export `export` of `pkg` (texture path `path`) and registers it.
pub fn note_export(pkg: &ow_package::package::Package, export: i32, path: &str) -> Result<MovieInfo, String> {
    use ow_package::props::PropValue;
    let tags = ow_package::props::read_tagged(
        pkg,
        export,
        ow_object::prefix::PropertyPrefix::Ordinary.bytes(),
        &ow_package::props::NoArrayTypes,
    )
    .map_err(|e| e.to_string())?;
    let find = |name: &str| tags.entries.iter().find(|e| e.name.eq_ignore_ascii_case(name)).map(|e| e.value.clone());
    let int = |name: &str| match find(name) {
        Some(PropValue::Int(n)) if n > 0 => Some(n as u32),
        _ => None,
    };
    let flag = |name: &str| match find(name) {
        Some(PropValue::Bool(b)) => b,
        _ => true,
    };
    let movie = match find("MovieName") {
        Some(PropValue::Str(s)) if !s.trim().is_empty() => s,
        _ => path.rsplit('.').next().unwrap_or(path).to_string(),
    };
    let info = MovieInfo {
        path: path.to_string(),
        movie,
        size: (int("SizeX").unwrap_or(256).min(4096), int("SizeY").unwrap_or(256).min(4096)),
        looping: flag("Looping"),
        autoplay: flag("AutoPlay"),
    };
    if let Ok(mut r) = REGISTRY.lock()
        && !r.iter().any(|m| m.path == info.path)
    {
        r.push(info.clone());
    }
    Ok(info)
}

/// The registered movie texture at `path`, if any.
pub fn info(path: &str) -> Option<MovieInfo> {
    REGISTRY.lock().ok()?.iter().find(|m| m.path == path).cloned()
}

/// The world's `TextureMovie` natives: the movie named `object` (its object path or name) plays or not.
pub fn set_state(object: &str, playing: bool) {
    let key = leaf(object);
    if let Ok(mut s) = STATE.lock() {
        match s.iter_mut().find(|(k, _)| *k == key) {
            Some(e) => e.1 = playing,
            None => s.push((key, playing)),
        }
    }
}

fn wanted(info: &MovieInfo) -> bool {
    let key = leaf(&info.path);
    STATE.lock().ok().and_then(|s| s.iter().find(|(k, _)| *k == key).map(|e| e.1)).unwrap_or(info.autoplay)
}

struct Feed {
    info: MovieInfo,
    texture: wgpu::Texture,
    playback: Option<crate::bink::Playback>,
    /// The file is missing or would not open: not tried again.
    failed: bool,
}

thread_local! {
    static FEEDS: RefCell<Vec<Feed>> = const { RefCell::new(Vec::new()) };
}

/// Makes the texture of movie `info` (black) and keeps it as a feed; its view for the material.
pub fn create(device: &wgpu::Device, queue: &wgpu::Queue, info: &MovieInfo) -> wgpu::TextureView {
    let (w, h) = info.size;
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("movie texture"),
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let black: Vec<u8> = [0u8, 0, 0, 255].repeat((w * h) as usize);
    write(queue, &texture, (w, h), &black);
    let view = texture.create_view(&Default::default());
    FEEDS.with(|f| f.borrow_mut().push(Feed { info: info.clone(), texture, playback: None, failed: false }));
    view
}

fn write(queue: &wgpu::Queue, texture: &wgpu::Texture, (w, h): (u32, u32), rgba: &[u8]) {
    queue.write_texture(
        wgpu::TexelCopyTextureInfo { texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
        rgba,
        wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4 * w), rows_per_image: Some(h) },
        wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
    );
}

/// `src` (`sw` x `sh` RGBA) resampled to `dw` x `dh`, nearest picture element.
pub fn resample(src: &[u8], (sw, sh): (u32, u32), (dw, dh): (u32, u32)) -> Vec<u8> {
    let mut out = vec![0u8; (dw * dh * 4) as usize];
    for y in 0..dh {
        let sy = (u64::from(y) * u64::from(sh) / u64::from(dh.max(1))) as u32;
        for x in 0..dw {
            let sx = (u64::from(x) * u64::from(sw) / u64::from(dw.max(1))) as u32;
            let s = ((sy * sw + sx) * 4) as usize;
            let d = ((y * dw + x) * 4) as usize;
            if let (Some(px), Some(o)) = (src.get(s..s + 4), out.get_mut(d..d + 4)) {
                o.copy_from_slice(px);
            }
        }
    }
    out
}

/// Per frame: starts, stops, advances and uploads the feeds (module documentation, steps 3 to 5).
pub fn update(queue: &wgpu::Queue) {
    FEEDS.with(|feeds| {
        let mut feeds = feeds.borrow_mut();
        if feeds.is_empty() {
            return;
        }
        let cooked = crate::bink::cooked_folder();
        for feed in feeds.iter_mut() {
            let play = wanted(&feed.info);
            if !play {
                if let Some(mut p) = feed.playback.take() {
                    p.skip();
                }
                continue;
            }
            if feed.playback.is_none() && !feed.failed {
                let name = std::env::var("OW_MOVIE_TEXTURE_FILE").unwrap_or_else(|_| feed.info.movie.clone());
                match cooked.as_deref().and_then(|c| crate::bink::movie_file(c, &name)) {
                    Some(file) => match crate::bink::Playback::start_silent(&name, &file) {
                        Ok(p) => feed.playback = Some(p),
                        Err(e) => {
                            eprintln!("movie texture {}: {e}", feed.info.path);
                            feed.failed = true;
                        }
                    },
                    None => {
                        eprintln!("movie texture {}: the install has no movie {name}", feed.info.path);
                        feed.failed = true;
                    }
                }
            }
            let Some(p) = feed.playback.as_mut() else { continue };
            p.update();
            if let Some((w, h, rgba)) = p.take_fresh() {
                let size = feed.info.size;
                if (w, h) == size {
                    write(queue, &feed.texture, size, rgba);
                } else {
                    let scaled = resample(rgba, (w, h), size);
                    write(queue, &feed.texture, size, &scaled);
                }
            }
            if p.ended() {
                feed.playback = None;
                if !feed.info.looping {
                    feed.failed = true; // keeps the last picture; not started again
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    /// Invented pixels (AGENTS.md rule 9): a 2x1 picture doubled to 4x2 repeats each column and row.
    #[test]
    fn resample_picks_the_nearest_picture_element() {
        let src = [1, 1, 1, 255, 2, 2, 2, 255];
        let out = super::resample(&src, (2, 1), (4, 2));
        let firsts: Vec<u8> = out.chunks(4).map(|p| p[0]).collect();
        assert_eq!(firsts, vec![1, 1, 2, 2, 1, 1, 2, 2]);
    }

    #[test]
    fn the_state_is_keyed_by_the_object_name() {
        super::set_state("Pkg.Group.Bink_Test_Key", false);
        let info = super::MovieInfo { path: "Other.Bink_Test_Key".into(), movie: "x".into(), size: (1, 1), looping: true, autoplay: true };
        assert!(!super::wanted(&info));
        super::set_state("bink_test_key", true);
        assert!(super::wanted(&info));
    }
}
