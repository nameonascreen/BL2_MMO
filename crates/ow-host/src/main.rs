//! `ow-host`: checks the Borderlands 2 install, then (with `--window` or `--frames N`) opens the host window and runs
//! the frame loop; `--walk` runs the scripted Sanctuary walk headless (lane H4); `--play` walks a map in the window
//! and `--play-script` drives it from a script, in the window or headless (lane H4-PLAY); `--headless-probe` prints the GPU adapter without a window. Commands and exit codes in
//! `args.rs` and below.
//!
//! Exit codes: 0 done; 1 refused or failed (no install, a GPU or window error, a `--frames` run closed early, a
//! `--walk` that could not load or did not pass its checks);
//! 2 bad command line; 4 `--headless-probe` found no adapter (no GPU or driver: not a fault of the build).

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::rc::Rc;
use std::time::Instant;

use ow_host::app::{self, Outcome, RunOptions};
use ow_host::args::{self, Command};
use ow_host::gpu;
use ow_host::sim::StubWorld;
use ow_host::stats::millis;

use ow_core::{PackageName, ParityMode};
use ow_defs::DefStore;
use ow_defs::identity::IdentityPolicy;
use ow_host::camera::FlyCamera;
use ow_host::draw::DrawPlan;
use ow_host::lighting::SceneLights;
use ow_host::lightmap::SceneLighting;
use ow_host::material::{Blend, MaterialLibrary};
use ow_host::render::{DrawReport, Lighting, SceneDrawer};
use ow_host::scene::{Scene, SceneAssets};

/// How far above a player start the camera starts, uu (`tools/prepare_level.py` raises its camera by 100).
const EYE_HEIGHT: f32 = 100.0;
use std::time::Duration;

fn main() -> ExitCode {
    let mut raw: Vec<_> = std::env::args_os().skip(1).collect();
    // BL2_MMO fork (decision 2026-12-13-20): no arguments (a double-click) starts the game as Borderlands 2 does:
    // the startup movies, then the title screens (ow_host::launch). A failure waits for Enter so it can be read.
    // BL2_MMO fork (decision 2026-12-14-08): started by Steam in front of the original game (the game's Launch
    // Options set to `"<this exe>" %command%`): the first argument is the original Borderlands2.exe. Ask which to
    // play, as a game with several launch options does; the original is started as Steam would have, and waited for.
    if let Some(code) = ow_host::launch::steam_front(&raw) {
        return code;
    }
    let double_click = raw.is_empty();
    if double_click {
        match ow_host::launch::default_args() {
            // Decision 2026-12-13-22: the game runs as a child of this window with its output in
            // `Borderlands2-log.txt` next to the exe (ow_host::launch::run_logged).
            Ok(args) if std::env::var_os(ow_host::launch::CHILD_ENV).is_none() => {
                return match ow_host::launch::run_logged(&args) {
                    Ok(0) => ExitCode::SUCCESS,
                    Ok(code) => {
                        eprintln!("The game stopped with an error (code {code}); the end of the log is above.");
                        wait_for_enter();
                        ExitCode::from(u8::try_from(code).unwrap_or(1))
                    }
                    Err(e) => {
                        eprintln!("{e}");
                        wait_for_enter();
                        ExitCode::from(2)
                    }
                };
            }
            Ok(args) => raw = args,
            Err(reason) => {
                eprintln!("{reason}");
                wait_for_enter();
                return ExitCode::from(2);
            }
        }
    }
    let code = run_command(&raw);
    if double_click && code != ExitCode::SUCCESS {
        eprintln!("The game stopped with an error (above).");
        wait_for_enter();
    }
    code
}

/// Keeps a double-clicked console window open until Enter.
fn wait_for_enter() {
    eprintln!("Press Enter to close.");
    let mut line = String::new();
    let _ = std::io::stdin().read_line(&mut line);
}

fn run_command(raw: &[std::ffi::OsString]) -> ExitCode {
    let command = match args::parse(raw) {
        Ok(command) => command,
        Err(reason) => {
            eprintln!("ow-host: {reason}\n{}", args::USAGE);
            return ExitCode::from(2);
        }
    };
    match command {
        Command::HeadlessProbe => probe(),
        Command::Check { game } => match check(&game) {
            Ok(()) => {
                println!("Install check only; add --window or --frames N to open the host window.");
                ExitCode::SUCCESS
            }
            Err(code) => code,
        },
        Command::Walk { game } => match check(&game) {
            Ok(()) => walk(&game),
            Err(code) => code,
        },
        Command::Scene { game, map, frames, vsync, time_limit, size, screenshot } => match check(&game) {
            Ok(()) => scene_window(
                &game,
                &map,
                RunOptions { frames, vsync, time_limit: time_limit.map(|s| Duration::from_secs(u64::from(s))) },
                size,
                screenshot,
            ),
            Err(code) => code,
        },
        Command::Play { game, map, script, vsync, size, screenshot, weapon, loadout, grenade, arms, pawns, world, world_pawns } => {
            // BL2_MMO fork (decision 2026-12-13-22, maintainer's ruling): the game does not start without the FFmpeg
            // libraries its movies play through. Scripted runs (tests, screenshots), which play no movies, are exempt.
            if script.is_none()
                && let Err(e) = ow_host::bink::ffmpeg()
            {
                eprintln!(
                    "The game needs FFmpeg's libraries for its movies, and they did not load: {e}\n\
                     Put the five DLLs from an LGPL shared FFmpeg 8.1 or 7.1 build (avutil, swresample, swscale, avcodec, \
                     avformat; for example BtbN's ffmpeg-n8.1-latest-win64-lgpl-shared-8.1.zip, its bin folder) next to \
                     this program, or set OW_FFMPEG_DIR to their folder."
                );
                return ExitCode::from(3);
            }
            // BL2_MMO fork (decision 2026-12-14-08): the original starts only through Steam (as app 49520); the host
            // initialises Steam before its window, and a windowed game does not start without it. Scripted runs are
            // exempt. Steam in offline mode initialises and plays offline.
            if script.is_none() && ow_host::steam::client().is_none() {
                eprintln!(
                    "Borderlands 2 needs Steam: start Steam, sign in with the account that owns Borderlands 2, and put \
                     steam_api64.dll (the Steamworks SDK's redistributable, win64) next to this program or set \
                     OW_STEAM_DIR to its folder."
                );
                return ExitCode::from(4);
            }
            ow_host::grenade::set_file(grenade); // Lane R5-MELEE-GRENADE hook
            match check(&game) {
                Ok(()) => play(
                    &game,
                    &map,
                    script.as_deref(),
                    (&weapon, loadout.as_deref()), // Lane R4-LOADOUT
                    world,
                    Some(PlayWindow { vsync, size, screenshot, arms, pawns, world_pawns }),
                ),
                Err(code) => code,
            }
        }
        Command::PlayHeadless { game, map, script, weapon, loadout, grenade, world } => match check(&game) {
            Ok(()) => {
                ow_host::grenade::set_file(grenade); // Lane R5-MELEE-GRENADE hook
                play(&game, &map, Some(&script), (&weapon, loadout.as_deref()), world, None) // Lane R4-LOADOUT
            }
            Err(code) => code,
        },
        Command::Window { game, frames, vsync, time_limit } => match check(&game) {
            Ok(()) => window(RunOptions {
                frames,
                vsync,
                time_limit: time_limit.map(|s| Duration::from_secs(u64::from(s))),
            }),
            Err(code) => code,
        },
        // Hook (lane V0-VIEWS): the headless capture of named viewpoints.
        Command::Capture(capture) => match check(&capture.game) {
            Ok(()) => ow_host::capture::run(&capture),
            Err(code) => code,
        },
        // Hook (lane V0-TEXFMT): the texture census.
        Command::TextureCensus(census) => match check(&census.game) {
            Ok(()) => ow_host::texture_census::run(&census),
            Err(code) => code,
        },
        // Hook (lane V4-PSYSREAD): the particle census and dump.
        Command::Particles(p) => match check(&p.game) {
            Ok(()) => ow_host::particle_census::run(&p),
            Err(code) => code,
        },
        // Hook (lane V4-DECALS): the placed decal census.
        Command::DecalCensus(d) => match check(&d.game) {
            Ok(()) => ow_host::decals::run(&d),
            Err(code) => code,
        },
        // Lane V2-TERRAINHOLES hook: the terrain census.
        Command::TerrainCensus(d) => match check(&d.game) {
            Ok(()) => ow_host::terrain::holes::run(&d),
            Err(code) => code,
        },
        // Lane V2-WATER hook: the water census.
        Command::WaterCensus(d) => match check(&d.game) {
            Ok(()) => ow_host::water::run(&d),
            Err(code) => code,
        },
        // Hook (lane V1-WEAPMAT): the weapon material census.
        Command::WeaponMaterialCensus(w) => match check(&w.game) {
            Ok(()) => ow_host::weapon::material::run(&w),
            Err(code) => code,
        },
        // Hook (lane V1-MASTERS): the master material census.
        Command::MastersCensus(m) => match check(&m.game) {
            Ok(()) => ow_host::material::masters::run(&m),
            Err(code) => code,
        },
        // Hook (lane R11-SKELPROPS): the skeletal mesh actor census.
        Command::SkelPropsCensus(s) => match check(&s.game) {
            Ok(()) => ow_host::skelprops::run(&s),
            Err(code) => code,
        },
        // Hook (lane V3-DYNLIGHTS): the light census.
        Command::LightsCensus(l) => match check(&l.game) {
            Ok(()) => ow_host::lighting::dynamic::run(&l),
            Err(code) => code,
        },
        // Hook (lane V3-SHADOWS): the dynamic shadow census.
        Command::ShadowsCensus(s) => match check(&s.game) {
            Ok(()) => ow_host::lighting::shadows::run(&s),
            Err(code) => code,
        },
        // Hook (lane V5-SCREENFX): the screen overlay census.
        Command::ScreenCensus(s) => match check(&s.game) {
            Ok(()) => ow_host::post::screen::run(&s),
            Err(code) => code,
        },
        // Lane V6-AUDIT hook: the walkable audit.
        Command::WalkAudit(a) => match check(&a.game) {
            Ok(()) => ow_host::nav::audit::run(&a),
            Err(code) => code,
        },
        // Lane R2-UPSTREAM: the Wwise cue catalog census.
        Command::AudioCensus(a) => match check(&a.game) {
            Ok(()) => ow_host::audio::census::run(&a),
            Err(code) => code,
        },
        _ => ExitCode::from(2),
    }
}

fn check(game: &std::path::Path) -> Result<(), ExitCode> {
    match ow_host::find_install(game) {
        Ok(install) => {
            println!("Borderlands 2 install found: {}", install.cooked.display());
            Ok(())
        }
        Err(e) => {
            eprintln!("ow-host refuses to start: {e}. The original game must be installed (AGENTS.md rule 11).");
            Err(ExitCode::from(1))
        }
    }
}

fn walk(game: &std::path::Path) -> ExitCode {
    let install = match ow_host::find_install(game) {
        Ok(install) => install,
        Err(e) => {
            eprintln!("ow-host --walk: {e}");
            return ExitCode::from(1);
        }
    };
    match ow_host::movement::sanctuary::run(&install.cooked) {
        Ok(run) => {
            print!("{}", run.text);
            if run.passed { ExitCode::SUCCESS } else { ExitCode::from(1) }
        }
        Err(e) => {
            eprintln!("ow-host --walk: {e}");
            ExitCode::from(1)
        }
    }
}

fn probe() -> ExitCode {
    match gpu::headless_probe() {
        Ok(adapter) => {
            println!("adapter: {}", adapter.name);
            println!("backend: {}", adapter.backend);
            println!("device type: {}", adapter.device_type);
            println!("driver: {}", adapter.driver);
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("ow-host --headless-probe: {e}");
            ExitCode::from(4)
        }
    }
}

/// `--map`: loads the scene, builds its draw plan and runs the window with it (lane H2).
fn scene_window(
    game: &Path,
    map: &str,
    options: RunOptions,
    size: Option<(u32, u32)>,
    screenshot: Option<PathBuf>,
) -> ExitCode {
    let Ok(install) = ow_host::find_install(game) else {
        return ExitCode::from(1);
    };
    let (map, map_file) = &match ow_host::movement::sanctuary::resolve_map(&install.cooked, map) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("ow-host: {e}");
            return ExitCode::from(1);
        }
    };
    let Ok(name) = PackageName::parse(map) else {
        eprintln!("ow-host: {map:?} is not a package name");
        return ExitCode::from(2);
    };
    let started = Instant::now();
    // The host runs no parity stand-in: the scene is read in ParityMode::Off.
    let mut defs = match DefStore::open(install.cooked.clone(), IdentityPolicy::FirstInScanOrder, ParityMode::Off) {
        Ok(defs) => defs,
        Err(e) => {
            eprintln!("ow-host: {e}");
            return ExitCode::from(1);
        }
    };
    let mut space = ow_object::heap::ObjectSpace::new();
    let assets = SceneAssets::new(install.cooked.clone());
    let scene = match Scene::load_at(&mut defs, &mut space, &assets, &name, map_file.as_deref()) {
        Ok(scene) => scene,
        Err(e) => {
            eprintln!("ow-host: loading {map}: {e}");
            return ExitCode::from(1);
        }
    };
    let loaded = started.elapsed();
    // Lane H8: the materials' and lights' reads, then the plan with them; the named-only plan for the counts before.
    let library = MaterialLibrary::read(&mut defs, &mut space, &scene);
    let lights = SceneLights::read(&mut defs, &mut space, &scene);
    let baked = SceneLighting::read(&defs, &scene, lights.sun.as_ref().and_then(|s| s.light_guid));
    let materials_read = started.elapsed();
    let before = DrawPlan::build(&scene).stats;
    // Lane V2-MOVERS hook: the start visibility (level visibility, Toggle Hidden at load).
    let start = ow_host::draw::movers::read_start_visibility(&install.cooked, &scene);
    let visibility = ow_host::draw::movers::Visibility::new(start, false);
    let plan = DrawPlan::build_visible(&scene, Some(&library), Some(&baked), Some(&visibility));
    for line in plan.movers.lines.iter().chain([&plan.movers.summary()]) {
        println!("{line}");
    }
    let planned = started.elapsed();
    let s = plan.stats;
    println!(
        "materials and lights read in {} ms: {} materials, {} textures only cooked lists name",
        millis(materials_read - loaded),
        library.materials.len(),
        library.textures.len()
    );
    let mut lighting = Lighting::from_scene(&lights);
    // Lane V3-FOG hook: the levels' fog (ow_host::fog), its census printed.
    let fog = ow_host::fog::SceneFog::read(&mut defs, &mut space, &scene);
    for line in fog.census() {
        println!("{line}");
    }
    lighting.fog = fog.uniform().0;
    match &lights.sun {
        Some(sun) => println!(
            "sun {}:{}, brightness {}, toward {:?}; sky light {}; exposure {}",
            sun.level,
            sun.path,
            sun.brightness,
            sun.toward(),
            lights.sky.as_ref().map_or("none".to_string(), |k| format!("{}:{}", k.level, k.path)),
            lighting.exposure
        ),
        None => println!("no directional light: the viewer's constant light"),
    }
    let l = &lights.lightmaps;
    println!(
        "lightmap exports: {} LightMapTexture2D, {} ShadowMap2D, {} ShadowMap1D; the lighting texture reader on the \
         first: {}",
        l.light_map_textures,
        l.shadow_maps_2d,
        l.shadow_maps_1d,
        match &l.decodable {
            Some(Ok(())) => "decoded".to_string(),
            Some(Err(e)) => e.clone(),
            None => "none to try".to_string(),
        }
    );
    let c = &baked.census;
    println!(
        "baked lighting: {} components read, {} refused; {} texture light maps, {} per-vertex, {} none; {} shadowed \
         ({} second sun shadow maps and {} other lights' not used); {} lighting textures; {} shadow vertex buffers \
         and {} override colour streams not read; {} meshes whose light-map UV set did not read",
        c.parsed,
        c.refused,
        c.texture_light_maps,
        c.vertex_light_maps,
        c.no_light_map,
        c.shadowed,
        c.second_sun_shadow_maps,
        c.other_shadow_maps,
        baked.textures.len(),
        c.shadow_vertex_buffers,
        c.override_colors,
        c.uv_set_unread
    );
    for e in baked.errors.iter().take(5) {
        println!("  refused: {e}");
    }
    println!(
        "lit placements: {} by a texture light map, {} per vertex, {} shadowed; not applied: {} light maps and {} \
         shadow maps without the light-map UVs, {} with a vertex count mismatch; {} with a third coefficient not \
         bound; {} lighting slots",
        s.lit_texture,
        s.lit_vertex,
        s.shadowed,
        s.lightmap_no_uvs,
        s.shadow_no_uvs,
        s.lightmap_vertex_mismatch,
        s.third_coefficient,
        plan.lightings.len()
    );
    println!("scene {map}: {} levels, {} placements, loaded in {} ms", scene.levels.len(), s.placements, millis(loaded));
    println!(
        "draw plan in {} ms: {} drawn, {} hidden, {} without a decoded mesh, {} refused transforms, {} mirrored",
        millis(planned - materials_read),
        s.drawn,
        s.hidden,
        s.no_mesh,
        s.bad_transform,
        s.mirrored
    );
    println!(
        "{} meshes, {} material slots, {} batches, {} section instances ({} empty sections skipped)",
        plan.meshes.len(),
        plan.slots.len(),
        plan.batches.len(),
        s.instances,
        s.empty_sections
    );
    println!(
        "untextured section instances before (named diffuse only): {} with no material, {} with a material not in \
         the scene, {} whose material names no diffuse",
        before.untextured_no_material, before.untextured_unknown_material, before.untextured_no_diffuse
    );
    println!(
        "untextured section instances after: {} with no material, {} with a material not in the scene, {} with no \
         diffuse; {} textured by a fallback rule, {} by a constant colour",
        s.untextured_no_material,
        s.untextured_unknown_material,
        s.untextured_no_diffuse,
        s.fallback_textured,
        s.constant_coloured
    );
    println!(
        "section instances by blend: {} opaque, {} masked, {} translucent, {} additive, {} modulate, {} sky",
        s.blend_count(Blend::Opaque),
        s.blend_count(Blend::Masked),
        s.blend_count(Blend::Translucent),
        s.blend_count(Blend::Additive),
        s.blend_count(Blend::Modulate),
        s.sky_instances
    );
    println!(
        "blended (translucent, additive, modulate) section instances not drawn: {} with no diffuse",
        s.blended_skipped
    );
    let start = scene.player_starts.values().next();
    let camera = match start {
        Some(p) => {
            let [x, y, z] = p.pose.location;
            FlyCamera::at([x, y, z + EYE_HEIGHT], p.pose.rotation)
        }
        None => FlyCamera::at([0.0; 3], Default::default()),
    };
    match start {
        Some(p) => println!("camera at player start {} (+{} uu)", p.path, EYE_HEIGHT),
        None => println!("no player start: camera at the origin"),
    }
    // The texture source owns the scene and the store, and decodes one texture at a time while the renderer uploads.
    // R8-UPRENDER: block-compressed textures kept for the renderer's BC upload.
    let source = Box::new(move |path: &str| ow_host::level_load::texture_or_lighting_blocks(&defs, &scene, &library, &baked, path));
    let report = Rc::new(RefCell::new(DrawReport::default()));
    let drawer = SceneDrawer::new(
        plan,
        lighting,
        source,
        camera,
        size,
        screenshot.clone().map(|path| (u64::from(args::SCREENSHOT_FRAME), path)),
        Rc::clone(&report),
    );
    let code = window_with(options, Some(Box::new(drawer)));
    let r = report.borrow();
    let u = r.upload;
    println!(
        "upload in {} ms: {} meshes ({} vertex and {} index bytes), {} instance bytes, {} textures ({} bytes), \
         {} candidate textures failed, {} materials on a later candidate, {} materials grey; {} lighting slots \
         ({} with a lighting texture that failed), {} per-vertex light bytes; {} instanced draws per frame",
        millis(r.upload_time),
        u.meshes,
        u.vertex_bytes,
        u.index_bytes,
        u.instance_bytes,
        u.textures,
        u.texture_bytes,
        u.textures_failed,
        u.fallbacks,
        u.grey_materials,
        u.lightings,
        u.lighting_failed,
        u.vertex_light_bytes,
        r.draw_calls
    );
    // Lane V0-COLOUR hook: the uploaded textures by decode space.
    println!("colour: {}", u.colour);
    println!(
        "blended slots not drawn: {} translucent whose diffuse has no alpha below 255, {} whose candidates all \
         failed ({} section instances); {} blended instances drawn one by one",
        u.translucent_without_alpha, u.blended_undecoded, u.skipped_instances, r.blended_instances
    );
    if let Some((w, h)) = r.size {
        println!("drawable size {w}x{h}");
    }
    if let (Some(median), Some(p95)) = (r.quantile(0.5), r.quantile(0.95)) {
        println!(
            "frame time over {} intervals (nearest rank): median {} ms, p95 {} ms",
            r.intervals.len(),
            millis(median),
            millis(p95)
        );
    }
    // A screenshot asked for and not written fails the run, whatever the window did.
    let shot_failed = match (&screenshot, &r.screenshot) {
        (_, Some(Ok(path))) => {
            println!("screenshot: {}", path.display());
            false
        }
        (_, Some(Err(e))) => {
            eprintln!("ow-host: screenshot failed: {e}");
            true
        }
        (Some(_), None) => {
            eprintln!("ow-host: no screenshot: the run ended before frame {}", args::SCREENSHOT_FRAME);
            true
        }
        (None, None) => false,
    };
    if shot_failed { ExitCode::from(1) } else { code }
}

/// The window part of a `--play` run.
struct PlayWindow {
    vsync: bool,
    size: Option<(u32, u32)>,
    screenshot: Option<PathBuf>,
    /// The UModel export folder of the first-person arms (lane H6-SKIN).
    arms: Option<PathBuf>,
    /// Third-person pawns (lane H-PAWNS).
    pawns: Vec<args::PawnArg>,
    /// UModel export folders for the loaded world's pawns (lane H-WORLD).
    world_pawns: Vec<PathBuf>,
}

/// `--play` (with `window`) or a headless `--play-script` (lane H4-PLAY), on the map loaded as a world unless
/// `on_world` is off (lane H-WORLD). Lane R6-TRAVEL: the level itself loads through `ow_host::level_load` (shared with
/// a travel's); what the player carries (the weapons, melee and grenades, the script) is built here once.
fn play(
    game: &Path,
    map: &str,
    script: Option<&Path>,
    weapons: (&[PathBuf], Option<&Path>), // Lane R4-LOADOUT: the `--weapon` files and the loadout file
    on_world: bool,
    window: Option<PlayWindow>,
) -> ExitCode {
    use ow_host::level_load::{self, LevelHost, LevelSpec, WeaponSetup, WindowParts};
    use ow_host::play::{self, InputCollector, PlayWorld};
    let Ok(install) = ow_host::find_install(game) else {
        return ExitCode::from(1);
    };
    // BL2_MMO fork (decision 2026-12-12-01): the map's world starts building now, alongside the loadout below.
    if on_world {
        level_load::prestart_world(&install.cooked, map);
    }
    // Lane V7-OPTIONS: the host's own settings file (ow_host::settings): every window run; a headless run only when
    // its folder is named, so scripted runs keep their own defaults.
    if window.is_some() || std::env::var_os(ow_host::settings::DIR_ENV).is_some() {
        for line in ow_host::settings::load_at_startup() {
            println!("{line}");
        }
    }
    let script = match script {
        Some(path) => match std::fs::read_to_string(path)
            .map_err(|e| e.to_string())
            .and_then(|text| ow_host::movement::walk::parse_script(&text))
        {
            Ok(script) => Some(script),
            Err(e) => {
                eprintln!("ow-host: the play script {}: {e}", path.display());
                return ExitCode::from(2);
            }
        },
        None => None,
    };
    // The held weapon (lane H4-WEAPON): the file's, evaluated through ow-items, or the equipped one (NotYet).
    // Lane V4-COMBATFX hook: what the combat effects read (the weapon file's definition and parts, or
    // `OW_COMBAT_WEAPON`; a shield from `OW_COMBAT_SHIELD`).
    let mut setup = WeaponSetup {
        combat: ow_host::particles::combat::Sources {
            weapon: std::env::var("OW_COMBAT_WEAPON").ok(),
            parts: Vec::new(),
            shield: std::env::var("OW_COMBAT_SHIELD").ok(),
        },
        ..WeaponSetup::default()
    };
    // Lane R4-LOADOUT hook: the weapons (each `--weapon` file, then the loadout file's) go into quick slots, each
    // evaluated as the single weapon was, with the player's ammo pools (ow_host::loadout). The held one's parts feed
    // the combat effects and its view model is drawn; the other slots' view models are preloaded with the level.
    let entries = match ow_host::loadout::entries(weapons.0, weapons.1) {
        Ok(e) => e,
        Err(e) => {
            eprintln!("ow-host: {e}");
            return ExitCode::from(2);
        }
    };
    // BL2_MMO fork (decision 2026-12-14-11): with no weapon files, the save's own weapons (ow_host::loadout::save_entries).
    let entries = if entries.is_empty() {
        let (e, lines) = ow_host::loadout::save_entries(&install.cooked);
        lines.iter().for_each(|l| println!("{l}"));
        e
    } else {
        entries
    };
    let built = if entries.is_empty() {
        let not_yet = ow_host::weapon::equipped_weapon();
        println!("weapon: {not_yet}");
        None
    } else {
        let started = Instant::now();
        match ow_host::loadout::build(&install.cooked, &entries) {
            Ok(b) => {
                b.lines.iter().for_each(|l| println!("{l}"));
                println!("loadout built in {} ms", millis(started.elapsed()));
                let inventory = b.inventory(); // Lane R8-UPINV hook: the inventory's items
                inventory.lines().iter().for_each(|l| println!("{l}"));
                ow_host::inventory::model::publish(inventory);
                // Lane R10-INVENTORY hook: the loadout file's gear lines (ow_host::inventory::gear).
                if let Some(path) = weapons.1 {
                    match ow_host::inventory::gear::read_gear(path) {
                        Ok(g) => {
                            println!("inventory (R10-INVENTORY) gear: {} item(s) from the loadout file", g.len());
                            ow_host::inventory::gear::publish(g);
                        }
                        Err(e) => println!("inventory (R10-INVENTORY) gear not read: {e}"),
                    }
                } else {
                    // BL2_MMO fork (decision 2026-12-14-12): with no loadout file, the save's own gear.
                    let (g, lines) = ow_host::inventory::gear::save_gear(&install.cooked);
                    lines.iter().for_each(|l| println!("{l}"));
                    if !g.is_empty() {
                        ow_host::inventory::gear::publish(g);
                    }
                }
                Some(b)
            }
            Err(e) => {
                eprintln!("ow-host: the loadout: {e}");
                return ExitCode::from(1);
            }
        }
    };
    if let Some(spec) = built.as_ref().and_then(|b| b.held_spec()) {
        if setup.combat.weapon.is_none() {
            setup.combat.weapon = Some(spec.definition.clone()); // Lane V4-COMBATFX hook
            setup.combat.parts = spec.parts.clone();
        }
        setup.manufacturer = spec.manufacturer.clone();
    }
    let loadout = match built {
        Some(b) => {
            setup.slot_specs = b.view_specs(); // Lane R9-INVENTORY: the backpack's weapons get view models too
            b.loadout
        }
        None => None,
    };
    setup.held_slot = loadout.as_ref().map_or(0, |l| l.held_id()); // Lane R9-INVENTORY: the view model's id
    // Lane R5-MELEE-GRENADE hook: melee for the held weapon's hold, and the grenade (`--grenade`, else the stock mod).
    let actions_read = {
        let started = Instant::now();
        let grenade_file = ow_host::grenade::file();
        let read = ow_host::melee::read_actions(&install.cooked, setup.combat.weapon.as_deref(), grenade_file.as_deref());
        read.lines.iter().for_each(|l| println!("{l}"));
        println!("actions read in {} ms", millis(started.elapsed()));
        read
    };
    let gun = ow_host::weapon::Gun::new(Err(ow_host::weapon::equipped_weapon()));
    let parts = window.as_ref().map(|w| WindowParts {
        size: w.size,
        screenshot: w.screenshot.clone(),
        arms: w.arms.clone(),
        pawns: w.pawns.clone(),
        world_pawns: w.world_pawns.clone(),
    });
    let spec = LevelSpec { cooked: install.cooked.clone(), map: map.to_string(), on_world, window: parts, weapons: setup, arrival: false };
    let level = match level_load::load(&spec) {
        Ok((parts, textures)) => level_load::assemble(parts, textures),
        Err(e) => {
            eprintln!("ow-host: {}", e.message);
            return ExitCode::from(e.code);
        }
    };
    let Some(window) = window else {
        let Some(script) = script else { return ExitCode::from(2) };
        let started = Instant::now();
        // Lane R6-TRAVEL: with `OW_TRAVEL_HEADLESS=1` a travel loads the destination in this process.
        let run = if level_load::headless_travel() {
            let stats = std::rc::Rc::clone(&level.stats);
            let mut sim = PlayWorld::new(level.collision, level.mover, Some(script), std::rc::Rc::clone(&stats));
            sim = match loadout {
                Some(l) => sim.with_loadout(l, level.labels, false),
                None => sim.with_gun(gun, level.labels, false),
            };
            sim = sim.with_action_skill(level.action_skill).with_actions(actions_read).with_in_process_travel(&level.map);
            if let Some((w, pawns)) = level.world {
                sim = sim.with_world(w, pawns);
            }
            level_load::run_headless(sim, stats, &spec).map_err(|e| e.to_string())
        } else {
            ow_host::melee::set_pending(actions_read); // Lane R5-MELEE-GRENADE hook
            // Lane R4-LOADOUT hook: with a loadout, its held weapon is the gun. Lane R5-PHASELOCK: with the action skill.
            play::run_headless_skill(level.collision, level.mover, script, &play::HEADLESS_FRAMES, gun, loadout, level.labels, level.world, level.action_skill)
                .map_err(|e| e.to_string())
        };
        return match run {
            Ok(stats) => {
                print!("{}", play::stats_text(&stats));
                println!("headless play in {} ms", millis(started.elapsed()));
                if stats.finished { ExitCode::SUCCESS } else { ExitCode::from(1) }
            }
            Err(e) => {
                eprintln!("ow-host: {e}");
                ExitCode::from(1)
            }
        };
    };
    let scripted = script.is_some();
    let level_load::Level { map: loaded_map, collision, mover, labels, world, doors, level_collision, action_skill, drawer, stats, draw } = level;
    let Some(drawer) = drawer else { return ExitCode::from(1) };
    // Lane R2-UPSTREAM (upstream A3): the Wwise audio router; headless (no output device opened) for a scripted run.
    let audio = if scripted {
        ow_host::audio::cues::PlayAudioBridge::new_headless(Some(&install.cooked), 48_000, &loaded_map)
    } else {
        ow_host::audio::cues::PlayAudioBridge::new(&install.cooked, &loaded_map)
    };
    let audio_stats = audio.stats();
    let audio_weapon = spec.weapons.combat.weapon.as_deref().and_then(ow_host::audio::cues::WeaponAudioHud::from_definition);
    println!(
        "audio: {} ({} cues resolved, {} clips prewarmed, ambience {}, weapon routing {})",
        if scripted { "headless (scripted)" } else if audio_stats.has_output_device { "live output" } else { "silent (no output device)" },
        audio_stats.resolved_cues,
        audio_stats.prewarmed_clips,
        if audio_stats.ambience_active { "on" } else { "off" },
        audio_weapon.as_ref().map_or("pistol (default)", |w| w.weapon_family.label()),
    );
    let drawer = drawer.with_audio(audio, audio_weapon);
    // BL2_MMO fork (decision 2026-12-12-15): dialog lines start once the bridge plays them (live output, or
    // `OW_DIALOG_AUDIO=1` to drive the silent mixer in a test run); without it a line ends at once, the dialog port's
    // rule for a Talk with no audio device.
    if audio_stats.has_output_device || std::env::var_os("OW_DIALOG_AUDIO").is_some() {
        ow_host::world::dialog::enable_audio();
    }
    let mut sim = PlayWorld::new(collision, mover, script, std::rc::Rc::clone(&stats));
    sim = match loadout {
        Some(l) => sim.with_loadout(l, labels, !scripted), // Lane R4-LOADOUT hook
        None => sim.with_gun(gun, labels, !scripted),
    };
    sim = sim.with_action_skill(action_skill); // Lane R5-PHASELOCK hook
    sim = sim.with_actions(actions_read); // Lane R5-MELEE-GRENADE hook
    if let Some((mut link, pawns)) = world {
        // BL2_MMO fork: the window's world ticks pipelined (the world thread ticks while this thread draws; frames
        // are one tick behind). Headless runs keep the strict request/reply.
        link.set_pipelined(true);
        sim = sim.with_world(link, pawns);
    }
    if let Some(doors) = doors {
        println!("{}", doors.summary()); // Lane R2-UPSTREAM
        sim = sim.with_doors(doors);
    }
    if let Some(levels) = level_collision {
        sim = sim.with_level_collision(levels); // Lane R2-UPSTREAM
    }
    // Lane R6-TRAVEL: a travel changes level in this window (ow_host::level_load::LevelHost).
    sim = sim.with_in_process_travel(&loaded_map);
    let host = LevelHost::new(sim, drawer, stats, draw, spec.clone());
    // BL2_MMO fork (decision 2026-12-12-13): the install's startup movies (not in a scripted run, nor with
    // OW_NO_STARTUP_MOVIES), then OW_PLAY_MOVIE's (a name in the install's Movies folder, for trying one by hand).
    if !scripted && std::env::var_os("OW_NO_STARTUP_MOVIES").is_none() {
        let names = ow_host::bink::startup_movies(&install.cooked);
        println!("movies: startup movies from the install's config: {}", if names.is_empty() { "none".to_string() } else { names.join(", ") });
        for n in &names {
            ow_host::bink::request(n);
        }
    }
    if let Some(n) = std::env::var_os("OW_PLAY_MOVIE") {
        ow_host::bink::request(&n.to_string_lossy());
    }
    let options = RunOptions { frames: None, vsync: window.vsync && ow_host::settings::loaded_vsync(), time_limit: None }; // V7-OPTIONS
    let code = match app::run_play(options, host.simulation(), Some(Box::new(host.drawer())), InputCollector::new(!scripted)) {
        Ok(report) => print_run(&report, options),
        Err(e) => {
            eprintln!("ow-host: {e}");
            ExitCode::from(1)
        }
    };
    // After a travel these are the destination level's.
    let (stats, draw, travels) = host.current();
    if travels > 0 {
        println!("travels in this process: {travels} (pid {})", std::process::id());
    }
    let d = draw.borrow();
    let u = d.draw.upload;
    println!(
        "upload in {} ms, {} instanced draws per frame; {} textures, {} failed; {} lighting slots ({} with a lighting \
         texture that failed), {} per-vertex light bytes",
        millis(d.draw.upload_time),
        d.draw.draw_calls,
        u.textures,
        u.textures_failed,
        u.lightings,
        u.lighting_failed,
        u.vertex_light_bytes
    );
    // Lane V0-COLOUR hook: the uploaded textures by decode space.
    println!("colour: {}", u.colour);
    if let (Some(median), Some(p95), Some(max)) = (d.draw.quantile(0.5), d.draw.quantile(0.95), d.draw.quantile(1.0)) {
        println!(
            "frame time over {} intervals (nearest rank): median {} ms, p95 {} ms, max {} ms",
            d.draw.intervals.len(),
            millis(median),
            millis(p95),
            millis(max)
        );
    }
    let mut failed = false;
    for (what, shot) in [("start", &d.start_shot), ("end", &d.end_shot)] {
        match (shot, &window.screenshot) {
            (Some(Ok(path)), _) => println!("screenshot {what}: {}", path.display()),
            (Some(Err(e)), _) => {
                eprintln!("ow-host: the {what} screenshot failed: {e}");
                failed = true;
            }
            (None, Some(_)) if what == "start" || scripted => {
                eprintln!("ow-host: no {what} screenshot was taken");
                failed = true;
            }
            _ => {}
        }
    }
    if let Some(a) = d.audio {
        println!(
            "audio: {} cues resolved, {} clips prewarmed, {} cue triggers queued a voice", // Lane R2-UPSTREAM
            a.resolved_cues, a.prewarmed_clips, a.total_triggered
        );
    }
    let s = stats.borrow();
    print!("{}", play::stats_text(&s));
    // A scripted run passes only when its script ran to the end.
    if scripted && !s.finished {
        eprintln!("ow-host: the play script did not finish");
        failed = true;
    }
    if failed { ExitCode::from(1) } else { code }
}

fn window(options: RunOptions) -> ExitCode {
    window_with(options, None)
}

fn window_with(options: RunOptions, drawer: Option<Box<dyn ow_host::render::Drawer>>) -> ExitCode {
    match app::run_with(options, StubWorld::new(), drawer) {
        Ok(report) => print_run(&report, options),
        Err(e) => {
            eprintln!("ow-host: {e}");
            ExitCode::from(1)
        }
    }
}

/// Prints a window run's report and gives its exit code.
fn print_run(report: &app::RunReport, options: RunOptions) -> ExitCode {
    if let Some(adapter) = &report.adapter {
        println!(
            "adapter: {} ({}), backend: {}, driver: {}",
            adapter.name, adapter.device_type, adapter.backend, adapter.driver
        );
    }
    if let Some(mode) = &report.present_mode {
        println!("present mode: {mode}"); // BL2_MMO fork: concrete without vsync (`gpu.rs`)
    }
    for grab in &report.cursor {
        println!("cursor: {grab:?}");
    }
    println!(
        "frames presented: {}, skipped: {}, first to last present: {} ms",
        report.presented,
        report.skipped,
        millis(report.elapsed)
    );
    if let Some(summary) = report.timer.summary() {
        let median = match summary.median {
            Some(median) if summary.sampled == summary.intervals => format!("median {} ms, ", millis(median)),
            Some(median) => format!("median {} ms (of the first {}), ", millis(median), summary.sampled),
            None => String::new(),
        };
        println!(
            "frame time over {} intervals: {median}min {} ms, max {} ms",
            summary.intervals,
            millis(summary.min),
            millis(summary.max)
        );
    }
    match (&report.outcome, options.frames) {
        (Outcome::Completed, _) | (Outcome::Closed, None) => ExitCode::SUCCESS,
        (Outcome::Closed, Some(n)) => {
            eprintln!("ow-host: the window was closed after {} of {n} frames", report.presented);
            ExitCode::from(1)
        }
        (Outcome::Failed(reason), _) => {
            eprintln!("ow-host: {reason}");
            ExitCode::from(1)
        }
        (_, _) => ExitCode::from(1),
    }
}
