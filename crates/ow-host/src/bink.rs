//! BL2_MMO fork (AI-assisted, Claude Code; decision 2026-12-12-13): the game's Bink movies, played in the window.
//!
//! **What the game does** (script, `WillowGame` and `Engine`): scripts ask for a movie by name through natives
//! (`WillowPlayerController.ClientPlayBinkMovie`, `IsBinkMoviePlaying`, `IsAnyBinkMoviePlaying`, `StopAnyBinkMovie`);
//! the files are `WillowGame/Movies/<name>.bik` in the install. How the native player draws, times and mixes them is
//! not read: what follows is the host's (UNVERIFIED as the game's look).
//!
//! **What this does.** [`Playback::start`] opens the movie with the player's own FFmpeg libraries ([`ffmpeg`],
//! `ow-ffmpeg`), on a thread of its own that decodes ahead into a short queue of pictures (at most
//! [`QUEUE_PICTURES`]) and pushes the sound into the movie's own output stream (cpal, the device's default rate, so
//! nothing is resampled twice). The clock starts at the first picture; [`Playback::update`] takes the latest picture
//! whose time has come. [`MovieScreen`] draws it fitted into the window, black around it (the loading picture's pass,
//! [`crate::loading_screen::ImagePass`]). A skip ([`Playback::skip`]) or the end stops the thread and the sound.
//!
//! **Where the libraries come from**: `OW_FFMPEG_DIR`, else the folder of `ow-host`'s own executable. Without them
//! [`ffmpeg`] says why once, and every movie is skipped, as before this module.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, sync_channel};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, StreamConfig};
use ow_ffmpeg::{Ffmpeg, Frame, Movie};

/// How many decoded pictures the thread keeps ahead of the clock.
pub const QUEUE_PICTURES: usize = 6;
/// How much sound (seconds) the thread may queue ahead of the output before it waits.
const AUDIO_AHEAD_SECONDS: f64 = 1.0;
/// The rate the sound is converted to when no output device opens (it is then dropped).
const SILENT_RATE: u32 = 48_000;

/// The player's FFmpeg libraries, loaded once (module notes).
pub fn ffmpeg() -> Result<Arc<Ffmpeg>, String> {
    static LIB: OnceLock<Result<Arc<Ffmpeg>, String>> = OnceLock::new();
    LIB.get_or_init(|| {
        let folder = match std::env::var_os("OW_FFMPEG_DIR") {
            Some(d) => PathBuf::from(d),
            None => std::env::current_exe()
                .ok()
                .and_then(|e| e.parent().map(Path::to_path_buf))
                .unwrap_or_else(|| PathBuf::from(".")),
        };
        let r = Ffmpeg::load(&folder);
        match &r {
            Ok(l) => eprintln!("movies: FFmpeg {} from {}", l.version(), folder.display()),
            Err(e) => eprintln!("movies: no FFmpeg (a play window will not start; scripted runs skip the movies): {e}"),
        }
        r
    })
    .clone()
}

/// The install's movie file for `name` (`Name` or `Name.bik`, letter case ignored) in the `Movies` folder next to
/// the cooked folder `cooked`.
pub fn movie_file(cooked: &Path, name: &str) -> Option<PathBuf> {
    let folder = cooked.parent()?.join("Movies");
    let stem = name.trim().trim_end_matches(".bik").trim_end_matches(".BIK");
    if stem.is_empty() {
        return None;
    }
    let want = format!("{stem}.bik").to_ascii_lowercase();
    std::fs::read_dir(&folder)
        .ok()?
        .filter_map(Result::ok)
        .find(|e| e.file_name().to_string_lossy().to_ascii_lowercase() == want)
        .map(|e| e.path())
}

/// One decoded picture waiting for its time.
struct Picture {
    time: f64,
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

/// The movie's own sound output: a queue the device callback drains.
struct AudioOut {
    _stream: cpal::Stream,
    queue: Arc<Mutex<VecDeque<f32>>>,
}

/// Opens the default output device for interleaved stereo `f32` fed from a queue; `None` when there is none (the
/// sound is then dropped).
fn open_audio() -> Option<(AudioOut, u32)> {
    let device = cpal::default_host().default_output_device()?;
    let supported = device.default_output_config().ok()?;
    let format = supported.sample_format();
    let config: StreamConfig = supported.into();
    let rate = config.sample_rate.max(1);
    let channels = usize::from(config.channels.max(1));
    let queue: Arc<Mutex<VecDeque<f32>>> = Arc::new(Mutex::new(VecDeque::new()));
    // Fills `out` (device frames of `channels`) from the stereo queue; a mono device takes the mean.
    let fill = {
        let q = Arc::clone(&queue);
        move |out: &mut [f32]| {
            let mut q = q.lock().ok();
            for frame in out.chunks_mut(channels) {
                let (l, r) = match q.as_mut() {
                    Some(q) if q.len() >= 2 => (q.pop_front().unwrap_or(0.0), q.pop_front().unwrap_or(0.0)),
                    _ => (0.0, 0.0),
                };
                if channels == 1 {
                    frame[0] = (l + r) * 0.5;
                } else {
                    frame[0] = l;
                    frame[1] = r;
                    for s in &mut frame[2..] {
                        *s = 0.0;
                    }
                }
            }
        }
    };
    let err = |_e: cpal::Error| {};
    let stream = match format {
        SampleFormat::F32 => {
            let fill = fill;
            device.build_output_stream(config, move |data: &mut [f32], _| fill(data), err, None)
        }
        SampleFormat::I16 => {
            let fill = fill;
            let mut scratch = Vec::new();
            device.build_output_stream(
                config,
                move |data: &mut [i16], _| {
                    scratch.resize(data.len(), 0.0);
                    fill(&mut scratch);
                    for (d, s) in data.iter_mut().zip(&scratch) {
                        *d = (s.clamp(-1.0, 1.0) * 32_767.0) as i16;
                    }
                },
                err,
                None,
            )
        }
        _ => return None,
    }
    .ok()?;
    stream.play().ok()?;
    Some((AudioOut { _stream: stream, queue }, rate))
}

/// A movie playing (module notes).
pub struct Playback {
    name: String,
    pictures: Receiver<Picture>,
    stop: Arc<AtomicBool>,
    audio: Option<AudioOut>,
    /// The clock's start, set at the first picture (minus its time).
    started: Option<Instant>,
    waiting: Option<Picture>,
    current: Option<Picture>,
    /// A new picture was taken since the screen last drew one.
    fresh: bool,
    ended: bool,
    shown: u64,
}

impl Playback {
    /// Starts `path` (named `name` in reports) on its own thread. Fails when the libraries are missing.
    pub fn start(name: &str, path: &Path) -> Result<Playback, String> {
        let lib = ffmpeg()?;
        let audio = open_audio();
        let rate = audio.as_ref().map_or(SILENT_RATE, |(_, r)| *r);
        let (tx, rx) = sync_channel::<Picture>(QUEUE_PICTURES);
        let stop = Arc::new(AtomicBool::new(false));
        let queue = audio.as_ref().map(|(a, _)| Arc::clone(&a.queue));
        let (path_owned, name_owned, stop_t) = (path.to_path_buf(), name.to_string(), Arc::clone(&stop));
        std::thread::Builder::new()
            .name(format!("movie {name}"))
            .spawn(move || {
                let mut movie = match Movie::open(&lib, &path_owned, rate) {
                    Ok(m) => m,
                    Err(e) => {
                        eprintln!("movies: {name_owned}: {e}");
                        return;
                    }
                };
                let ahead = (f64::from(rate) * AUDIO_AHEAD_SECONDS) as usize * 2;
                while !stop_t.load(Ordering::Relaxed) {
                    match movie.next() {
                        Ok(Some(Frame::Video { time, width, height, rgba })) => {
                            if tx.send(Picture { time, width, height, rgba }).is_err() {
                                return;
                            }
                        }
                        Ok(Some(Frame::Audio { samples })) => {
                            if let Some(q) = &queue {
                                // Wait while the output is far behind (an audio-heavy stretch), so memory stays small.
                                while !stop_t.load(Ordering::Relaxed) && q.lock().map_or(0, |q| q.len()) > ahead {
                                    std::thread::sleep(Duration::from_millis(5));
                                }
                                if let Ok(mut q) = q.lock() {
                                    q.extend(samples);
                                }
                            }
                        }
                        Ok(None) => return,
                        Err(e) => {
                            eprintln!("movies: {name_owned}: {e}");
                            return;
                        }
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        eprintln!("movies: playing {name} ({})", path.display());
        Ok(Playback {
            name: name.to_string(),
            pictures: rx,
            stop,
            audio: audio.map(|(a, _)| a),
            started: None,
            waiting: None,
            current: None,
            fresh: false,
            ended: false,
            shown: 0,
        })
    }

    /// The movie's name as asked for.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Advances the clock: takes the latest picture whose time has come. Returns false once the movie has ended.
    pub fn update(&mut self) -> bool {
        if self.ended {
            return false;
        }
        loop {
            if self.waiting.is_none() {
                match self.pictures.try_recv() {
                    Ok(p) => self.waiting = Some(p),
                    Err(TryRecvError::Empty) => return true,
                    Err(TryRecvError::Disconnected) => {
                        // The thread finished: the movie ends once its sound has played out.
                        let sound_left = self.audio.as_ref().is_some_and(|a| a.queue.lock().map_or(0, |q| q.len()) > 0);
                        if !sound_left {
                            self.ended = true;
                            eprintln!("movies: {} ended after {} pictures", self.name, self.shown);
                        }
                        return !self.ended;
                    }
                }
            }
            let Some(p) = self.waiting.as_ref() else { return true };
            let now = Instant::now();
            let start = *self.started.get_or_insert_with(|| now - Duration::from_secs_f64(p.time.max(0.0)));
            if now.duration_since(start).as_secs_f64() + 1e-3 < p.time {
                return true;
            }
            self.current = self.waiting.take();
            self.fresh = true;
            self.shown += 1;
        }
    }

    /// Stops the movie now (a key press, or the game asking).
    pub fn skip(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(a) = &self.audio
            && let Ok(mut q) = a.queue.lock()
        {
            q.clear();
        }
        if !self.ended {
            eprintln!("movies: {} skipped after {} pictures", self.name, self.shown);
        }
        self.ended = true;
    }

    /// Whether the movie has ended (played out or skipped).
    pub fn ended(&self) -> bool {
        self.ended
    }

    /// The picture to show, if a new one was taken since the last call (`(width, height, rgba)`).
    fn take_fresh(&mut self) -> Option<(u32, u32, &[u8])> {
        if !self.fresh {
            return None;
        }
        self.fresh = false;
        self.current.as_ref().map(|p| (p.width, p.height, p.rgba.as_slice()))
    }

    /// The current picture as RGBA, for a screenshot.
    pub fn current_rgba(&self) -> Option<(u32, u32, &[u8])> {
        self.current.as_ref().map(|p| (p.width, p.height, p.rgba.as_slice()))
    }
}

impl Drop for Playback {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // Unblocks the thread if it waits on a full queue: dropping the receiver makes its send fail.
    }
}

/// Whether a key press skips a movie: Escape, Enter, Space (the host's choice; the game's skip keys are not read).
pub fn is_skip_key(key: &winit::keyboard::Key) -> bool {
    use winit::keyboard::{Key, NamedKey};
    matches!(key, Key::Named(NamedKey::Escape | NamedKey::Enter | NamedKey::Space))
}

/// The window side: the picture's GPU pass.
pub struct MovieScreen {
    image: crate::loading_screen::ImagePass,
}

impl MovieScreen {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> MovieScreen {
        MovieScreen { image: crate::loading_screen::ImagePass::new(device, format) }
    }

    /// Uploads `playback`'s new picture, if any, and draws the current one fitted into `target` (black around it;
    /// black alone before the first picture).
    pub fn encode(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        size: (u32, u32),
        playback: &mut Playback,
    ) {
        if let Some((w, h, rgba)) = playback.take_fresh() {
            self.image.set_rgba(device, queue, w, h, rgba);
        }
        if !self.image.encode(queue, encoder, target, size) {
            let _ = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("movie black"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                ..Default::default()
            });
        }
    }
}

// ------------------------------------------------------------------------------------------------- the requests

/// What the world thread's natives ask for and the window plays (module notes): a queue of movies, a stop request,
/// and the movie on screen.
#[derive(Debug, Default)]
struct Requests {
    /// The window's cooked folder, set when a window that plays movies exists ([`enable`]); `None`: no player.
    cooked: Option<PathBuf>,
    queue: VecDeque<(String, PathBuf)>,
    stop: bool,
    playing: Option<String>,
    /// The install's `[FullScreenMovie]` lists, read by [`enable`].
    config: MovieConfig,
}

fn requests() -> std::sync::MutexGuard<'static, Requests> {
    static REQ: OnceLock<Mutex<Requests>> = OnceLock::new();
    REQ.get_or_init(|| Mutex::new(Requests::default())).lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Turns movie playing on for a window over the install at `cooked` (headless runs never call it, so their requests
/// are skipped at once instead of waiting for a window that is not there).
pub fn enable(cooked: &Path) {
    let config = movie_config(cooked);
    let mut r = requests();
    r.cooked = Some(cooked.to_path_buf());
    r.config = config;
}

/// Asks for the movie `name` (`WillowPlayerController.ClientPlayBinkMovie`). Returns false, and plays nothing, when
/// no window plays movies, the install has no such file, or FFmpeg is missing: the caller then goes on as if the
/// movie had played through (the host's behaviour before this module).
pub fn request(name: &str) -> bool {
    let mut r = requests();
    let Some(cooked) = r.cooked.clone() else { return false };
    let Some(path) = movie_file(&cooked, name) else {
        eprintln!("movies: {name}: no such file in the install's Movies folder; skipped");
        return false;
    };
    drop(r);
    if ffmpeg().is_err() {
        return false;
    }
    r = requests();
    r.stop = false;
    r.queue.push_back((name.to_string(), path));
    true
}

/// Asks the window to stop the movie playing and drop the queue (`StopAnyBinkMovie`).
pub fn request_stop() {
    let mut r = requests();
    r.queue.clear();
    r.stop = true;
}

/// Whether `name` is playing or waiting to (`IsBinkMoviePlaying`; letter case and a `.bik` ignored).
pub fn is_playing(name: &str) -> bool {
    let want = name.trim().trim_end_matches(".bik").to_ascii_lowercase();
    let r = requests();
    let same = |n: &str| n.trim().trim_end_matches(".bik").eq_ignore_ascii_case(&want);
    r.playing.as_deref().is_some_and(same) || r.queue.iter().any(|(n, _)| same(n))
}

/// Whether any movie is playing or waiting (`IsAnyBinkMoviePlaying`).
pub fn any_playing() -> bool {
    let r = requests();
    r.playing.is_some() || !r.queue.is_empty()
}

/// Whether a movie covers the window this frame: the window then draws no UI movies or thumbnails over it (in the
/// game a Bink movie covers everything).
static ON_SCREEN: AtomicBool = AtomicBool::new(false);

/// Whether a movie covers the window this frame ([`ON_SCREEN`]).
pub fn on_screen() -> bool {
    ON_SCREEN.load(Ordering::Relaxed)
}

/// The window's player: plays the queue one movie after another ([`MoviePlayer::frame`]).
pub struct MoviePlayer {
    current: Option<Playback>,
    screen: Option<MovieScreen>,
    /// A first press on a movie that needs a confirmed skip ([`skip_rule`]) was seen.
    armed: bool,
}

impl MoviePlayer {
    pub fn new() -> MoviePlayer {
        MoviePlayer { current: None, screen: None, armed: false }
    }

    /// Takes the stop request and starts the next movie when none plays; advances the clock. True while a movie is on
    /// screen (the window then draws [`MoviePlayer::encode`] instead of the game).
    pub fn frame(&mut self) -> bool {
        let next = {
            let mut r = requests();
            if std::mem::take(&mut r.stop)
                && let Some(p) = self.current.as_mut()
            {
                p.skip();
            }
            if self.current.as_ref().is_some_and(Playback::ended) {
                self.current = None;
                r.playing = None;
            }
            if self.current.is_none() { r.queue.pop_front() } else { None }
        };
        if let Some((name, path)) = next {
            match Playback::start(&name, &path) {
                Ok(p) => {
                    requests().playing = Some(name);
                    self.current = Some(p);
                    self.armed = false;
                }
                Err(e) => eprintln!("movies: {name}: {e}; skipped"),
            }
        }
        let on = match self.current.as_mut() {
            Some(p) => p.update(),
            None => false,
        };
        ON_SCREEN.store(on, Ordering::Relaxed);
        on
    }

    /// A skip key pressed over the movie on screen: skips it as the install's [`skip_rule`] says (one press, a second
    /// press, or not at all).
    pub fn skip_key(&mut self) {
        let Some(p) = self.current.as_mut() else { return };
        let rule = skip_rule(&requests().config, &p.name);
        match rule {
            None => {}
            Some(true) if !self.armed => {
                self.armed = true;
                eprintln!("movies: {}: press again to skip (ConfirmSkipMovies)", p.name);
            }
            Some(_) => p.skip(),
        }
    }

    /// Skips the movie on screen; the queue goes on with the next one.
    pub fn skip(&mut self) {
        if let Some(p) = self.current.as_mut() {
            p.skip();
        }
    }

    /// Whether a movie is on screen.
    pub fn active(&self) -> bool {
        self.current.as_ref().is_some_and(|p| !p.ended())
    }

    /// Draws the movie on screen into `target`.
    pub fn encode(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        format: wgpu::TextureFormat,
        size: (u32, u32),
    ) {
        let Some(p) = self.current.as_mut() else { return };
        let screen = self.screen.get_or_insert_with(|| MovieScreen::new(device, format));
        screen.encode(device, queue, encoder, target, size, p);
    }

    /// The picture on screen, for a screenshot.
    pub fn current_rgba(&self) -> Option<(u32, u32, &[u8])> {
        self.current.as_ref().and_then(Playback::current_rgba)
    }
}

impl Default for MoviePlayer {
    fn default() -> Self {
        Self::new()
    }
}

// ------------------------------------------------------------------------------------------------- startup movies

/// BL2_MMO fork (decisions 2026-12-12-13 and 2026-12-14-01): the install's `[FullScreenMovie]` lists, from its
/// `WillowGame/Config/DefaultEngine.ini`, else `Engine/Config/BaseEngine.ini` (the first file that lists any startup
/// movie). Each array follows UE3's config array rules: `+Key=` adds a name once, `-Key=` removes it, `!Key=` clears.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct MovieConfig {
    /// `StartupMovies`, every entry (the last one included).
    pub startup: Vec<String>,
    /// `SkippableMovies`: the movies a key press skips.
    pub skippable: Vec<String>,
    /// `ConfirmSkipMovies`: the skippable movies that take a second press.
    pub confirm: Vec<String>,
}

impl MovieConfig {
    /// The startup movies played as logos: every `StartupMovies` entry but the last, which the install's own config
    /// comment calls the generic looping movie shown while the game loads (the host's level is already loaded when
    /// the window opens, so it is not played). A one-entry list is played as it is.
    pub fn logos(&self) -> Vec<String> {
        let mut v = self.startup.clone();
        if v.len() > 1 {
            v.pop();
        }
        v
    }

    fn lists(&self, list: &[String], name: &str) -> bool {
        let want = name.trim().trim_end_matches(".bik");
        list.iter().any(|n| n.eq_ignore_ascii_case(want))
    }
}

/// The install's [`MovieConfig`] (empty when no file lists a startup movie).
pub fn movie_config(cooked: &Path) -> MovieConfig {
    let Some(game) = cooked.parent() else { return MovieConfig::default() };
    let Some(root) = game.parent() else { return MovieConfig::default() };
    for file in [game.join("Config").join("DefaultEngine.ini"), root.join("Engine").join("Config").join("BaseEngine.ini")] {
        let Ok(text) = std::fs::read_to_string(&file) else { continue };
        let c = movie_config_in(&text);
        if !c.startup.is_empty() {
            return c;
        }
    }
    MovieConfig::default()
}

/// The startup movies played as logos ([`MovieConfig::logos`] of [`movie_config`]).
pub fn startup_movies(cooked: &Path) -> Vec<String> {
    movie_config(cooked).logos()
}

/// Every `StartupMovies` entry of one file's text (the last, looping, one included).
pub fn startup_movies_in(text: &str) -> Vec<String> {
    movie_config_in(text).startup
}

/// [`movie_config`] over one file's text.
pub fn movie_config_in(text: &str) -> MovieConfig {
    let mut c = MovieConfig::default();
    let mut inside = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            inside = line.eq_ignore_ascii_case("[FullScreenMovie]");
            continue;
        }
        if !inside {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else { continue };
        let value = value.trim().trim_matches('"').to_string();
        let key = key.trim();
        let (op, name) = match key.chars().next() {
            Some(o @ ('+' | '-' | '!' | '.')) => (o, &key[1..]),
            _ => ('+', key),
        };
        let list = if name.eq_ignore_ascii_case("StartupMovies") {
            &mut c.startup
        } else if name.eq_ignore_ascii_case("SkippableMovies") {
            &mut c.skippable
        } else if name.eq_ignore_ascii_case("ConfirmSkipMovies") {
            &mut c.confirm
        } else {
            continue;
        };
        match op {
            '-' => list.retain(|n| !n.eq_ignore_ascii_case(&value)),
            '!' => list.clear(),
            _ => {
                if !value.is_empty() && !list.iter().any(|n| n.eq_ignore_ascii_case(&value)) {
                    list.push(value);
                }
            }
        }
    }
    c
}

/// What a skip key does to the movie `name` under `config` (BL2_MMO fork, decision 2026-12-14-01): `None` when the
/// movie cannot be skipped by a key, `Some(true)` when it needs a second press, `Some(false)` when one press skips
/// it. With no `SkippableMovies` list every movie skips on one press (the host's behaviour before this decision).
/// UNVERIFIED: the real game's prompt, if any, between the two presses of a confirmed skip is not drawn.
pub fn skip_rule(config: &MovieConfig, name: &str) -> Option<bool> {
    if config.skippable.is_empty() {
        return Some(false);
    }
    if !config.lists(&config.skippable, name) {
        return None;
    }
    Some(config.lists(&config.confirm, name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn movie_files_match_with_or_without_the_extension_and_case() {
        let root = std::env::temp_dir().join(format!("ow-bink-test-{}", std::process::id()));
        let cooked = root.join("WillowGame").join("CookedPCConsole");
        let movies = root.join("WillowGame").join("Movies");
        std::fs::create_dir_all(&cooked).unwrap();
        std::fs::create_dir_all(&movies).unwrap();
        std::fs::write(movies.join("Attract.BIK"), b"synthetic").unwrap();
        assert_eq!(movie_file(&cooked, "attract"), Some(movies.join("Attract.BIK")));
        assert_eq!(movie_file(&cooked, "Attract.bik"), Some(movies.join("Attract.BIK")));
        assert_eq!(movie_file(&cooked, "Missing"), None);
        assert_eq!(movie_file(&cooked, ""), None);
        let _ = std::fs::remove_dir_all(&root);
    }

    fn headless() -> Option<(wgpu::Device, wgpu::Queue)> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let adapter = crate::executor::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).ok()?;
        crate::executor::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).ok()
    }

    /// Draws `frames` (each 4 x 4, one colour) one after another into an 8 x 4 target and reads the last result.
    fn draw_frames(device: &wgpu::Device, queue: &wgpu::Queue, frames: &[[u8; 4]]) -> Vec<[u8; 4]> {
        let (w, h) = (8u32, 4u32);
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let target = device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = target.create_view(&Default::default());
        let mut pass = crate::loading_screen::ImagePass::new(device, format);
        for c in frames {
            let rgba: Vec<u8> = (0..16).flat_map(|_| *c).collect();
            pass.set_rgba(device, queue, 4, 4, &rgba);
            let mut encoder = device.create_command_encoder(&Default::default());
            assert!(pass.encode(queue, &mut encoder, &view, (w, h)));
            queue.submit([encoder.finish()]);
        }
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: 256 * u64::from(h),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            target.as_image_copy(),
            wgpu::TexelCopyBufferInfo { buffer: &readback, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(256), rows_per_image: Some(h) } },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        queue.submit([encoder.finish()]);
        let slice = readback.slice(..);
        slice.map_async(wgpu::MapMode::Read, |r| r.unwrap());
        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let data = slice.get_mapped_range().unwrap();
        (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).map(|(x, y)| {
            let i = (y * 256 + x * 4) as usize;
            [data[i], data[i + 1], data[i + 2], data[i + 3]]
        }).collect()
    }

    #[test]
    #[ignore = "needs a GPU adapter or the software fallback"]
    fn a_square_frame_is_fitted_with_black_bars_and_the_next_frame_rewrites_it() {
        let Some((device, queue)) = headless() else { return };
        let px = draw_frames(&device, &queue, &[[255, 0, 0, 255], [0, 0, 255, 255]]);
        let at = |x: usize, y: usize| px[y * 8 + x];
        // 4 x 4 into 8 x 4: columns 2..6 hold the picture, 0..2 and 6..8 are black.
        assert_eq!(at(0, 1), [0, 0, 0, 255]);
        assert_eq!(at(7, 2), [0, 0, 0, 255]);
        assert_eq!(at(3, 1), [0, 0, 255, 255], "the second frame replaced the first");
        assert_eq!(at(4, 2), [0, 0, 255, 255]);
    }

    #[test]
    fn startup_movies_follow_the_config_array_rules() {
        let text = "[Other]\nStartupMovies=No\n[FullScreenMovie]\nStartupMovies=Logo_A\n+StartupMovies=Logo_B\n\
                    StartupMovies=logo_a\n-StartupMovies=Logo_B\n+StartupMovies=\"Attract\"\nbForceNoMovies=False\n";
        assert_eq!(startup_movies_in(text), vec!["Logo_A".to_string(), "Attract".to_string()]);
        assert!(startup_movies_in("[FullScreenMovie]\nStartupMovies=A\n!StartupMovies=ClearArray\n").is_empty());
    }

    #[test]
    fn the_last_startup_movie_loops_and_skips_follow_the_lists() {
        let text = "[FullScreenMovie]\n+StartupMovies=Logo_A\n+StartupMovies=Logo_B\n+StartupMovies=Waiting\n\
                    +SkippableMovies=Logo_A\n+SkippableMovies=Big\n+ConfirmSkipMovies=Big\n";
        let c = movie_config_in(text);
        assert_eq!(c.logos(), vec!["Logo_A".to_string(), "Logo_B".to_string()]);
        assert_eq!(skip_rule(&c, "logo_a"), Some(false));
        assert_eq!(skip_rule(&c, "Big.bik"), Some(true));
        assert_eq!(skip_rule(&c, "Logo_B"), None);
        assert_eq!(skip_rule(&MovieConfig::default(), "Anything"), Some(false));
        assert_eq!(movie_config_in("[FullScreenMovie]\nStartupMovies=Only\n").logos(), vec!["Only".to_string()]);
    }

    #[test]
    fn requests_without_a_window_are_skipped_and_nothing_waits() {
        // No `enable` in this process's tests: a request is refused, so the script never waits on it.
        assert!(!request("SyntheticMovie"));
        assert!(!is_playing("SyntheticMovie"));
        assert!(!any_playing());
    }
}
