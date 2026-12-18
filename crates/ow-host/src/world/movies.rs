//! BL2_MMO fork (AI-assisted, Claude Code): the game's own UI movies, run by Ruffle (THIRD_PARTY.md "Ruffle crates")
//! and driven by the game's script through the GFx natives, after docs/verification/NATIVE_GFX_BRIDGE.md (own-words
//! notes from the executable). Every rule here is UNVERIFIED in the running game; stand-ins are named as such.
//!
//! **Where it runs.** On the world thread, next to the VM: the script calls a native, the native calls into the movie,
//! and the movie's `ExternalInterface` calls come back to script, all on one thread. Ruffle draws each movie with the
//! host's `wgpu` device into a texture the main thread draws over the scene (or, headless, into its own texture that
//! the screenshots read).
//!
//! **Movies.** A `SwfMovie` named by a movie definition is converted from the player's own install at first use
//! (`ow_ui::gfx`, decision 2026-12-04-34): its `RawData`, the `Texture2D` exports of its package that its images
//! name, the `.int` files of the install's `INT` localization, and the libraries it imports (converted first, so
//! their fonts inline). The converted SWFs go into a cache folder under the system's temporary directory, made fresh
//! for each run (they are derived from the player's own files and never leave that machine), which Ruffle's file
//! navigator serves. Each movie is loaded into a wrapper (`ow_ui::harness`) whose `ow(...)` callback the natives use.
//!
//! **Bridge (the note's rules, with this port's limits):**
//! - `GFxMovieDefinition.SpawnPlayerMovie(PC, ?, Other)`: not in the note; a stand-in. A new object of the
//!   definition's `SwfMovieClass` from its defaults, with `MyDefinition`, `MovieInfo` (the definition's `SwfMovie`),
//!   `LocalPlayerOwnerIndex` 0 and `ContextObject` (`Other`) set where the class declares them; then the script hook
//!   `InitFromDefinition`.
//! - `GFxMoviePlayer.Start`: converts and loads `MovieInfo`, true once loaded. `Close`: `OnClose`, `OnCleanup`, the
//!   movie dropped. `Advance(t)`: the movie advanced by `t`. `SetPause`. `GetPC` / `GetLP`: the local player.
//! - `ActionScript*` (movie and `GFxObject` level): the calling script function's parameters, converted by the note's
//!   table, sent to the method; the result converted to the caller's return type.
//! - `SetVariable*`, `GetVariable*`, `Invoke`, `GetVariableObject`, `SingleArgInvoke*`.
//! - A string the script passes to a movie that starts with `$` is translated first (`ow_ui::gfx::translate_text`:
//!   `$File.Section.Key` from the install's localization, `$<markup>` resolved), as Scaleform's translator does for the
//!   texts it shows (UNVERIFIED: which strings the game's translator sees).
//! - `ext*` calls from the movie: queued while ActionScript runs and dispatched to script right after the movie call
//!   that raised them returns (the note's calls are synchronous: a value an `ext*` function returns does not reach the
//!   movie here, and it runs after, not inside, the ActionScript; UNVERIFIED stand-in). The target is the movie's
//!   `ExternalInterface` object, else the movie object itself. A name starting with `_` (the CLIK data protocol) is
//!   counted, not ported. **Echoes:** the game's calls run inside the ActionScript that raises them, so a call the
//!   handler's own movie calls raise again sees the movie mid-change and settles; here they run after it, so the same
//!   call raised while its handler runs is dropped and counted instead (the Load Character lobby's `FocusOn` ->
//!   `SetListSelection` -> `ClearSlots` -> `FocusOn` would otherwise never end). UNVERIFIED stand-in for synchronous
//!   delivery.
//! - A `GFxObject` wrapper is a path into the movie (`GetVariableObject`'s). `CreateObject(Class)` makes
//!   `new Class()` at `_level0.__ow.o<N>` and wraps that path. A wrapper passed to the movie (an argument, `SetObject`)
//!   reaches it as the object at its path (the wrapper SWF's references, `ow_ui::harness`).
//! - `GFxObject` members by name: `Get` / `GetBool` / `GetFloat` / `GetString` / `GetObject` (a wrapper of the member's
//!   path when it holds an object, movie clip or function, else None), `Set*` likewise, the `*Element*` forms with the
//!   index as the member name, `GetText` / `SetText` (`htmlText` when the field's `html` is true, else `text`;
//!   UNVERIFIED), `SetVisible` (`_visible`), `GetPosition` / `SetPosition` (`_x`, `_y`) and `Invoke`.
//! - `SetFunction(Member, Context, Name)` and `ActionScriptSetFunction[On]([Target,] Member)` (the calling function's
//!   first delegate parameter; `GFxClikWidget.SetListener` goes through it): the member becomes a function that calls
//!   `Context.Name` (the delegate's object and function) after the movie call returns,
//!   as the `ext*` calls are. Its parameters are read from the movie by path: a scalar by value, an object as a wrapper,
//!   and a struct (`EventData`) field by field, its `_this` the wrapper of the first argument. UNVERIFIED stand-in: the
//!   function's return value does not reach the movie.
//! - `PlayUISound`: counted (no audio). `InitMoviePlayback` / `ShutdownMoviePlayback`: not read; counted no-ops.
//! - Input: a key the host sends goes to the topmost movie's `OnInputKey` delegate when one is bound; a key it does
//!   not take (false, or no delegate) goes on to the movie as a key event (`movie_key`'s map).

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use ow_core::DetMap;
use ow_object::ids::{ObjRef, PropAddr};
use ow_object::layout::PropKind;
use ow_object::value::Value;
use ow_vm::api::{NativeCall, Vm};
use ow_vm::error::VmError;
use ruffle_core::backend::navigator::{NullExecutor, NullNavigatorBackend};
use ruffle_core::context::UpdateContext;
use ruffle_core::external::{ExternalInterfaceProvider, Value as Ext};
use ruffle_core::{FloatDuration, Player, PlayerBuilder};
use ruffle_render_wgpu::backend::WgpuRenderBackend;
use ruffle_render_wgpu::descriptors::Descriptors;
use ruffle_render_wgpu::target::TextureTarget;

/// The movies' stage, as the front-end movies declare it.
pub const STAGE: (u32, u32) = (1280, 720);

/// The device the movies draw with, and where.
#[derive(Clone)]
pub struct MovieGpu {
    pub descriptors: Arc<Descriptors>,
    /// The texture the main thread draws over the scene; `None` headless (each movie draws into its own texture,
    /// which the screenshots read).
    pub output: Option<ruffle_render_wgpu::wgpu::Texture>,
}

impl std::fmt::Debug for MovieGpu {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MovieGpu").field("shared_output", &self.output.is_some()).finish_non_exhaustive()
    }
}

/// The device the window hands to the world thread before it starts (`set_window_gpu`).
static WINDOW_GPU: Mutex<Option<MovieGpu>> = Mutex::new(None);

/// The window's device and output texture for the movies of the world it is about to start.
pub fn set_window_gpu(gpu: MovieGpu) {
    if let Ok(mut k) = KEPT_WINDOW_GPU.lock() {
        *k = Some(gpu.clone()); // Lane R6-TRAVEL hook: kept for the next level's world
    }
    if let Ok(mut g) = WINDOW_GPU.lock() {
        *g = Some(gpu);
    }
}

/// Lane R6-TRAVEL hook: the window's movie device as last set, for the world of the next level in this process.
static KEPT_WINDOW_GPU: Mutex<Option<MovieGpu>> = Mutex::new(None);

/// Lane R6-TRAVEL hook: after the old level's world has stopped, no movie is shown or takes input any more, and the
/// window's movie device is handed again to the next level's world ([`run_gpu`] takes it).
pub fn travel_reset() {
    VISIBLE.store(false, std::sync::atomic::Ordering::Relaxed);
    CAPTURES_INPUT.store(false, std::sync::atomic::Ordering::Relaxed);
    let kept = KEPT_WINDOW_GPU.lock().ok().and_then(|k| k.clone());
    if let (Some(gpu), Ok(mut g)) = (kept, WINDOW_GPU.lock()) {
        *g = Some(gpu);
    }
}

/// A movie is playing (set by the world thread each frame; the window's overlay draws only then).
static VISIBLE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Key events from the window for the topmost movie: (key name, 0 pressed / 1 released).
static WINDOW_KEYS: Mutex<Vec<(String, u8)>> = Mutex::new(Vec::new());

/// Whether a movie is playing (module notes).
pub fn visible() -> bool {
    VISIBLE.load(std::sync::atomic::Ordering::Relaxed)
}

/// BL2_MMO fork: whether a playing movie takes the window's keys, cursor and clicks (a menu; not the HUD or the
/// scope, see the store in the tick).
static CAPTURES_INPUT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// BL2_MMO fork: see [`CAPTURES_INPUT`].
pub fn captures_input() -> bool {
    CAPTURES_INPUT.load(std::sync::atomic::Ordering::Relaxed)
}

/// Mouse events from the window for the topmost movie: kind (0 move, 1 left down, 2 left up) and the cursor as a
/// fraction of the window (the overlay stretches the stage over the whole window).
static WINDOW_MOUSE: Mutex<Vec<(u8, f64, f64)>> = Mutex::new(Vec::new());

/// A mouse event from the window (BL2_MMO fork): `kind` 0 a move, 1 the left button down, 2 up; `fx`, `fy` the cursor
/// as a fraction of the window's width and height.
pub fn push_window_mouse(kind: u8, fx: f64, fy: f64) {
    if let Ok(mut m) = WINDOW_MOUSE.lock() {
        m.push((kind, fx, fy));
    }
}

/// A key event from the window, by the engine's key name (`Enter`, `Up`, `A`, ...), for the topmost movie.
pub fn push_window_key(name: &str, event: u8) {
    if let Ok(mut k) = WINDOW_KEYS.lock() {
        k.push((name.to_string(), event));
    }
}

/// The device for this run's movies: the window's, else a headless one when screenshots are asked
/// (`OW_MENU_SHOTS=<folder>=<seconds,...>`), else none.
pub fn run_gpu() -> Result<Option<MovieGpu>, String> {
    if let Some(g) = WINDOW_GPU.lock().ok().and_then(|mut g| g.take()) {
        return Ok(Some(g));
    }
    if std::env::var_os("OW_MENU_SHOTS").is_some() {
        return headless_gpu().map(Some);
    }
    Ok(None)
}

type Calls = Rc<RefCell<Vec<(usize, String, Vec<Ext>)>>>;

struct Provider {
    slot: usize,
    calls: Calls,
}

impl ExternalInterfaceProvider for Provider {
    fn call_method(&self, _c: &mut UpdateContext<'_>, name: &str, args: &[Ext]) -> Ext {
        self.calls.borrow_mut().push((self.slot, name.to_string(), args.to_vec()));
        Ext::Undefined
    }
    fn on_callback_available(&self, _name: &str) {}
    fn get_id(&self) -> Option<String> {
        None
    }
}

struct Slot {
    id: usize,
    owner: ObjRef,
    player: Arc<Mutex<Player>>,
    paused: bool,
    url: String,
    /// Whether `_level0.__ow` and `_level0.__owargs` are made.
    bridge: bool,
    /// BL2_MMO fork: where the two-panel library fix-up stands for this movie ([`two_panel_fixup`]).
    two_panel: u8,
    /// BL2_MMO fork (decision 2026-12-14-22): whether the movie has had its first `Advance` or frame tick. Until then
    /// its `ext*` calls wait: in the game the first frame's actions (and the calls they make) run at that first
    /// `Advance`, after the script's `Start` has finished its own set-up.
    advanced: bool,
}

/// The controllers whose initial storage device selection is done (`SetDoneInitialDeviceSelection`).
#[derive(Debug, Default)]
pub struct DeviceSelection(pub std::collections::BTreeSet<ObjRef>);

/// Simple per-controller flags the front end sets (`SetHasSaveGamesAvailable` and the like).
#[derive(Debug, Default)]
pub struct PlayerFlags(pub BTreeMap<(ObjRef, &'static str), bool>);

/// The movies service (module notes).
pub struct Movies {
    gpu: Option<MovieGpu>,
    cooked: PathBuf,
    cache: PathBuf,
    table: BTreeMap<String, String>,
    /// `<StringAliasMap:Name>` texts from the install's default game settings (`MenuInputMapArray`, PC set).
    aliases: BTreeMap<String, String>,
    fonts: BTreeMap<String, BTreeMap<String, Vec<u8>>>,
    converted: BTreeMap<String, Result<(), String>>,
    slots: Vec<Slot>,
    wrappers: BTreeMap<ObjRef, (usize, String)>,
    /// The script functions movie members call (`SetFunction`, `SetListener`), by the number in their relay name.
    callbacks: Vec<(ObjRef, String)>,
    /// Objects made by `CreateObject` so far (their names under `_level0.__ow`).
    made: usize,
    /// The `ext*` calls being run now (module notes, "echoes").
    handling: Vec<String>,
    calls: Calls,
    executor: NullExecutor,
    next_id: usize,
    time: f64,
    keys: Vec<(f64, String)>,
    /// `OW_MENU_MOUSE` (BL2_MMO fork, a headless test input like `OW_MENU_KEYS`): left clicks at times, each a move then
    /// a press and a release at a place given as fractions of the window (`t:fx/fy`, comma-separated).
    clicks: Vec<(f64, f64, f64)>,
    shots: Option<(PathBuf, Vec<f64>)>,
    /// Movies whose `Start` came before the device (the window opens after the world loads): owner, movie path and
    /// paused, loaded on the first tick with a device ([`tick`]).
    pending: Vec<(ObjRef, String, bool)>,
    /// What the bridge did, by kind, for the run report.
    pub counts: DetMap<String, usize>,
    /// Lane V7-HUD: the pass that lays the playing movies one over the other (`crate::hud::Layers`).
    layers: Option<crate::hud::Layers>,
}

impl Movies {
    fn count(&mut self, key: impl Into<String>) {
        *self.counts.entry(key.into()).or_default() += 1;
    }

    /// The report lines (`movies ...`).
    pub fn lines(&self) -> Vec<String> {
        let mut out = vec![format!(
            "movies: {} playing, {} key aliases{}",
            self.slots.len(),
            self.aliases.len(),
            self.slots.last().map(|s| format!(", top {}", s.url)).unwrap_or_default()
        )];
        for (k, n) in &self.counts {
            out.push(format!("movies {k} x{n}"));
        }
        for (path, r) in &self.converted {
            if let Err(e) = r {
                out.push(format!("movies conversion of {path} failed: {e}"));
            }
        }
        out
    }
}

fn service(vm: &Vm) -> Result<Rc<RefCell<Movies>>, VmError> {
    vm.service::<Movies>().ok_or_else(|| err("the movies service is not installed"))
}

fn err(m: impl Into<String>) -> VmError {
    VmError::Script { function: "movies".into(), message: m.into() }
}

/// Installs the service. `gpu` `None`: movies are created and their script runs, but nothing loads (every movie
/// native then behaves as the note's "no movie" gate: setters dropped, getters zero).
pub fn install(vm: &mut Vm, gpu: Option<MovieGpu>, game: &Path) -> Result<(), VmError> {
    let cooked = game.join("WillowGame").join("CookedPCConsole");
    let cache = std::env::temp_dir().join(format!("bl2_mmo_ui_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&cache);
    std::fs::create_dir_all(&cache).map_err(|e| err(format!("cache folder {}: {e}", cache.display())))?;
    let mut files = Vec::new();
    if let Ok(dir) = std::fs::read_dir(game.join("WillowGame").join("Localization").join("INT")) {
        for e in dir.flatten() {
            let p = e.path();
            if p.extension().and_then(|x| x.to_str()).is_some_and(|x| x.eq_ignore_ascii_case("int"))
                && let (Some(stem), Ok(bytes)) = (p.file_stem().and_then(|s| s.to_str()), std::fs::read(&p))
            {
                files.push((stem.to_string(), bytes));
            }
        }
    }
    let table = ow_ui::gfx::load_localization(&files);
    // Through the shipped settings file's one reader (`ow_world::world::mapload::game_info`); none when it is missing.
    let aliases = ow_world::world::mapload::game_info::installed_default_game_text(game)
        .map(|t| menu_input_aliases(&t))
        .unwrap_or_default();
    let keys = std::env::var("OW_MENU_KEYS")
        .ok()
        .map(|s| {
            s.split(',')
                .filter_map(|k| k.split_once(':').and_then(|(t, n)| Some((t.trim().parse().ok()?, n.trim().to_string()))))
                .collect()
        })
        .unwrap_or_default();
    let clicks = std::env::var("OW_MENU_MOUSE")
        .ok()
        .map(|s| {
            s.split(',')
                .filter_map(|k| {
                    let (t, at) = k.split_once(':')?;
                    let (x, y) = at.split_once('/')?;
                    Some((t.trim().parse().ok()?, x.trim().parse().ok()?, y.trim().parse().ok()?))
                })
                .collect()
        })
        .unwrap_or_default();
    let shots = std::env::var("OW_MENU_SHOTS").ok().and_then(|s| {
        let (dir, times) = s.split_once('=')?;
        Some((PathBuf::from(dir), times.split(',').filter_map(|t| t.trim().parse().ok()).collect()))
    });
    vm.add_service(Movies {
        gpu,
        cooked,
        cache,
        table,
        aliases,
        fonts: BTreeMap::new(),
        converted: BTreeMap::new(),
        slots: Vec::new(),
        wrappers: BTreeMap::new(),
        callbacks: Vec::new(),
        made: 0,
        handling: Vec::new(),
        calls: Rc::new(RefCell::new(Vec::new())),
        executor: NullExecutor::new(),
        next_id: 0,
        time: 0.0,
        keys,
        clicks,
        shots,
        pending: Vec::new(),
        counts: DetMap::new(),
        layers: None, // Lane V7-HUD
    })?;
    Ok(())
}

/// `{FieldName: MappedText}` of the `MenuInputMapArray=(FieldName="...",Set="PC",MappedText="...")` lines of the
/// settings text, the first of each name kept (as `tools/prepare_skill_tree.py` `key_aliases` reads them).
pub fn menu_input_aliases(text: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for line in text.lines() {
        // BL2_MMO fork (decision 2026-12-14-01): the shipped file writes each entry as `+MenuInputMapArray=(...)` (a
        // config array add), which the reader skipped, so no alias resolved on a real install.
        let Some(rest) = line.trim().trim_start_matches(['+', '.']).strip_prefix("MenuInputMapArray=(") else { continue };
        let field = |name: &str| -> Option<String> {
            let at = rest.find(&format!("{name}=\""))? + name.len() + 2;
            let end = rest[at..].find('"')? + at;
            Some(rest[at..end].to_string())
        };
        if field("Set").as_deref() != Some("PC") {
            continue;
        }
        if let (Some(name), Some(mapped)) = (field("FieldName"), field("MappedText")) {
            out.entry(name).or_insert(mapped);
        }
    }
    out
}

/// A headless device for the screenshots (`OW_MENU_SHOTS`): any backend Ruffle's helper finds, GL included.
pub fn headless_gpu() -> Result<MovieGpu, String> {
    use ruffle_render_wgpu::wgpu;
    let backends = wgpu::Backends::all();
    let instance = ruffle_render_wgpu::backend::create_wgpu_instance(backends, wgpu::BackendOptions::default(), None);
    // The window's own request (`crate::gpu::Gpu::new`): default features, default limits within the adapter's,
    // so the screenshots test Ruffle on the device the window gives it.
    let adapter = crate::executor::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        ..Default::default()
    }))
    .map_err(|e| e.to_string())?;
    let (device, queue) = crate::executor::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("ow-host movies"),
        required_limits: wgpu::Limits::default().using_resolution(adapter.limits()),
        ..Default::default()
    }))
    .map_err(|e| e.to_string())?;
    // `OW_MENU_SHARED=1`: draw into a texture made outside Ruffle, as the window's overlay does (the screenshots
    // then read it back with plain wgpu), so the window's path is tested headless too.
    let output = std::env::var_os("OW_MENU_SHARED").is_some().then(|| {
        device.create_texture(&wgpu::TextureDescriptor {
            label: Some("ui movies (shared test)"),
            size: wgpu::Extent3d { width: STAGE.0, height: STAGE.1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        })
    });
    Ok(MovieGpu { descriptors: Arc::new(Descriptors::new(instance, adapter, device, queue)), output })
}

/// Reads `texture` (RGBA8, the movies' stage size) back to RGBA bytes.
pub(crate) fn read_back(d: &Descriptors, // pub(crate): lane V7-HUD (crate::hud screenshots)
    texture: &ruffle_render_wgpu::wgpu::Texture) -> Option<Vec<u8>> {
    use ruffle_render_wgpu::wgpu;
    let (w, h) = (STAGE.0, STAGE.1);
    let row = (w * 4).div_ceil(256) * 256;
    let buffer = d.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("movie read-back"),
        size: u64::from(row) * u64::from(h),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut enc = d.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
    enc.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(h) },
        },
        wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
    );
    d.queue.submit([enc.finish()]);
    let slice = buffer.slice(..);
    slice.map_async(wgpu::MapMode::Read, |_| {});
    d.device.poll(wgpu::PollType::wait_indefinitely()).ok()?;
    let data = slice.get_mapped_range().ok()?;
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h as usize {
        out.extend_from_slice(&data[y * row as usize..y * row as usize + (w * 4) as usize]);
    }
    Some(out)
}

// ------------------------------------------------------------------------------------------------- conversion

/// The `SwfMovie` path an import URL names, relative to the importing movie's folder (`Owner`): the font library
/// is `UI_FontsEn.FontsEn` (the install's English fonts); any other is `<folder>.<file stem>`.
fn library_path(owner: &str, url: &str) -> Option<(String, String)> {
    let mut parts: Vec<&str> = vec![owner];
    for p in url.split('/') {
        match p {
            ".." => {
                parts.pop()?;
            }
            "." | "" => {}
            x => parts.push(x),
        }
    }
    let rel = parts.join("/");
    let file = parts.last()?;
    let stem = file.strip_suffix(".swf").unwrap_or(file);
    if stem.eq_ignore_ascii_case("gfxfontlib") {
        return Some(("UI_FontsEn.FontsEn".into(), rel));
    }
    let folder = parts.get(parts.len().checked_sub(2)?)?;
    Some((format!("{folder}.{stem}"), rel))
}

struct Sources<'a> {
    vm: &'a mut Vm,
    aliases: BTreeMap<String, String>,
    package: ow_package::PackageId,
    owner: String,
    cooked: PathBuf,
    fonts: &'a BTreeMap<String, BTreeMap<String, Vec<u8>>>,
    folder: String,
}

impl ow_ui::gfx::Sources for Sources<'_> {
    fn image(&mut self, image: &ow_ui::gfx::ExternalImage) -> Option<ow_ui::gfx::Rgba> {
        let name = if image.export.is_empty() { image.stem().to_string() } else { image.export.clone() };
        let want = format!("{}.{name}", self.owner);
        let pkg = self.vm.defs.packages().get(self.package);
        // BL2_MMO fork (decision 2026-12-15-14): a texture export only. A skill icon's package holds a `SwfMovie` and
        // its image `Texture2D` under the same path, and the movie came first, so the image read nothing.
        let is_texture = |i: i32| {
            pkg.object(i).ok().and_then(|o| pkg.path_of(o.class).ok()).is_some_and(|c| c.eq_ignore_ascii_case("Engine.Texture2D"))
        };
        let index = (1..=pkg.exports.len() as i32).find(|&i| {
            ow_assets::scene::full_path(pkg, i).is_ok_and(|p| p.eq_ignore_ascii_case(&want)) && is_texture(i)
        })?;
        let t = ow_assets::texture::read_texture(
            pkg,
            index,
            ow_object::prefix::PropertyPrefix::Ordinary.bytes(),
            &ow_package::props::NoArrayTypes,
            &self.cooked,
        )
        .ok()?;
        let mip = t.mips.first()?;
        Some(ow_ui::gfx::Rgba { width: mip.width, height: mip.height, pixels: mip.rgba.clone() })
    }

    fn library_fonts(&mut self, url: &str) -> Option<BTreeMap<String, Vec<u8>>> {
        let (_, rel) = library_path(&self.folder, url)?;
        self.fonts.get(&rel).cloned()
    }

    fn aliases(&self) -> BTreeMap<String, String> {
        self.aliases.clone()
    }
}

/// The `RawData` bytes of `SwfMovie` `movie` and the package that holds it.
fn raw_data(vm: &mut Vm, movie: ObjRef) -> Result<(Vec<u8>, ow_package::PackageId), String> {
    if vm.defs.is_unloaded(&vm.space, movie) {
        let r = vm.defs.ensure_loaded(&mut vm.space, movie);
        vm.log.extend(vm.defs.take_log());
        r.map_err(|e| e.to_string())?;
    }
    let o = vm.space.heap.get(movie).map_err(|e| e.to_string())?;
    let package = match o.origin {
        ow_object::heap::Origin::Export { package, .. } | ow_object::heap::Origin::Resource { package, .. } => package,
        other => return Err(format!("not a package object: {other:?}")),
    };
    let p = vm.space.prop(o.class, "RawData").ok_or("no RawData")?;
    let Value::Array(items) = vm.space.read(movie, PropAddr::scalar(p)).map_err(|e| e.to_string())? else {
        return Err("RawData is not an array".into());
    };
    let bytes = items
        .iter()
        .map(|v| match v {
            Value::Byte(b) => Ok(*b),
            other => Err(format!("RawData holds {}", other.kind_name())),
        })
        .collect::<Result<Vec<u8>, String>>()?;
    Ok((bytes, package))
}

/// The frame header (stage rect, frame rate, frame count) of a parsed SWF header, as the stream holds it: the rect
/// with the fewest bits that hold its four values.
fn frame_header(h: &ruffle_core::swf::HeaderExt) -> Vec<u8> {
    let r = h.stage_size();
    let v = [r.x_min.get(), r.x_max.get(), r.y_min.get(), r.y_max.get()];
    let nbits = v.iter().map(|x| 33 - if *x < 0 { (!*x).leading_zeros() } else { x.leading_zeros() }).max().unwrap_or(1).max(1);
    let mut bits: Vec<u8> = Vec::new();
    let mut put = |value: u32, n: u32| {
        for i in (0..n).rev() {
            bits.push(((value >> i) & 1) as u8);
        }
    };
    put(nbits, 5);
    for x in v {
        put((x as u32) & ((1u64 << nbits) - 1) as u32, nbits);
    }
    while bits.len() % 8 != 0 {
        bits.push(0);
    }
    let mut out: Vec<u8> = bits.chunks(8).map(|c| c.iter().fold(0u8, |a, b| (a << 1) | b)).collect();
    out.extend_from_slice(&h.frame_rate().get().to_le_bytes());
    out.extend_from_slice(&h.num_frames().to_le_bytes());
    out
}

/// Converts `SwfMovie` `path` (and its libraries first) into the cache; returns its URL relative to the cache.
fn convert(vm: &mut Vm, path: &str, depth: u32) -> Result<String, String> {
    let (owner, name) = path.split_once('.').ok_or_else(|| format!("{path}: no package part"))?;
    let rel = if path == "UI_FontsEn.FontsEn" { "gfxfontlib.swf".to_string() } else { format!("{owner}/{name}.swf") };
    let svc = service(vm).map_err(|e| e.to_string())?;
    if let Some(done) = svc.borrow().converted.get(path) {
        return done.clone().map(|()| rel.clone());
    }
    if depth > 6 {
        return Err("libraries nested too deep".into());
    }
    let parsed = ow_core::ObjectPath::parse(path).map_err(|e| e.to_string())?;
    let found = vm.defs.find(&mut vm.space, &parsed);
    vm.log.extend(vm.defs.take_log());
    let movie = found.map_err(|e| e.to_string())?.ok_or_else(|| format!("{path} not found"))?;
    let (raw, package) = raw_data(vm, movie)?;
    let raw_len = raw.len();
    let (version, body) = ow_ui::gfx::movie_body(&raw, &|z| {
        let mut swf = b"CWS".to_vec();
        swf.extend_from_slice(&raw[3..8]);
        swf.extend_from_slice(z);
        // Ruffle's decompressor parses the frame header off the stream; it is written back in front.
        let buf = ruffle_core::swf::decompress_swf(&swf[..]).map_err(|e| e.to_string())?;
        let mut out = frame_header(&buf.header);
        out.extend_from_slice(&buf.data);
        Ok(out)
    })
    .map_err(|e| e.to_string())?;
    let folder = if rel == "gfxfontlib.swf" { String::new() } else { owner.to_string() };
    // Libraries first, so the movie's font imports inline.
    let start = ow_ui::gfx::header_end(&body).map_err(|e| e.to_string())?;
    let tags = ow_ui::gfx::read_tags(&body, start, body.len()).map_err(|e| e.to_string())?;
    let mut libs = Vec::new();
    for (code, b) in &tags {
        if (*code == ow_ui::gfx::IMPORT_ASSETS || *code == ow_ui::gfx::IMPORT_ASSETS2)
            && let Ok((url, _)) = ow_ui::gfx::parse_assets(b, *code)
            && let Some((lib, lib_rel)) = library_path(&folder, &url.replace('\\', "/"))
        {
            libs.push((lib, lib_rel));
        }
    }
    for (lib, lib_rel) in libs {
        if lib != path {
            match convert(vm, &lib, depth + 1) {
                Ok(lib_url) if lib_url != lib_rel => {
                    // A plain `gfxfontlib.swf` next to the movie: a copy of the root's.
                    let cache = svc.borrow().cache.clone();
                    let _ = std::fs::copy(cache.join(&lib_url), cache.join(&lib_rel));
                    let fonts = svc.borrow().fonts.get(&lib_url).cloned();
                    if let Some(f) = fonts {
                        svc.borrow_mut().fonts.insert(lib_rel, f);
                    }
                }
                Ok(_) => {}
                Err(e) => svc.borrow_mut().count(format!("library {lib} not converted: {e}")),
            }
        }
    }
    let (table, cooked, cache, aliases) = {
        let s = svc.borrow();
        (s.table.clone(), s.cooked.clone(), s.cache.clone(), s.aliases.clone())
    };
    let fonts = svc.borrow().fonts.clone();
    let mut sources = Sources { vm, aliases, package, owner: owner.to_string(), cooked, fonts: &fonts, folder };
    let result = ow_ui::gfx::convert(version, &body, &table, &mut sources).map_err(|e| e.to_string());
    let out = match result {
        Ok((swf, report)) => {
            // Lane R10-INVENTORY: a library's imports go after its exports (ow_ui::gfx::defer_library_imports: Ruffle
            // stops a library's preload at its first import, so later exports, the StatusMenu's storage panel among
            // them, never registered).
            let swf = if depth > 0 {
                match ow_ui::gfx::defer_library_imports(&swf) {
                    Ok((out, moved, unreached)) => {
                        if moved > 0 {
                            svc.borrow_mut().count(format!(
                                "library {path}: {moved} import tag(s) moved after its exports (R10-INVENTORY); {unreached} later import tag(s) not reached by Ruffle"
                            ));
                        }
                        out
                    }
                    Err(e) => {
                        svc.borrow_mut().count(format!("library {path}: imports not moved: {e}"));
                        swf
                    }
                }
            } else {
                swf
            };
            let file = cache.join(&rel);
            if let Some(dir) = file.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            std::fs::write(&file, &swf).map_err(|e| e.to_string())?;
            let b = &swf[8..];
            let start = ow_ui::gfx::header_end(b).map_err(|e| e.to_string())?;
            let tags = ow_ui::gfx::read_tags(b, start, b.len()).map_err(|e| e.to_string())?;
            let missing = report.images.iter().filter(|(_, found)| !found).count();
            let mut s = svc.borrow_mut();
            s.fonts.insert(rel.clone(), ow_ui::gfx::exported_fonts(&tags));
            s.count(format!(
                "converted {path} ({} raw bytes, {} stream bytes, {} SWF bytes, {} images, {missing} missing)",
                raw_len,
                body.len(),
                swf.len(),
                report.images.len()
            ));
            Ok(())
        }
        Err(e) => Err(e),
    };
    svc.borrow_mut().converted.insert(path.to_string(), out.clone());
    out.map(|()| rel)
}

// ------------------------------------------------------------------------------------------------- values

/// A struct type's fields: (name, slot in the value).
fn struct_fields(vm: &Vm, ty: ow_object::ids::StructId) -> Vec<(String, usize)> {
    vm.space
        .classes
        .struct_layout(ty)
        .map(|l| l.fields().map(|(slot, d)| (vm.space.names.text(d.name).to_string(), slot as usize)).collect())
        .unwrap_or_default()
}

fn to_ext(vm: &Vm, wrappers: &BTreeMap<ObjRef, (usize, String)>, v: &Value) -> Ext {
    match v {
        Value::Bool(b) => Ext::Bool(*b),
        Value::Byte(b) => Ext::Number(f64::from(*b)),
        Value::Int(i) => Ext::Number(f64::from(*i)),
        Value::Float(f) => Ext::Number(f64::from(*f)),
        // A `$` text goes through the translator first (module notes).
        Value::Str(s) if s.starts_with('$') => Ext::String(
            vm.service::<Movies>()
                .and_then(|m| m.try_borrow().ok().map(|m| ow_ui::gfx::translate_text(s, &m.table, &m.aliases)))
                .unwrap_or_else(|| s.to_string()),
        ),
        Value::Str(s) => Ext::String(s.to_string()),
        Value::Object(None) => Ext::Null,
        // A wrapper passes a reference to the path it stands for (module notes; `ow_ui::harness`, "References").
        Value::Object(Some(o)) => wrappers.get(o).map_or(Ext::Null, |(_, p)| Ext::String(format!("\u{1}{p}"))),
        Value::Array(items) => Ext::List(items.iter().map(|x| to_ext(vm, wrappers, x)).collect()),
        Value::Struct(s) => Ext::Object(
            struct_fields(vm, s.ty)
                .into_iter()
                .filter_map(|(n, slot)| s.fields.get(slot).map(|f| (n, to_ext(vm, wrappers, f))))
                .collect(),
        ),
        _ => Ext::Undefined,
    }
}

/// An ActionScript value into a script value of `kind` (the note's result table); `None` keeps the zero.
fn from_ext(vm: &Vm, kind: &PropKind, v: &Ext) -> Option<Value> {
    match (kind, v) {
        (PropKind::Byte { .. }, Ext::Number(n)) => Some(Value::Byte((*n as i64) as u8)),
        (PropKind::Int, Ext::Number(n)) => Some(Value::Int(*n as i32)),
        (PropKind::Float, Ext::Number(n)) => Some(Value::Float(*n as f32)),
        (PropKind::Bool, Ext::Bool(b)) => Some(Value::Bool(*b)),
        (PropKind::Str, Ext::String(s)) => Some(Value::string(s)),
        (PropKind::Name, Ext::String(s)) => Some(Value::Name(vm.space.names.find(s)?)),
        _ => None,
    }
}

// ------------------------------------------------------------------------------------------------- movie calls

fn slot_of(m: &Movies, owner: ObjRef) -> Option<&Slot> {
    m.slots.iter().find(|s| s.owner == owner)
}

/// One `ow(...)` call on the movie of `owner`, then the `ext*` calls it raised. `None` when there is no movie.
fn ow(vm: &mut Vm, owner: ObjRef, args: Vec<Ext>) -> Result<Option<Ext>, VmError> {
    let svc = service(vm)?;
    let player = match slot_of(&svc.borrow(), owner) {
        Some(s) => s.player.clone(),
        None => return Ok(None),
    };
    let trace = std::env::var_os("OW_MENU_TRACE").is_some().then(|| format!("{args:?}"));
    let r = player.lock().map_err(|_| err("a movie player's lock is poisoned"))?.call_internal_interface("ow", args);
    // `OW_MENU_TRACE=1`: every bridge call and its answer on stderr (a debugging aid).
    if let Some(t) = trace {
        let a: String = format!("{r:?}").chars().take(200).collect();
        eprintln!("ow {} -> {a}", t.chars().take(300).collect::<String>());
    }
    dispatch(vm)?;
    Ok(Some(r))
}

/// BL2_MMO fork (decision 2026-12-15-12): `GFxMoviePlayer.Invoke(path, args)` from the host: the function at `path`
/// (a movie path, `_level1` when it has no dot) called with `args` on the movie of `owner`.
pub(crate) fn invoke(vm: &mut Vm, owner: ObjRef, path: &str, args: Vec<Ext>) -> Result<Option<Ext>, VmError> {
    let (target, method) = split_path(path);
    ow(vm, owner, vec![Ext::String(target), Ext::String("apply".into()), Ext::String(method), Ext::List(args)])
}

/// BL2_MMO fork (decision 2026-12-16-01): the globals' `GlobalsDefinition` (`WillowGlobals.GetWillowGlobals()` then
/// `GetGlobalsDefinition()`).
pub(crate) fn globals_definition(vm: &mut Vm) -> Option<ObjRef> {
    let f = vm.find_function("WillowGame.WillowGlobals.GetWillowGlobals").ok()?;
    let Value::Object(Some(globals)) = vm.call(f, None, Vec::new()).ok()?.ret else { return None };
    let g = vm.find_function("WillowGame.WillowGlobals.GetGlobalsDefinition").ok()?;
    let Value::Object(Some(def)) = vm.call(g, Some(globals), Vec::new()).ok()?.ret else { return None };
    Some(def)
}

/// BL2_MMO fork (decision 2026-12-16-01; own words from the executable's `TextMarkupDictionary` native). The game's
/// own text markup, `[tag]text[-tag]` (`[skill]`, `[flavor]` and the rest): when the text has a `[` with a `]` after
/// it, each `Dictionary` entry of the globals' `TheTextMarkupDictionary` replaces `[MarkupTag]` with its
/// `HTMLMarkupBeginText` and `[-MarkupTag]` with its `HTMLMarkupEndText`, entry by entry in order, case ignored (the
/// engine's replace; UNVERIFIED that it ignores case). A text without the brackets, or with no dictionary, is
/// unchanged.
pub(crate) fn resolve_custom_markup(vm: &mut Vm, text: &str) -> String {
    let Some(open) = text.find('[') else { return text.to_string() };
    if !text[open..].contains(']') {
        return text.to_string();
    }
    let Some(dict) = globals_definition(vm).and_then(|g| match read(vm, g, "TheTextMarkupDictionary") {
        Some(Value::Object(o)) => o,
        _ => None,
    }) else {
        return text.to_string();
    };
    let _ = vm.defs.ensure_loaded(&mut vm.space, dict);
    let entries = match read(vm, dict, "Dictionary") {
        Some(Value::Array(a)) => a.iter().cloned().collect::<Vec<_>>(),
        _ => return text.to_string(),
    };
    let field = |vm: &Vm, e: &Value, name: &str| match super::saves::struct_get(vm, e, name) {
        Some(Value::Str(s)) => s.to_string(),
        _ => String::new(),
    };
    let mut out = text.to_string();
    for e in &entries {
        let tag = field(vm, e, "MarkupTag");
        if tag.is_empty() {
            continue;
        }
        out = replace_ignoring_case(&out, &format!("[{tag}]"), &field(vm, e, "HTMLMarkupBeginText"));
        out = replace_ignoring_case(&out, &format!("[-{tag}]"), &field(vm, e, "HTMLMarkupEndText"));
    }
    out
}

/// BL2_MMO fork (decision 2026-12-16-01; own words from the executable's `WillowUIDataStore_StringAliasMap`): a
/// `<StringAliasMap:Action.Name>` names the key bound to input action `Name` now. It becomes
/// `<Strings:WillowGame.GameMappedStrings.GMS_<Key>>` (the key's display text, `F` for `F`, `Mouse-1` for
/// `LeftMouseButton`), or `<StringAliasMap:<Key>>` for a gamepad key (`XboxTypeS...`, case ignored), for the
/// data-store pass to resolve. The key is the action's first keyboard or mouse key, else its first key: the host
/// plays with keyboard and mouse (the executable asks the player input for the current device's key; UNVERIFIED that
/// it gives the keyboard key on PC). An action with no key read is left as it is.
fn action_aliases(text: &str) -> String {
    const OPEN: &str = "<StringAliasMap:Action.";
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find(OPEN) {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        let Some(end) = tail.find('>') else {
            out.push_str(tail);
            return out;
        };
        let action = &tail[OPEN.len()..end];
        let keys = crate::settings::bindings::keys_for_action(action);
        let pad = |k: &String| {
            let l = k.to_ascii_lowercase();
            l.contains("xboxtypes") || l.starts_with("gamepad")
        };
        match keys.iter().find(|k| !pad(k)).or_else(|| keys.first()).cloned() {
            Some(key) if pad(&key) => out.push_str(&format!("<StringAliasMap:{key}>")),
            Some(key) => out.push_str(&format!("<Strings:WillowGame.GameMappedStrings.GMS_{key}>")),
            None => out.push_str(&tail[..=end]),
        }
        rest = &tail[end + 1..];
    }
    out.push_str(rest);
    out
}

/// `ResolveDataStoreMarkup`'s pass on `text` (its binding below): key aliases, the data-store markup the front end
/// passes, then the game's own `[tag]...[-tag]` markup. Also what a native that sets a prompt's text through the
/// markup-resolving setter uses (the interaction prompt, `world::interaction_icon`).
pub(crate) fn resolve_text(vm: &mut Vm, text: &str) -> Result<String, VmError> {
    let text = action_aliases(text);
    let resolved = {
        let svc = service(vm)?;
        let s = svc.borrow();
        ow_ui::gfx::resolve_markup(&text, &s.aliases, &s.table)
    };
    Ok(resolve_custom_markup(vm, &resolved))
}

/// `text` with every ASCII-case-insensitive occurrence of `from` replaced by `to`.
fn replace_ignoring_case(text: &str, from: &str, to: &str) -> String {
    if from.is_empty() {
        return text.to_string();
    }
    let lower = text.to_ascii_lowercase();
    let needle = from.to_ascii_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while let Some(i) = lower[at..].find(&needle) {
        out.push_str(&text[at..at + i]);
        out.push_str(to);
        at += i + needle.len();
    }
    out.push_str(&text[at..]);
    out
}

/// BL2_MMO fork (decision 2026-12-15-14): `GFxObject.Invoke(member, args)` from the host on the movie object `me`
/// (a clip wrapper or a movie); None when `me` names no movie object.
pub(crate) fn object_invoke(vm: &mut Vm, me: ObjRef, member: &str, args: Vec<Ext>) -> Result<Option<Ext>, VmError> {
    let Some((owner, _, path)) = object_target(vm, me) else { return Ok(None) };
    ow(vm, owner, vec![Ext::String(path), Ext::String("apply".into()), Ext::String(member.into()), Ext::List(args)])
}

/// Lane V7-HUD: one wrapper call on the movie of `owner` (`crate::hud` writes the HUD movie's clips through it).
pub(crate) fn call_movie(vm: &mut Vm, owner: ObjRef, args: Vec<Ext>) -> Result<Option<Ext>, VmError> {
    ow(vm, owner, args)
}

/// Dispatches the queued `ext*` calls to script (module notes).
fn dispatch(vm: &mut Vm) -> Result<(), VmError> {
    for _ in 0..64 {
        let svc = service(vm)?;
        let pending: Vec<_> = {
            let s = svc.borrow();
            let mut calls = s.calls.borrow_mut();
            let all: Vec<_> = calls.drain(..).collect();
            let (ready, wait): (Vec<_>, Vec<_>) =
                all.into_iter().partition(|(slot, _, _)| s.slots.iter().find(|x| x.id == *slot).is_none_or(|x| x.advanced));
            calls.extend(wait);
            ready
        };
        if pending.is_empty() {
            return Ok(());
        }
        for (slot, name, args) in pending {
            let owner = svc.borrow().slots.iter().find(|s| s.id == slot).map(|s| s.owner);
            let Some(owner) = owner else { continue };
            // The movie's own external call, its arguments stored by the wrapper (`ow_ui::harness`): the name is the
            // first, the rest are read by path for the target function's parameters.
            let (name, stored) = if name == "owext" {
                let Some(Ext::Number(i)) = args.first() else { continue };
                let base = format!("_level0.__owargs.{}", *i as i64);
                match ow(vm, owner, vec![Ext::String(base.clone()), Ext::String("get".into()), Ext::String("0".into())])? {
                    Some(Ext::String(n)) => (n, Some(base)),
                    _ => continue,
                }
            } else {
                (name, None)
            };
            if name.starts_with('_') {
                svc.borrow_mut().count(format!("CLIK data message {name} (not ported)"));
                continue;
            }
            if let Some(n) = name.strip_prefix("owfn_").and_then(|n| n.parse::<usize>().ok()) {
                callback(vm, slot, owner, n, args.first())?;
                continue;
            }
            let target = match read(vm, owner, "ExternalInterface") {
                Some(Value::Object(Some(t))) => t,
                _ => owner,
            };
            let (class, state) = {
                let o = vm.space.heap.get(target)?;
                (o.class, o.state)
            };
            let Some(f) = vm.find_method(class, &name, state)? else {
                svc.borrow_mut().count(format!("ext call {name}: no such function"));
                continue;
            };
            let kinds: Vec<PropKind> = vm.function(f).map(|d| d.params.iter().map(|p| p.kind.clone()).collect()).unwrap_or_default();
            let values: Vec<Value> = match &stored {
                Some(base) => read_params(vm, owner, slot, base, 1, &kinds)?,
                None => kinds
                    .iter()
                    .enumerate()
                    .map(|(i, k)| args.get(i).and_then(|a| from_ext(vm, k, a)).unwrap_or_else(|| vm.space.classes.zero_value(k)))
                    .collect(),
            };
            // An echo: the same call raised by the movie while the script runs it (module notes).
            if svc.borrow().handling.contains(&name) {
                svc.borrow_mut().count(format!("ext call {name} raised while it ran (dropped)"));
                continue;
            }
            svc.borrow_mut().count(format!("ext call {name}"));
            if std::env::var_os("OW_MENU_TRACE").is_some() {
                let detail = match &stored {
                    Some(base) => format!(
                        "{:?}",
                        ow(vm, owner, vec![Ext::String(format!("{base}.1")), Ext::String("get".into()), Ext::String("_target".into())])?
                    ),
                    None => format!("{args:?}"),
                };
                let detail: String = detail.chars().take(200).collect();
                eprintln!("ext {name} {} {detail}", stored.as_deref().unwrap_or(""));
                let shown: String = format!("{values:?}").chars().take(300).collect();
                eprintln!("ext {name} values {shown}");
            }
            svc.borrow_mut().handling.push(name.clone());
            let r = vm.call(f, Some(target), values);
            svc.borrow_mut().handling.pop();
            if let Err(e) = r {
                svc.borrow_mut().count(format!("ext call {name} stopped: {}", e.to_string().lines().next().unwrap_or_default()));
            }
        }
    }
    Ok(())
}

fn read(vm: &Vm, o: ObjRef, name: &str) -> Option<Value> {
    let class = vm.space.heap.get(o).ok()?.class;
    let p = vm.space.prop(class, name)?;
    vm.space.read(o, PropAddr::scalar(p)).ok().cloned()
}

fn write(vm: &mut Vm, o: ObjRef, name: &str, v: Value) -> Result<bool, VmError> {
    let class = vm.space.heap.get(o)?.class;
    match vm.space.prop(class, name) {
        Some(p) => {
            vm.space.write(o, PropAddr::scalar(p), v)?;
            Ok(true)
        }
        None => Ok(false),
    }
}

/// A movie path as the wrapper SWF resolves it: relative to the movie (`_level1`); a path that already starts at a
/// level or `_global` is kept, and `_root` is the movie's root, `_level1`.
fn absolute(path: &str) -> String {
    let first = path.split('.').next().unwrap_or_default();
    if first == "_root" {
        format!("_level1{}", &path[first.len()..])
    } else if first.starts_with("_level") || first == "_global" {
        path.to_string()
    } else if path.is_empty() {
        "_level1".to_string()
    } else {
        format!("_level1.{path}")
    }
}

/// `"a.b.c"` as (`"_level1.a.b"`, `"c"`); a bare name as (`"_level1"`, name) ([`absolute`] for the target).
fn split_path(path: &str) -> (String, String) {
    match path.rsplit_once('.') {
        Some((t, m)) => (absolute(t), m.to_string()),
        None => ("_level1".to_string(), path.to_string()),
    }
}

fn str_arg(c: &NativeCall<'_>, i: usize) -> String {
    match c.arg(i) {
        Ok(Value::Str(s)) => s.to_string(),
        Ok(Value::Name(n)) => c.vm.space.names.text(*n).to_string(),
        _ => String::new(),
    }
}

fn this(c: &NativeCall<'_>) -> Result<ObjRef, VmError> {
    c.this.ok_or_else(|| err("a movie native called without an object"))
}

/// Lane R9-INVENTORY: [`target_of`] for the inventory's list natives (`crate::inventory::list`).
pub(crate) fn wrapper_target(vm: &Vm, me: ObjRef) -> Option<(ObjRef, String)> {
    target_of(vm, me)
}

/// The movie a `GFxObject` wrapper belongs to and its path, or the movie itself (root) for a movie player.
fn target_of(vm: &Vm, me: ObjRef) -> Option<(ObjRef, String)> {
    let svc = vm.service::<Movies>()?;
    let s = svc.borrow();
    if let Some((slot, path)) = s.wrappers.get(&me) {
        return s.slots.iter().find(|x| x.id == *slot).map(|x| (x.owner, path.clone()));
    }
    slot_of(&s, me).map(|x| (x.owner, "_level1".to_string()))
}

/// The calling function's parameters as ActionScript arguments (the note's argument table).
fn caller_args(vm: &Vm) -> (Vec<Ext>, Option<PropKind>) {
    let wrappers = vm.service::<Movies>().map(|s| s.borrow().wrappers.clone()).unwrap_or_default();
    match vm.caller_frame() {
        Some(f) => (f.params.iter().map(|(_, v)| to_ext(vm, &wrappers, v)).collect(), f.result.map(|r| r.kind)),
        None => (Vec::new(), None),
    }
}

fn action_script(c: &mut NativeCall<'_>, object_level: bool) -> Result<Value, VmError> {
    let me = this(c)?;
    let name = str_arg(c, 0);
    let (args, result) = caller_args(c.vm);
    let Some((owner, base)) = target_of(c.vm, me) else {
        return Ok(Value::None);
    };
    let (target, method) = if object_level { (base, name) } else { split_path(&name) };
    let r = ow(c.vm, owner, vec![Ext::String(target), Ext::String("apply".into()), Ext::String(method), Ext::List(args)])?;
    Ok(match (r, result) {
        (Some(r), Some(kind)) => from_ext(c.vm, &kind, &r).unwrap_or(Value::None),
        _ => Value::None,
    })
}

/// Lane R10-INVENTORY: `ActionScriptObject(Path)` (movie and `GFxObject` level), as the other `ActionScript*` forms
/// (module notes), for a method that returns an object: the harness's `"keep"` op calls it and keeps the result at
/// `_level0.__owkept[i]`, and the answer is a wrapper of that path (None when the result is not an object, movie clip
/// or function). UNVERIFIED stand-in for Scaleform handing the script the returned object itself.
fn action_script_object(c: &mut NativeCall<'_>, object_level: bool) -> Result<Value, VmError> {
    let me = this(c)?;
    let name = str_arg(c, 0);
    let (args, _) = caller_args(c.vm);
    let class = match c.vm.function(c.function).and_then(|d| d.result.as_ref()).map(|r| r.kind.clone()) {
        Some(PropKind::Object { class, .. }) => Some(class),
        _ => None,
    };
    let Some((owner, base)) = target_of(c.vm, me) else { return Ok(Value::Object(None)) };
    let Some(slot) = service(c.vm)?.borrow().slots.iter().find(|s| s.owner == owner).map(|s| s.id) else {
        return Ok(Value::Object(None));
    };
    let (target, method) = if object_level { (base, name) } else { split_path(&name) };
    let r = ow(c.vm, owner, vec![Ext::String(target), Ext::String("keep".into()), Ext::String(method), Ext::List(args)])?;
    let Some(Ext::Number(i)) = r else { return Ok(Value::Object(None)) };
    let member = format!("{}", i as i64);
    let t = type_of(c.vm, owner, "_level0.__owkept", &member)?;
    if !matches!(t.as_str(), "object" | "movieclip" | "function") {
        return Ok(Value::Object(None));
    }
    let w = wrap(c.vm, owner, slot, class, format!("_level0.__owkept.{member}"))?;
    Ok(Value::Object(Some(w)))
}

/// Lane R10-INVENTORY: `GFxObject.GetDisplayInfo` / `SetDisplayInfo` (the binding's notes).
fn display_info(c: &mut NativeCall<'_>, set: bool) -> Result<Value, VmError> {
    const MEMBERS: [(&str, &str); 11] = [
        ("X", "_x"),
        ("Y", "_y"),
        ("Z", "_z"),
        ("Rotation", "_rotation"),
        ("XRotation", "_xrotation"),
        ("YRotation", "_yrotation"),
        ("XScale", "_xscale"),
        ("YScale", "_yscale"),
        ("ZScale", "_zscale"),
        ("Alpha", "_alpha"),
        ("Visible", "_visible"),
    ];
    let me = this(c)?;
    let Some((owner, slot, path)) = object_target(c.vm, me) else { return Ok(Value::None) };
    let Value::Struct(sv) = c.arg(0)?.clone() else { return Ok(Value::None) };
    let fields = struct_fields(c.vm, sv.ty);
    let at = |n: &str| fields.iter().find(|(x, _)| x.eq_ignore_ascii_case(n)).map(|(_, i)| *i);
    if set {
        for (f, m) in MEMBERS {
            let (Some(i), Some(h)) = (at(f), at(&format!("has{f}"))) else { continue };
            if !matches!(sv.fields.get(h), Some(Value::Bool(true))) {
                continue;
            }
            let v = match sv.fields.get(i) {
                Some(Value::Float(x)) => Ext::Number(f64::from(*x)),
                Some(Value::Bool(b)) => Ext::Bool(*b),
                _ => continue,
            };
            ow(c.vm, owner, vec![Ext::String(path.clone()), Ext::String("set".into()), Ext::String(m.into()), v])?;
        }
        return Ok(Value::None);
    }
    let mut out = (*sv).clone();
    for (f, m) in MEMBERS {
        let Some(i) = at(f) else { continue };
        let kind = if f == "Visible" { PropKind::Bool } else { PropKind::Float };
        let v = read_member(c.vm, owner, slot, &path, m, &kind)?;
        if let Some(x) = out.fields.get_mut(i) {
            *x = v;
        }
        if let Some(h) = at(&format!("has{f}"))
            && let Some(x) = out.fields.get_mut(h)
        {
            *x = Value::Bool(true);
        }
    }
    let value = Value::Struct(std::rc::Rc::new(out));
    if c.vm.function(c.function).is_some_and(|d| d.params.first().is_some_and(|p| p.is_out())) {
        c.set_out(0, value.clone())?;
    }
    Ok(if c.vm.function(c.function).is_some_and(|d| d.result.is_some()) { value } else { Value::None })
}

/// BL2_MMO fork (decision 2026-12-15-04): a `$` markup text given to a text field's `text` whose resolution is HTML
/// (the PC key aliases for the tab arrows are `<IMG ...>` tags) goes to `htmlText` instead, resolved, as Scaleform's
/// translator hands back an HTML result (UNVERIFIED stand-in). Anything else is unchanged.
fn html_markup(vm: &Vm, member: String, value: Ext) -> (String, Ext) {
    if member != "text" {
        return (member, value);
    }
    let Ext::String(text) = &value else { return (member, value) };
    let Some(markup) = text.strip_prefix('$') else { return (member, value) };
    if !(markup.contains("<StringAliasMap:") || markup.contains("<Strings:")) {
        return (member, value);
    }
    let resolved = vm
        .service::<Movies>()
        .and_then(|m| m.try_borrow().ok().map(|m| ow_ui::gfx::resolve_markup(markup, &m.aliases, &m.table)));
    match resolved {
        Some(r) if !r.contains("<StringAliasMap:") && !r.contains("<Strings:") && r.contains('<') => {
            ("htmlText".to_string(), Ext::String(r))
        }
        _ => (member, value),
    }
}

fn set_variable(c: &mut NativeCall<'_>, value: Ext) -> Result<Value, VmError> {
    let me = this(c)?;
    let (target, member) = split_path(&str_arg(c, 0));
    let raw = match c.arg(1) {
        Ok(Value::Str(s)) => Ext::String(s.to_string()),
        _ => value.clone(),
    };
    let (member, value) = match html_markup(c.vm, member.clone(), raw) {
        (m, v) if m != member => (m, v),
        _ => (member, value),
    };
    if target_of(c.vm, me).is_some() {
        ow(c.vm, me, vec![Ext::String(target), Ext::String("set".into()), Ext::String(member), value])?;
    }
    Ok(Value::None)
}

fn get_variable(c: &mut NativeCall<'_>) -> Result<Option<Ext>, VmError> {
    let me = this(c)?;
    let (target, member) = split_path(&str_arg(c, 0));
    if target_of(c.vm, me).is_none() {
        return Ok(None);
    }
    ow(c.vm, me, vec![Ext::String(target), Ext::String("get".into()), Ext::String(member)])
}

/// An `ASValue` struct (`Type`, `B`, `N`, `S`) as an ActionScript value.
fn as_value_to_ext(vm: &Vm, v: &Value) -> Ext {
    let Value::Struct(s) = v else { return Ext::Undefined };
    let names = struct_fields(vm, s.ty);
    let field = |n: &str| names.iter().find(|(x, _)| x.eq_ignore_ascii_case(n)).and_then(|(_, i)| s.fields.get(*i));
    match field("Type") {
        Some(Value::Byte(1)) => Ext::Null,
        Some(Value::Byte(2)) => match field("N") {
            Some(Value::Float(f)) => Ext::Number(f64::from(*f)),
            _ => Ext::Undefined,
        },
        Some(Value::Byte(3)) => match field("S") {
            Some(Value::Str(x)) => Ext::String(x.to_string()),
            _ => Ext::Undefined,
        },
        Some(Value::Byte(4)) => match field("B") {
            Some(Value::Bool(b)) => Ext::Bool(*b),
            _ => Ext::Undefined,
        },
        _ => Ext::Undefined,
    }
}

/// An ActionScript value as an `ASValue` struct of `like`'s type (objects and arrays become undefined).
fn ext_to_as_value(vm: &Vm, like: &Value, v: &Ext) -> Value {
    let Value::Struct(s) = like else { return Value::None };
    let names = struct_fields(vm, s.ty);
    let mut fields = s.fields.to_vec();
    let mut set = |n: &str, x: Value| {
        if let Some((_, i)) = names.iter().find(|(y, _)| y.eq_ignore_ascii_case(n))
            && let Some(f) = fields.get_mut(*i)
        {
            *f = x;
        }
    };
    match v {
        Ext::Null => set("Type", Value::Byte(1)),
        Ext::Number(n) => {
            set("Type", Value::Byte(2));
            set("N", Value::Float(*n as f32));
        }
        Ext::String(x) => {
            set("Type", Value::Byte(3));
            set("S", Value::string(x));
        }
        Ext::Bool(b) => {
            set("Type", Value::Byte(4));
            set("B", Value::Bool(*b));
        }
        _ => set("Type", Value::Byte(0)),
    }
    Value::structure(s.ty, fields)
}

// ------------------------------------------------------------------------------------------------- lifecycle

fn local_pc(vm: &Vm) -> Option<ObjRef> {
    vm.service::<ow_world::actors::Actors>()?.try_borrow().ok()?.local_players().first().copied()
}

fn spawn_player_movie(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let def = this(c)?;
    // Lane V7-HUD: a definition that is still an unloaded handle (the HUD's, reached through the globals definition's
    // `HUDDefinition`) is loaded first, as the game holds it loaded (UNVERIFIED stand-in for its package's load).
    if c.vm.defs.is_unloaded(&c.vm.space, def) {
        let loaded = c.vm.defs.ensure_loaded(&mut c.vm.space, def);
        let log = c.vm.defs.take_log();
        c.vm.log.extend(log);
        let what = match loaded {
            Ok(()) => "loaded a movie definition at spawn".to_string(),
            Err(e) => format!("a movie definition failed to load at spawn: {e}"),
        };
        service(c.vm)?.borrow_mut().count(what);
    }
    let Some(Value::Class(Some(class))) = read(c.vm, def, "SwfMovieClass") else {
        return Ok(Value::Object(None));
    };
    let movie = ow_vm::interp::instantiate_from_defaults(c.vm, class)?;
    write(c.vm, movie, "MyDefinition", Value::Object(Some(def)))?;
    if let Some(m @ Value::Object(Some(_))) = read(c.vm, def, "SwfMovie") {
        write(c.vm, movie, "MovieInfo", m)?;
    }
    write(c.vm, movie, "LocalPlayerOwnerIndex", Value::Int(0))?;
    if c.arg_count() > 2
        && let Ok(Value::Object(Some(other))) = c.arg(2)
    {
        let other = *other;
        write(c.vm, movie, "ContextObject", Value::Object(Some(other)))?;
    }
    ow_world::actors::send_event(c.vm, movie, "InitFromDefinition", Vec::new())?;
    service(c.vm)?.borrow_mut().count("spawned a movie player");
    Ok(Value::Object(Some(movie)))
}

fn start(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let me = this(c)?;
    let paused = matches!(c.arg(0), Ok(Value::Bool(true)));
    let svc = service(c.vm)?;
    if let Some(s) = svc.borrow_mut().slots.iter_mut().find(|s| s.owner == me) {
        s.paused = paused;
        return Ok(Value::Bool(true));
    }
    let Some(Value::Object(Some(info))) = read(c.vm, me, "MovieInfo") else {
        return Ok(Value::Bool(false));
    };
    let path = ow_vm::path_name::path_name(c.vm, info)?;
    let gpu = svc.borrow().gpu.clone();
    let Some(gpu) = gpu else {
        // The window's device comes after the world loads, and the front end starts its first movie while loading.
        // The start waits for the device and runs on the first tick that has one ([`tick`]); `Start` answers true as
        // for a started movie (calls into it before then find no movie and answer None).
        let mut s = svc.borrow_mut();
        if !s.pending.iter().any(|(o, _, _)| *o == me) {
            s.pending.push((me, path.clone(), paused));
        }
        s.count(format!("{path} waiting for the window's device"));
        return Ok(Value::Bool(true));
    };
    start_loaded(c.vm, &svc, &gpu, me, &path, paused)
}

/// Converts movie `path`, loads it for `me` with `gpu`, and counts the outcome; true once loaded.
fn start_loaded(vm: &mut Vm, svc: &Rc<RefCell<Movies>>, gpu: &MovieGpu, me: ObjRef, path: &str, paused: bool) -> Result<Value, VmError> {
    let url = match convert(vm, path, 0) {
        Ok(u) => u,
        Err(e) => {
            svc.borrow_mut().count(format!("{path} not loaded: {e}"));
            return Ok(Value::Bool(false));
        }
    };
    let made = make_player(svc, gpu, me, &url, paused);
    match made {
        Ok(()) => {
            // The `ext*` calls the first frames raised wait for the next movie call or tick (in the game they come from
            // the movie's first `Advance`, which the script's `Start` runs after its own set-up).
            svc.borrow_mut().count(format!("started {path}"));
            apply_priority_effects(vm)?; // Lane R7-POLISH
            Ok(Value::Bool(true))
        }
        Err(e) => {
            svc.borrow_mut().count(format!("{path} not started: {e}"));
            Ok(Value::Bool(false))
        }
    }
}

fn make_player(svc: &Rc<RefCell<Movies>>, gpu: &MovieGpu, owner: ObjRef, url: &str, paused: bool) -> Result<(), String> {
    let mut s = svc.borrow_mut();
    let id = s.next_id;
    s.next_id += 1;
    let folder = Path::new(url).parent().map(|p| s.cache.join(p)).unwrap_or_else(|| s.cache.clone());
    let file = Path::new(url).file_name().and_then(|f| f.to_str()).ok_or("no file name")?.to_string();
    let wrapper = folder.join(format!("ow_wrapper_{id}.swf"));
    std::fs::write(&wrapper, ow_ui::harness::wrapper(&file)).map_err(|e| e.to_string())?;
    // Ruffle keeps its own target (its `resize` replaces the target's texture, so a texture handed in would not stay
    // the one it draws into); after each render the frame is copied into the window's texture (`lay_out`, lane V7-HUD).
    let target = TextureTarget::new(&gpu.descriptors.device, STAGE).map_err(|e| e.to_string())?;
    let renderer = WgpuRenderBackend::new(gpu.descriptors.clone(), target).map_err(|e| e.to_string())?;
    let nav = NullNavigatorBackend::with_base_path(&folder, &s.executor).map_err(|e| e.to_string())?;
    let data = std::fs::read(&wrapper).map_err(|e| e.to_string())?;
    let wurl = format!("file:///{}", wrapper.display().to_string().replace('\\', "/").trim_start_matches('/'));
    let movie = ruffle_core::tag_utils::SwfMovieData::from_data(&data, wurl, None, None).map_err(|e| e.to_string())?;
    let player = PlayerBuilder::new()
        .with_renderer(renderer)
        .with_navigator(nav)
        .with_external_interface(Box::new(Provider { slot: id, calls: s.calls.clone() }))
        .with_movie(movie)
        .with_viewport_dimensions(STAGE.0, STAGE.1, 1.0)
        .build();
    {
        let mut p = player.lock().map_err(|_| "poisoned".to_string())?;
        // Lane V7-HUD: a transparent colour rather than none, so the loaded movie's own SetBackgroundColor (which
        // Ruffle applies to the stage when none is set: the HUD's grey, the scope's blue) does not paint the frame.
        p.set_background_color(Some(ruffle_core::swf::Color::from_rgba(0)));
        p.set_is_playing(true);
        p.preload(&mut ruffle_core::limits::ExecutionLimit::none());
    }
    // Run the wrapper until its callback answers and the movie is in `_level1`, so the script's first calls after
    // `Start` reach it (the wrapper's frame script registers `ow` and loads the movie asynchronously). At most 60
    // frames; a movie that is not in by then is reported and left to load on later ticks.
    let mut ready = false;
    for _ in 0..60 {
        s.executor.run();
        let mut p = player.lock().map_err(|_| "poisoned".to_string())?;
        p.run_frame();
        drop(p);
        s.executor.run();
        let probe = vec![Ext::String("_level1".into()), Ext::String("get".into()), Ext::String("_currentframe".into())];
        let r = player.lock().map_err(|_| "poisoned".to_string())?.call_internal_interface("ow", probe);
        if matches!(&r, Ext::Number(n) if *n >= 1.0) {
            // Its first frame has run; one more lets the components it placed finish their set-up (their classes
            // register and construct in the frame's actions), as the first `Advance` does in the game (UNVERIFIED).
            player.lock().map_err(|_| "poisoned".to_string())?.run_frame();
            s.executor.run();
            ready = true;
            break;
        }
    }
    if !ready {
        s.count(format!("{url} not in _level1 after 60 frames"));
    }
    s.slots.push(Slot { id, owner, player, paused, url: url.to_string(), bridge: false, two_panel: 0, advanced: false });
    Ok(())
}

fn close(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let me = this(c)?;
    let svc = service(c.vm)?;
    // A start still waiting for the device is dropped.
    svc.borrow_mut().pending.retain(|(o, _, _)| *o != me);
    if slot_of(&svc.borrow(), me).is_none() {
        return Ok(Value::None);
    }
    ow_world::actors::send_event(c.vm, me, "OnClose", Vec::new())?;
    ow_world::actors::send_event(c.vm, me, "OnCleanup", Vec::new())?;
    let mut s = svc.borrow_mut();
    if let Some(i) = s.slots.iter().position(|x| x.owner == me) {
        let id = s.slots[i].id;
        s.slots.remove(i);
        s.wrappers.retain(|_, (slot, _)| *slot != id);
    }
    s.count("closed a movie");
    drop(s);
    apply_priority_effects(c.vm)?; // Lane R7-POLISH
    Ok(Value::None)
}

// ------------------------------------------------------------------------------------- priority effects (R7-POLISH)

/// Lane R7-POLISH: a movie's `Priority` (a byte; 0 when the class declares none).
fn priority_of(vm: &Vm, o: ObjRef) -> i32 {
    match read(vm, o, "Priority") {
        Some(Value::Byte(b)) => i32::from(b),
        Some(Value::Int(i)) => i,
        _ => 0,
    }
}

/// Lane R7-POLISH: the open movies' priority effects. The script's half is read
/// (`GFxMoviePlayer.ApplyPriorityEffect`, an event: it calls `ApplyPriorityVisibilityEffect(!hidden)` when the hidden
/// state changes, unless the movie has `bIgnoreVisibilityEffect` and the request is to hide, and the blur half alike;
/// the front end's override hands both to its menu clip, whose ActionScript sets `inner._visible` and `_alpha` 25 or
/// 100). The native half that calls the event is not read; this is public UE3's rule as a stand-in, UNVERIFIED for BL2:
/// the movies in draw order (`Priority`, then start order), from the top down, each told whether a movie above it
/// asks to hide (`bHideLesserMovies`) or blur (`bBlurLesserMovies`) the movies under it. Run whenever a movie starts,
/// closes or changes priority. The event's parameters are matched by name, so their order is the package's.
fn apply_priority_effects(vm: &mut Vm) -> Result<(), VmError> {
    let svc = service(vm)?;
    let mut order: Vec<(i32, usize, ObjRef)> =
        svc.borrow().slots.iter().enumerate().map(|(k, s)| (0, k, s.owner)).collect();
    for e in &mut order {
        e.0 = priority_of(vm, e.2);
    }
    order.sort_by_key(|&(p, k, _)| (p, k));
    let flag = |vm: &Vm, o: ObjRef, n: &str| matches!(read(vm, o, n), Some(Value::Bool(true)));
    let (mut blur, mut hide) = (false, false);
    for &(_, _, o) in order.iter().rev() {
        let Ok(h) = vm.space.heap.get(o) else { continue };
        let (class, state) = (h.class, h.state);
        if let Some(f) = vm.find_method(class, "ApplyPriorityEffect", state)? {
            let args: Vec<Value> = vm
                .function(f)
                .map(|d| {
                    d.params
                        .iter()
                        .map(|p| {
                            let n = vm.space.names.text(p.name).to_ascii_lowercase();
                            Value::Bool(if n.contains("blur") { blur } else if n.contains("hidden") { hide } else { false })
                        })
                        .collect()
                })
                .unwrap_or_default();
            let before = (flag(vm, o, "bIsPriorityHidden"), flag(vm, o, "bIsPriorityBlurred"));
            if let Err(e) = vm.call(f, Some(o), args) {
                svc.borrow_mut().count(format!("ApplyPriorityEffect stopped: {}", e.to_string().lines().next().unwrap_or_default()));
            } else if before != (hide, blur) {
                let name = ow_attr::eval::class_path(&vm.space, o);
                svc.borrow_mut().count(format!("priority effect on {name}: hidden {hide}, blurred {blur}"));
            }
        }
        blur |= flag(vm, o, "bBlurLesserMovies");
        hide |= flag(vm, o, "bHideLesserMovies");
    }
    dispatch(vm)
}

/// Lane R7-POLISH: `SetPriority(NewPriority)`: the movie's `Priority`, then the priority effects again (public UE3:
/// the native keeps the field and re-sorts the open movies; UNVERIFIED for BL2).
fn set_priority(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let me = this(c)?;
    let p = match c.arg(0) {
        Ok(Value::Byte(b)) => Value::Byte(*b),
        Ok(Value::Int(i)) => Value::Byte((*i).clamp(0, 255) as u8),
        _ => return counted(c, "SetPriority without a byte argument"),
    };
    write(c.vm, me, "Priority", p)?;
    if slot_of(&service(c.vm)?.borrow(), me).is_some() {
        apply_priority_effects(c.vm)?;
    }
    Ok(Value::None)
}

fn advance(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let me = this(c)?;
    let t = match c.arg(0) {
        Ok(Value::Float(t)) => f64::from(*t),
        _ => 0.0,
    };
    let svc = service(c.vm)?;
    let player = slot_of(&svc.borrow(), me).map(|s| s.player.clone());
    if let Some(slot) = svc.borrow_mut().slots.iter_mut().find(|s| s.owner == me) {
        slot.advanced = true;
    }
    if let Some(p) = player {
        if t > 0.0
            && let Ok(mut p) = p.lock()
        {
            p.tick(FloatDuration::from_secs(t));
        }
        dispatch(c.vm)?;
    }
    Ok(Value::None)
}

fn get_variable_object(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let me = this(c)?;
    let path = str_arg(c, 0);
    let svc = service(c.vm)?;
    let Some(slot) = slot_of(&svc.borrow(), me).map(|s| s.id) else {
        return Ok(Value::Object(None));
    };
    let class = match c.arg(1) {
        Ok(Value::Class(Some(k))) => *k,
        _ => c.vm.find_class("GFxUI.GFxObject")?,
    };
    let w = ow_vm::interp::instantiate_from_defaults(c.vm, class)?;
    localize_object(c.vm, w)?;
    c.vm.space.heap.get_mut(w)?.outer = Some(me);
    svc.borrow_mut().wrappers.insert(w, (slot, absolute(&path)));
    Ok(Value::Object(Some(w)))
}


/// A new wrapper of `class` (GFxObject when None) for `path` in the movie of `owner` (slot `slot`).
fn wrap(vm: &mut Vm, owner: ObjRef, slot: usize, class: Option<ow_object::ids::ClassId>, path: String) -> Result<ObjRef, VmError> {
    let class = match class {
        Some(k) => k,
        None => vm.find_class("GFxUI.GFxObject")?,
    };
    let w = ow_vm::interp::instantiate_from_defaults(vm, class)?;
    localize_object(vm, w)?;
    vm.space.heap.get_mut(w)?.outer = Some(owner);
    service(vm)?.borrow_mut().wrappers.insert(w, (slot, path));
    Ok(w)
}

/// BL2_MMO fork (decision 2026-12-18-02): a `GFxObject` of class `class` standing for the clip at `path` of the
/// movie `owner` is playing (as `GetObject` makes them); `None` when that movie is not playing.
pub(crate) fn wrap_path(vm: &mut Vm, owner: ObjRef, class: &str, path: &str) -> Result<Option<ObjRef>, VmError> {
    let Some(slot) = slot_of(&service(vm)?.borrow(), owner).map(|s| s.id) else { return Ok(None) };
    let class = vm.find_class(class)?;
    wrap(vm, owner, slot, Some(class), path.to_string()).map(Some)
}

/// BL2_MMO fork (decision 2026-12-15-14): a new movie object's `localized` string properties (property flag 0x8000)
/// from the install's localization, as the game's class defaults carry them (the cooked class defaults hold none):
/// for each class from the root down, the key named after the property in `[<Class>]` of `<Package>.int` overwrites
/// the value when the file has it. Scalar strings only; `\n` becomes a line break. UNVERIFIED in the running game
/// (the order of the classes follows how a class's defaults inherit its parent's).
fn localize_object(vm: &mut Vm, o: ObjRef) -> Result<(), VmError> {
    let Some(loc) = vm.service::<ow_world::world::localize::Localization>() else { return Ok(()) };
    let mut chain = Vec::new();
    let mut c = Some(vm.space.heap.get(o)?.class);
    while let Some(k) = c {
        chain.push(k);
        c = vm.space.classes.get_layout(k).and_then(|l| l.super_class());
    }
    chain.reverse();
    let mut writes = Vec::new();
    for k in chain {
        let Some(l) = vm.space.classes.get_layout(k) else { continue };
        let path = l.path().as_str().to_string();
        let Some((pkg, class_name)) = path.split_once('.') else { continue };
        for (_, d) in l.own_decls() {
            if d.flags & 0x8000 == 0 || d.array_dim > 1 || !matches!(d.kind, PropKind::Str) {
                continue;
            }
            let name = vm.space.names.text(d.name).to_string();
            if let Some(v) = loc.borrow().raw(class_name, &name, pkg) {
                writes.push((name, v.replace("\\n", "\n")));
            }
        }
    }
    if std::env::var_os("OW_MENU_TRACE").is_some() {
        eprintln!("ow localized {} properties of {}", writes.len(), ow_vm::path_name::path_name(vm, o).unwrap_or_default());
    }
    for (name, v) in writes {
        write(vm, o, &name, Value::string(&v))?;
    }
    Ok(())
}

/// Makes `_level0.__ow` (the objects `CreateObject` makes) and `_level0.__owargs` (the relayed arguments) once per
/// movie.
fn ensure_bridge(vm: &mut Vm, owner: ObjRef) -> Result<(), VmError> {
    let svc = service(vm)?;
    let ready = slot_of(&svc.borrow(), owner).is_none_or(|s| s.bridge);
    if ready {
        return Ok(());
    }
    for (name, class) in [("__ow", "Object"), ("__owargs", "Array")] {
        ow(vm, owner, vec![Ext::String("_level0".into()), Ext::String("new".into()), Ext::String(name.into()), Ext::String(class.into())])?;
    }
    if let Some(s) = svc.borrow_mut().slots.iter_mut().find(|s| s.owner == owner) {
        s.bridge = true;
    }
    Ok(())
}

/// The movies that place the shared two-panel library's `two panel interface` (the shops), with where they place it.
const TWO_PANEL_HOSTS: [(&str, &str, &str); 1] =
    [("UI_VendingMachine/VendingMachineInterface.swf", "_level1", "twoPanelInterface")];
/// The library, as the shop movies' own import names it (relative to them).
const TWO_PANEL_URL: &str = "../UI_TwoPanelInterface/TwoPanelInterface.swf";

/// BL2_MMO fork (decision 2026-12-11-08): **the two-panel library loaded as a movie of its own, a Ruffle workaround**.
/// A shop movie imports `two panel interface` from `UI_TwoPanelInterface.TwoPanelInterface`, which itself imports the
/// list panel, the item card and the button glyphs from three more libraries. Ruffle preloads an imported library
/// once and stops at its first import (`ow_ui::gfx::defer_library_imports`), so the shop's copy lacks the list panels,
/// and its class (`TwoPanelInterface`, whose `onLoad` sends `extInitMainPanel`) is not set up: the shop's lists never
/// come up. As the retired page did (VENDORS.md section 10), the library is loaded with `loadMovie` into a clip of
/// its own beside the shop's copy (a loaded movie preloads through all its imports), the panel is attached from it
/// under the same instance name and at the copy's place, and the copy is hidden. The attached panel's own `onLoad`
/// then calls `extInitMainPanel` with its path, as the game's does. Not a game rule; Scaleform resolves nested
/// imports itself.
fn two_panel_fixup(vm: &mut Vm) -> Result<(), VmError> {
    let svc = service(vm)?;
    let work: Vec<(ObjRef, u8, &str, &str)> = svc
        .borrow()
        .slots
        .iter()
        .filter(|s| s.bridge && s.two_panel < 3)
        .filter_map(|s| {
            TWO_PANEL_HOSTS.iter().find(|(u, _, _)| s.url.ends_with(u)).map(|(_, parent, name)| (s.owner, s.two_panel, *parent, *name))
        })
        .collect();
    for (owner, state, parent, name) in work {
        let copy = format!("{parent}.{name}");
        let holder = format!("{parent}.owTwoPanel");
        let next = match state {
            // Wait for the shop's copy, then make the holder clip and load the library into it.
            0 => {
                let t = type_of(vm, owner, parent, name)?;
                if t != "movieclip" {
                    let keys = match ow(vm, owner, vec![Ext::String(parent.into()), Ext::String("keys".into()), Ext::Null, Ext::Null])? {
                        Some(Ext::String(k)) => k.chars().take(300).collect::<String>(),
                        _ => String::new(),
                    };
                    svc.borrow_mut().count(format!("two-panel library: waiting for {copy} (typeof {t:?}; {parent} holds {})", keys.chars().take(120).collect::<String>()));
                    continue;
                }
                let s = |t: &str| Ext::String(t.into());
                ow(vm, owner, vec![s(parent), s("apply"), s("createEmptyMovieClip"), Ext::List(vec![s("owTwoPanel"), Ext::Number(15999.0)])])?;
                ow(vm, owner, vec![s(&holder), s("loadMovie"), s(TWO_PANEL_URL), Ext::Null])?;
                svc.borrow_mut().count("two-panel library: loaded as a movie of its own (Ruffle workaround)");
                1
            }
            // Loaded: attach the panel, put it where the copy is, hide the copy.
            1 => {
                let s = |t: &str| Ext::String(t.into());
                let number = |r: Option<Ext>| match r {
                    Some(Ext::Number(n)) => n,
                    _ => -1.0,
                };
                let total = number(ow(vm, owner, vec![s(&holder), s("getBytesTotal"), Ext::Null, Ext::Null])?);
                let loaded = number(ow(vm, owner, vec![s(&holder), s("getBytesLoaded"), Ext::Null, Ext::Null])?);
                if total <= 0.0 || loaded < total {
                    continue;
                }
                ow(vm, owner, vec![s(&holder), s("apply"), s("attachMovie"), Ext::List(vec![s("two panel interface"), s(name), Ext::Number(1.0)])])?;
                if type_of(vm, owner, &holder, name)? != "movieclip" {
                    svc.borrow_mut().count("two-panel library: the panel did not attach");
                    3
                } else {
                    for member in ["_x", "_y", "_xscale", "_yscale", "_rotation"] {
                        if let Some(v) = ow(vm, owner, vec![s(&copy), s("get"), s(member), Ext::Null])? {
                            ow(vm, owner, vec![s(&holder), s("set"), s(member), v])?;
                        }
                    }
                    ow(vm, owner, vec![s(&copy), s("set"), s("_visible"), Ext::Bool(false)])?;
                    svc.borrow_mut().count("two-panel library: the panel attached in place of the shop's copy");
                    3
                }
            }
            n => n,
        };
        if let Some(slot) = svc.borrow_mut().slots.iter_mut().find(|s| s.owner == owner) {
            slot.two_panel = next;
        }
        dispatch(vm)?;
    }
    Ok(())
}

/// `typeof target[member]` in the movie of `owner`.
fn type_of(vm: &mut Vm, owner: ObjRef, target: &str, member: &str) -> Result<String, VmError> {
    Ok(match ow(vm, owner, vec![Ext::String(target.into()), Ext::String("typeof".into()), Ext::String(member.into())])? {
        Some(Ext::String(t)) => t,
        _ => String::new(),
    })
}

/// A member of a movie value read as a script value of `kind`: an object kind gives a wrapper of the member's path
/// when the member holds an object, movie clip or function (else None); a scalar kind is read and converted.
fn read_member(vm: &mut Vm, owner: ObjRef, slot: usize, target: &str, member: &str, kind: &PropKind) -> Result<Value, VmError> {
    if let PropKind::Object { class, .. } = kind {
        let t = type_of(vm, owner, target, member)?;
        if !matches!(t.as_str(), "object" | "movieclip" | "function") {
            return Ok(Value::Object(None));
        }
        let w = wrap(vm, owner, slot, Some(*class), format!("{target}.{member}"))?;
        return Ok(Value::Object(Some(w)));
    }
    let v = ow(vm, owner, vec![Ext::String(target.into()), Ext::String("get".into()), Ext::String(member.into())])?;
    Ok(v.and_then(|v| from_ext(vm, kind, &v)).unwrap_or_else(|| vm.space.classes.zero_value(kind)))
}

/// The arguments stored at `base` (`_level0.__owargs[i]`), from index `offset`, read as script values of `kinds`
/// (module notes, `SetFunction`): a scalar by value, an object as a wrapper of its path, a struct field by field.
fn read_params(vm: &mut Vm, owner: ObjRef, slot: usize, base: &str, offset: usize, kinds: &[PropKind]) -> Result<Vec<Value>, VmError> {
    let mut values = Vec::new();
    for (k, kind) in kinds.iter().enumerate() {
        let k = k + offset;
        let v = match kind {
            PropKind::Struct(ty) => {
                let zero = vm.space.classes.zero_value(kind);
                let Value::Struct(z) = zero else { values.push(zero); continue };
                let mut fields = z.fields.to_vec();
                let layout: Vec<(String, usize, PropKind)> = vm
                    .space
                    .classes
                    .struct_layout(*ty)
                    .map(|l| l.fields().map(|(i, d)| (vm.space.names.text(d.name).to_string(), i as usize, d.kind.clone())).collect())
                    .unwrap_or_default();
                let arg = format!("{base}.{k}");
                // Script names are case-insensitive and ActionScript's are not: each field reads the member whose
                // name matches it ignoring case (`type` for `Type`).
                let members: Vec<String> = match ow(vm, owner, vec![Ext::String(arg.clone()), Ext::String("keys".into())])? {
                    Some(Ext::String(k)) => k.split(',').filter(|x| !x.is_empty()).map(str::to_string).collect(),
                    _ => Vec::new(),
                };
                for (fname, i, fkind) in layout {
                    let fname = members.iter().find(|m| m.eq_ignore_ascii_case(&fname)).cloned().unwrap_or(fname);
                    let v = if fname.eq_ignore_ascii_case("_this") {
                        read_member(vm, owner, slot, base, &k.to_string(), &fkind)?
                    } else if matches!(fkind, PropKind::Object { .. } | PropKind::Struct(_) | PropKind::Array(_)) {
                        continue;
                    } else {
                        read_member(vm, owner, slot, &arg, &fname, &fkind)?
                    };
                    if let Some(f) = fields.get_mut(i) {
                        *f = v;
                    }
                }
                Value::structure(*ty, fields)
            }
            _ => read_member(vm, owner, slot, base, &k.to_string(), kind)?,
        };
        values.push(v);
    }
    Ok(values)
}

/// A relayed member function call (module notes, `SetFunction`): callback `n` with the arguments the relay stored
/// at `_level0.__owargs[index]`.
fn callback(vm: &mut Vm, slot: usize, owner: ObjRef, n: usize, index: Option<&Ext>) -> Result<(), VmError> {
    let svc = service(vm)?;
    let Some((target, fname)) = svc.borrow().callbacks.get(n).cloned() else { return Ok(()) };
    let Some(Ext::Number(i)) = index else { return Ok(()) };
    let base = format!("_level0.__owargs.{}", *i as i64);
    let Ok(obj) = vm.space.heap.get(target) else { return Ok(()) };
    let (class, state) = (obj.class, obj.state);
    let Some(f) = vm.find_method(class, &fname, state)? else {
        svc.borrow_mut().count(format!("movie callback {fname}: no such function"));
        return Ok(());
    };
    let kinds: Vec<PropKind> = vm.function(f).map(|d| d.params.iter().map(|p| p.kind.clone()).collect()).unwrap_or_default();
    let values = read_params(vm, owner, slot, &base, 0, &kinds)?;
    // An event struct's `type` names the event in the count (`itemClick`, `change`, ...).
    let event_type = values.iter().find_map(|v| match v {
        Value::Struct(sv) => struct_fields(vm, sv.ty)
            .into_iter()
            .find(|(n, _)| n.eq_ignore_ascii_case("type"))
            .and_then(|(_, i)| match sv.fields.get(i) {
                Some(Value::Str(t)) => Some(format!(" ({t})")),
                _ => None,
            }),
        _ => None,
    });
    svc.borrow_mut().count(format!("movie callback {fname}{}", event_type.unwrap_or_default()));
    if let Err(e) = vm.call(f, Some(target), values) {
        svc.borrow_mut().count(format!("movie callback {fname} stopped: {}", e.to_string().lines().next().unwrap_or_default()));
    }
    Ok(())
}

/// Makes member `member` of the movie value at `path` call `target.fname` (module notes, `SetFunction`).
fn relay(vm: &mut Vm, owner: ObjRef, path: String, member: String, target: ObjRef, fname: String) -> Result<(), VmError> {
    ensure_bridge(vm, owner)?;
    let svc = service(vm)?;
    let n = {
        let mut s = svc.borrow_mut();
        s.callbacks.push((target, fname));
        s.callbacks.len() - 1
    };
    ow(vm, owner, vec![Ext::String(path), Ext::String("forward".into()), Ext::String(member), Ext::String(format!("owfn_{n}"))])?;
    Ok(())
}

/// `target[member]` relays to the calling script function's first delegate parameter (`ActionScriptSetFunction*`).
fn set_function_from_caller(c: &mut NativeCall<'_>, target: ObjRef, member: String) -> Result<Value, VmError> {
    let Some((owner, _, path)) = object_target(c.vm, target) else { return Ok(Value::None) };
    let delegate = c.vm.caller_frame().and_then(|f| {
        f.params.into_iter().find_map(|(_, v)| match v {
            Value::Delegate(Some(d)) => Some(d),
            _ => None,
        })
    });
    let Some(d) = delegate else {
        service(c.vm)?.borrow_mut().count("ActionScriptSetFunction with no delegate parameter set (not set)");
        return Ok(Value::None);
    };
    let object = match (d.object, c.this) {
        (Some(o), _) | (None, Some(o)) => o,
        (None, None) => return Ok(Value::None),
    };
    let fname = c.vm.space.names.text(d.function).to_string();
    relay(c.vm, owner, path, member, object, fname)?;
    Ok(Value::None)
}

/// The movie, slot and path of a wrapper or movie (`target_of` with the slot).
fn object_target(vm: &Vm, me: ObjRef) -> Option<(ObjRef, usize, String)> {
    let (owner, path) = target_of(vm, me)?;
    let svc = vm.service::<Movies>()?;
    let slot = slot_of(&svc.borrow(), owner)?.id;
    Some((owner, slot, path))
}

/// Native `GFxObject.<name>` reading member `member(c)` as the native's own return kind.
fn object_get(c: &mut NativeCall<'_>, member: String) -> Result<Value, VmError> {
    let me = this(c)?;
    let zero = return_zero(c);
    let Some((owner, slot, path)) = object_target(c.vm, me) else { return Ok(zero) };
    let kind = c.vm.function(c.function).and_then(|d| d.result.as_ref()).map(|r| r.kind.clone());
    match kind {
        Some(PropKind::Struct(_)) => {
            let v = ow(c.vm, owner, vec![Ext::String(path), Ext::String("get".into()), Ext::String(member)])?;
            Ok(ext_to_as_value(c.vm, &zero, &v.unwrap_or(Ext::Undefined)))
        }
        Some(PropKind::Object { class, .. }) => {
            let wanted = match c.arg(1) {
                Ok(Value::Class(Some(k))) => *k,
                _ => class,
            };
            read_member(c.vm, owner, slot, &path, &member, &PropKind::Object { class: wanted })
        }
        Some(k) => read_member(c.vm, owner, slot, &path, &member, &k),
        None => Ok(zero),
    }
}

/// Native `GFxObject.Set*`: member `member` set to argument `at` of the call (an `ASValue`, a scalar or a wrapper).
fn object_set(c: &mut NativeCall<'_>, member: String, at: usize) -> Result<Value, VmError> {
    let me = this(c)?;
    let Some((owner, _, path)) = object_target(c.vm, me) else { return Ok(Value::None) };
    let v = c.arg(at).cloned().unwrap_or(Value::None);
    let wrappers = service(c.vm)?.borrow().wrappers.clone();
    let e = match &v {
        Value::Struct(_) => as_value_to_ext(c.vm, &v),
        other => to_ext(c.vm, &wrappers, other),
    };
    let (member, e) = match (&v, html_markup(c.vm, member.clone(), match &v {
        Value::Str(s) => Ext::String(s.to_string()),
        _ => Ext::Undefined,
    })) {
        (Value::Str(_), (m, x)) if m != member => (m, x),
        _ => (member, e),
    };
    ow(c.vm, owner, vec![Ext::String(path), Ext::String("set".into()), Ext::String(member), e])?;
    Ok(Value::None)
}

fn int_arg(c: &NativeCall<'_>, i: usize) -> i32 {
    match c.arg(i) {
        Ok(Value::Int(n)) => *n,
        Ok(Value::Byte(b)) => i32::from(*b),
        Ok(Value::Float(f)) => *f as i32,
        _ => 0,
    }
}

fn local_player_answer(c: &mut NativeCall<'_>, lp: bool) -> Result<Value, VmError> {
    let pc = local_pc(c.vm);
    if !lp {
        return Ok(Value::Object(pc));
    }
    Ok(match pc.and_then(|p| read(c.vm, p, "Player")) {
        Some(v @ Value::Object(_)) => v,
        _ => Value::Object(None),
    })
}

/// The zero value of the native's own declared return type (the `ASValue` struct for `Invoke` and `GetVariable`).
fn return_zero(c: &NativeCall<'_>) -> Value {
    c.vm.function(c.function).and_then(|d| d.result.as_ref()).map_or(Value::None, |r| c.vm.space.classes.zero_value(&r.kind))
}

fn counted(c: &mut NativeCall<'_>, what: &str) -> Result<Value, VmError> {
    service(c.vm)?.borrow_mut().count(what.to_string());
    Ok(Value::None)
}

/// `BehaviorBase.GetBehaviorContext(ContextData, Self, Instigator, Other, EventData)`, the rule of
/// NATIVE_BEHAVIOR_CONTEXT.md as `ow_mission::bridge` ports it (UNVERIFIED): the selector `BehaviorContext` picks the
/// base object, 0 `SelfObject`, 1 `MyInstigatorObject`, 2 `OtherEventParticipantObject`, 4 the struct's own
/// `ContextObject`; 3 and anything else give None. A non-empty `InstancedDataContextName` (the instance-data path) is
/// not ported. The behaviors the menus run go through it (`Behavior_GFxMoviePlay`).
fn behavior_context(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    behavior_context_at(c, 0)
}

/// `BehaviorBase.GetBehaviorContextInterface(InterfaceClass, ContextData, Self, Instigator, Other, EventData, out
/// ContextObject)` (NATIVE_BEHAVIOR_CONTEXT.md, "Siblings sharing the resolver"; BL2_MMO fork, decision
/// 2026-12-05-69): the first object as [`behavior_context`] resolves it (its arguments one place later); when its
/// class implements `InterfaceClass`, the out `ContextObject` is that object and the answer is it as the interface.
/// With no object, or one without the interface, both are empty (the record's reading). UNVERIFIED.
fn behavior_context_interface(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let resolved = match behavior_context_at(c, 1)? {
        Value::Object(o) => o,
        _ => None,
    };
    let iface = match c.arg(0)?.clone() {
        Value::Class(k) => k,
        Value::Object(Some(o)) => {
            let path = ow_vm::path_name::path_name(c.vm, o).unwrap_or_default();
            c.vm.space.classes.by_path(&path)
        }
        _ => None,
    };
    let found = match (resolved, iface) {
        (Some(o), Some(iface)) => {
            let class = c.vm.space.heap.get(o)?.class;
            c.vm.implements(class, iface).then_some(o)
        }
        _ => None,
    };
    if c.has(6) {
        c.set_out(6, Value::Object(found))?;
    }
    Ok(Value::Interface(found))
}

/// [`behavior_context`]'s rule with the context data at argument `at` and the three objects after it.
fn behavior_context_at(c: &mut NativeCall<'_>, at: usize) -> Result<Value, VmError> {
    let d = c.arg(at)?.clone();
    let Value::Struct(sv) = &d else { return Ok(Value::Object(None)) };
    let fields = struct_fields(c.vm, sv.ty);
    let field = |n: &str| fields.iter().find(|(x, _)| x.eq_ignore_ascii_case(n)).and_then(|(_, i)| sv.fields.get(*i)).cloned();
    let selector = match field("BehaviorContext") {
        Some(Value::Byte(b)) => i32::from(b),
        Some(Value::Int(i)) => i,
        _ => 0,
    };
    let named = match field("InstancedDataContextName") {
        Some(Value::Name(n)) => !c.vm.space.names.text(n).eq_ignore_ascii_case("None"),
        _ => false,
    };
    let arg_object = |c: &NativeCall<'_>, i: usize| match c.arg(i) {
        Ok(Value::Object(o)) => *o,
        _ => None,
    };
    let base = match selector {
        0 => arg_object(c, at + 1),
        1 => arg_object(c, at + 2),
        2 => arg_object(c, at + 3),
        4 => match field("ContextObject") {
            Some(Value::Object(o)) => o,
            _ => None,
        },
        _ => None,
    };
    if base.is_some() && named {
        return Err(ow_core::NotYet::not_ported(
            "GetBehaviorContext with an InstancedDataContextName (the instance-data path)",
            "docs/verification/NATIVE_BEHAVIOR_CONTEXT.md",
        )
        .into());
    }
    Ok(Value::Object(if named { None } else { base }))
}

/// Binds the bridge natives (keep-existing, so earlier bindings win; the host installs these first).
pub fn register(vm: &mut Vm) -> Result<(), VmError> {
    use ow_combat::hit::bind_fn;
    bind_fn(vm, "Engine.BehaviorBase.GetBehaviorContext", behavior_context)?;
    bind_fn(vm, "Engine.BehaviorBase.GetBehaviorContextInterface", behavior_context_interface)?;
    bind_fn(vm, "WillowGame.WillowGlobals.GetDefaultPlayerSaveGame", super::character::default_player_save_game)?;
    bind_fn(vm, "WillowGame.WillowGlobals.GetUISortedValidPlayerNameIdentifiers", super::character::ui_sorted_player_name_identifiers)?;
    bind_fn(vm, "WillowGame.WillowPlayerController.GenerateSaveGameGuid", super::character::generate_save_game_guid)?;
    bind_fn(vm, "WillowGame.WillowPlayerController.AreSaveGuidsEqual", super::character::are_save_guids_equal)?;
    // ExtractExpansionSavedataFromUnloadableItemData(save) (NATIVE_SAVE_LOAD.md): reads marker entries of the save's
    // `UnloadableDlcItemData` back into their fields and removes them. A save with no entries (a new character's
    // default save, the only kind the host makes yet) has nothing to read; one with entries is not ported.
    bind_fn(vm, "WillowGame.WillowPlayerController.ExtractExpansionSavedataFromUnloadableItemData", |c| {
        let Value::Object(Some(save)) = c.arg(0)?.clone() else { return Ok(Value::None) };
        match read(c.vm, save, "UnloadableDlcItemData") {
            Some(Value::Array(items)) if !items.is_empty() => Err(ow_core::NotYet::not_ported(
                "ExtractExpansionSavedataFromUnloadableItemData on a save with entries",
                "docs/verification/NATIVE_SAVE_LOAD.md",
            )
            .into()),
            _ => Ok(Value::None),
        }
    })?;
    // The press-start session step makes the world a listen server for co-op hosting. The host runs a standalone
    // world with no networking yet: neither is made (false), counted. Not read; UNVERIFIED stand-in.
    for name in ["WillowGame.WillowPlayerController.CreateListenServer", "WillowGame.WillowPlayerController.EnableListenServer"] {
        let what = format!("{} (standalone, no networking: false)", name.rsplit('.').next().unwrap_or(name));
        bind_fn(vm, name, move |c| {
            counted(c, &what)?;
            Ok(Value::Bool(false))
        })?;
    }
    // Object.GuidToString(Guid): only feeds telemetry events (which the host does not send); the four words as 32
    // upper-case hex digits, in field order. The game's format is UNVERIFIED.
    bind_fn(vm, "Core.Object.GuidToString", |c| {
        let v = c.arg(0)?.clone();
        let Value::Struct(sv) = &v else { return Ok(Value::string("")) };
        let mut text = String::new();
        for (_, slot) in struct_fields(c.vm, sv.ty) {
            if let Some(Value::Int(w)) = sv.fields.get(slot) {
                text.push_str(&format!("{:08X}", *w as u32));
            }
        }
        Ok(Value::string(&text))
    })?;
    // The note: a virtual hook whose GearboxGFxMovie version is empty (Willow movie classes override it in script).
    bind_fn(vm, "GearboxFramework.GearboxGFxMovie.InitFromDefinition", |_| Ok(Value::None))?;
    // A 3D movie's InitFromDefinition (not read): in the game it places the movie on a plane in the world. The host
    // draws every movie flat over the view, so the placement is not modelled; counted no-op.
    for name in ["InitFromDefinition", "Set3DMatrices"] {
        let what = format!("WillowGFxMovie3D.{name} (3D placement not modelled; drawn flat)");
        bind_fn(vm, &format!("WillowGame.WillowGFxMovie3D.{name}"), move |c| counted(c, &what))?;
    }
    bind_fn(vm, "GearboxFramework.GFxMovieDefinition.SpawnPlayerMovie", spawn_player_movie)?;
    bind_fn(vm, "GFxUI.GFxMoviePlayer.Start", start)?;
    bind_fn(vm, "GFxUI.GFxMoviePlayer.SetPriority", set_priority)?; // Lane R7-POLISH
    bind_fn(vm, "GFxUI.GFxMoviePlayer.Close", close)?;
    bind_fn(vm, "GFxUI.GFxMoviePlayer.Advance", advance)?;
    bind_fn(vm, "GFxUI.GFxMoviePlayer.SetPause", |c| {
        let me = this(c)?;
        let paused = !matches!(c.arg(0), Ok(Value::Bool(false)));
        if let Some(s) = service(c.vm)?.borrow_mut().slots.iter_mut().find(|s| s.owner == me) {
            s.paused = paused;
        }
        Ok(Value::None)
    })?;
    bind_fn(vm, "GFxUI.GFxMoviePlayer.GetPC", |c| local_player_answer(c, false))?;
    bind_fn(vm, "GFxUI.GFxMoviePlayer.GetLP", |c| local_player_answer(c, true))?;
    bind_fn(vm, "GearboxFramework.GearboxGFxMovie.GetLocalPlayer", |c| local_player_answer(c, true))?;
    // BL2_MMO fork (decision 2026-12-11-07): `GetInstanceContextObject()` (NATIVE_GFX_BRIDGE.md): the movie's
    // `ContextObject` (what `SetOtherObject` stored, the object the movie was opened for) when set. The note's other
    // branch (the first owner with a controller, through a virtual call it did not follow) is not ported: None.
    bind_fn(vm, "GearboxFramework.GearboxGFxMovie.GetInstanceContextObject", |c| {
        let me = this(c)?;
        let class = c.vm.space.heap.get(me)?.class;
        let Some(p) = c.vm.space.prop(class, "ContextObject") else { return Ok(Value::Object(None)) };
        Ok(match c.vm.space.read(me, PropAddr::scalar(p))? {
            v @ Value::Object(Some(_)) => v.clone(),
            _ => Value::Object(None),
        })
    })?;
    for name in ["ActionScript", "ActionScriptVoid", "ActionScriptInt", "ActionScriptFloat", "ActionScriptString"] {
        bind_fn(vm, &format!("GFxUI.GFxMoviePlayer.{name}"), |c| action_script(c, false))?;
    }
    for name in ["ActionScriptVoid", "ActionScriptInt", "ActionScriptFloat", "ActionScriptString"] {
        bind_fn(vm, &format!("GFxUI.GFxObject.{name}"), |c| action_script(c, true))?;
    }
    // Lane R10-INVENTORY: `GetDisplayInfo(out D)` / `SetDisplayInfo(D)` (not read; the backpack cells' trash and
    // favourite marks use them): an `ASDisplayInfo`'s fields by name as the clip's display members (`X` -> `_x`, `Y`,
    // `Z`, `Rotation`, `XRotation`, `YRotation`, `XScale`, `YScale`, `ZScale`, `Alpha`, `Visible`); `Get` reads each
    // and sets its `has<Field>` flag, `Set` writes those whose `has<Field>` flag is set. UNVERIFIED stand-in.
    bind_fn(vm, "GFxUI.GFxObject.GetDisplayInfo", |c| display_info(c, false))?;
    bind_fn(vm, "GFxUI.GFxObject.SetDisplayInfo", |c| display_info(c, true))?;
    // Lane R10-INVENTORY: the object-returning form.
    bind_fn(vm, "GFxUI.GFxObject.ActionScriptObject", |c| action_script_object(c, true))?;
    bind_fn(vm, "GFxUI.GFxMoviePlayer.ActionScriptObject", |c| action_script_object(c, false))?;
    bind_fn(vm, "GFxUI.GFxMoviePlayer.SetVariableString", |c| {
        let v = to_ext(c.vm, &BTreeMap::new(), &Value::string(&str_arg(c, 1)));
        set_variable(c, v)
    })?;
    bind_fn(vm, "GFxUI.GFxMoviePlayer.SetVariableBool", |c| {
        let v = Ext::Bool(matches!(c.arg(1), Ok(Value::Bool(true))));
        set_variable(c, v)
    })?;
    bind_fn(vm, "GFxUI.GFxMoviePlayer.SetVariableNumber", |c| {
        let v = match c.arg(1) {
            Ok(Value::Float(f)) => Ext::Number(f64::from(*f)),
            _ => Ext::Number(0.0),
        };
        set_variable(c, v)
    })?;
    bind_fn(vm, "GFxUI.GFxMoviePlayer.SetVariable", |c| {
        let v = c.arg(1).cloned().unwrap_or(Value::None);
        let e = as_value_to_ext(c.vm, &v);
        set_variable(c, e)
    })?;
    bind_fn(vm, "GFxUI.GFxMoviePlayer.GetVariable", |c| {
        let like = return_zero(c);
        let r = get_variable(c)?;
        Ok(ext_to_as_value(c.vm, &like, &r.unwrap_or(Ext::Undefined)))
    })?;
    bind_fn(vm, "GFxUI.GFxMoviePlayer.GetVariableString", |c| {
        Ok(match get_variable(c)? {
            Some(Ext::String(s)) => Value::string(&s),
            Some(Ext::Number(n)) => Value::string(&n.to_string()),
            Some(Ext::Bool(b)) => Value::string(if b { "true" } else { "false" }),
            _ => Value::string(""),
        })
    })?;
    bind_fn(vm, "GFxUI.GFxMoviePlayer.GetVariableBool", |c| {
        Ok(Value::Bool(match get_variable(c)? {
            Some(Ext::Bool(b)) => b,
            Some(Ext::Number(n)) => n != 0.0,
            Some(Ext::String(s)) => !s.is_empty(),
            _ => false,
        }))
    })?;
    bind_fn(vm, "GFxUI.GFxMoviePlayer.GetVariableNumber", |c| {
        Ok(Value::Float(match get_variable(c)? {
            Some(Ext::Number(n)) => n as f32,
            _ => 0.0,
        }))
    })?;
    // `ow-world` binds GetVariableObject first, answering None (its mission screen is not hosted); this host has the
    // movie, so its binding replaces that one.
    if let Ok(id) = vm.find_function("GFxUI.GFxMoviePlayer.GetVariableObject") {
        vm.replace_native_for(id, std::rc::Rc::new(get_variable_object))?;
    }
    // WillowGFxMovie3D.FocusOn(Thing): `ow-world` stops on a set `Thing` (it hosts no movie). With the movie's own
    // calls now reaching script with their objects (the front end's lists call FocusOn on every row change), this
    // host keeps the note's stored target and leaves the offset at zero: the flat presentation draws no 3D plane to
    // move (NATIVE_GFX_BRIDGE.md, "WillowGFxMovie3D.FocusOn": "a no-op is safe for the flat Ruffle presentation").
    if let Ok(id) = vm.find_function("WillowGame.WillowGFxMovie3D.FocusOn") {
        vm.replace_native_for(
            id,
            std::rc::Rc::new(|c: &mut NativeCall<'_>| {
                let movie = this(c)?;
                let thing = c.arg(0)?.clone();
                write(c.vm, movie, "FocusObject", thing)?;
                let class = c.vm.space.heap.get(movie)?.class;
                if let Some(p) = c.vm.space.prop(class, "FocusOffset")
                    && let Some(kind) = c.vm.space.classes.decl(p).map(|d| d.kind.clone())
                {
                    let zero = c.vm.space.classes.zero_value(&kind);
                    c.vm.space.write(movie, PropAddr::scalar(p), zero)?;
                }
                Ok(Value::None)
            }),
        )?;
    }
    // ResolveDataStoreMarkup(Markup): not read; the markup kinds the front end passes resolved
    // (`ow_ui::gfx::resolve_markup`: key aliases from the install's default game settings, `<Strings:...>` from its
    // localization); any other markup is left as it is (UNVERIFIED).
    // BL2_MMO fork (decision 2026-12-16-01): then the game's own `[tag]...[-tag]` markup (`resolve_custom_markup`), as
    // the executable's native does after the data-store pass.
    bind_fn(vm, "GFxUI.GFxMoviePlayer.ResolveDataStoreMarkup", |c| {
        let text = str_arg(c, 0);
        Ok(Value::string(&resolve_text(c.vm, &text)?))
    })?;
    bind_fn(vm, "GFxUI.GFxMoviePlayer.Invoke", |c| {
        let me = this(c)?;
        let (target, method) = split_path(&str_arg(c, 0));
        let args = match c.arg(1) {
            Ok(Value::Array(items)) => items.iter().map(|v| as_value_to_ext(c.vm, v)).collect(),
            _ => Vec::new(),
        };
        let like = return_zero(c);
        let r = ow(c.vm, me, vec![Ext::String(target), Ext::String("apply".into()), Ext::String(method), Ext::List(args)])?;
        // The note: null, boolean, number and string results map to an ASValue; an object or array is undefined.
        Ok(ext_to_as_value(c.vm, &like, &r.unwrap_or(Ext::Undefined)))
    })?;
    for (name, kind) in [("SingleArgInvokeS", 0u8), ("SingleArgInvokeF", 1), ("SingleArgInvokeB", 2)] {
        bind_fn(vm, &format!("GearboxFramework.GearboxGFxMovie.{name}"), move |c| {
            let me = this(c)?;
            let (target, method) = split_path(&str_arg(c, 0));
            let arg = match (kind, c.arg(1)) {
                (0, _) => Ext::String(str_arg(c, 1)),
                (1, Ok(Value::Float(f))) => Ext::Number(f64::from(*f)),
                (2, Ok(Value::Bool(b))) => Ext::Bool(*b),
                _ => Ext::Undefined,
            };
            ow(c.vm, me, vec![Ext::String(target), Ext::String("apply".into()), Ext::String(method), Ext::List(vec![arg])])?;
            Ok(Value::None)
        })?;
    }
    bind_fn(vm, "GearboxFramework.GearboxGFxMovie.PlayUISound", |c| {
        let n = str_arg(c, 0);
        counted(c, &format!("UI sound {n} (no audio)"))
    })?;
    // Natives the note lists as not read, met on the movies' start path: counted no-ops (the movies' stage already
    // matches the host's 1280 x 720 view; there is no mouse cursor yet).
    for name in [
        "GearboxFramework.GearboxGFxMovie.SetMouseableFlag",
        "GearboxFramework.GearboxGFxMovie.MovieState_Enable",
        "GFxUI.GFxMoviePlayer.SetAlignment",
        "GFxUI.GFxMoviePlayer.SetViewScaleMode",
        "WillowGame.WillowGFxDialogBox.SetViewScaleMode",
        "WillowGame.WillowGFxDialogBox.SetAlignment",
        // Lane R3-MENUBG: void GFxMoviePlayer natives the front end's title and main menu path now meets (public UE3
        // declarations; not read): draw priority, timing, input capture and focus keys, 3D view, data-store
        // bindings, split screen. Counted no-ops, UNVERIFIED; without them the title's `extContinue` stopped.
        "GFxUI.GFxMoviePlayer.SetTimingMode",
        "GFxUI.GFxMoviePlayer.SetMovieCanReceiveInput",
        "GFxUI.GFxMoviePlayer.AddCaptureKey",
        "GFxUI.GFxMoviePlayer.ClearCaptureKeys",
        "GFxUI.GFxMoviePlayer.AddFocusIgnoreKey",
        "GFxUI.GFxMoviePlayer.ClearFocusIgnoreKeys",
        "GFxUI.GFxMoviePlayer.FlushPlayerInput",
        "GFxUI.GFxMoviePlayer.SetSceneDPG",
        "GFxUI.GFxMoviePlayer.SetPerspective3D",
        "GFxUI.GFxMoviePlayer.SetView3D",
        "GFxUI.GFxMoviePlayer.RefreshDataStoreBindings",
        "GFxUI.GFxMoviePlayer.PublishDataStoreValues",
        "GFxUI.GFxMoviePlayer.UpdateSplitscreenLayout",
    ] {
        let what = format!("{} (not read; no-op)", name.rsplit('.').next().unwrap_or(name));
        bind_fn(vm, name, move |c| counted(c, &what))?;
    }
    // Not read; stand-ins consistent with the host (UNVERIFIED): no attract video plays (the host plays no Bink
    // movies; `IsBinkMoviePlaying` answers false too), so there is no video texture to pause, and the install is the
    // game's shipping build (the flag gates debug text).
    bind_fn(vm, "WillowGame.WillowGFxMoviePressStart.IsAttractPlaying", |_| Ok(Value::Bool(false)))?;
    bind_fn(vm, "WillowGame.WillowPlayerController.IsLoadingMoviePlaying", |_| Ok(Value::Bool(false)))?;
    // The movies' view is the host's 16:9 stage (1280 x 720).
    bind_fn(vm, "WillowGame.WillowGameViewportClient.IsWidescreen", |_| Ok(Value::Bool(true)))?;
    bind_fn(vm, "WillowGame.WillowPlayerController.SetTextureMoviePauseState", |c| {
        counted(c, "SetTextureMoviePauseState (no video textures; no-op)")
    })?;
    bind_fn(vm, "WillowGame.WillowGameInfo.IsShippingBuild", |_| Ok(Value::Bool(true)))?;
    // The host is offline: no Gearbox online service (SHiFT/Spark), so its interface is None and the script's calls
    // through it are skipped as calls on None are (UNVERIFIED stand-in: the native is not read). The one local
    // player's controller id is 0.
    bind_fn(vm, "GearboxFramework.GearboxEngine.GetSparkInterface", |c| {
        counted(c, "GetSparkInterface (offline: None)")?;
        Ok(Value::Interface(None))
    })?;
    bind_fn(vm, "GearboxFramework.GearboxPlayerController.GetMyControllerId", |_| Ok(Value::Int(0)))?;
    // WorldInfo.GetMapInfo(): the level's own map info, its `MyMapInfo` field (stock UE3; UNVERIFIED for this build).
    bind_fn(vm, "Engine.WorldInfo.GetMapInfo", |c| {
        let me = this(c)?;
        Ok(match read(c.vm, me, "MyMapInfo") {
            Some(v @ Value::Object(_)) => v,
            _ => Value::Object(None),
        })
    })?;
    // Whether the online service's matchmaking backend is on: offline, no (UNVERIFIED stand-in).
    bind_fn(vm, "GearboxFramework.SparkInterfaceImpl.WithBifrost", |_| Ok(Value::Bool(false)))?;
    // BL2_MMO fork (decision 2026-12-14-23): `SparkInterfaceImpl.WithShift()` (static): the executable's native is a
    // shared stub that returns 1, so true: the build has SHiFT. The Extras menu asks it to build its list.
    bind_fn(vm, "GearboxFramework.SparkInterfaceImpl.WithShift", |_| Ok(Value::Bool(true)))?;
    // BL2_MMO fork (decision 2026-12-14-24): `WillowGFxMovieCredits.GetNewCreditsDef()`, in our words from the
    // executable: the loaded object named `Credits_DEF_New` of the credits definition class, in any package (None
    // before the engine is up). The installed one is `UI_Credits_New.Credits_DEF_New` (`UI_Credits_New_SF`); the
    // host looks it up by that path, which loads it if the credits movie's start has not already.
    // BL2_MMO fork (decision 2026-12-14-24): `LoadMiddlewareTexture()` / `LoadSplatTexture()`, in our words from the
    // executable: with the movie's credits definition set, each starts an async load of the package its definition
    // names (`MiddlewareLogosPackageName` / `SplatPackageName`); when that finishes, the callback sets the movie's
    // `MiddlewareTexture` / `SplatTexture` to the texture at `MiddlewareTexturePath` / `SplatTexturePath` and raises
    // `OnMiddlewareTextureLoaded` / `OnSplatTextureLoaded`. The host loads packages on demand, so it finds the texture
    // by its path and raises the event on the next frame (`crate::world::deferred`). Which of the movie's two
    // definition fields the native reads was not pinned down: `CreditsDef`, else `NewCreditsDef` (UNVERIFIED).
    for (native, package_field, path_field, texture_field, event) in [
        ("LoadMiddlewareTexture", "MiddlewareLogosPackageName", "MiddlewareTexturePath", "MiddlewareTexture", "OnMiddlewareTextureLoaded"),
        ("LoadSplatTexture", "SplatPackageName", "SplatTexturePath", "SplatTexture", "OnSplatTextureLoaded"),
    ] {
        bind_fn(vm, &format!("WillowGame.WillowGFxMovieCredits.{native}"), move |c| {
            let me = this(c)?;
            let def = [read(c.vm, me, "CreditsDef"), read(c.vm, me, "NewCreditsDef")]
                .into_iter()
                .find_map(|v| match v {
                    Some(Value::Object(Some(o))) => Some(o),
                    _ => None,
                });
            let Some(def) = def else {
                counted(c, &format!("{native}: the movie has no credits definition"))?;
                return Ok(Value::None);
            };
            let text = |f: &str| match read(c.vm, def, f) {
                Some(Value::Str(p)) => p.to_string(),
                _ => String::new(),
            };
            // The texture path is relative to the package the definition names.
            let (package, relative) = (text(package_field), text(path_field));
            let path = if package.is_empty() { relative } else { format!("{package}.{relative}") };
            counted(c, &format!("{native}: texture {path}"))?;
            crate::world::deferred::later(c.vm, move |vm| {
                if let Ok(parsed) = ow_core::ObjectPath::parse(&path) {
                    let found = vm.defs.find(&mut vm.space, &parsed);
                    vm.log.extend(vm.defs.take_log());
                    if let Ok(Some(t)) = found {
                        let _ = vm.defs.ensure_loaded(&mut vm.space, t);
                        vm.log.extend(vm.defs.take_log());
                        let class = vm.space.heap.get(me)?.class;
                        if let Some(p) = vm.space.prop(class, texture_field) {
                            vm.space.write(me, PropAddr::scalar(p), Value::Object(Some(t)))?;
                        }
                    }
                }
                let (class, state) = {
                    let o = vm.space.heap.get(me)?;
                    (o.class, o.state)
                };
                let f = vm.find_method(class, event, state)?;
                if std::env::var_os("OW_MENU_TRACE").is_some() {
                    eprintln!("credits: {event} found {}", f.is_some());
                }
                if let Some(f) = f {
                    vm.call(f, Some(me), Vec::new())?;
                }
                Ok(())
            })?;
            Ok(Value::None)
        })?;
    }
    bind_fn(vm, "WillowGame.WillowGFxMovieCredits.GetNewCreditsDef", |c| {
        let Ok(path) = ow_core::ObjectPath::parse("UI_Credits_New.Credits_DEF_New") else { return Ok(Value::Object(None)) };
        let found = c.vm.defs.find(&mut c.vm.space, &path);
        c.vm.log.extend(c.vm.defs.take_log());
        Ok(match found {
            Ok(Some(o)) => {
                let _ = c.vm.defs.ensure_loaded(&mut c.vm.space, o);
                c.vm.log.extend(c.vm.defs.take_log());
                Value::Object(Some(o))
            }
            _ => Value::Object(None),
        })
    })?;
    // HasSignedAllEulas: not read; the EULAs are the online service's (SHiFT), which this offline host never reaches:
    // true, so the front end does not stop for them (UNVERIFIED stand-in; counted).
    bind_fn(vm, "WillowGame.WillowPlayerController.HasSignedAllEulas", |c| {
        counted(c, "HasSignedAllEulas (offline: true)")?;
        Ok(Value::Bool(true))
    })?;
    // The per-player "initial storage device selection done" flag pair: not read; kept per controller for the run,
    // false until the script sets it (UNVERIFIED stand-in).
    bind_fn(vm, "WillowGame.WillowPlayerController.HasDoneInitialDeviceSelection", |c| {
        let me = this(c)?;
        let done = c.vm.service::<DeviceSelection>().is_some_and(|d| d.borrow().0.contains(&me));
        Ok(Value::Bool(done))
    })?;
    bind_fn(vm, "WillowGame.WillowPlayerController.SetDoneInitialDeviceSelection", |c| {
        let me = this(c)?;
        let done = matches!(c.arg(0), Ok(Value::Bool(true)));
        let svc = match c.vm.service::<DeviceSelection>() {
            Some(d) => d,
            None => c.vm.add_service(DeviceSelection::default())?,
        };
        if done {
            svc.borrow_mut().0.insert(me);
        } else {
            svc.borrow_mut().0.remove(&me);
        }
        Ok(Value::None)
    })?;
    // Per-controller flags the front end sets and reads (not read; kept for the run; UNVERIFIED stand-ins).
    for (setter, getter, key) in [
        // BL2_MMO fork (decision 2026-12-14-03): the getter is `GetHasSaveGamesAvailable` (the name the front end's
        // `Start` calls); `HasSaveGamesAvailable` is not a function of the class, so the getter answered false.
        ("WillowGame.WillowPlayerController.SetHasSaveGamesAvailable", Some("WillowGame.WillowPlayerController.GetHasSaveGamesAvailable"), "save games available"),
    ] {
        bind_fn(vm, setter, move |c| {
            let me = this(c)?;
            let v = matches!(c.arg(0), Ok(Value::Bool(true)));
            let svc = match c.vm.service::<PlayerFlags>() {
                Some(f) => f,
                None => c.vm.add_service(PlayerFlags::default())?,
            };
            svc.borrow_mut().0.insert((me, key), v);
            Ok(Value::None)
        })?;
        if let Some(getter) = getter {
            bind_fn(vm, getter, move |c| {
                let me = this(c)?;
                Ok(Value::Bool(c.vm.service::<PlayerFlags>().and_then(|f| f.borrow().0.get(&(me, key)).copied()).unwrap_or(false)))
            })?;
        }
    }
    // A debug command (parse a title-storage file) run after the patcher files: nothing to parse offline.
    bind_fn(vm, "Engine.OnlineSubsystem.DbgCmdParseTMSFile", |c| counted(c, "DbgCmdParseTMSFile (debug; no-op)"))?;
    // GFxMoviePlayer.WantsInput(optional name): not read; the movie's own `bCaptureInput` (stock UE3's input
    // capture flag), else false. UNVERIFIED.
    bind_fn(vm, "GFxUI.GFxMoviePlayer.WantsInput", |c| {
        let me = this(c)?;
        Ok(Value::Bool(matches!(read(c.vm, me, "bCaptureInput"), Some(Value::Bool(true)))))
    })?;
    // GFxObject.GotoAndPlay / GotoAndStop(frame): not read; by name, the clip's own gotoAndPlay / gotoAndStop.
    // The `I` forms take the frame number.
    for (name, method) in [("GotoAndPlay", "gotoAndPlay"), ("GotoAndStop", "gotoAndStop"), ("GotoAndPlayI", "gotoAndPlay"), ("GotoAndStopI", "gotoAndStop")] {
        bind_fn(vm, &format!("GFxUI.GFxObject.{name}"), move |c| {
            let me = this(c)?;
            let frame = match c.arg(0) {
                Ok(Value::Int(n)) => Ext::Number(f64::from(*n)),
                _ => Ext::String(str_arg(c, 0)),
            };
            if let Some((owner, path)) = target_of(c.vm, me) {
                ow(c.vm, owner, vec![Ext::String(path), Ext::String("apply".into()), Ext::String(method.into()), Ext::List(vec![frame])])?;
            }
            Ok(Value::None)
        })?;
    }
    // GFxObject members by name and by index (module notes).
    for name in ["Get", "GetBool", "GetFloat", "GetString", "GetObject"] {
        bind_fn(vm, &format!("GFxUI.GFxObject.{name}"), |c| {
            let m = str_arg(c, 0);
            object_get(c, m)
        })?;
    }
    for name in ["GetElement", "GetElementBool", "GetElementFloat", "GetElementString", "GetElementObject"] {
        bind_fn(vm, &format!("GFxUI.GFxObject.{name}"), |c| {
            let m = int_arg(c, 0).to_string();
            object_get(c, m)
        })?;
    }
    for name in ["Set", "SetBool", "SetFloat", "SetString", "SetObject"] {
        bind_fn(vm, &format!("GFxUI.GFxObject.{name}"), |c| {
            let m = str_arg(c, 0);
            object_set(c, m, 1)
        })?;
    }
    for name in ["SetElement", "SetElementBool", "SetElementFloat", "SetElementString", "SetElementObject"] {
        bind_fn(vm, &format!("GFxUI.GFxObject.{name}"), |c| {
            let m = int_arg(c, 0).to_string();
            object_set(c, m, 1)
        })?;
    }
    bind_fn(vm, "GFxUI.GFxObject.SetVisible", |c| object_set(c, "_visible".into(), 0))?;
    // BL2_MMO fork (decision 2026-12-17-02): `GFxObject.SetColorTransform(ASColorTransform)`: the clip's
    // `transform.colorTransform` becomes a `flash.geom.ColorTransform` whose multipliers are `Multiply`'s R, G, B, A
    // and whose offsets are `Add`'s times 255 (Scaleform's documented meaning of the struct; UNVERIFIED stand-in, the
    // engine side was not read). Made through the movie bridge's `new` / `set` ops.
    bind_fn(vm, "GFxUI.GFxObject.SetColorTransform", |c| {
        let me = this(c)?;
        let Some((owner, _slot, path)) = object_target(c.vm, me) else { return Ok(Value::None) };
        let Value::Struct(sv) = c.arg(0)?.clone() else { return Ok(Value::None) };
        let fields = struct_fields(c.vm, sv.ty);
        let color = |vm: &Vm, name: &str| -> [f64; 4] {
            let Some(i) = fields.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, i)| *i) else {
                return [0.0; 4];
            };
            let Some(Value::Struct(lc)) = sv.fields.get(i) else { return [0.0; 4] };
            let f = struct_fields(vm, lc.ty);
            let get = |n: &str| match f.iter().find(|(x, _)| x == n).and_then(|(_, j)| lc.fields.get(*j)) {
                Some(Value::Float(x)) => f64::from(*x),
                _ => 0.0,
            };
            [get("R"), get("G"), get("B"), get("A")]
        };
        let (mul, add) = (color(c.vm, "Multiply"), color(c.vm, "Add"));
        let ct = "_level0.__ow.owct".to_string();
        ow(c.vm, owner, vec![Ext::String("_level0.__ow".into()), Ext::String("new".into()), Ext::String("owct".into()), Ext::String("flash.geom.ColorTransform".into())])?;
        for (k, v) in [
            ("redMultiplier", mul[0]),
            ("greenMultiplier", mul[1]),
            ("blueMultiplier", mul[2]),
            ("alphaMultiplier", mul[3]),
            ("redOffset", add[0] * 255.0),
            ("greenOffset", add[1] * 255.0),
            ("blueOffset", add[2] * 255.0),
            ("alphaOffset", add[3] * 255.0),
        ] {
            ow(c.vm, owner, vec![Ext::String(ct.clone()), Ext::String("set".into()), Ext::String(k.into()), Ext::Number(v)])?;
        }
        let reference = format!("\u{1}{ct}");
        ow(c.vm, owner, vec![Ext::String(format!("{path}.transform")), Ext::String("set".into()), Ext::String("colorTransform".into()), Ext::String(reference)])?;
        Ok(Value::None)
    })?;
    bind_fn(vm, "GFxUI.GFxObject.GetText", |c| {
        let me = this(c)?;
        let Some((owner, slot, path)) = object_target(c.vm, me) else { return Ok(Value::string("")) };
        let html = matches!(read_member(c.vm, owner, slot, &path, "html", &PropKind::Bool)?, Value::Bool(true));
        read_member(c.vm, owner, slot, &path, if html { "htmlText" } else { "text" }, &PropKind::Str)
    })?;
    bind_fn(vm, "GFxUI.GFxObject.SetText", |c| {
        let me = this(c)?;
        let Some((owner, slot, path)) = object_target(c.vm, me) else { return Ok(Value::None) };
        let html = matches!(read_member(c.vm, owner, slot, &path, "html", &PropKind::Bool)?, Value::Bool(true));
        object_set(c, if html { "htmlText" } else { "text" }.into(), 0)
    })?;
    bind_fn(vm, "GFxUI.GFxObject.SetPosition", |c| {
        object_set(c, "_x".into(), 0)?;
        object_set(c, "_y".into(), 1)
    })?;
    bind_fn(vm, "GFxUI.GFxObject.GetPosition", |c| {
        let me = this(c)?;
        let Some((owner, slot, path)) = object_target(c.vm, me) else { return Ok(Value::Bool(false)) };
        let x = read_member(c.vm, owner, slot, &path, "_x", &PropKind::Float)?;
        let y = read_member(c.vm, owner, slot, &path, "_y", &PropKind::Float)?;
        c.set_out(0, x)?;
        c.set_out(1, y)?;
        Ok(Value::Bool(true))
    })?;
    // Invoke(Member, Args): the member called with the `ASValue` arguments; the result as an `ASValue`.
    bind_fn(vm, "GFxUI.GFxObject.Invoke", |c| {
        let me = this(c)?;
        let zero = return_zero(c);
        let Some((owner, _, path)) = object_target(c.vm, me) else { return Ok(zero) };
        let member = str_arg(c, 0);
        let args: Vec<Ext> = match c.arg(1) {
            Ok(Value::Array(a)) => a.iter().map(|v| as_value_to_ext(c.vm, v)).collect(),
            _ => Vec::new(),
        };
        let r = ow(c.vm, owner, vec![Ext::String(path), Ext::String("apply".into()), Ext::String(member), Ext::List(args)])?;
        Ok(ext_to_as_value(c.vm, &zero, &r.unwrap_or(Ext::Undefined)))
    })?;
    bind_fn(vm, "GFxUI.GFxObject.SetFunction", |c| {
        let me = this(c)?;
        let Some((owner, _, path)) = object_target(c.vm, me) else { return Ok(Value::None) };
        let member = str_arg(c, 0);
        let Ok(Value::Object(Some(target))) = c.arg(1).cloned() else { return Ok(Value::None) };
        let fname = str_arg(c, 2);
        relay(c.vm, owner, path, member, target, fname)?;
        Ok(Value::None)
    })?;
    // ActionScriptSetFunction[On]([Target,] Member): the calling script function's first delegate parameter is
    // installed as the member (GFxClikWidget.SetListener's route; module notes). A delegate with no object calls the
    // native's own object (UNVERIFIED).
    bind_fn(vm, "GFxUI.GFxObject.ActionScriptSetFunctionOn", |c| {
        let target = match c.arg(0) {
            Ok(Value::Object(Some(o))) => *o,
            _ => return Ok(Value::None),
        };
        let member = str_arg(c, 1);
        set_function_from_caller(c, target, member)
    })?;
    bind_fn(vm, "GFxUI.GFxMoviePlayer.ActionScriptSetFunction", |c| {
        let target = match c.arg(0) {
            Ok(Value::Object(Some(o))) => *o,
            _ => return Ok(Value::None),
        };
        let member = str_arg(c, 1);
        set_function_from_caller(c, target, member)
    })?;
    bind_fn(vm, "GFxUI.GFxObject.ActionScriptSetFunction", |c| {
        let me = this(c)?;
        let member = str_arg(c, 0);
        set_function_from_caller(c, me, member)
    })?;
    // SwfMovie.GetPathForLoadMovie(): not read; the URL a movie's `loadMovie` reaches this movie at: the movie is
    // converted (as `Start` does) and its file in the conversion cache named relative to any movie's folder
    // (`../<Package>/<Name>.swf`; UNVERIFIED stand-in for the game's own path form).
    bind_fn(vm, "GFxUI.SwfMovie.GetPathForLoadMovie", |c| {
        let me = this(c)?;
        let path = ow_vm::path_name::path_name(c.vm, me)?;
        Ok(match convert(c.vm, &path, 0) {
            Ok(url) => Value::string(&format!("../{url}")),
            Err(e) => {
                service(c.vm)?.borrow_mut().count(format!("GetPathForLoadMovie {path}: not converted: {e}"));
                Value::string("")
            }
        })
    })?;
    // WillowGFxUIManager.IsMoviePlaying(Movie): whether that movie is one this host is playing (UNVERIFIED stand-in by
    // the name).
    bind_fn(vm, "WillowGame.WillowGFxUIManager.IsMoviePlaying", |c| {
        let Ok(Value::Object(Some(m))) = c.arg(0).cloned() else { return Ok(Value::Bool(false)) };
        Ok(Value::Bool(slot_of(&service(c.vm)?.borrow(), m).is_some()))
    })?;
    // CreateObject(ASClass, Type): `new ASClass()` at `_level0.__ow.o<N>`, wrapped (module notes).
    bind_fn(vm, "GFxUI.GFxMoviePlayer.CreateObject", |c| {
        let me = this(c)?;
        let svc = service(c.vm)?;
        let Some(slot) = slot_of(&svc.borrow(), me).map(|s| s.id) else { return Ok(Value::Object(None)) };
        ensure_bridge(c.vm, me)?;
        let class_name = str_arg(c, 0);
        let class_name = if class_name.is_empty() { "Object".to_string() } else { class_name };
        let n = {
            let mut s = svc.borrow_mut();
            s.made += 1;
            s.made
        };
        let name = format!("o{n}");
        ow(c.vm, me, vec![Ext::String("_level0.__ow".into()), Ext::String("new".into()), Ext::String(name.clone()), Ext::String(class_name)])?;
        let class = match c.arg(1) {
            Ok(Value::Class(Some(k))) => Some(*k),
            _ => None,
        };
        let w = wrap(c.vm, me, slot, class, format!("_level0.__ow.{name}"))?;
        Ok(Value::Object(Some(w)))
    })?;
    // Lane R3-MENUBG: `GFxMoviePlayer.SetMovieCanReceiveFocus(bool)` (public UE3 declaration; native not read): the flag
    // kept in the player object's `bCanReceiveFocus` when the class declares it, counted. Unbound, it stopped the
    // title's `extContinue`, so the front end never reached the main menu. UNVERIFIED stand-in.
    bind_fn(vm, "GFxUI.GFxMoviePlayer.SetMovieCanReceiveFocus", |c| {
        let on = matches!(c.arg(0)?, Value::Bool(true));
        let o = this(c)?;
        let class = c.vm.space.heap.get(o)?.class;
        if let Some(p) = c.vm.space.prop(class, "bCanReceiveFocus") {
            c.vm.space.write(o, PropAddr::scalar(p), Value::Bool(on))?;
        }
        counted(c, "SetMovieCanReceiveFocus (not read; kept in bCanReceiveFocus)")
    })?;
    bind_fn(vm, "GearboxFramework.GearboxGFxMovie.InitMoviePlayback", |c| counted(c, "InitMoviePlayback (not read; no-op)"))?;
    bind_fn(vm, "GearboxFramework.GearboxGFxMovie.ShutdownMoviePlayback", |c| {
        counted(c, "ShutdownMoviePlayback (not read; no-op)")
    })?;
    Ok(())
}

/// One world frame: scheduled test keys, every playing movie advanced by `dt`, the `ext*` calls dispatched, the top
/// movie drawn, and the screenshots due taken.
pub fn tick(vm: &mut Vm, dt: f64) -> Result<(), VmError> {
    let Some(svc) = vm.service::<Movies>() else { return Ok(()) };
    // The window's device arrives after the world is built (the window opens after the load).
    if svc.borrow().gpu.is_none()
        && let Some(g) = WINDOW_GPU.lock().ok().and_then(|mut g| g.take())
    {
        svc.borrow_mut().gpu = Some(g);
    }
    // The starts that waited for it.
    let gpu = svc.borrow().gpu.clone();
    if let Some(gpu) = gpu {
        let pending = std::mem::take(&mut svc.borrow_mut().pending);
        for (owner, path, paused) in pending {
            if vm.space.heap.get(owner).is_err() {
                continue;
            }
            start_loaded(vm, &svc, &gpu, owner, &path, paused)?;
        }
    }
    let window_keys: Vec<(String, u8)> = WINDOW_KEYS.lock().map(|mut k| k.drain(..).collect()).unwrap_or_default();
    for (k, e) in window_keys {
        key(vm, &k, e)?;
    }
    // The window's mouse, to the topmost movie, in stage pixels (the overlay stretches the stage over the window).
    let mouse: Vec<(u8, f64, f64)> = WINDOW_MOUSE.lock().map(|mut m| m.drain(..).collect()).unwrap_or_default();
    if !mouse.is_empty() {
        let top = input_target(vm, &svc).map(|(_, p)| p); // Lane R3-MENUBG: the focus movie
        if let Some(top) = top {
            use ruffle_core::events::{MouseButton, PlayerEvent};
            for (kind, fx, fy) in mouse {
                let (x, y) = (fx.clamp(0.0, 1.0) * f64::from(STAGE.0), fy.clamp(0.0, 1.0) * f64::from(STAGE.1));
                let event = match kind {
                    0 => PlayerEvent::MouseMove { x, y },
                    1 => PlayerEvent::MouseDown { x, y, button: MouseButton::Left, index: None },
                    _ => PlayerEvent::MouseUp { x, y, button: MouseButton::Left },
                };
                if let Ok(mut p) = top.lock() {
                    p.handle_event(event);
                }
                if kind != 0 {
                    svc.borrow_mut().count("mouse clicks to the movie");
                }
            }
            dispatch(vm)?;
        }
    }
    let (players, keys) = {
        let mut s = svc.borrow_mut();
        s.time += dt;
        let t = s.time;
        let keys: Vec<String> = s.keys.iter().filter(|(at, _)| *at <= t).map(|(_, k)| k.clone()).collect();
        s.keys.retain(|(at, _)| *at > t);
        for (_, x, y) in s.clicks.iter().filter(|(at, _, _)| *at <= t) {
            push_window_mouse(0, *x, *y);
            push_window_mouse(1, *x, *y);
            push_window_mouse(2, *x, *y);
        }
        s.clicks.retain(|(at, _, _)| *at > t);
        for x in s.slots.iter_mut().filter(|x| !x.paused) {
            x.advanced = true;
        }
        let players: Vec<_> = s.slots.iter().filter(|x| !x.paused).map(|x| x.player.clone()).collect();
        (players, keys)
    };
    for k in keys {
        key(vm, &k, 0)?;
        key(vm, &k, 1)?;
    }
    for p in players {
        if let Ok(mut p) = p.lock() {
            p.tick(FloatDuration::from_secs(dt));
        }
    }
    svc.borrow_mut().executor.run();
    dispatch(vm)?;
    two_panel_fixup(vm)?;
    // Lane V7-HUD: every playing movie is drawn, in start order (the HUD under the menus and the scope), not only the
    // top one; each is rasterised only when Ruffle says it needs it (a frame ran, the viewport changed) or the set of
    // movies changed, and the layers are laid into the window's texture only then (`crate::hud::Layers`).
    // Lane R4-MENUFIX: a movie whose player object has `GearboxGFxMovie.bRenderingDisabled` set is not drawn (the
    // scope movie sets it when it closes, `WeaponScopeGFxMovie.CloseScope` / `WillowHUD.CloseHUDMovie`; the flag's
    // native reader is not read, UNVERIFIED that the engine skips the whole movie).
    let all: Vec<(usize, Arc<Mutex<Player>>)> = svc
        .borrow()
        .slots
        .iter()
        .filter(|s| !matches!(read(vm, s.owner, "bRenderingDisabled"), Some(Value::Bool(true))))
        .map(|s| (s.id, s.player.clone()))
        .collect();
    // BL2_MMO fork: the window's keys, cursor and clicks go to the movies only while one that captures input plays
    // (see `passive` below). Since V7-HUD the HUD movie always plays, and it does not
    // capture input: counting it took every click (so the cursor was never grabbed and the player could not look,
    // fire or, with the cursor free, steer).
    // A movie of the HUD or the weapon scope (by class: `WillowHUDGFxMovie`, `WeaponScopeGFxMovie`) never takes
    // the window's input unless its own `bCaptureInput` is set; any other playing movie does, as before.
    let owners: Vec<ObjRef> = svc.borrow().slots.iter().filter(|s| !s.paused).map(|s| s.owner).collect();
    let passive = |o: ObjRef| -> bool {
        let mut class = vm.space.heap.get(o).ok().map(|h| h.class);
        for _ in 0..16 {
            let Some(c) = class else { break };
            let Some(layout) = vm.space.classes.get_layout(c) else { break };
            let path = layout.path().as_str().to_string();
            // BL2_MMO fork (decision 2026-12-14-25): the version overlay only shows text; it never takes the keys.
            if path.ends_with(".WillowHUDGFxMovie")
                || path.ends_with(".WeaponScopeGFxMovie")
                || path.ends_with(".EchoVersionGFxMovie")
            {
                return true;
            }
            class = layout.super_class();
        }
        false
    };
    let capturing = owners
        .iter()
        .any(|o| matches!(read(vm, *o, "bCaptureInput"), Some(Value::Bool(true))) || !passive(*o));
    // BL2_MMO fork (decision 2026-12-14-25): which movies take the keys, when that changes (`OW_MENU_TRACE`).
    if capturing != CAPTURES_INPUT.load(std::sync::atomic::Ordering::Relaxed)
        && std::env::var_os("OW_MENU_TRACE").is_some()
    {
        let class_of = |o: ObjRef| -> String {
            let class = vm.space.heap.get(o).ok().map(|h| h.class);
            class.and_then(|c| vm.space.classes.get_layout(c)).map(|l| l.path().as_str().to_string()).unwrap_or_default()
        };
        let who: Vec<String> = owners
            .iter()
            .filter(|o| matches!(read(vm, **o, "bCaptureInput"), Some(Value::Bool(true))) || !passive(**o))
            .map(|o| class_of(*o))
            .collect();
        eprintln!("ow movies: captures input {capturing} by {who:?}");
    }
    VISIBLE.store(!all.is_empty(), std::sync::atomic::Ordering::Relaxed);
    CAPTURES_INPUT.store(capturing, std::sync::atomic::Ordering::Relaxed);
    let key = all.iter().fold(all.len(), |k, (id, _)| k.wrapping_mul(31).wrapping_add(id + 1));
    let changed_set = LAST_SET.swap(key, std::sync::atomic::Ordering::Relaxed) != key;
    let mut textures = Vec::new();
    let mut rendered = false;
    let raster = std::time::Instant::now();
    for (_, p) in &all {
        let Ok(mut p) = p.lock() else { continue };
        if changed_set || p.needs_render() {
            p.render();
            rendered = true;
        }
        if let Some(r) = <dyn std::any::Any>::downcast_mut::<WgpuRenderBackend<TextureTarget>>(p.renderer_mut()) {
            textures.push(r.target().get_texture().clone());
        }
    }
    if rendered && !textures.is_empty() {
        lay_out(&svc, &textures);
        svc.borrow_mut().count("frames rasterised");
    }
    RASTER_NANOS.fetch_add(raster.elapsed().as_nanos() as u64, std::sync::atomic::Ordering::Relaxed);
    if let Some((_, p)) = all.last()
        && let Ok(mut p) = p.lock()
    {
        shots(&svc, &mut p);
    }
    Ok(())
}

/// Lane V7-HUD: time spent rasterising and laying out the movies since the last [`take_raster_time`].
static RASTER_NANOS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Lane V7-HUD: the movies' rasterising time since the last call (the world loop's profile stage).
pub fn take_raster_time() -> std::time::Duration {
    std::time::Duration::from_nanos(RASTER_NANOS.swap(0, std::sync::atomic::Ordering::Relaxed))
}

/// Lane V7-HUD: a key of the set of playing movies last drawn (0: none yet).
static LAST_SET: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Lane V7-HUD: lays the movies' frames, in order, into the window's texture (or, headless, the layers' own).
fn lay_out(svc: &Rc<RefCell<Movies>>, textures: &[ruffle_render_wgpu::wgpu::Texture]) {
    let Some(gpu) = svc.borrow().gpu.clone() else { return };
    let d = &gpu.descriptors;
    let mut s = svc.borrow_mut();
    let layers = s.layers.get_or_insert_with(|| crate::hud::Layers::new(&d.device));
    let out = layers.output(&d.device, gpu.output.as_ref(), STAGE);
    if let Some(t) = textures.iter().find(|t| t.size() != out.size() || t.format() != out.format()) {
        let what = format!("layers skipped: a movie texture is {:?} {:?}, the output {:?} {:?}", t.size(), t.format(), out.size(), out.format());
        s.count(what);
        return;
    }
    layers.draw(&d.device, &d.queue, &out, textures);
}

fn shots(svc: &Rc<RefCell<Movies>>, p: &mut Player) {
    let mut s = svc.borrow_mut();
    let t = s.time;
    let Some((dir, times)) = s.shots.as_mut() else { return };
    let Some(i) = times.iter().position(|x| *x <= t) else { return };
    let at = times.remove(i);
    let dir = dir.clone();
    // Lane V7-HUD: the laid-out movies (the window's texture, or the layers' own headless).
    let shared = s.gpu.as_ref().and_then(|g| {
        let t = g.output.clone().or_else(|| s.layers.as_ref().and_then(|l| l.own_output()))?;
        Some((g.descriptors.clone(), t))
    });
    let pixels = match shared {
        Some((d, t)) => read_back(&d, &t).map(|px| (STAGE.0, STAGE.1, px)),
        None => <dyn std::any::Any>::downcast_mut::<WgpuRenderBackend<TextureTarget>>(p.renderer_mut())
            .and_then(|r| r.capture_frame())
            .map(|img| (img.width(), img.height(), img.into_raw())),
    };
    if let Some((w, h, mut px)) = pixels {
        // Lane R11-INVENTORY hook: the inventory's 3D thumbnails over the shot, as the window draws them.
        if crate::inventory::layer::paint_over(&mut px, w, h) {
            s.count("screenshot with the inventory thumbnails painted over".to_string());
        }
        let _ = std::fs::create_dir_all(&dir);
        let file = dir.join(format!("menu_{}.png", ow_core::fmt::fmt_f(at, 1)));
        let ok = ow_assets::png::encode(w, h, &px).ok().is_some_and(|bytes| std::fs::write(&file, bytes).is_ok());
        s.count(format!("screenshot at {at}s {}", if ok { "saved" } else { "failed" }));
    }
}

/// The movie key an engine key name stands for: the arrows, Enter, Escape, Tab, space and backspace, and the
/// gamepad's d-pad and A / B as the arrows, Enter and Escape (UNVERIFIED: Scaleform's own key map is not read).
/// BL2_MMO fork (decision 2026-12-15-02): Up or Down in a `WillowGFxDialogBox` (UNVERIFIED stand-in for Scaleform's
/// directional focus). The dialog's buttons move focus through CLIK's focus handler, which asks Scaleform's own
/// `Selection.findFocus` for the next button in the key's direction; Ruffle has no `findFocus`, so the arrow keys did
/// nothing. Here the button whose movie clip (`button<widget>` on the root) lies nearest above (Up) or below (Down)
/// the selected one becomes the dialog's `CurrentSelection`, and the dialog's own `ApplySelection` shows it (it sets
/// that button's `focused`, as a click on it would). At the first or last button nothing moves (no wrap). Returns
/// whether the key moved the selection.
fn dialog_step(vm: &mut Vm, owner: ObjRef, name: &str) -> bool {
    let up = match name {
        "Up" | "XboxTypeS_DPad_Up" | "Gamepad_LeftStick_Up" => true,
        "Down" | "XboxTypeS_DPad_Down" | "Gamepad_LeftStick_Down" => false,
        _ => return false,
    };
    let Ok(dialog) = vm.find_class("WillowGame.WillowGFxDialogBox") else { return false };
    let Ok(class) = vm.space.heap.get(owner).map(|o| o.class) else { return false };
    if !vm.space.classes.is_child_of(class, dialog) {
        return false;
    }
    let count = match read(vm, owner, "Buttons") {
        Some(Value::Array(a)) => a.len(),
        _ => 0,
    };
    let current = match read(vm, owner, "CurrentSelection") {
        Some(Value::Int(i)) => i,
        _ => return false,
    };
    let mut ys = Vec::new();
    for i in 0..count {
        let Ok(logical) = i32::try_from(i) else { break };
        let widget = match crate::inventory::natives::call_method(vm, owner, "GetWidgetIndex", vec![Value::Int(logical)]) {
            Some(Value::Int(w)) => w,
            _ => continue,
        };
        let args = vec![Ext::String(format!("_level1.button{widget}")), Ext::String("get".into()), Ext::String("_y".into())];
        if let Ok(Some(Ext::Number(y))) = call_movie(vm, owner, args) {
            ys.push((logical, y));
        }
    }
    let Some(&(_, here)) = ys.iter().find(|(i, _)| *i == current) else { return false };
    let next = ys
        .iter()
        .filter(|(i, y)| *i != current && if up { *y < here } else { *y > here })
        .min_by(|a, b| (a.1 - here).abs().total_cmp(&(b.1 - here).abs()))
        .map(|(i, _)| *i);
    let Some(next) = next else { return false };
    let Some(p) = vm.space.prop(class, "CurrentSelection") else { return false };
    if vm.space.write(owner, PropAddr::scalar(p), Value::Int(next)).is_err() {
        return false;
    }
    crate::inventory::natives::call_method(vm, owner, "ApplySelection", Vec::new());
    if let Some(svc) = vm.service::<Movies>() {
        svc.borrow_mut().count("dialog selection moved by an arrow key (findFocus stand-in)");
    }
    true
}

fn movie_key(name: &str) -> Option<ruffle_core::events::KeyDescriptor> {
    use ruffle_core::events::{KeyDescriptor, KeyLocation, LogicalKey, NamedKey, PhysicalKey};
    let (physical, logical) = match name {
        "Up" | "XboxTypeS_DPad_Up" | "Gamepad_LeftStick_Up" => (PhysicalKey::ArrowUp, LogicalKey::Named(NamedKey::ArrowUp)),
        "Down" | "XboxTypeS_DPad_Down" | "Gamepad_LeftStick_Down" => (PhysicalKey::ArrowDown, LogicalKey::Named(NamedKey::ArrowDown)),
        "Left" | "XboxTypeS_DPad_Left" => (PhysicalKey::ArrowLeft, LogicalKey::Named(NamedKey::ArrowLeft)),
        "Right" | "XboxTypeS_DPad_Right" => (PhysicalKey::ArrowRight, LogicalKey::Named(NamedKey::ArrowRight)),
        "Enter" | "XboxTypeS_A" => (PhysicalKey::Enter, LogicalKey::Named(NamedKey::Enter)),
        "Escape" | "XboxTypeS_B" => (PhysicalKey::Escape, LogicalKey::Named(NamedKey::Escape)),
        "Tab" => (PhysicalKey::Tab, LogicalKey::Named(NamedKey::Tab)),
        "SpaceBar" => (PhysicalKey::Space, LogicalKey::Character(' ')),
        "BackSpace" => (PhysicalKey::Backspace, LogicalKey::Named(NamedKey::Backspace)),
        _ => return None,
    };
    Some(KeyDescriptor { physical_key: physical, logical_key: logical, key_location: KeyLocation::Standard })
}

/// Lane R3-MENUBG: the movie input goes to: the topmost playing movie whose player object takes input
/// (`bCaptureInput` or `bAllowFocus`, the public UE3 `GFxMoviePlayer` flags), else the topmost. Before, the topmost
/// alone took it, so a HUD or scope movie opened after the front end (the play pawn's HUD in Menumap) took the title's
/// keys. UNVERIFIED: Scaleform's focus rules (`GetFocusMovie`, `bTakeFocus`, capture keys) are not read.
fn input_target(vm: &Vm, svc: &Rc<RefCell<Movies>>) -> Option<(ObjRef, Arc<Mutex<Player>>)> {
    let s = svc.borrow();
    let takes = |o: ObjRef| {
        ["bCaptureInput", "bAllowFocus"].iter().any(|f| matches!(read(vm, o, f), Some(Value::Bool(true))))
    };
    s.slots
        .iter()
        .rev()
        .find(|x| takes(x.owner))
        .or_else(|| s.slots.last())
        .map(|x| (x.owner, x.player.clone()))
}

/// A key event for the topmost movie (module notes): `event` 0 pressed, 1 released. The movie's `OnInputKey`
/// delegate sees it first; when there is none or it returns false, the movie itself gets it as a key event (Scaleform
/// passes input the script does not take on to the movie; UNVERIFIED for which keys).
pub fn key(vm: &mut Vm, name: &str, event: u8) -> Result<(), VmError> {
    let Some(svc) = vm.service::<Movies>() else { return Ok(()) };
    let top = input_target(vm, &svc); // Lane R3-MENUBG: the focus movie, not only the topmost
    let Some((owner, player)) = top else { return Ok(()) };
    let mut handled = false;
    if let Some(Value::Delegate(Some(d))) = read(vm, owner, "__OnInputKey__Delegate") {
        let target = d.object.unwrap_or(owner);
        let fname = vm.space.names.text(d.function).to_string();
        let (class, state) = {
            let o = vm.space.heap.get(target)?;
            (o.class, o.state)
        };
        if let Some(f) = vm.find_method(class, &fname, state)? {
            let key = vm.space.names.intern(name);
            let r = vm.call(f, Some(target), vec![Value::Int(0), Value::Name(key), Value::Byte(event)]);
            if std::env::var_os("OW_MENU_TRACE").is_some() {
                let path = vm.function(f).map(|d| d.path.as_str().to_string()).unwrap_or_default();
                eprintln!("key {name} {event} -> {path}: {:?}", r.as_ref().map(|r| &r.ret).map_err(|e| e.to_string()));
            }
            svc.borrow_mut().count(format!("key {name} {} to {fname}", if event == 0 { "pressed" } else { "released" }));
            match r {
                Ok(r) if matches!(r.ret, Value::Bool(true)) => handled = true,
                Ok(_) => {}
                Err(e) => {
                    handled = true;
                    svc.borrow_mut().count(format!("key handler {fname} stopped: {}", e.to_string().lines().next().unwrap_or_default()));
                }
            }
        }
    }
    // BL2_MMO fork (decision 2026-12-15-02): a dialog box's Up and Down move its selection (below).
    if !handled && event == 0 && dialog_step(vm, owner, name) {
        handled = true;
    }
    // The handler may have closed or replaced the movie: the key goes to the one that is on top now.
    let still_top = input_target(vm, &svc).is_some_and(|(o, _)| o == owner); // Lane R3-MENUBG
    if !handled
        && still_top
        && let Some(k) = movie_key(name)
        && let Ok(mut p) = player.lock()
    {
        use ruffle_core::events::PlayerEvent;
        p.handle_event(if event == 0 { PlayerEvent::KeyDown { key: k } } else { PlayerEvent::KeyUp { key: k } });
        drop(p);
        svc.borrow_mut().count(format!("key {name} {} to the movie", if event == 0 { "pressed" } else { "released" }));
    }
    dispatch(vm)
}

#[cfg(test)]
mod tests {
    use super::{absolute, menu_input_aliases, split_path};

    #[test]
    fn movie_paths_resolve_from_the_movie_root() {
        assert_eq!(absolute("menu.list"), "_level1.menu.list");
        assert_eq!(absolute("_level1.lobby"), "_level1.lobby");
        assert_eq!(absolute("_root.lobby"), "_level1.lobby");
        assert_eq!(absolute("_global.gfx"), "_global.gfx");
        assert_eq!(split_path("_level1.lobby.SetQuadrant"), ("_level1.lobby".to_string(), "SetQuadrant".to_string()));
        assert_eq!(split_path("Name"), ("_level1".to_string(), "Name".to_string()));
    }

    #[test]
    fn custom_markup_tags_are_replaced_whatever_their_case() {
        assert_eq!(
            super::replace_ignoring_case("[skill]A[-skill] and [SKILL]b[-Skill]", "[skill]", "<i>"),
            "<i>A[-skill] and <i>b[-Skill]"
        );
        assert_eq!(super::replace_ignoring_case("no tags", "[x]", "y"), "no tags");
    }

    #[test]
    fn menu_input_aliases_keep_the_pc_set_and_the_first_of_each_name() {
        let ini = "[X]\nMenuInputMapArray=(FieldName=\"Accept\",Set=\"360\",MappedText=\"A\")\n\
            MenuInputMapArray=(FieldName=\"Accept\",Set=\"PC\", MappedText=\"[Enter]\")\n\
            MenuInputMapArray=(FieldName=\"Accept\",Set=\"PC\",MappedText=\"later\")\n\
            +MenuInputMapArray=(FieldName=\"Back\",Set=\"PC\",MappedText=\"[Escape]\")\n";
        let a = menu_input_aliases(ini);
        assert_eq!(a.len(), 2);
        assert_eq!(a.get("Back").map(String::as_str), Some("[Escape]"));
        assert_eq!(a.get("Accept").map(String::as_str), Some("[Enter]"));
    }
}
