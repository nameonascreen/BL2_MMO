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
//! - `ext*` calls from the movie: queued while ActionScript runs and dispatched to script right after the movie call
//!   that raised them returns (the note's calls are synchronous: a value an `ext*` function returns does not reach the
//!   movie here, and it runs after, not inside, the ActionScript; UNVERIFIED stand-in). The target is the movie's
//!   `ExternalInterface` object, else the movie object itself. A name starting with `_` (the CLIK data protocol) is
//!   counted, not ported.
//! - A `GFxObject` wrapper is a path into the movie (`GetVariableObject`'s): objects that have no path (`CreateObject`)
//!   are not ported.
//! - `PlayUISound`: counted (no audio). `InitMoviePlayback` / `ShutdownMoviePlayback`: not read; counted no-ops.
//! - Input: a key the host sends goes to the topmost movie's `OnInputKey` delegate when one is bound.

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
    if let Ok(mut g) = WINDOW_GPU.lock() {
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
    fonts: BTreeMap<String, BTreeMap<String, Vec<u8>>>,
    converted: BTreeMap<String, Result<(), String>>,
    slots: Vec<Slot>,
    wrappers: BTreeMap<ObjRef, (usize, String)>,
    calls: Calls,
    executor: NullExecutor,
    next_id: usize,
    time: f64,
    keys: Vec<(f64, String)>,
    shots: Option<(PathBuf, Vec<f64>)>,
    /// What the bridge did, by kind, for the run report.
    pub counts: DetMap<String, usize>,
}

impl Movies {
    fn count(&mut self, key: impl Into<String>) {
        *self.counts.entry(key.into()).or_default() += 1;
    }

    /// The report lines (`movies ...`).
    pub fn lines(&self) -> Vec<String> {
        let mut out = vec![format!(
            "movies: {} playing{}",
            self.slots.len(),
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
    let keys = std::env::var("OW_MENU_KEYS")
        .ok()
        .map(|s| {
            s.split(',')
                .filter_map(|k| k.split_once(':').and_then(|(t, n)| Some((t.trim().parse().ok()?, n.trim().to_string()))))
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
        fonts: BTreeMap::new(),
        converted: BTreeMap::new(),
        slots: Vec::new(),
        wrappers: BTreeMap::new(),
        calls: Rc::new(RefCell::new(Vec::new())),
        executor: NullExecutor::new(),
        next_id: 0,
        time: 0.0,
        keys,
        shots,
        counts: DetMap::new(),
    })?;
    Ok(())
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
fn read_back(d: &Descriptors, texture: &ruffle_render_wgpu::wgpu::Texture) -> Option<Vec<u8>> {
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
        let index = (1..=pkg.exports.len() as i32).find(|&i| {
            ow_assets::scene::full_path(pkg, i).is_ok_and(|p| p.eq_ignore_ascii_case(&want))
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
    let (table, cooked, cache) = {
        let s = svc.borrow();
        (s.table.clone(), s.cooked.clone(), s.cache.clone())
    };
    let fonts = svc.borrow().fonts.clone();
    let mut sources = Sources { vm, package, owner: owner.to_string(), cooked, fonts: &fonts, folder };
    let result = ow_ui::gfx::convert(version, &body, &table, &mut sources).map_err(|e| e.to_string());
    let out = match result {
        Ok((swf, report)) => {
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
        Value::Str(s) => Ext::String(s.to_string()),
        Value::Object(None) => Ext::Null,
        // A wrapper passes the path it stands for (this port's wrappers are paths; module notes).
        Value::Object(Some(o)) => wrappers.get(o).map_or(Ext::Null, |(_, p)| Ext::String(p.clone())),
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
    let r = player.lock().map_err(|_| err("a movie player's lock is poisoned"))?.call_internal_interface("ow", args);
    dispatch(vm)?;
    Ok(Some(r))
}

/// Dispatches the queued `ext*` calls to script (module notes).
fn dispatch(vm: &mut Vm) -> Result<(), VmError> {
    for _ in 0..64 {
        let svc = service(vm)?;
        let pending: Vec<_> = svc.borrow().calls.borrow_mut().drain(..).collect();
        if pending.is_empty() {
            return Ok(());
        }
        for (slot, name, args) in pending {
            let owner = svc.borrow().slots.iter().find(|s| s.id == slot).map(|s| s.owner);
            let Some(owner) = owner else { continue };
            if name.starts_with('_') {
                svc.borrow_mut().count(format!("CLIK data message {name} (not ported)"));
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
            let values: Vec<Value> = kinds
                .iter()
                .enumerate()
                .map(|(i, k)| args.get(i).and_then(|a| from_ext(vm, k, a)).unwrap_or_else(|| vm.space.classes.zero_value(k)))
                .collect();
            svc.borrow_mut().count(format!("ext call {name}"));
            if let Err(e) = vm.call(f, Some(target), values) {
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

/// `"a.b.c"` as (`"_level1.a.b"`, `"c"`); a bare name as (`"_level1"`, name).
fn split_path(path: &str) -> (String, String) {
    match path.rsplit_once('.') {
        Some((t, m)) => (format!("_level1.{t}"), m.to_string()),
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

fn set_variable(c: &mut NativeCall<'_>, value: Ext) -> Result<Value, VmError> {
    let me = this(c)?;
    let (target, member) = split_path(&str_arg(c, 0));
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
        svc.borrow_mut().count(format!("{path} not loaded (no device)"));
        return Ok(Value::Bool(false));
    };
    let url = match convert(c.vm, &path, 0) {
        Ok(u) => u,
        Err(e) => {
            svc.borrow_mut().count(format!("{path} not loaded: {e}"));
            return Ok(Value::Bool(false));
        }
    };
    let made = make_player(&svc, &gpu, me, &url, paused);
    match made {
        Ok(()) => {
            svc.borrow_mut().count(format!("started {path}"));
            dispatch(c.vm)?;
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
    // the one it draws into); after each render the frame is copied into the window's texture (`copy_out`).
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
        p.set_background_color(None);
        p.set_is_playing(true);
        p.preload(&mut ruffle_core::limits::ExecutionLimit::none());
    }
    s.executor.run();
    s.slots.push(Slot { id, owner, player, paused, url: url.to_string() });
    Ok(())
}

fn close(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let me = this(c)?;
    let svc = service(c.vm)?;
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
    c.vm.space.heap.get_mut(w)?.outer = Some(me);
    svc.borrow_mut().wrappers.insert(w, (slot, format!("_level1.{path}")));
    Ok(Value::Object(Some(w)))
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
    let d = c.arg(0)?.clone();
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
        0 => arg_object(c, 1),
        1 => arg_object(c, 2),
        2 => arg_object(c, 3),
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
    // The note: a virtual hook whose GearboxGFxMovie version is empty (Willow movie classes override it in script).
    bind_fn(vm, "GearboxFramework.GearboxGFxMovie.InitFromDefinition", |_| Ok(Value::None))?;
    bind_fn(vm, "GearboxFramework.GFxMovieDefinition.SpawnPlayerMovie", spawn_player_movie)?;
    bind_fn(vm, "GFxUI.GFxMoviePlayer.Start", start)?;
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
    for name in ["ActionScript", "ActionScriptVoid", "ActionScriptInt", "ActionScriptFloat", "ActionScriptString"] {
        bind_fn(vm, &format!("GFxUI.GFxMoviePlayer.{name}"), |c| action_script(c, false))?;
    }
    for name in ["ActionScriptVoid", "ActionScriptInt", "ActionScriptFloat", "ActionScriptString"] {
        bind_fn(vm, &format!("GFxUI.GFxObject.{name}"), |c| action_script(c, true))?;
    }
    bind_fn(vm, "GFxUI.GFxMoviePlayer.SetVariableString", |c| {
        let v = Ext::String(str_arg(c, 1));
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
    bind_fn(vm, "GFxUI.GFxMoviePlayer.GetVariableObject", get_variable_object)?;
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
    ] {
        let what = format!("{} (not read; no-op)", name.rsplit('.').next().unwrap_or(name));
        bind_fn(vm, name, move |c| counted(c, &what))?;
    }
    // Not read; stand-ins consistent with the host (UNVERIFIED): no attract video plays (the host plays no Bink
    // movies; `IsBinkMoviePlaying` answers false too), so there is no video texture to pause, and the install is the
    // game's shipping build (the flag gates debug text).
    bind_fn(vm, "WillowGame.WillowGFxMoviePressStart.IsAttractPlaying", |_| Ok(Value::Bool(false)))?;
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
        ("WillowGame.WillowPlayerController.SetHasSaveGamesAvailable", Some("WillowGame.WillowPlayerController.HasSaveGamesAvailable"), "save games available"),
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
    for (name, method) in [("GotoAndPlay", "gotoAndPlay"), ("GotoAndStop", "gotoAndStop")] {
        bind_fn(vm, &format!("GFxUI.GFxObject.{name}"), move |c| {
            let me = this(c)?;
            let frame = str_arg(c, 0);
            if let Some((owner, path)) = target_of(c.vm, me) {
                ow(c.vm, owner, vec![Ext::String(path), Ext::String("apply".into()), Ext::String(method.into()), Ext::List(vec![Ext::String(frame)])])?;
            }
            Ok(Value::None)
        })?;
    }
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
    let window_keys: Vec<(String, u8)> = WINDOW_KEYS.lock().map(|mut k| k.drain(..).collect()).unwrap_or_default();
    for (k, e) in window_keys {
        key(vm, &k, e)?;
    }
    let (players, keys) = {
        let mut s = svc.borrow_mut();
        s.time += dt;
        let t = s.time;
        let keys: Vec<String> = s.keys.iter().filter(|(at, _)| *at <= t).map(|(_, k)| k.clone()).collect();
        s.keys.retain(|(at, _)| *at > t);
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
    let top = svc.borrow().slots.last().map(|s| s.player.clone());
    VISIBLE.store(top.is_some(), std::sync::atomic::Ordering::Relaxed);
    if let Some(p) = top
        && let Ok(mut p) = p.lock()
    {
        p.render();
        copy_out(&svc, &mut p);
        shots(&svc, &mut p);
    }
    Ok(())
}

/// Copies the top movie's frame into the window's texture, when there is one.
fn copy_out(svc: &Rc<RefCell<Movies>>, p: &mut Player) {
    let Some(gpu) = svc.borrow().gpu.clone() else { return };
    let Some(out) = gpu.output else { return };
    let Some(r) = <dyn std::any::Any>::downcast_mut::<WgpuRenderBackend<TextureTarget>>(p.renderer_mut()) else {
        return;
    };
    let src = r.target().get_texture();
    if src.size() != out.size() || src.format() != out.format() {
        return;
    }
    let d = &gpu.descriptors;
    let mut enc = d.device.create_command_encoder(&ruffle_render_wgpu::wgpu::CommandEncoderDescriptor { label: Some("ui movie copy") });
    enc.copy_texture_to_texture(src.as_image_copy(), out.as_image_copy(), src.size());
    d.queue.submit([enc.finish()]);
}

fn shots(svc: &Rc<RefCell<Movies>>, p: &mut Player) {
    let mut s = svc.borrow_mut();
    let t = s.time;
    let Some((dir, times)) = s.shots.as_mut() else { return };
    let Some(i) = times.iter().position(|x| *x <= t) else { return };
    let at = times.remove(i);
    let dir = dir.clone();
    let shared = s.gpu.as_ref().and_then(|g| g.output.clone().map(|t| (g.descriptors.clone(), t)));
    let pixels = match shared {
        Some((d, t)) => read_back(&d, &t).map(|px| (STAGE.0, STAGE.1, px)),
        None => <dyn std::any::Any>::downcast_mut::<WgpuRenderBackend<TextureTarget>>(p.renderer_mut())
            .and_then(|r| r.capture_frame())
            .map(|img| (img.width(), img.height(), img.into_raw())),
    };
    if let Some((w, h, px)) = pixels {
        let _ = std::fs::create_dir_all(&dir);
        let file = dir.join(format!("menu_{}.png", ow_core::fmt::fmt_f(at, 1)));
        let ok = ow_assets::png::encode(w, h, &px).ok().is_some_and(|bytes| std::fs::write(&file, bytes).is_ok());
        s.count(format!("screenshot at {at}s {}", if ok { "saved" } else { "failed" }));
    }
}

/// A key event for the topmost movie (module notes): `event` 0 pressed, 1 released.
pub fn key(vm: &mut Vm, name: &str, event: u8) -> Result<(), VmError> {
    let Some(svc) = vm.service::<Movies>() else { return Ok(()) };
    let owner = svc.borrow().slots.last().map(|s| s.owner);
    let Some(owner) = owner else { return Ok(()) };
    let Some(Value::Delegate(Some(d))) = read(vm, owner, "__OnInputKey__Delegate") else {
        return Ok(());
    };
    let target = d.object.unwrap_or(owner);
    let fname = vm.space.names.text(d.function).to_string();
    let (class, state) = {
        let o = vm.space.heap.get(target)?;
        (o.class, o.state)
    };
    let Some(f) = vm.find_method(class, &fname, state)? else { return Ok(()) };
    let key = vm.space.names.intern(name);
    let r = vm.call(f, Some(target), vec![Value::Int(0), Value::Name(key), Value::Byte(event)]);
    svc.borrow_mut().count(format!("key {name} {} to {fname}", if event == 0 { "pressed" } else { "released" }));
    if let Err(e) = r {
        svc.borrow_mut().count(format!("key handler {fname} stopped: {}", e.to_string().lines().next().unwrap_or_default()));
    }
    dispatch(vm)
}
