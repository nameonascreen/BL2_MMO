//! Owner: lane V0-VIEWS (BL2_MMO fork, visual parity plan). Named viewpoints and a headless capture mode:
//! `ow-host --game <install> --capture <views.toml>` loads the map the file names, draws each of its named viewpoints
//! offscreen at a fixed resolution and writes one PNG per view, `<out>/<name>.png`. No window is opened and no
//! wall clock is read, so the same build on the same adapter writes the same bytes twice (the run prints each PNG's
//! FNV-1a 64 digest so two runs can be compared line by line).
//!
//! AI-assisted (Claude Code). Written from the host's own renderer API ([`SceneRenderer`]), not from any listing.
//!
//! **What is drawn** is what `ow-host --map NAME --frames N` draws: the scene's draw plan with the packages'
//! materials, lights and baked lighting ([`DrawPlan::build_lit`]), through [`SceneRenderer`]. The first-person arms
//! are not drawn; a lane that adds a scene feature to the renderer gets it in the captures with no change here. Lane
//! V2-PAWNS: the map's placed pawns are drawn inside the scene pass (`crate::anim::pawns::placed`, read from the
//! levels' packages: the capture runs no world, so no pawn it would spawn is drawn), in the bind pose.
//!
//! **Frames.** Each view is encoded `frames` times into an offscreen target of the file's size and the last one is
//! read back ([`SceneRenderer::capture`]). The renderer's clock (lane V2-FOLIAGE: the wind sway reads it) is set to
//! [`FRAME_SECONDS`] per frame from 0 at each view's first frame, never from the wall clock, so captures stay
//! deterministic.
//!
//! **The views file** is a small TOML subset ([`parse_views`]): top-level `map`, `width`, `height`, `frames`, then one
//! `[[view]]` table per view with `name`, `position = [x, y, z]` (uu, the map's world space) and either
//! `look_at = [x, y, z]` or `yaw` and `pitch` in degrees (yaw 0 faces +X and 90 faces +Y; positive pitch looks up),
//! as the host's fly camera reads them ([`FlyCamera`], vertical field of view [`crate::camera::FOV_DEG`]). Strings
//! take no escapes; comments start with `#`.
//!
//! **Survey.** To help pick positions from the loaded geometry, a run prints the map's placement bounds, its player
//! starts and travel stations; `OW_CAPTURE_SURVEY=word,word` also lists the drawn placements whose path, mesh or
//! owner class contains a word (case ignored), with their world translations.
//!
//! Status: the capture path is the host's own; nothing here claims the game's look, camera or field of view. A view
//! file's positions are picked from the host's drawing of the packages' geometry; UNVERIFIED against the running game
//! (the reference captures are lane V0-DIFF's).

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::{Arc, Mutex};

use ow_core::units::Rotator;
use ow_core::{PackageName, ParityMode};
use ow_defs::DefStore;
use ow_defs::identity::IdentityPolicy;

use crate::camera::FlyCamera;
use crate::draw::{DrawPlan, world_affine};
use crate::executor::block_on;
use crate::lighting::SceneLights;
use crate::lightmap::SceneLighting;
use crate::material::{MaterialLibrary, decode_texture};
use crate::render::{Lighting, SceneRenderer};
use crate::scene::{Scene, SceneAssets};

/// The default capture size, physical pixels.
pub const DEFAULT_SIZE: (u32, u32) = (1280, 720);
/// The default number of frames encoded per view (the last is read back).
pub const DEFAULT_FRAMES: u32 = 3;
/// The fixed time step a capture frame stands for, seconds (for any future animated input; module documentation).
pub const FRAME_SECONDS: f64 = 1.0 / 30.0;
/// The largest capture side and frame count a views file may ask for.
pub const MAX_SIDE: u32 = 8192;
pub const MAX_FRAMES: u32 = 600;
/// The target format: 8-bit RGBA with sRGB encoding, as the window's surface asks for (`crate::gpu`).
pub const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
/// The default output folder (ignored by git), relative to the working folder.
pub const DEFAULT_OUT: &str = "local/visual/capture";
/// Rotator units per degree.
const UNITS_PER_DEGREE: f64 = 65536.0 / 360.0;

/// One named viewpoint.
#[derive(Debug, Clone, PartialEq)]
pub struct View {
    /// Letters, digits, `_` and `-` only: it names the PNG.
    pub name: String,
    /// uu.
    pub position: [f32; 3],
    /// Pitch and yaw in rotator units, roll 0.
    pub rotation: Rotator,
    /// Lane R3-MENUBG: `camera = "menu"` (with `matinee_time`, seconds, default 0): the view is the front end's menu
    /// camera read from the packages at that Matinee time (`crate::menu::scene::capture_view`); `position` and the
    /// rotation are then not given (both zero here).
    pub menu: Option<f32>,
}

/// A views file.
#[derive(Debug, Clone, PartialEq)]
pub struct ViewSet {
    pub map: Option<String>,
    pub size: (u32, u32),
    pub frames: u32,
    pub views: Vec<View>,
}

/// One TOML value of the subset.
#[derive(Debug, Clone, PartialEq)]
enum Value {
    Str(String),
    Num(f64),
    Array(Vec<f64>),
}

/// The text before a `#` that is not inside a string.
fn strip_comment(line: &str) -> &str {
    let mut in_string = false;
    for (i, c) in line.char_indices() {
        match c {
            '"' => in_string = !in_string,
            '#' if !in_string => return &line[..i],
            _ => {}
        }
    }
    line
}

fn parse_number(text: &str) -> Option<f64> {
    let t = text.trim().replace('_', "");
    let ok = !t.is_empty() && t.chars().all(|c| c.is_ascii_digit() || matches!(c, '+' | '-' | '.' | 'e' | 'E'));
    if !ok {
        return None;
    }
    t.parse::<f64>().ok().filter(|v| v.is_finite())
}

fn parse_value(text: &str) -> Result<Value, String> {
    let t = text.trim();
    if let Some(rest) = t.strip_prefix('"') {
        let body = rest.strip_suffix('"').ok_or_else(|| format!("unterminated string {t}"))?;
        if body.contains('"') || body.contains('\\') {
            return Err(format!("strings take no quotes or escapes: {t}"));
        }
        return Ok(Value::Str(body.to_string()));
    }
    if let Some(rest) = t.strip_prefix('[') {
        let body = rest.strip_suffix(']').ok_or_else(|| format!("unterminated array {t}"))?;
        let items: Vec<&str> = body.split(',').map(str::trim).filter(|s| !s.is_empty()).collect();
        let numbers = items
            .iter()
            .map(|s| parse_number(s).ok_or_else(|| format!("arrays hold numbers only, not {s}")))
            .collect::<Result<Vec<_>, _>>()?;
        return Ok(Value::Array(numbers));
    }
    parse_number(t).map(Value::Num).ok_or_else(|| format!("not a string, number or array: {t}"))
}

/// The keys of one table, in file order, each once.
#[derive(Default)]
struct Table {
    line: usize,
    entries: Vec<(String, Value, usize)>,
}

impl Table {
    fn take(&mut self, key: &str) -> Option<(Value, usize)> {
        let i = self.entries.iter().position(|(k, _, _)| k == key)?;
        let (_, v, line) = self.entries.remove(i);
        Some((v, line))
    }

    fn finish(self, what: &str) -> Result<(), String> {
        match self.entries.first() {
            Some((k, _, line)) => Err(format!("line {line}: unknown key {k} in {what}")),
            None => Ok(()),
        }
    }
}

fn whole(v: Value, line: usize, key: &str, max: u32) -> Result<u32, String> {
    match v {
        Value::Num(n) if n.fract() == 0.0 && n >= 1.0 && n <= f64::from(max) => Ok(n as u32),
        _ => Err(format!("line {line}: {key} must be a whole number from 1 to {max}")),
    }
}

fn vec3(v: Value, line: usize, key: &str) -> Result<[f32; 3], String> {
    match v {
        Value::Array(a) if a.len() == 3 && a.iter().all(|x| x.abs() <= 1.0e7) => {
            // Checked: finite and within 1e7 uu, so the f64-to-f32 `as` rounds and stays finite.
            Ok([a[0] as f32, a[1] as f32, a[2] as f32])
        }
        _ => Err(format!("line {line}: {key} must be [x, y, z], each within 1e7 uu")),
    }
}

fn degrees(v: Value, line: usize, key: &str) -> Result<f64, String> {
    match v {
        Value::Num(n) if n.abs() <= 3600.0 => Ok(n),
        _ => Err(format!("line {line}: {key} must be a number of degrees")),
    }
}

fn units(degrees: f64) -> i32 {
    // Within +-3600 degrees, so within i32 after scaling.
    (degrees * UNITS_PER_DEGREE).round() as i32
}

/// The pitch and yaw (rotator units) that face from `from` toward `to`; `None` when they coincide.
pub fn look_at(from: [f32; 3], to: [f32; 3]) -> Option<Rotator> {
    let d = [0, 1, 2].map(|k| f64::from(to[k]) - f64::from(from[k]));
    let horizontal = d[0].hypot(d[1]);
    if horizontal == 0.0 && d[2] == 0.0 {
        return None;
    }
    let yaw = d[1].atan2(d[0]).to_degrees();
    let pitch = d[2].atan2(horizontal).to_degrees();
    Some(Rotator::new(units(pitch), units(yaw), 0))
}

/// Parses a views file (module documentation). Errors name the line.
pub fn parse_views(text: &str) -> Result<ViewSet, String> {
    let mut top = Table::default();
    let mut views: Vec<Table> = Vec::new();
    for (index, raw) in text.lines().enumerate() {
        let line = index + 1;
        let t = strip_comment(raw).trim();
        if t.is_empty() {
            continue;
        }
        if t == "[[view]]" {
            views.push(Table { line, entries: Vec::new() });
            continue;
        }
        if t.starts_with('[') {
            return Err(format!("line {line}: only [[view]] tables are read, not {t}"));
        }
        let (key, value) = t.split_once('=').ok_or_else(|| format!("line {line}: expected key = value"))?;
        let key = key.trim();
        if key.is_empty() || !key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            return Err(format!("line {line}: bad key {key:?}"));
        }
        let value = parse_value(value).map_err(|e| format!("line {line}: {e}"))?;
        let table = views.last_mut().unwrap_or(&mut top);
        if table.entries.iter().any(|(k, _, _)| k == key) {
            return Err(format!("line {line}: {key} given twice"));
        }
        table.entries.push((key.to_string(), value, line));
    }
    let map = match top.take("map") {
        Some((Value::Str(s), _)) if !s.is_empty() => Some(s),
        Some((_, line)) => return Err(format!("line {line}: map must be a package name string")),
        None => None,
    };
    let mut side = |key: &str, default: u32| match top.take(key) {
        Some((v, line)) => whole(v, line, key, MAX_SIDE),
        None => Ok(default),
    };
    let size = (side("width", DEFAULT_SIZE.0)?, side("height", DEFAULT_SIZE.1)?);
    let frames = match top.take("frames") {
        Some((v, line)) => whole(v, line, "frames", MAX_FRAMES)?,
        None => DEFAULT_FRAMES,
    };
    top.finish("the top level")?;
    let mut out: Vec<View> = Vec::new();
    for mut t in views {
        let at = t.line;
        let name = match t.take("name") {
            Some((Value::Str(s), _))
                if !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') =>
            {
                s
            }
            _ => return Err(format!("line {at}: a view needs a name of letters, digits, _ and - only")),
        };
        if out.iter().any(|v| v.name == name) {
            return Err(format!("line {at}: view {name} given twice"));
        }
        // Lane R3-MENUBG: a menu camera view takes its pose from the packages.
        let menu = match (t.take("camera"), t.take("matinee_time")) {
            (Some((Value::Str(c), _)), time) if c == "menu" => Some(match time {
                Some((Value::Num(n), _)) => n as f32,
                Some((_, line)) => return Err(format!("line {line}: matinee_time must be a number")),
                None => 0.0,
            }),
            (Some((_, line)), _) => return Err(format!("line {line}: camera must be \"menu\"")),
            (None, Some((_, line))) => return Err(format!("line {line}: matinee_time needs camera = \"menu\"")),
            (None, None) => None,
        };
        if menu.is_some() {
            t.finish(&format!("view {name}"))?;
            out.push(View { name, position: [0.0; 3], rotation: Rotator::default(), menu });
            continue;
        }
        let position = match t.take("position") {
            Some((v, line)) => vec3(v, line, "position")?,
            None => return Err(format!("line {at}: view {name} needs a position")),
        };
        let target = t.take("look_at");
        let (yaw, pitch) = (t.take("yaw"), t.take("pitch"));
        let rotation = match (target, yaw, pitch) {
            (Some((v, line)), None, None) => {
                let to = vec3(v, line, "look_at")?;
                look_at(position, to).ok_or_else(|| format!("line {line}: view {name} looks at its own position"))?
            }
            (None, Some((y, yl)), p) => {
                let pitch = match p {
                    Some((p, pl)) => degrees(p, pl, "pitch")?,
                    None => 0.0,
                };
                Rotator::new(units(pitch), units(degrees(y, yl, "yaw")?), 0)
            }
            _ => return Err(format!("line {at}: view {name} needs look_at, or yaw (and pitch), not both")),
        };
        t.finish(&format!("view {name}"))?;
        out.push(View { name, position, rotation, menu: None });
    }
    if out.is_empty() {
        return Err("the file has no [[view]]".into());
    }
    Ok(ViewSet { map, size, frames, views: out })
}

/// FNV-1a 64 of `bytes`, to compare two runs' PNGs.
pub fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

// ------------------------------------------------------------------------------------------------ the command line

/// `--capture`'s arguments (parsed by [`parse_args`], hooked from `crate::args`).
#[derive(Debug, Clone, PartialEq)]
pub struct CaptureArgs {
    pub game: PathBuf,
    pub views: PathBuf,
    /// Replaces the file's `map`.
    pub map: Option<String>,
    /// Where the PNGs go ([`DEFAULT_OUT`] when not given).
    pub out: PathBuf,
    /// Only these views, when any are given.
    pub only: Vec<String>,
}

/// Parses `--game DIR --capture FILE [--map NAME] [--out DIR] [--view NAME]...`; any other flag is refused.
pub fn parse_args(args: &[OsString]) -> Result<CaptureArgs, String> {
    let (mut game, mut views, mut map, mut out) = (None, None, None, None);
    let mut only = Vec::new();
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let flag = arg.to_str().ok_or_else(|| format!("unknown argument {}", arg.to_string_lossy()))?;
        let mut value = || {
            it.next()
                .and_then(|v| v.to_str())
                .map(str::to_string)
                .ok_or_else(|| format!("{flag} needs a value"))
        };
        let slot = match flag {
            "--game" => &mut game,
            "--capture" => &mut views,
            "--map" => &mut map,
            "--out" => &mut out,
            "--view" => {
                only.push(value()?);
                continue;
            }
            other => return Err(format!("--capture takes --game, --map, --out and --view only, not {other}")),
        };
        if slot.replace(value()?).is_some() {
            return Err(format!("{flag} given twice"));
        }
    }
    Ok(CaptureArgs {
        game: PathBuf::from(game.ok_or("--game is required")?),
        views: PathBuf::from(views.ok_or("--capture needs a views file")?),
        map,
        out: PathBuf::from(out.unwrap_or_else(|| DEFAULT_OUT.to_string())),
        only,
    })
}

// --------------------------------------------------------------------------------------------------- the capture

/// Validation errors the device reported, in order.
type Errors = Arc<Mutex<Vec<String>>>;

/// A device with no window: the preferred adapter, else the software fallback; limits as the window asks for them.
fn headless_device() -> Result<(wgpu::Device, wgpu::Queue, String, Errors), String> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        ..Default::default()
    }))
    .or_else(|_| {
        block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            force_fallback_adapter: true,
            ..Default::default()
        }))
    })
    .map_err(|e| format!("no GPU adapter: {e}"))?;
    let info = adapter.get_info();
    let name = format!("{} ({:?}, {})", info.name, info.backend, info.driver);
    let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("ow-host capture"),
        // R8-UPRENDER: block-compressed textures where the adapter samples them (crate::render::bc::wants_bc).
        required_features: crate::render::bc_features(&adapter),
        required_limits: wgpu::Limits::default().using_resolution(adapter.limits()),
        ..Default::default()
    }))
    .map_err(|e| format!("no device: {e}"))?;
    let errors: Errors = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&errors);
    device.on_uncaptured_error(Arc::new(move |e: wgpu::Error| {
        if let Ok(mut list) = sink.lock() {
            list.push(e.to_string());
        }
    }));
    Ok((device, queue, name, errors))
}

fn take_errors(errors: &Errors) -> Vec<String> {
    errors.lock().map(|mut l| std::mem::take(&mut *l)).unwrap_or_default()
}

/// A placement's world-space box: its mesh's LOD 0 vertices through its transform; `None` for an undecoded mesh.
fn world_bounds(scene: &Scene, p: &crate::scene::Placement) -> Option<([f64; 3], [f64; 3])> {
    let affine = world_affine(&p.pose)?;
    let crate::scene::MeshStatus::Decoded(mesh) = &scene.meshes.get(&p.mesh)?.status else { return None };
    let lod = mesh.lods.first()?;
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for v in &lod.vertices {
        let w = affine.point(v.position.map(f64::from));
        for k in 0..3 {
            lo[k] = lo[k].min(w[k]);
            hi[k] = hi[k].max(w[k]);
        }
    }
    lo[0].is_finite().then_some((lo, hi))
}

/// Prints the map's placement bounds, player starts and travel stations, and the `OW_CAPTURE_SURVEY` matches.
fn survey(scene: &Scene) {
    let mut points: Vec<([f64; 3], usize)> = Vec::new();
    for (i, p) in scene.placements.values().enumerate() {
        if p.is_hidden() {
            continue;
        }
        if let Some(a) = world_affine(&p.pose) {
            points.push((a.translation, i));
        }
    }
    if !points.is_empty() {
        let axis = |k: usize| {
            let mut v: Vec<f64> = points.iter().map(|(p, _)| p[k]).collect();
            v.sort_by(f64::total_cmp);
            let at = |q: f64| v[((v.len() - 1) as f64 * q).round() as usize];
            format!("{:.0} / {:.0} / {:.0} / {:.0} / {:.0}", at(0.0), at(0.05), at(0.5), at(0.95), at(1.0))
        };
        println!(
            "capture survey: {} visible placements; translation min / p5 / median / p95 / max: x {}; y {}; z {}",
            points.len(),
            axis(0),
            axis(1),
            axis(2)
        );
    }
    for s in scene.player_starts.values() {
        let [x, y, z] = s.pose.location;
        println!("capture survey: player start {} at [{x:.0}, {y:.0}, {z:.0}] yaw {}", s.path, s.pose.rotation.yaw);
    }
    for t in scene.travel_stations.values() {
        let [x, y, z] = t.station.pose.location;
        println!(
            "capture survey: travel station {} at [{x:.0}, {y:.0}, {z:.0}] to {}",
            t.station.path,
            t.destination_level.as_deref().unwrap_or("-")
        );
    }
    let Ok(words) = std::env::var("OW_CAPTURE_SURVEY") else { return };
    let placements: Vec<_> = scene.placements.values().collect();
    for word in words.split(',').map(str::trim).filter(|w| !w.is_empty()) {
        let w = word.to_ascii_lowercase();
        let mut shown = 0;
        for (t, i) in &points {
            let p = placements[*i];
            let hit = [&p.path, &p.mesh, &p.owner_class].iter().any(|s| s.to_ascii_lowercase().contains(&w));
            if hit {
                shown += 1;
                if shown <= 40 {
                    let bounds = match world_bounds(scene, p) {
                        Some((lo, hi)) => format!(
                            "; bounds [{:.0}, {:.0}, {:.0}] to [{:.0}, {:.0}, {:.0}]",
                            lo[0], lo[1], lo[2], hi[0], hi[1], hi[2]
                        ),
                        None => String::new(),
                    };
                    println!("capture survey {word}: [{:.0}, {:.0}, {:.0}]{bounds} {} ({})", t[0], t[1], t[2], p.path, p.mesh);
                }
            }
        }
        println!("capture survey {word}: {shown} visible placements match");
    }
}

/// `--capture`: loads the map, draws each view and writes its PNG. Exit 0 when every view asked for was written, 1
/// when the install, map, device or any view failed, 2 for a bad views file or an unknown `--view`.
pub fn run(args: &CaptureArgs) -> ExitCode {
    let text = match std::fs::read_to_string(&args.views) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("ow-host --capture: {}: {e}", args.views.display());
            return ExitCode::from(2);
        }
    };
    let set = match parse_views(&text) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("ow-host --capture: {}: {e}", args.views.display());
            return ExitCode::from(2);
        }
    };
    if let Some(missing) = args.only.iter().find(|n| !set.views.iter().any(|v| &v.name == *n)) {
        eprintln!("ow-host --capture: no view named {missing} in {}", args.views.display());
        return ExitCode::from(2);
    }
    let Some(map) = args.map.clone().or_else(|| set.map.clone()) else {
        eprintln!("ow-host --capture: the views file names no map and no --map was given");
        return ExitCode::from(2);
    };
    match capture(args, &set, &map) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("ow-host --capture: {e}");
            ExitCode::from(1)
        }
    }
}

/// Lane V4-COMBATFX: the weapon type and shield `OW_CAPTURE_FX` reads when `OW_COMBAT_WEAPON` / `OW_COMBAT_SHIELD`
/// name none: the Maliwan pistol type of the weapon records (WEAPON_VISUALS.md) and the standard shield (test inputs,
/// names of game objects only).
const FX_WEAPON: &str = "GD_Weap_Pistol.A_Weapons.WeaponType_Maliwan_Pistol";
const FX_SHIELD: &str = "GD_Shields.A_Item.Shield_Standard";
/// Lane V1-CHARMAT hook: how far from a status event's point a pawn takes its look (uu; a host choice).
const STATUS_RADIUS: f32 = 300.0;
/// Lane V4-COMBATFX: how far a capture view traces for its combat hit, uu.
const FX_RANGE: f64 = 20_000.0;

/// Lane V4-COMBATFX: one view's combat hit: eye, forward, hit point, normal, surface.
type FxHit = ([f32; 3], [f32; 3], [f32; 3], [f32; 3], crate::particles::combat::Surface);

/// Lane V4-COMBATFX: each chosen view's hit along its view against the scene's collision (built and dropped here),
/// and the first section material of each placement hit (the others `None`, so the table reads only those).
fn capture_fx_hits(
    set: &ViewSet,
    args: &CaptureArgs,
    only: Option<&str>,
    scene: &Scene,
    defs: &mut DefStore,
    space: &mut ow_object::heap::ObjectSpace,
) -> (std::collections::BTreeMap<String, FxHit>, Vec<Option<String>>) {
    use crate::particles::combat::Surface;
    let c = crate::movement::level::build(scene, defs, space);
    let all = crate::particles::combat::placement_materials(scene);
    let mut materials = vec![None; all.len()];
    let mut hits = std::collections::BTreeMap::new();
    let ray = crate::movement::collide::Shape::Cylinder { radius: 0.0, half_height: 0.0 };
    let f = |v: [f64; 3]| v.map(|c| c as f32);
    for view in set.views.iter().filter(|v| args.only.is_empty() || args.only.contains(&v.name)) {
        if only.is_some_and(|o| o != view.name) {
            continue;
        }
        let camera = FlyCamera::at(view.position, view.rotation);
        let forward = crate::frame::rotator_axes(camera.rotation())[0];
        let start = camera.position.map(f64::from);
        let hit = c.world.trace(&ray, start, [0, 1, 2].map(|i| start[i] + forward[i] * FX_RANGE));
        let surface = match hit.brush.and_then(|b| c.world.brushes().get(b as usize)).map(|b| b.source) {
            Some(s) if s != u32::MAX => {
                if let (Some(slot), Some(m)) = (materials.get_mut(s as usize), all.get(s as usize)) {
                    slot.clone_from(m);
                }
                Surface::Placement(s)
            }
            _ => Surface::Unknown,
        };
        let normal = if hit.brush.is_some() { f(hit.normal) } else { f(forward.map(|c| -c)) };
        hits.insert(view.name.clone(), (camera.position, f(forward), f(hit.end), normal, surface));
    }
    (hits, materials)
}

/// Lane V4-COMBATFX: the combat table for the capture (`OW_COMBAT_WEAPON` / `OW_COMBAT_SHIELD`, else [`FX_WEAPON`] and
/// [`FX_SHIELD`]) through a store of its own, the systems it names and the capture's chosen system paths, their looks
/// in `looks`, and its decal materials' looks in `decals`; the store is dropped before it returns.
fn capture_fx(
    cooked: &std::path::Path,
    map: &str,
    assets: SceneAssets,
    items: &[String],
    placement_materials: &[Option<String>],
    looks: &mut crate::particles::render::LookSet,
    decals: &mut crate::decals::DecalLayer,
    parts: Vec<(String, String)>, // Lane V2-VIEWMODEL hook: the drawn weapon's parts (its barrel's firing mode)
) -> Result<crate::particles::combat::CombatFx, String> {
    use crate::particles::combat;
    let mut defs = DefStore::open(cooked.to_path_buf(), IdentityPolicy::FirstInScanOrder, ParityMode::Off).map_err(|e| e.to_string())?;
    let mut space = ow_object::heap::ObjectSpace::new();
    let sources = combat::Sources {
        weapon: Some(std::env::var("OW_COMBAT_WEAPON").unwrap_or_else(|_| FX_WEAPON.to_string())),
        parts,
        shield: Some(std::env::var("OW_COMBAT_SHIELD").unwrap_or_else(|_| FX_SHIELD.to_string())),
    };
    let table = combat::CombatDefs::read(&mut defs, &mut space, placement_materials, &sources);
    let mut own = Scene::empty(map, assets);
    let decal_materials = combat::read_decal_materials(&table, &mut defs, &mut space, &mut own);
    let mut paths = table.templates();
    paths.extend(items.iter().filter(|i| i.contains('.')).cloned());
    let (templates, refused) = combat::read_templates(cooked, &paths);
    combat::choose_looks(&templates, looks, &mut defs, &mut space, &own);
    let library = MaterialLibrary::read(&mut defs, &mut space, &own);
    decals.prepare(&decal_materials, &own, &library, &mut |p| decode_texture(&defs, &own, &library, p));
    let fx = combat::CombatFx::new(table, templates, refused);
    fx.census_lines().iter().for_each(|l| println!("capture {l}"));
    Ok(fx)
}

/// Lane V5-SCREENFX: how long a forced screen state has lasted at a capture view's first frame, s (a capture choice:
/// past the injured overlay's 1 s fade-in, inside the status particles' 5 s play).
const SCREEN_SECONDS: f64 = 2.5;

/// Lane V5-SCREENFX: the screen overlays for the capture (`crate::post::screen::load`) through a store of their own,
/// their particle systems' looks in `looks`; the census printed.
fn capture_screen(
    cooked: &std::path::Path,
    map: &str,
    assets: SceneAssets,
    looks: &mut crate::particles::render::LookSet,
) -> Result<crate::post::screen::ScreenFx, String> {
    let mut defs = DefStore::open(cooked.to_path_buf(), IdentityPolicy::FirstInScanOrder, ParityMode::Off).map_err(|e| e.to_string())?;
    let mut space = ow_object::heap::ObjectSpace::new();
    let own = Scene::empty(map, assets);
    let fx = crate::post::screen::load(cooked, &mut defs, &mut space, &own, Some(looks), crate::post::screen::Scan::Install);
    fx.census().iter().for_each(|l| println!("capture {l}"));
    Ok(fx)
}

/// Lane V2-VIEWMODEL: the first-person view model for the capture (`crate::weapon::view`), read by a store of its own
/// after the map's is dropped: Maya's arms and a weapon. The weapon type is `OW_COMBAT_WEAPON` when set (its parts
/// then only from a weapon file), else a weapon file's (`OW_CAPTURE_WEAPON=FILE`, the `--weapon` format), else the
/// stand-in balance (`OW_CAPTURE_VIEWMODEL` when it names one, else `crate::weapon::view::VIEW_BALANCE`).
fn capture_view_model(cooked: &std::path::Path, map: &str, assets: SceneAssets) -> Result<crate::weapon::view::ViewModel, String> {
    use crate::weapon::view;
    let mut sources = view::ViewSources { body_class: view::BODY_CLASS.to_string(), ..Default::default() };
    if let Ok(path) = std::env::var("OW_CAPTURE_WEAPON") {
        let text = std::fs::read_to_string(&path).map_err(|e| format!("OW_CAPTURE_WEAPON {path}: {e}"))?;
        let spec = crate::weapon::parse_spec(&text).map_err(|e| format!("OW_CAPTURE_WEAPON {path}: {e}"))?;
        sources.weapon_type = Some(spec.definition);
        sources.parts = spec.parts;
        sources.manufacturer = spec.manufacturer; // BL2_MMO fork: the hold gates
    }
    match std::env::var("OW_COMBAT_WEAPON") {
        Ok(t) => sources.weapon_type = Some(t),
        Err(_) if sources.weapon_type.is_none() => {
            let named = std::env::var("OW_CAPTURE_VIEWMODEL").ok().filter(|v| v.contains('.'));
            sources.balance = Some(named.unwrap_or_else(|| view::VIEW_BALANCE.to_string()));
        }
        Err(_) => {}
    }
    let mut defs = DefStore::open(cooked.to_path_buf(), IdentityPolicy::FirstInScanOrder, ParityMode::Off).map_err(|e| e.to_string())?;
    let mut space = ow_object::heap::ObjectSpace::new();
    let read = view::ViewDefs::read(&mut defs, &mut space, &sources);
    let mut own = Scene::empty(map, assets);
    // BL2_MMO fork: `OW_CAPTURE_ARMS_ROOT` names a UModel export folder whose `.psa` sets replace the package
    // decoder's (the comparison oracle; THIRD_PARTY.md, "Oracles").
    let roots: Vec<std::path::PathBuf> = std::env::var_os("OW_CAPTURE_ARMS_ROOT").map(std::path::PathBuf::from).into_iter().collect();
    view::ViewModel::load(&mut defs, &mut space, &mut own, read, &roots)
}

fn capture(args: &CaptureArgs, set: &ViewSet, map: &str) -> Result<(), String> {
    // Lane R2-OPTIONS hook: with `OW_SETTINGS_DIR` set, the capture loads the host's settings file there (as a window
    // run does; written with the seeds when missing), so the options' effects can be captured; without it, the host's
    // defaults as before.
    if std::env::var_os(crate::settings::DIR_ENV).is_some() {
        for line in crate::settings::load_at_startup() {
            println!("capture {line}");
        }
    }
    let install = crate::find_install(&args.game).map_err(|e| e.to_string())?;
    let (map, map_file) =
        crate::movement::sanctuary::resolve_map(&install.cooked, map).map_err(|e| e.to_string())?;
    let name = PackageName::parse(&map).map_err(|_| format!("{map:?} is not a package name"))?;
    // Lane V4-PSYSSIM hook: the placed particle systems, read (and their store dropped) before the scene's store opens.
    let mut particles = crate::particles::PlacedParticles::read(&install.cooked, &map);
    // As `--map` reads it: ParityMode::Off, the materials, lights and baked lighting, then the lit plan.
    // BL2_MMO fork (decision 2026-12-14-05): the store `--map` reads with, DLC folders included.
    let mut defs = DefStore::new(
        ow_assets::movement::sanctuary::installed_store(&install.cooked)?,
        IdentityPolicy::FirstInScanOrder,
        ParityMode::Off,
    );
    let mut space = ow_object::heap::ObjectSpace::new();
    let assets = SceneAssets::new(install.cooked.clone());
    let mut scene = Scene::load_at(&mut defs, &mut space, &assets, &name, map_file.as_deref())
        .map_err(|e| format!("loading {map}: {e}"))?;
    // Lane V4-COMBATFX hook: `OW_CAPTURE_FX` (crate::particles::combat::parse_capture_spec) spawns combat effects at
    // each chosen view's hit, traced now against the collision (dropped at once: captures run near the memory
    // limit); the table is read after the upload by a store of its own (`capture_fx`).
    let fx_spec = match std::env::var("OW_CAPTURE_FX") {
        Ok(spec) => Some(crate::particles::combat::parse_capture_spec(&spec)?),
        Err(_) => None,
    };
    let fx_hits = fx_spec.as_ref().map(|(_, only)| capture_fx_hits(set, args, only.as_deref(), &scene, &mut defs, &mut space));
    // Lane V2-PAWNS hook: the placed pawns, loaded before the library so their materials are read with the scene's.
    let mut pawns = capture_pawns(&mut defs, &mut space, &mut scene);
    // Lane R3-MENUBG hook: the menu camera views' poses, read while the scene's store is here.
    let mut menu_views: Vec<(String, crate::menu::scene::MenuView)> = Vec::new();
    for v in set.views.iter().filter(|v| args.only.is_empty() || args.only.contains(&v.name)) {
        if let Some(t) = v.menu {
            let (view, line) = crate::menu::scene::capture_view(&mut defs, &mut space, &scene, t).map_err(|e| format!("view {}: {e}", v.name))?;
            println!("{line}");
            menu_views.push((v.name.clone(), view));
        }
    }
    // Lane V4-DECALS hook: the placed decals, read before the library so their materials are read with the scene's.
    let decals_read = crate::decals::SceneDecals::read(&mut defs, &mut space, &mut scene);
    let library = MaterialLibrary::read(&mut defs, &mut space, &scene);
    particles.choose_looks(&mut defs, &mut space, &scene); // Lane V4-PSYSSIM hook: the emitters' material looks
    pawns.choose_looks(&scene, &library, &mut |p| decode_texture(&defs, &scene, &library, p));
    for line in pawns.report() {
        println!("capture {line}");
    }
    // Lane V1-CHARMAT hook: the character material census (crate::anim::materials), the packed tangents' check and
    // the pawns' customisation data.
    {
        let (sections, check) = pawns.charmat_sections();
        let entries: Vec<crate::anim::materials::CensusSection<'_>> = sections
            .iter()
            .map(|(o, m, c)| crate::anim::materials::CensusSection { owner: o, material: m.as_deref(), look: c })
            .collect();
        crate::anim::materials::census_lines(&entries, &library).iter().for_each(|l| println!("capture {l}"));
        println!("capture charmat tangents pawns: {}", check.line());
        let ids = pawns.identities();
        crate::anim::materials::customisation_lines(&mut defs, &mut space, &ids).iter().for_each(|l| println!("capture {l}"));
    }
    let lights = SceneLights::read(&mut defs, &mut space, &scene);
    let baked = SceneLighting::read(&defs, &scene, lights.sun.as_ref().and_then(|s| s.light_guid));
    // Lane V1-VCOLOR hook: the vertex colour evidence census.
    for line in crate::draw::vertex_colour::survey(&mut defs, &mut space, &scene, &library, &baked) {
        println!("capture {line}");
    }
    // Lane V2-MOVERS hook: the start visibility (level visibility, Toggle Hidden at load); captures are static.
    let start = crate::draw::movers::read_start_visibility(&install.cooked, &scene);
    let visibility = crate::draw::movers::Visibility::new(start, false);
    let plan = DrawPlan::build_visible(&scene, Some(&library), Some(&baked), Some(&visibility));
    for line in plan.movers.lines.iter().chain([&plan.movers.summary()]) {
        println!("capture {line}");
    }
    // Lane V4-PSYSSIM hook: the systems that start active and shown, spawned; their census.
    let mut particles = particles.spawn(Some(&visibility.start), &scene);
    for line in &particles.census {
        println!("capture {line}");
    }
    // Lane V2-BSPLIGHT hook: the BSP lighting census and what the plan drew with it.
    println!("capture bsp lighting: {}", baked.bsp.census);
    for e in baked.bsp.errors.iter().take(5) {
        println!("capture bsp lighting refused: {e}");
    }
    println!("capture bsp lighting: {}", plan.stats.bsp_light);
    let mut lighting = Lighting::from_scene(&lights);
    // Lane V3-FOG hook: the levels' fog actors, their census, and the fog drawn (crate::fog).
    let fog = crate::fog::SceneFog::read(&mut defs, &mut space, &scene);
    for line in fog.census() {
        println!("capture {line}");
    }
    lighting.fog = fog.uniform().0;
    // Lane V3-DYNLIGHTS hook: every light, which the light maps hold and which run at run time, the light and fog
    // tracks and the load toggles (crate::lighting::dynamic).
    let dynamic_lights = crate::lighting::dynamic::DynamicLights::read(&mut defs, &mut space, &scene, &lights, &fog);
    for line in dynamic_lights.census() {
        println!("capture {line}");
    }
    // Lane V4-FLARES hook: the levels' lens flares and light shafts, their census, and the shaft drawn (crate::flares).
    let flares = crate::flares::SceneFlares::read(&mut defs, &mut space, &scene, &lights, &dynamic_lights);
    for line in flares.census() {
        println!("capture {line}");
    }
    // Lane V3-LIGHTENV hook: the light environments' visibility, traced once against the collision brushes (the
    // capture's pawns do not move) and the collision dropped before the upload.
    if !pawns.is_empty() {
        let c = crate::movement::level::build(&scene, &mut defs, &mut space);
        let rays = pawns.precompute_environment(&dynamic_lights, 0.0, &c.world);
        println!("capture light environment visibility: {} collision brushes, {rays} rays traced ahead", c.world.brushes().len());
    }
    // Lane V2-SKY hook: the sky census (crate::sky).
    for line in crate::sky::census(&mut defs, &mut space, &scene, &library, &plan, Some(&visibility)) {
        println!("capture sky: {line}");
    }
    println!("capture fog: scene exposure {} (the fog's inscattered colour is drawn without it)", lighting.exposure);
    println!(
        "capture {map}: {} placements, {} drawn, {} batches; {} views at {}x{}, {} frames each",
        plan.stats.placements,
        plan.stats.drawn,
        plan.batches.len(),
        set.views.len(),
        set.size.0,
        set.size.1,
        set.frames
    );
    survey(&scene);
    // Lane V2-TERRAINLAYERS hook: the terrains, their layers and blends.
    for line in crate::terrain::layers::survey(&scene, &plan) {
        println!("capture terrain: {line}");
    }
    println!("capture terrain layers: {}", plan.terrain_layers.stats);
    // Lane V2-TERRAINLIGHT hook: the terrain components' baked lighting, read and planned.
    for line in crate::terrain::light::survey(&scene, &baked.terrains) {
        println!("capture terrain light: {line}");
    }
    println!("capture terrain light read: {}", baked.terrains.census);
    for e in &baked.terrains.errors {
        println!("capture terrain light refused: {e}");
    }
    println!("capture terrain light plan: {}", plan.terrain_layers.light.stats);
    // Lane V2-TERRAINHOLES hook: holes, edge turns and tessellation against the cooked strips, seams, layer maps.
    for line in crate::terrain::holes::census(&map, &defs, &scene, &plan) {
        println!("capture {line}");
    }
    // Lane V4-DECALS hook: the decals drawn at the start visibility, their looks, and the census (crate::decals).
    let mut decals = crate::decals::DecalLayer::new(&decals_read, Some(&visibility.start), &scene, &library, &mut |p| {
        decode_texture(&defs, &scene, &library, p)
    });
    for line in &decals.census {
        println!("capture {line}");
    }
    let (device, queue, adapter, errors) = headless_device()?;
    println!("capture adapter: {adapter}");
    // R8-UPRENDER: block-compressed textures kept for the renderer's BC upload; the upload timed.
    let mut source =
        |path: &str| crate::level_load::texture_or_lighting_blocks(&defs, &scene, &library, &baked, path);
    let upload_started = std::time::Instant::now();
    let mut renderer = SceneRenderer::new(&device, &queue, FORMAT, &plan, lighting, &mut source)?;
    let upload_took = upload_started.elapsed();
    renderer.dynamic_lights = dynamic_lights; // Lane V3-DYNLIGHTS hook
    renderer.shafts.set_source(flares.source.clone()); // Lane V4-FLARES hook
    let u = renderer.upload;
    println!(
        "capture upload: {} meshes, {} textures ({} failed, {} from a lower mip), {} materials grey, {} lighting slots",
        u.meshes, u.textures, u.textures_failed, u.textures_lower_mip, u.grey_materials, u.lightings
    );
    // R8-UPRENDER: the upload's time and texture bytes, the block-compressed ones among them.
    println!(
        "capture upload time: {} ms; {} texture bytes, {} textures uploaded as BC blocks",
        crate::stats::millis(upload_took),
        u.texture_bytes,
        u.textures_bc
    );
    // Lane V0-GREY hook: what is still drawn without a texture, and why.
    for line in crate::material::diffuse_rules::UntexturedReport::of(&plan, &scene, &library).lines() {
        println!("capture {line}");
    }
    // Lane V5-OUTLINE hook: what the ink outlines read and draw.
    let (inked, masked) = renderer.outline_counts();
    println!(
        "capture outline: {}; drawn {inked}, {masked} batches masked",
        library.outline.summary()
    );
    // Lane V5-CHAIN hook: the post-process chain, the world defaults and the volumes, and the host's slots.
    for line in plan.post.census().iter().chain(&renderer.post.slot_lines()) {
        println!("capture post {line}");
    }
    // Lane V5-AA hook: the chain's FXAA entry as read.
    println!("capture fxaa entry: {}", crate::post::aa::entry_line(renderer.post.effect(crate::post::chain::EntryKind::Fxaa)));
    // Lane V5-GRADE hook (joined with V5-CHAIN): what the colour grade draws, from the chain's settings.
    match &renderer.grade {
        Ok(g) => g.census(&plan.post).iter().for_each(|line| println!("capture {line}")),
        Err(e) => println!("capture grade: not drawn: {e}"),
    }
    println!("capture terrain upload: {}", renderer.terrain_layers.upload);
    println!("capture terrain upload: {}", renderer.terrain_layers.normals); // Lane V2-TERRAINHOLES hook
    println!("capture terrain light upload: {}", renderer.terrain_layers.light); // Lane V2-TERRAINLIGHT hook
    // Lane V1-MASTERS hook: the per-master rule census (crate::material::masters).
    for line in crate::material::masters::plan_census(&plan) {
        println!("capture {line}");
    }
    // Lane V1-ANIM hook: what animates materials, what the plan writes each frame, and what is not drawn.
    for line in library.animated.census().iter().chain(&plan.animated.census(&plan.slots)) {
        println!("capture {line}");
    }
    // Lane V1-PARAMS hook: the parameter census, and the plan's slots drawn tinted.
    for line in library.params.census(&library).lines() {
        println!("capture {line}");
    }
    for line in library.params.details() {
        println!("capture params tinted {line}");
    }
    let tinted = plan.slots.iter().filter(|s| s.tint != crate::material::params::NO_TINT).count();
    println!("capture params drawn: {tinted} of {} plan slots tinted", plan.slots.len());
    // Lane V2-FOLIAGE hook: the placement kinds, what the foliage reads, draws and skips.
    println!("capture foliage {}", library.foliage.kinds.summary());
    println!("capture foliage {}", library.foliage.summary());
    for line in library.foliage.details(&library) {
        println!("capture foliage material {line}");
    }
    println!("capture foliage {}", plan.foliage.summary());
    // Lane V2-CULL hook: the foliage entries are culled by the cull groups now (crate::draw::cull).
    println!(
        "capture foliage upload: {} foliage section instances with a distance in cull groups",
        renderer.cull.foliage_instances()
    );
    // Lane V2-CULL hook: what the distances and LODs read, plan and upload.
    for line in library.cull.summary().iter().chain(&plan.cull.summary()) {
        println!("capture cull {line}");
    }
    if std::env::var_os("OW_CULL_DETAILS").is_some() {
        library.cull.details().iter().for_each(|line| println!("capture cull {line}"));
    }
    println!(
        "capture cull upload: {} groups, {} section instances in batches not uploaded",
        renderer.cull.len(),
        renderer.cull.not_uploaded
    );
    // Lane V1-NORMAL hook: what the normal maps read, draw and skip.
    let ns = &plan.normals.stats;
    println!(
        "capture normals: slots by source {:?}; meshes {} packed tangents, {} derived, {} none; upload: {}",
        ns.sources, ns.packed_meshes, ns.derived_meshes, ns.no_tangent_meshes, renderer.normals.upload
    );
    // Lane V1-EMISSIVE hook: what the emissive reads, draws and skips.
    println!(
        "capture emissive: slots by source {:?}; upload: {}",
        plan.emissive.sources, renderer.emissive.upload
    );
    // Lane V1-SPEC hook: the specular census, each chain drawn with specular, and what the upload drew.
    for line in library.specular.census() {
        println!("capture {line}");
    }
    for line in library.specular.details() {
        println!("capture specular material {line}");
    }
    println!("capture specular upload: {}", renderer.specular);
    // Lane V1-VCOLOR hook: what the vertex colours draw and upload.
    println!("capture vertex colour plan: {}", plan.vertex_colour.summary());
    println!("capture vertex colour upload: {}", renderer.vertex_colour);
    let layers: Vec<_> = plan.terrain_layers.blends.iter().flat_map(|b| b.layers.iter()).collect();
    let lit = layers.iter().filter(|l| l.slot.and_then(|s| plan.slots.get(s as usize)).is_some_and(|s| s.specular.lit()));
    println!("capture specular terrain: {} of {} terrain layers name a material with specular", lit.count(), layers.len());
    // Lane V1-TRANSLUCENT hook: the blended materials, what each shows, and what is drawn and skipped.
    {
        let mut counts = vec![0usize; plan.slots.len()];
        for b in &plan.batches {
            if let Some(n) = b.key.material.and_then(|m| counts.get_mut(m as usize)) {
                *n += b.instances.len();
            }
        }
        let why = |i: usize| renderer.translucent_skipped.get(i).copied().flatten();
        for line in crate::render::translucent::census(&library, &plan.slots, &|i| counts.get(i).copied().unwrap_or(0), &why) {
            println!("capture {line}");
        }
        if std::env::var_os("OW_TRANSLUCENT_DETAILS").is_some() {
            for line in crate::render::translucent::evidence(&scene, &library) {
                println!("capture {line}");
            }
        }
    }
    // Lane V2-WATER hook: the water census and what the water pass drew (crate::water).
    for line in crate::water::census(&map, &library.water, Some(&plan)).iter().chain(&renderer.water.upload.lines()) {
        println!("capture {line}");
    }
    // Lane V3-SHADOWS hook: the dynamic shadow settings, casters and census (crate::lighting::shadows).
    let scene_shadows =
        crate::lighting::shadows::SceneShadows::read(&mut defs, &mut space, &scene, &lights, &plan, &pawns.archetypes());
    for line in &scene_shadows.census {
        println!("capture {line}");
    }
    renderer.set_shadows(&scene_shadows);
    pawns.attach(&device, &queue, renderer.scene_format())?; // lane V2-PAWNS; lane V5-CHAIN: the HDR scene pass
    // Lane V3-LIGHTENV hook: the pawns' light environment settings; rebuilt every frame, rays against the collision.
    for line in pawns.environment_settings() {
        println!("capture {line}");
    }
    pawns.env.every_frame = true;
    pawns.set_shadow_map(&device, &renderer.shadows.view, &renderer.shadows.sampler); // Lane V3-SHADOWS hook
    decals.attach(&device, &queue); // Lane V4-DECALS hook
    // Lane V4-DECALS hook: nothing reads the store, the scene or the library after the upload; dropped to lower the
    // frames' footprint (captures run near the machine's 6 GiB limit; the saving is not measured).
    drop(library);
    drop(baked);
    let assets = scene.assets.clone(); // Lane V4-COMBATFX hook
    let screen_assets = assets.clone(); // Lane V5-SCREENFX hook
    drop(scene);
    drop(space);
    drop(defs);
    // Lane V4-COMBATFX hook: the combat table, its systems and looks, read by a store of its own now that the map's is
    // gone; the particles are attached after it so the combat looks upload with theirs.
    // Lane V2-VIEWMODEL hook: the view model, with `OW_CAPTURE_VIEWMODEL` or a `fire` combat item (unless
    // `OW_CAPTURE_FX_SHOOTER` moves the shot off the eye), read by a store of its own; its parts go to the combat table.
    let fires = fx_spec.as_ref().is_some_and(|(items, _)| items.iter().any(|i| i == "fire"))
        && std::env::var_os("OW_CAPTURE_FX_SHOOTER").is_none();
    let mut view_model = if std::env::var_os("OW_CAPTURE_VIEWMODEL").is_some() || fires {
        let mut vm = capture_view_model(&install.cooked, &map, assets.clone())?;
        vm.attach(&device, &queue, renderer.scene_format())?;
        Some(vm)
    } else {
        None
    };
    let view_parts: Vec<(String, String)> = view_model
        .as_ref()
        .map(|v| v.defs.parts.iter().map(|p| (p.slot.clone(), p.path.clone())).collect())
        .unwrap_or_default();
    let mut fx = match (&fx_spec, fx_hits) {
        (Some((items, _)), Some((hits, materials))) => {
            Some(capture_fx(&install.cooked, &map, assets, items, &materials, &mut particles.looks, &mut decals, view_parts)?)
                .map(|fx| (fx, hits))
        }
        _ => None,
    };
    // Lane V5-SCREENFX hook: `OW_CAPTURE_SCREEN` (crate::post::screen::capture_vitals) forces the vitals the screen
    // overlays draw from; the definitions read by a store of their own.
    let mut screen = match std::env::var("OW_CAPTURE_SCREEN") {
        Ok(spec) => {
            let fx = capture_screen(&install.cooked, &map, screen_assets, &mut particles.looks)?;
            let vitals = crate::post::screen::capture_vitals(&spec, &fx.defs)?;
            println!("capture screen fx: forced vitals (a capture stand-in, not the game's): {vitals:?}");
            Some((fx, vitals))
        }
        Err(_) => None,
    };
    particles.attach(&device, &queue); // Lane V4-PSYSSIM hook
    renderer.particles = Some(particles);
    renderer.decals = Some(decals);
    if let Some(e) = take_errors(&errors).first() {
        return Err(format!("the device reported an error during upload: {e}"));
    }
    std::fs::create_dir_all(&args.out).map_err(|e| format!("{}: {e}", args.out.display()))?;
    let (width, height) = set.size;
    // The target the frames before the last are drawn into (the last is drawn by `capture` into its own).
    let scratch = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("capture warm-up"),
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let scratch_view = scratch.create_view(&Default::default());
    renderer.bloom.request_census(); // Lane V5-BLOOM hook: per-view bloom census
    renderer.dof.request_census(); // Lane V5-DOF hook: per-view depth of field and ambient occlusion census
    println!("capture dof {}", plan.post.system.line()); // Lane V5-DOF hook
    let mut written = 0usize;
    for view in set.views.iter().filter(|v| args.only.is_empty() || args.only.contains(&v.name)) {
        // Lane R3-MENUBG hook: a menu view's eye, rotation and FOV from the packages.
        let menu = menu_views.iter().find(|(n, _)| n == &view.name).map(|(_, m)| *m);
        let camera = match menu {
            Some(m) => FlyCamera::at(m.eye, m.rotation),
            None => FlyCamera::at(view.position, view.rotation),
        };
        let view_proj = match menu {
            Some(m) => {
                let vfov = m.fov_h_deg.map_or(f64::from(crate::camera::FOV_DEG), |h| crate::world::fov::to_vfov(f64::from(h)));
                crate::frame::perspective_reverse_z_infinite(vfov as f32, width as f32 / height.max(1) as f32, crate::camera::NEAR)
                    .and_then(|p| Some(p.mul(&crate::frame::view_matrix(m.eye, m.rotation)?)))
            }
            None => camera.view_projection(width, height),
        }
        .ok_or_else(|| format!("view {}: the boundary refused its position", view.name))?;
        let eye = camera.position;
        // Lane V2-PAWNS hook: the pawns skinned before and drawn inside the scene pass, their clock at
        // `FRAME_SECONDS` per frame from 0 at each view's first frame (module documentation, "Frames").
        pawns.reset_clock();
        // Lane R7-ENEMY hook: the capture enemy's death move from the view's start, its pose clock past the clip's end.
        let pawn_t0 = match pawns.capture_death.clone() {
            Some(d) => {
                println!("{}", crate::anim::pawns::enemy::play_capture_death(&mut pawns, &d));
                pawns.clip_seconds_world(crate::anim::pawns::enemy::CAPTURE_PATH, &d.clip).map_or(0.0, |s| s / f64::from(d.rate.max(1e-3)) + 0.5)
            }
            None => 0.0,
        };
        for i in 0..pawns.len() {
            pawns.set_status(i, Default::default()); // Lane V1-CHARMAT hook: no status carried across views
        }
        // BL2_MMO fork: `OW_CAPTURE_HANDS` = `view:speed:direction_deg:shot_s:t_s;...` forces this view's hands
        // inputs, a shot at `shot_s` (negative for none) and starts the pose clock at `t_s` (a stand-in: the play
        // window takes these from the eye's motion and the gun).
        let hands = std::env::var("OW_CAPTURE_HANDS").ok().and_then(|spec| {
            spec.split(';').find_map(|item| {
                let f: Vec<&str> = item.split(':').map(str::trim).collect();
                // Optional sixth and seventh fields: the posture (0 standing, 1 crouched, 2 sprinting) and `R` to
                // start a reload at the pose clock's start (lane R5-MELEE-GRENADE: `M` a melee, `G` a grenade throw).
                ((5..=7).contains(&f.len()) && f[0] == view.name).then(|| {
                    let n = |i: usize| f[i].parse::<f64>().ok().filter(|v| v.is_finite()).unwrap_or(0.0);
                    let posture = f.get(5).and_then(|p| p.parse::<usize>().ok()).unwrap_or(0);
                    let reload = f.get(6).map(|r| r.to_ascii_uppercase()).filter(|r| matches!(r.as_str(), "R" | "M" | "G"));
                    (n(1) as f32, n(2).to_radians() as f32, n(3), n(4).max(0.0), posture, reload)
                })
            })
        });
        let hands_t0 = hands.as_ref().map_or(0.0, |h| h.3);
        if let Some(vm) = &mut view_model {
            vm.reset_clock(); // Lane V2-VIEWMODEL hook
            vm.forced_inputs = hands.as_ref().map(|h| (h.0, h.1));
            if let Some(h) = hands {
                if h.2 >= 0.0 {
                    vm.force_shot_at(std::time::Duration::from_secs_f64(h.2));
                }
                vm.posture = h.4;
                match h.5.as_deref() {
                    Some("R") => println!("capture view {}: reload move {:?}", view.name, vm.reload()),
                    // Lane R5-MELEE-GRENADE hook: the hold's melee or throw move from the pose clock's start.
                    Some("M") => println!("capture view {}: melee move {:?}", view.name, vm.melee()),
                    Some("G") => println!("capture view {}: throw move {:?}", view.name, vm.throw_grenade()),
                    _ => {}
                }
                println!(
                    "capture view {}: hands forced (BL2_MMO fork stand-in): speed {} uu/s, direction {:.0} deg, shot {}, pose clock from {} s",
                    view.name,
                    h.0,
                    h.1.to_degrees(),
                    if h.2 >= 0.0 { format!("at {} s", h.2) } else { "none".into() },
                    h.3
                );
            }
        }
        // Lane R5-PHASELOCK hook: `OW_CAPTURE_PHASELOCK=view:hit|miss;...` starts the action skill's first-person cast
        // move (read from the packages, crate::action_skill) at this view's pose clock start; combine with
        // OW_CAPTURE_HANDS's pose clock to pose it part way.
        if let (Ok(spec), Some(vm)) = (std::env::var("OW_CAPTURE_PHASELOCK"), view_model.as_mut())
            && let Some(kind) = spec.split(';').find_map(|i| i.split_once(':').filter(|(v, _)| v.trim() == view.name).map(|(_, k)| k.trim().to_string()))
        {
            if crate::action_skill::first_person_move(true).is_none() {
                match crate::action_skill::read(&install.cooked, &[]) {
                    Ok((Some(d), _)) => crate::action_skill::set_shared(&d),
                    Ok((None, lines)) => lines.iter().for_each(|l| println!("capture {l}")),
                    Err(e) => println!("capture phaselock: the store did not open ({e})"),
                }
            }
            println!("capture view {}: phaselock cast move ({kind}) {:?}", view.name, vm.cast_move(kind == "hit"));
        }
        // Lane V4-PSYSSIM hook: every system from its spawn state, warmed up, then one FRAME_SECONDS a frame.
        if let Some(p) = &mut renderer.particles {
            p.world.reset();
            p.world.warm_up(crate::particles::WARMUP_SECONDS, FRAME_SECONDS);
        }
        // Lane V4-COMBATFX hook: the events at this view's traced hit, spawned `OW_CAPTURE_FX_FRAMES` frames (default 1)
        // before the last frame; the world is truncated after the view.
        let systems_before = renderer.particles.as_ref().map_or(0, |p| p.world.systems.len());
        // Lane V5-SCREENFX hook: the forced vitals' screen particles spawned and warmed up, and the overlay settled.
        if let Some((fx, vitals)) = &mut screen {
            fx.reset();
            let aspect = width as f32 / height.max(1) as f32;
            let world = renderer.particles.as_mut().map(|p| &mut p.world);
            fx.frame(Some(vitals), 0.0, eye, camera.rotation(), crate::camera::FOV_DEG, aspect, world);
            if let Some(p) = &mut renderer.particles {
                // `OW_CAPTURE_SCREEN_SECONDS` (default SCREEN_SECONDS): how long the forced state has lasted at the
                // view's first frame; the status screen particles play once over about 5 s, so not the map warm-up.
                let seconds = std::env::var("OW_CAPTURE_SCREEN_SECONDS").ok().and_then(|v| v.parse().ok()).unwrap_or(SCREEN_SECONDS);
                fx.warm(&mut p.world, seconds, FRAME_SECONDS);
            }
        }
        // Lane V4-COMBATFX hook: `OW_CAPTURE_FX_SHOOTER=RIGHT,UP,FORWARD` (uu) moves the shot's origin off the eye.
        let fx_shooter: [f32; 3] = std::env::var("OW_CAPTURE_FX_SHOOTER")
            .ok()
            .map(|v| v.split(',').filter_map(|x| x.trim().parse::<f32>().ok()).collect::<Vec<_>>())
            .filter(|v| v.len() == 3)
            .map_or([0.0; 3], |v| [v[0], v[1], v[2]]);
        let fx_events = match (&fx, &fx_spec) {
            (Some((_, hits)), Some((items, _))) => hits.get(&view.name).map_or_else(Vec::new, |h| {
                println!("capture combat fx view {}: hit at [{:.0}, {:.0}, {:.0}], surface {:?}", view.name, h.2[0], h.2[1], h.2[2], h.4);
                crate::particles::combat::capture_events(items, h.0, h.1, h.2, h.3, h.4.clone(), fx_shooter)
            }),
            _ => Vec::new(),
        };
        let fx_frames: u32 = std::env::var("OW_CAPTURE_FX_FRAMES").ok().and_then(|v| v.parse().ok()).unwrap_or(1);
        let fx_spawn_at = set.frames.saturating_sub(1).saturating_sub(fx_frames);
        let mut frame = |encoder: &mut wgpu::CommandEncoder,
                         target: &wgpu::TextureView,
                         index: u32,
                         renderer: &mut SceneRenderer|
         -> Result<(), String> {
            pawns.snapshot(std::time::Duration::from_secs_f64(pawn_t0 + FRAME_SECONDS * f64::from(index))); // R7-ENEMY: t0
            // Lane V2-VIEWMODEL hook: the view model's pose and placements for this frame, and its muzzle for the shots.
            let view_frame = match &mut view_model {
                Some(vm) => {
                    vm.snapshot(
                        Some(crate::sim::ViewPose { eye, rotation: camera.rotation(), fly: true, bob: Default::default() }),
                        std::time::Duration::from_secs_f64(hands_t0 + FRAME_SECONDS * f64::from(index)),
                    );
                    let f = vm.frame(set.size, crate::camera::FOV_DEG)?;
                    if let Some((fx, _)) = &mut fx {
                        fx.muzzle = f.muzzle.map(|m| m.at);
                    }
                    Some(f)
                }
                None => None,
            };
            // Lane V2-FOLIAGE hook: the wind's clock, FRAME_SECONDS per frame from 0 at each view's first frame.
            renderer.set_time(f64::from(index) * FRAME_SECONDS);
            // Lane V5-SCREENFX hook: the overlays follow the forced vitals; the screen particles at the camera.
            if let Some((fx, vitals)) = &mut screen {
                let aspect = width as f32 / height.max(1) as f32;
                let world = renderer.particles.as_mut().map(|p| &mut p.world);
                let dt = if index > 0 { FRAME_SECONDS as f32 } else { 0.0 };
                renderer.post.overlay = fx.frame(Some(vitals), dt, eye, camera.rotation(), crate::camera::FOV_DEG, aspect, world);
            }
            // Lane V4-PSYSSIM hook: frame 0 is the warm-up's end.
            if let (Some(p), true) = (&mut renderer.particles, index > 0) {
                p.world.step(FRAME_SECONDS as f32);
            }
            // Lane V4-COMBATFX hook: the view's combat events.
            if index == fx_spawn_at
                && let (Some((fx, _)), Some(p)) = (&mut fx, &mut renderer.particles)
            {
                for e in &fx_events {
                    fx.handle(e, &mut p.world, renderer.decals.as_mut().map(|d| &mut d.decals));
                    // Lane V1-CHARMAT hook: a status effect's material look on the pawn nearest its point (within
                    // STATUS_RADIUS uu), from the coordinated effects' parameters.
                    if let crate::particles::combat::CombatEvent::StatusApplied { element, at, .. } = e {
                        match (fx.defs.status_look(*element), pawns.nearest(*at, STATUS_RADIUS)) {
                            (Some((look, _)), Some(i)) => {
                                pawns.set_status(i, look);
                                println!("capture charmat status {}: pawn {i} drawn with {look:?}", element.label());
                            }
                            (None, _) => println!("capture charmat status {}: no status effect read", element.label()),
                            (_, None) => println!("capture charmat status {}: no pawn within {STATUS_RADIUS} uu", element.label()),
                        }
                    }
                }
            }
            renderer.shadows.pawns = pawns.shadow_casters(); // Lane V3-SHADOWS hook: this frame's pawn casters
            // Lane V3-DYNLIGHTS hook: the pawns take the frame's lighting (tracks and run-time lights applied).
            let (frame_lighting, _) = renderer.frame_lighting(&view_proj, eye);
            // Lane V3-LIGHTENV hook: each pawn lit by its own light environment (rebuilt every frame in captures).
            pawns.prepare_lit(&queue, encoder, &view_proj, &frame_lighting, Some((&renderer.dynamic_lights, renderer.clock())))?;
            // Lane V2-VIEWMODEL hook: the view model drawn on the HDR image before the after-scene post entries.
            let mut fg_error = None;
            // Lane V5-DOF hook: the view model's depth, for the depth of field, where it draws this frame.
            renderer.post.foreground = match (&mut view_model, &view_frame) {
                (Some(vm), Some(_)) => Some(vm.post_depth(&device, set.size)),
                _ => None,
            };
            renderer.encode_with_foreground(
                &device,
                &queue,
                encoder,
                target,
                set.size,
                &view_proj,
                eye,
                &mut |pass| pawns.draw(pass),
                &mut |encoder, hdr| {
                    if let (Some(vm), Some(f)) = (&mut view_model, &view_frame)
                        && let Err(e) = vm.encode(&device, &queue, encoder, hdr, set.size, f, &frame_lighting)
                    {
                        fg_error = Some(e);
                    }
                },
            );
            fg_error.map_or(Ok(()), Err)
        };
        for index in 0..set.frames.saturating_sub(1) {
            let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("warm-up") });
            frame(&mut encoder, &scratch_view, index, &mut renderer)?;
            queue.submit([encoder.finish()]);
        }
        let last = set.frames.saturating_sub(1);
        let rgba = crate::anim::arms::capture_with(&device, &queue, FORMAT, set.size, &mut |encoder, target| {
            frame(encoder, target, last, &mut renderer)
        })?;
        if let Some(e) = take_errors(&errors).first() {
            return Err(format!("view {}: the device reported an error: {e}", view.name));
        }
        // Lane V5-CHAIN hook: the post-process settings in effect at this view.
        println!("capture post view {}: {}", view.name, renderer.post.settings_line());
        // Lane V5-GRADE hook: the grade drawn at this view, from the chain's resolution.
        if let Ok(g) = &renderer.grade {
            println!("capture {}", g.view_line(&view.name, &renderer.post));
        }
        // Lane V5-BLOOM hook: the bloom in effect at this view, its threshold and the pixels above it.
        match renderer.bloom.read(&device)? {
            Some(c) => println!("capture bloom view {}: {}", view.name, c.line(width)),
            None => println!("capture bloom view {}: no bloom pass ran", view.name),
        }
        // Lane V5-DOF hook: the depth of field and ambient occlusion at this view, and the pixels each touched.
        let [dof, ao] = renderer.dof.read(&device)?;
        for (name, c) in [("dof", dof), ("ao", ao)] {
            match c {
                Some(c) => println!("capture {name} view {}: {}", view.name, c.summary()),
                None => println!("capture {name} view {}: no pass ran", view.name),
            }
        }
        // Lane V1-ANIM hook: the animated values at this view's last frame.
        println!(
            "capture animated view {}: {}",
            view.name,
            plan.animated.view_line(f64::from(last) * FRAME_SECONDS, &plan.slots)
        );
        // Lane V3-DYNLIGHTS hook: the lights and tracks at this view's last frame.
        let (frame_lighting, _) = renderer.frame_lighting(&view_proj, eye);
        println!(
            "capture dynamic lights view {}: {}",
            view.name,
            renderer.dynamic_lights.view_line(&frame_lighting, &renderer.dynamic_frame)
        );
        // Lane V5-AA hook: the FXAA option at this view and the frames it filtered.
        println!("capture fxaa view {}: {}", view.name, renderer.aa.view_line());
        // Lane V4-FLARES hook: the light shaft source and settings at this view's last frame.
        println!("capture shafts view {}: {}", view.name, renderer.shafts.view_line());
        // Lane V3-LIGHTENV hook: the pawns' light environments at this view's last frame.
        for line in pawns.environment_lines() {
            println!("capture light environment view {}: {line}", view.name);
        }
        // Lane V3-SHADOWS hook: the casters drawn into the dynamic shadow map at this view's last frame, and receivers.
        println!(
            "capture shadows view {}: {}",
            view.name,
            renderer.shadows.view_line(
                &frame_lighting.shadow,
                &format!(
                    "{} world batches and {} blended instances (fs_main, fs_terrain), {} pawn meshes (skin shader)",
                    renderer.draw_calls(),
                    renderer.blended_instances(),
                    renderer.shadows.pawns.len()
                )
            )
        );
        if std::env::var_os("OW_SHADOW_DETAILS").is_some() {
            renderer.shadows.pawn_lines().iter().for_each(|l| println!("capture shadows view {}: {l}", view.name));
        }
        // Lane V5-SCREENFX hook: what the screen overlays did at this view.
        if let Some((fx, _)) = &screen {
            println!("capture screen fx view {}: {}", view.name, fx.frame_line());
        }
        // Lane V4-PSYSSIM hook: the particles at this view.
        if let Some(p) = &renderer.particles {
            println!("capture particles view {}: {}", view.name, p.frame_line());
        }
        // Lane V4-DECALS hook: the decals at this view.
        if let Some(d) = &renderer.decals {
            println!("capture decals view {}: {}", view.name, d.frame_line());
        }
        // Lane V2-VIEWMODEL hook: the view model's census at this view.
        if let Some(vm) = &view_model {
            vm.census_lines().iter().for_each(|l| println!("capture view {}: {l}", view.name));
        }
        // Lane V4-COMBATFX hook: what the view's combat events spawned; the world and decals back as they were.
        if let Some((fx, _)) = &mut fx
            && !fx_events.is_empty()
        {
            fx.census_lines().iter().for_each(|l| println!("capture view {}: {l}", view.name));
            fx.forget();
            if let Some(p) = &mut renderer.particles {
                p.world.systems.truncate(systems_before);
            }
            if let Some(d) = &mut renderer.decals {
                d.decals.clear_spawned();
            }
        }
        // Lane V2-FOLIAGE hook: what the cull distances removed at this view (lane V2-CULL: from the cull groups).
        println!(
            "capture foliage view {}: {} of {} foliage section instances culled by distance",
            view.name,
            renderer.cull.foliage_culled,
            renderer.cull.foliage_instances()
        );
        // Lane V2-CULL hook: placements culled and LODs picked at this view.
        println!("capture cull view {}: {}", view.name, renderer.cull.view_line());
        let png = ow_assets::png::encode(width, height, &rgba).map_err(|e| e.to_string())?;
        let path: PathBuf = args.out.join(format!("{}.png", view.name));
        std::fs::write(&path, &png).map_err(|e| format!("{}: {e}", path.display()))?;
        let r = camera.rotation();
        println!(
            "capture view {}: [{:.0}, {:.0}, {:.0}] pitch {} yaw {}; {} bytes, fnv1a64 {:016x}, {}",
            view.name,
            view.position[0],
            view.position[1],
            view.position[2],
            r.pitch,
            r.yaw,
            png.len(),
            fnv1a64(&png),
            path.display()
        );
        written += 1;
    }
    println!("capture: {written} views written to {}", args.out.display());
    Ok(())
}

/// Lane V2-PAWNS: the map's placed pawns (`crate::anim::pawns::placed`, read from the packages; the capture runs no
/// world), each loaded with its mesh from its package, in the bind pose (the capture is given no AnimSet exports).
// Lane V1-MASTERS hook: pub(crate), so the master census loads the pawns as a capture does.
pub(crate) fn capture_pawns(defs: &mut DefStore, space: &mut ow_object::heap::ObjectSpace, scene: &mut Scene) -> crate::anim::pawns::PawnLayer {
    use crate::anim::pawns;
    let (placed, refused) = pawns::placed::placed_pawns(defs, space, scene);
    let mut loaded = Vec::new();
    let mut not_drawn: Vec<String> = refused.into_iter().map(|r| format!("{r} (transform not read)")).collect();
    for p in &placed {
        let Some(archetype) = &p.archetype else {
            not_drawn.push(format!("{}: its export names no archetype", p.path));
            continue;
        };
        let Some(at) = pawns::world_placement(p.location, p.rotation) else {
            not_drawn.push(format!("{}: its location is not finite", p.path));
            continue;
        };
        match pawns::load_archetype(defs, space, scene, &p.path, archetype, &[], at) {
            Ok(pawn) => loaded.push(pawn),
            Err(e) => not_drawn.push(format!("{}: {e}", p.path)),
        }
    }
    println!("capture pawns: {} placed in the levels' packages (the capture runs no world, so none spawned)", placed.len());
    // Lane R7-ENEMY hook: `OW_CAPTURE_ENEMY` places the test enemy (crate::anim::pawns::enemy).
    let (death, lines) = pawns::enemy::load_capture(defs, space, scene, &mut loaded);
    lines.iter().for_each(|l| println!("{l}"));
    // Lane R3-MENUBG hook: on the front end's map, the primary stand-in's figure.
    if scene.map.eq_ignore_ascii_case("Menumap") {
        let (figure, lines) = crate::menu::scene::load_stand_in(defs, space, scene, &[]);
        lines.iter().for_each(|l| println!("{l}"));
        loaded.extend(figure);
    }
    // Lane R11-SKELPROPS hook: the levels' placed SkeletalMeshActors join the layer (crate::skelprops).
    let (props, _, lines) = crate::skelprops::read_all(defs, space, scene);
    lines.iter().for_each(|l| println!("capture {l}"));
    loaded.extend(props);
    let mut layer = pawns::PawnLayer::new(loaded);
    layer.not_drawn = not_drawn;
    layer.capture_death = death; // Lane R7-ENEMY hook
    layer
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = r#"
# An invented views file.
map = "Test_P"   # trailing comment
width = 320
height = 200
frames = 2

[[view]]
name = "a-one"
position = [10, -20.5, 3e2]
yaw = 90
pitch = -10

[[view]]
name = "b_two"   # "quoted # not a comment" is not used here
position = [0, 0, 0]
look_at = [100, 0, 100]
"#;

    #[test]
    fn a_views_file_reads_its_settings_and_views() {
        let set = parse_views(FILE).unwrap();
        assert_eq!(set.map.as_deref(), Some("Test_P"));
        assert_eq!((set.size, set.frames), ((320, 200), 2));
        assert_eq!(set.views.len(), 2);
        assert_eq!(set.views[0].name, "a-one");
        assert_eq!(set.views[0].position, [10.0, -20.5, 300.0]);
        // 90 degrees is a quarter turn; -10 degrees rounds to -1820 units.
        assert_eq!(set.views[0].rotation, Rotator::new(-1820, 16384, 0));
        // Up 45 degrees along +X.
        assert_eq!(set.views[1].rotation, Rotator::new(8192, 0, 0));
    }

    #[test]
    fn defaults_apply_when_the_top_level_is_empty() {
        let set = parse_views("[[view]]\nname = \"v\"\nposition = [1, 2, 3]\nyaw = 0\n").unwrap();
        assert_eq!((set.map, set.size, set.frames), (None, DEFAULT_SIZE, DEFAULT_FRAMES));
        assert_eq!(set.views[0].rotation, Rotator::new(0, 0, 0));
    }

    #[test]
    fn bad_files_are_refused_with_their_line() {
        let refused = |text: &str, needle: &str| {
            let e = parse_views(text).unwrap_err();
            assert!(e.contains(needle), "{e:?} should mention {needle:?}");
        };
        refused("", "no [[view]]");
        refused("colour = 1\n[[view]]\nname=\"v\"\nposition=[0,0,0]\nyaw=0\n", "unknown key colour");
        refused("[[view]]\nname = \"v\"\nposition = [0, 0]\nyaw = 0\n", "line 3: position");
        refused("[[view]]\nname = \"v\"\nposition = [0, 0, 0]\n", "needs look_at");
        refused("[[view]]\nname = \"v\"\nposition = [0,0,0]\nyaw = 0\nlook_at = [1,0,0]\n", "not both");
        refused("[[view]]\nname = \"v\"\nposition = [0,0,0]\nlook_at = [0,0,0]\n", "own position");
        refused("[[view]]\nname = \"a/b\"\nposition = [0,0,0]\nyaw = 0\n", "name of letters");
        refused("[[view]]\nname = \"v\"\nposition = [0,0,0]\nyaw = 0\n[[view]]\nname = \"v\"\nposition = [0,0,0]\nyaw = 0\n", "given twice");
        refused("width = 0\n[[view]]\nname = \"v\"\nposition = [0,0,0]\nyaw = 0\n", "line 1: width");
        refused("frames = 1.5\n[[view]]\nname = \"v\"\nposition = [0,0,0]\nyaw = 0\n", "frames");
        refused("[table]\n", "only [[view]]");
        refused("map = \"a\\\"b\"\n", "no quotes or escapes");
        refused("[[view]]\nname = \"v\"\nposition = [0,0,1e9]\nyaw = 0\n", "within 1e7");
    }

    #[test]
    fn look_at_turns_toward_each_axis() {
        assert_eq!(look_at([0.0; 3], [0.0, 5.0, 0.0]), Some(Rotator::new(0, 16384, 0)));
        assert_eq!(look_at([0.0; 3], [-5.0, 0.0, 0.0]), Some(Rotator::new(0, 32768, 0)));
        assert_eq!(look_at([0.0; 3], [5.0, 0.0, -5.0]), Some(Rotator::new(-8192, 0, 0)));
        assert_eq!(look_at([1.0; 3], [1.0; 3]), None);
    }

    #[test]
    fn capture_arguments_parse_and_refuse_others() {
        let os = |a: &[&str]| a.iter().map(OsString::from).collect::<Vec<_>>();
        let a = parse_args(&os(&["--game", "G", "--capture", "v.toml", "--view", "x", "--view", "y"])).unwrap();
        assert_eq!(a.game, PathBuf::from("G"));
        assert_eq!(a.views, PathBuf::from("v.toml"));
        assert_eq!(a.out, PathBuf::from(DEFAULT_OUT));
        assert_eq!(a.only, vec!["x".to_string(), "y".to_string()]);
        assert!(parse_args(&os(&["--game", "G", "--capture", "v", "--play"])).is_err());
        assert!(parse_args(&os(&["--capture", "v"])).is_err());
        assert!(parse_args(&os(&["--game", "G", "--capture", "v", "--out", "a", "--out", "b"])).is_err());
    }

    #[test]
    fn the_digest_is_fnv1a_64() {
        // The published FNV-1a 64 test values for "" and "a".
        assert_eq!(fnv1a64(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a64(b"a"), 0xaf63_dc4c_8601_ec8c);
    }

    /// Drawn on an invented scene, offscreen: the same plan captured twice gives the same bytes. Needs an adapter,
    /// so ignored in the ordinary run, as `render::tests` are.
    #[test]
    #[ignore]
    fn an_empty_plan_captures_the_same_bytes_twice() {
        let Ok((device, queue, _, errors)) = headless_device() else { return };
        let plan = DrawPlan::build(&Scene::empty("Test_P", SceneAssets::new(PathBuf::new())));
        let mut none = |_: &str| -> Result<ow_assets::texture::TextureAsset, String> { Err("none".into()) };
        let mut r = SceneRenderer::new(&device, &queue, FORMAT, &plan, Lighting::viewer(), &mut none).unwrap();
        let cam = FlyCamera::at([0.0; 3], Rotator::default());
        let vp = cam.view_projection(64, 32).unwrap();
        let a = r.capture(&device, &queue, (64, 32), &vp, cam.position).unwrap();
        let b = r.capture(&device, &queue, (64, 32), &vp, cam.position).unwrap();
        assert_eq!(a, b);
        assert_eq!(a.len(), 64 * 32 * 4);
        assert!(take_errors(&errors).is_empty());
    }
}
