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
use ow_host::lightmap::{self, SceneLighting};
use ow_host::material::{Blend, MaterialLibrary, decode_texture};
use ow_host::render::{DrawReport, Lighting, SceneDrawer};
use ow_host::scene::{Scene, SceneAssets};

/// How far above a player start the camera starts, uu (`tools/prepare_level.py` raises its camera by 100).
const EYE_HEIGHT: f32 = 100.0;
use std::time::Duration;

fn main() -> ExitCode {
    let raw: Vec<_> = std::env::args_os().skip(1).collect();
    let command = match args::parse(&raw) {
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
    let source = Box::new(move |path: &str| texture_or_lighting(&defs, &scene, &library, &baked, path));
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

/// A renderer texture: a lighting texture by its key ([`lightmap::KEY_PREFIX`]), else a material's.
fn texture_or_lighting(
    defs: &ow_defs::DefStore,
    scene: &ow_host::scene::Scene,
    library: &MaterialLibrary,
    baked: &SceneLighting,
    path: &str,
) -> Result<ow_assets::texture::TextureAsset, String> {
    if path.starts_with(lightmap::KEY_PREFIX) {
        baked.decode(defs, scene, path)
    } else {
        decode_texture(defs, scene, library, path)
    }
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
/// `on_world` is off (lane H-WORLD).
fn play(
    game: &Path,
    map: &str,
    script: Option<&Path>,
    weapons: (&[PathBuf], Option<&Path>), // Lane R4-LOADOUT: the `--weapon` files and the loadout file
    on_world: bool,
    window: Option<PlayWindow>,
) -> ExitCode {
    use ow_host::movement::sanctuary;
    use ow_host::play::{self, InputCollector, PlayDrawReport, PlayDrawer, PlayStats, PlayWorld};
    let Ok(install) = ow_host::find_install(game) else {
        return ExitCode::from(1);
    };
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
    let (map, map_file) = match sanctuary::resolve_map(&install.cooked, map) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("ow-host: {e}");
            return ExitCode::from(1);
        }
    };
    // Lane V4-PSYSSIM hook: the placed particle systems, read (their store dropped) before the scene's store opens;
    // drawn only with a window.
    let mut particles = window.as_ref().map(|_| ow_host::particles::PlacedParticles::read(&install.cooked, &map));
    let mut loaded = match sanctuary::load_at(&install.cooked, &map, map_file.as_deref()) {
        Ok(loaded) => loaded,
        Err(e) => {
            eprintln!("ow-host: loading {map}: {e}");
            return ExitCode::from(1);
        }
    };
    print!("{}", loaded.text);
    // Lane R3-MOVE: the player's movement numbers (sprint, crouch, jump and the rest) read from the packages.
    let movement = ow_host::movement::pawn_data::read_player(
        &mut loaded.defs,
        &mut loaded.space,
        ow_host::movement::pawn_data::MAYA_CLASS,
        ow_host::movement::MovementParams::maya(),
    );
    for line in &movement.lines {
        println!("{line}");
    }
    let mut spawn_text = String::new();
    let mover = match sanctuary::spawn_with(&loaded.scene, &loaded.collision.world, movement.params, &mut spawn_text) {
        Ok(mover) => mover,
        Err(e) => {
            eprintln!("ow-host: {e}");
            return ExitCode::from(1);
        }
    };
    print!("{spawn_text}");
    // The held weapon (lane H4-WEAPON): the file's, evaluated through ow-items, or the equipped one (NotYet).
    // Lane V4-COMBATFX hook: what the combat effects read (the weapon file's definition and parts, or
    // `OW_COMBAT_WEAPON`; a shield from `OW_COMBAT_SHIELD`).
    let mut combat_sources = ow_host::particles::combat::Sources {
        weapon: std::env::var("OW_COMBAT_WEAPON").ok(),
        parts: Vec::new(),
        shield: std::env::var("OW_COMBAT_SHIELD").ok(),
    };
    let mut weapon_manufacturer: Option<String> = None; // BL2_MMO fork: the view model's hold gates
    // Lane R4-LOADOUT hook: the weapons (each `--weapon` file, then the loadout file's) go into quick slots, each
    // evaluated as the single weapon was, with the player's ammo pools (ow_host::loadout). The held one's parts feed
    // the combat effects and its view model is drawn; the other slots' view models are preloaded below.
    let entries = match ow_host::loadout::entries(weapons.0, weapons.1) {
        Ok(e) => e,
        Err(e) => {
            eprintln!("ow-host: {e}");
            return ExitCode::from(2);
        }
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
                Some(b)
            }
            Err(e) => {
                eprintln!("ow-host: the loadout: {e}");
                return ExitCode::from(1);
            }
        }
    };
    if let Some(spec) = built.as_ref().and_then(|b| b.held_spec()) {
        if combat_sources.weapon.is_none() {
            combat_sources.weapon = Some(spec.definition.clone()); // Lane V4-COMBATFX hook
            combat_sources.parts = spec.parts.clone();
        }
        weapon_manufacturer = spec.manufacturer.clone();
    }
    let (loadout, slot_specs) = match built {
        Some(b) => (b.loadout, b.specs),
        None => (None, Vec::new()),
    };
    // Lane R5-MELEE-GRENADE hook: melee for the held weapon's hold, and the grenade (`--grenade`, else the stock mod).
    let mut actions_read = {
        let started = Instant::now();
        let grenade_file = ow_host::grenade::file();
        let read = ow_host::melee::read_actions(&install.cooked, combat_sources.weapon.as_deref(), grenade_file.as_deref());
        read.lines.iter().for_each(|l| println!("{l}"));
        println!("actions read in {} ms", millis(started.elapsed()));
        Some(read)
    };
    let gun = ow_host::weapon::Gun::new(Err(ow_host::weapon::equipped_weapon()));
    // Each brush's placement, by `Brush::source` (the placement's ordinal), for the shot log.
    let labels: Vec<String> = loaded
        .scene
        .placements
        .values()
        .map(|p| format!("{} ({})", p.path, p.mesh))
        .collect();
    // Lane V2-PAWNS: the scene is mutable, so the pawns' materials are read into it before the library.
    let sanctuary::Loaded { mut scene, mut defs, mut space, mut collision, .. } = loaded; // R2-UPSTREAM: mut collision
    // Lane R2-UPSTREAM: the movers' collision toggle (ow_host::doors), read while the scene's placements are as the
    // collision was built from them.
    let doors = on_world.then(|| ow_host::doors::MoverCollision::from_scene(&scene, &collision.world));
    // The map as a world (lane H-WORLD), on its own thread, in Off: the slice gate counts only there.
    let world = if on_world {
        let (cooked, name) = (install.cooked.clone(), map.clone());
        let build: ow_host::world::Builder =
            Box::new(move || ow_host::world::build_installed(cooked, name, ow_core::ParityMode::Off));
        match ow_host::world::WorldLink::spawn(build) {
            Ok((link, summary)) => {
                print!("{}", summary.text());
                let pawns = summary.pawns.clone();
                Some((Box::new(link) as Box<dyn ow_host::world::WorldTick>, pawns))
            }
            Err(e) => {
                eprintln!("ow-host: loading {map} as a world: {e}");
                return ExitCode::from(1);
            }
        }
    } else {
        eprintln!("world: not loaded (--no-world): the play mode runs on the scene alone");
        None
    };
    // Lane R5-PHASELOCK hook: Maya's action skill, read from the packages with the world's pawn archetypes.
    let action_skill = {
        let archetypes: Vec<String> = world.as_ref().map(|(_, p)| p.iter().filter_map(|a| a.archetype.clone()).collect()).unwrap_or_default();
        let (skill, lines) = ow_host::action_skill::build(&install.cooked, &archetypes);
        lines.iter().for_each(|l| println!("{l}"));
        skill
    };
    let Some(window) = window else {
        let Some(script) = script else { return ExitCode::from(2) };
        let started = Instant::now();
        if let Some(a) = actions_read.take() {
            ow_host::melee::set_pending(a); // Lane R5-MELEE-GRENADE hook
        }
        // Lane R4-LOADOUT hook: with a loadout, its held weapon is the gun. Lane R5-PHASELOCK: with the action skill.
        let run = play::run_headless_skill(collision.world, mover, script, &play::HEADLESS_FRAMES, gun, loadout, labels, world, action_skill);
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
    // Third-person pawns, through the same store and object space (lane H-PAWNS), and the loaded world's placed
    // pawns from their archetypes (lane H-WORLD): the look is read through the scene's store, never the world's.
    // Lane V2-PAWNS: every placed pawn is loaded (meshes from the packages); `--world-pawns` folders only add the
    // AnimSets' clips. Loaded before the material library, so the pawns' materials are read with the scene's.
    let mut world_drawn = Vec::new();
    let mut world_not_drawn = Vec::new();
    if let Some((_, placed)) = &world {
        for actor in placed {
            let Some(archetype) = &actor.archetype else {
                world_not_drawn.push(format!("{}: its export names no archetype", actor.path));
                continue;
            };
            let Some(at) = ow_host::anim::pawns::world_placement(actor.location, actor.rotation) else {
                world_not_drawn.push(format!("{}: its location is not finite", actor.path));
                continue;
            };
            match ow_host::anim::pawns::load_archetype(&mut defs, &mut space, &mut scene, &actor.path, archetype, &window.world_pawns, at) {
                Ok(pawn) => world_drawn.push(pawn),
                Err(e) => world_not_drawn.push(format!("{}: {e}", actor.path)),
            }
        }
    }
    // Lane R3-MENUBG hook: on the front end's map, the primary stand-in's figure, and the menu camera's rig checked
    // against the packages' stored poses (ow_host::menu::scene).
    if map.eq_ignore_ascii_case("Menumap") {
        let (figure, lines) = ow_host::menu::scene::load_stand_in(&mut defs, &mut space, &mut scene, &window.world_pawns);
        lines.iter().for_each(|l| println!("{l}"));
        world_drawn.extend(figure);
        match ow_host::menu::scene::capture_view(&mut defs, &mut space, &scene, 0.0) {
            Ok((_, line)) => println!("{}", line.replacen("capture menu", "menu scene", 1)),
            Err(e) => println!("menu scene (R3-MENUBG): the menu camera's rig did not read: {e}"),
        }
    }
    let mut pawns = if window.pawns.is_empty() && world_drawn.is_empty() && world_not_drawn.is_empty() {
        None
    } else {
        let mut loaded = world_drawn;
        for arg in &window.pawns {
            let Some(kind) = ow_host::anim::pawns::kind(&arg.kind) else {
                eprintln!("ow-host: --pawn {}: not a known pawn (bullymong, maya)", arg.kind);
                return ExitCode::from(2);
            };
            let Some(actor) = ow_host::anim::pawns::actor_placement(arg.location, arg.yaw_degrees) else {
                eprintln!("ow-host: --pawn {}: the placement is not finite", arg.kind);
                return ExitCode::from(2);
            };
            match ow_host::anim::pawns::load(&mut defs, &mut space, &mut scene, kind, std::slice::from_ref(&arg.dir), actor) {
                Ok(pawn) => loaded.push(pawn),
                Err(e) => {
                    eprintln!("ow-host: loading pawn {} from {}: {e}", arg.kind, arg.dir.display());
                    return ExitCode::from(1);
                }
            }
        }
        let mut layer = ow_host::anim::pawns::PawnLayer::new(loaded);
        layer.not_drawn = world_not_drawn;
        for line in layer.summary() {
            println!("{line}");
        }
        // Lane V3-LIGHTENV hook: the pawns' light environment settings; visibility rays against the collision.
        for line in layer.environment_settings() {
            println!("{line}");
        }
        layer.env.world = Some(std::sync::Arc::new(collision.world.clone()));
        Some(layer)
    };
    // Drawn with the materials and lights as `scene_window` draws them (lane H8); drawing never feeds the simulation.
    let read_started = Instant::now();
    // Lane V4-DECALS hook: the placed decals, read before the library so their materials are read with the scene's.
    let decals_read = ow_host::decals::SceneDecals::read(&mut defs, &mut space, &mut scene);
    // Lane V4-COMBATFX hook: the combat effects' table, read when a weapon is named; its decal materials read into
    // the scene before the library.
    let combat_read = combat_sources.weapon.is_some().then(|| {
        let table = ow_host::particles::combat::CombatDefs::read(
            &mut defs,
            &mut space,
            &ow_host::particles::combat::placement_materials(&scene),
            &combat_sources,
        );
        let decal_materials = ow_host::particles::combat::read_decal_materials(&table, &mut defs, &mut space, &mut scene);
        (table, decal_materials)
    });
    if combat_read.is_none() {
        println!("combat fx: not read (no weapon: --weapon or OW_COMBAT_WEAPON)");
    }
    let library = MaterialLibrary::read(&mut defs, &mut space, &scene);
    // Lane V4-PSYSSIM hook: the emitters' material looks, read through a scene and library of their own.
    if let Some(p) = &mut particles {
        p.choose_looks(&mut defs, &mut space, &scene);
    }
    // Lane V4-COMBATFX hook: the systems the table names, read by a store of their own, and their looks.
    let (combat, combat_decals) = match combat_read {
        Some((table, decal_materials)) => {
            let (templates, refused) = ow_host::particles::combat::read_templates(&install.cooked, &table.templates());
            if let Some(p) = &mut particles {
                ow_host::particles::combat::choose_looks(&templates, &mut p.looks, &mut defs, &mut space, &scene);
            }
            (Some(ow_host::particles::combat::CombatFx::new(table, templates, refused)), decal_materials)
        }
        None => (None, Vec::new()),
    };
    // Lane V5-SCREENFX hook: the screen overlays' definitions, their particle systems and looks; the census printed.
    let screen = ow_host::post::screen::load(&install.cooked, &mut defs, &mut space, &scene, particles.as_mut().map(|p| &mut p.looks), ow_host::post::screen::Scan::Loaded);
    screen.census().iter().for_each(|l| println!("{l}"));
    let lights = SceneLights::read(&mut defs, &mut space, &scene);
    let mut lighting = Lighting::from_scene(&lights);
    // Lane V3-FOG hook: the levels' fog (ow_host::fog), its census printed.
    let fog = ow_host::fog::SceneFog::read(&mut defs, &mut space, &scene);
    for line in fog.census() {
        println!("{line}");
    }
    lighting.fog = fog.uniform().0;
    // Lane V3-DYNLIGHTS hook: the lights, which run at run time, the light and fog tracks (ow_host::lighting::dynamic).
    let dynamic_lights = ow_host::lighting::dynamic::DynamicLights::read(&mut defs, &mut space, &scene, &lights, &fog);
    for line in dynamic_lights.census().iter().take(8) {
        println!("{line}");
    }
    // Lane V4-FLARES hook: the lens flares and light shafts (ow_host::flares); the census's first lines.
    let flares = ow_host::flares::SceneFlares::read(&mut defs, &mut space, &scene, &lights, &dynamic_lights);
    for line in flares.census().iter().take(6) {
        println!("{line}");
    }
    let baked = SceneLighting::read(&defs, &scene, lights.sun.as_ref().and_then(|s| s.light_guid));
    println!(
        "materials and lights read in {} ms: {} materials; exposure {}; {} components with baked lighting",
        millis(read_started.elapsed()),
        library.materials.len(),
        lighting.exposure,
        baked.components.len()
    );
    // Lane V2-PAWNS: each pawn section's diffuse, decoded while the store and the scene are still here.
    if let Some(layer) = &mut pawns {
        layer.choose_looks(&scene, &library, &mut |p| ow_host::material::decode_texture(&defs, &scene, &library, p));
        for line in layer.report() {
            println!("{line}");
        }
    }
    // Lane V2-VIEWMODEL hook: with a weapon type named, the first-person view model from the packages (arms and gun,
    // ow_host::weapon::view); its arms replace the `--arms` layer (whose folder then only overrides clips).
    let view_model = combat_sources.weapon.as_ref().and_then(|t| {
        let sources = ow_host::weapon::view::ViewSources {
            body_class: ow_host::weapon::view::BODY_CLASS.to_string(),
            weapon_type: Some(t.clone()),
            parts: combat_sources.parts.clone(),
            balance: None,
            manufacturer: weapon_manufacturer.clone(),
        };
        let read = ow_host::weapon::view::ViewDefs::read(&mut defs, &mut space, &sources);
        let mut own = ow_host::scene::Scene::empty(&scene.map, scene.assets.clone());
        let roots: Vec<std::path::PathBuf> = window.arms.iter().cloned().collect();
        match ow_host::weapon::view::ViewModel::load(&mut defs, &mut space, &mut own, read, &roots) {
            Ok(vm) => Some(vm),
            Err(e) => {
                println!("view model: not drawn: {e}");
                None
            }
        }
    });
    // Lane R4-LOADOUT hook: the other slots' view models, preloaded now so a switch loads nothing.
    let held_slot = loadout.as_ref().map_or(0, |l| l.held_slot());
    let slot_views: Vec<(u8, Option<ow_host::weapon::view::ViewModel>)> = slot_specs
        .iter()
        .filter(|(slot, _)| *slot != held_slot && view_model.is_some())
        .map(|(slot, spec)| {
            let sources = ow_host::weapon::view::ViewSources {
                body_class: ow_host::weapon::view::BODY_CLASS.to_string(),
                weapon_type: Some(spec.definition.clone()),
                parts: spec.parts.clone(),
                balance: None,
                manufacturer: spec.manufacturer.clone(),
            };
            let read = ow_host::weapon::view::ViewDefs::read(&mut defs, &mut space, &sources);
            let mut own = ow_host::scene::Scene::empty(&scene.map, scene.assets.clone());
            let roots: Vec<std::path::PathBuf> = window.arms.iter().cloned().collect();
            match ow_host::weapon::view::ViewModel::load(&mut defs, &mut space, &mut own, read, &roots) {
                Ok(vm) => {
                    println!("view model slot {slot} ({}): loaded", spec.definition);
                    (*slot, Some(vm))
                }
                Err(e) => {
                    println!("view model slot {slot} ({}): not drawn: {e}", spec.definition);
                    (*slot, None)
                }
            }
        })
        .collect();
    // The arms load through the scene's store and object space, before the store moves into the texture source.
    let arms = match window.arms.as_ref().filter(|_| view_model.is_none()) {
        Some(dir) => match ow_host::anim::arms::load(&mut defs, &mut space, std::slice::from_ref(dir)) {
            Ok(arms) => {
                println!(
                    "arms: {} bones, {} vertices, {} triangles, posed by {}",
                    arms.skeleton.bone_count(),
                    arms.mesh.vertices.len(),
                    arms.mesh.triangle_count(),
                    ow_host::anim::tree::report::HANDS_TREE
                );
                Some(ow_host::anim::arms::ArmsLayer::new(arms))
            }
            Err(e) => {
                eprintln!("ow-host: loading the arms from {}: {e}", dir.display());
                return ExitCode::from(1);
            }
        },
        None => None,
    };
    // Lane V2-MOVERS hook: the start visibility, and the movers kept for the world to move.
    let start = ow_host::draw::movers::read_start_visibility(&install.cooked, &scene);
    let visibility = ow_host::draw::movers::Visibility::new(start, world.is_some());
    let plan = DrawPlan::build_visible(&scene, Some(&library), Some(&baked), Some(&visibility));
    for line in plan.movers.lines.iter().chain([&plan.movers.summary()]) {
        println!("{line}");
    }
    // Lane V4-PSYSSIM hook: the systems that start active and shown, spawned and warmed up; their census.
    let particles = particles.map(|p| {
        let mut layer = p.spawn(Some(&visibility.start), &scene);
        layer.world.warm_up(ow_host::particles::WARMUP_SECONDS, ow_host::capture::FRAME_SECONDS);
        for line in &layer.census {
            println!("{line}");
        }
        layer
    });
    // Lane V4-DECALS hook: the decals drawn at the start visibility, their looks, and the census.
    let mut decals = ow_host::decals::DecalLayer::new(&decals_read, Some(&visibility.start), &scene, &library, &mut |p| {
        ow_host::material::decode_texture(&defs, &scene, &library, p)
    });
    // Lane V4-COMBATFX hook: looks for the combat decals, and the combat census.
    decals.prepare(&combat_decals, &scene, &library, &mut |p| ow_host::material::decode_texture(&defs, &scene, &library, p));
    if let Some(fx) = &combat {
        fx.census_lines().iter().for_each(|l| println!("{l}"));
    }
    for line in &decals.census {
        println!("{line}");
    }
    println!(
        "draw plan: {} drawn, {} batches, {} section instances; eye {} uu above the pawn's centre, vertical FOV {} \
         degrees, step {} s, at most {} steps a frame",
        plan.stats.drawn,
        plan.batches.len(),
        plan.stats.instances,
        ow_core::fmt::fmt_f(mover.params.base_eye_height, 0),
        ow_core::fmt::fmt_f(play::vertical_fov_deg(), 2),
        ow_core::fmt::fmt_f(play::step_seconds(), 6),
        play::MAX_STEPS_PER_FRAME
    );
    // Lane R2-UPSTREAM (upstream F1, in part): the levels hidden at start lose their placements' collision; with a
    // world, dynamic ones follow streaming in play.
    let level_collision = ow_host::doors::LevelCollision::new(
        &scene,
        &mut collision.world,
        &visibility.start.hidden_levels,
        world.is_some().then_some(&plan.movers.levels.streaming),
    );
    println!("{}", level_collision.summary());
    // Lane V3-SHADOWS hook: the dynamic shadow settings, the casters and their census (ow_host::lighting::shadows).
    let archetypes: Vec<String> =
        pawns.as_ref().map(|p| p.archetypes().iter().map(|a| a.to_string()).collect()).unwrap_or_default();
    let archetypes: Vec<&str> = archetypes.iter().map(String::as_str).collect();
    let scene_shadows =
        ow_host::lighting::shadows::SceneShadows::read(&mut defs, &mut space, &scene, &lights, &plan, &archetypes);
    for line in &scene_shadows.census {
        println!("{line}");
    }
    let source = Box::new(move |path: &str| texture_or_lighting(&defs, &scene, &library, &baked, path));
    let stats = Rc::new(RefCell::new(PlayStats::default()));
    let draw = Rc::new(RefCell::new(PlayDrawReport::default()));
    let end_shot = window.screenshot.as_ref().map(|p| {
        let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        p.with_file_name(format!("{stem}_end.png"))
    });
    let drawer = PlayDrawer::new(
        plan,
        lighting,
        source,
        window.size.or_else(|| ow_host::settings::loaded_window_size()), // V7-OPTIONS
        window.screenshot.clone().map(|p| (u64::from(args::SCREENSHOT_FRAME), p)),
        end_shot,
        Rc::clone(&draw),
    )
    .with_arms(arms)
    .with_pawns(pawns)
    .with_movers(Rc::clone(&stats)) // Lane V2-MOVERS hook
    .with_particles(particles) // Lane V4-PSYSSIM hook
    .with_dynamic_lights(dynamic_lights) // Lane V3-DYNLIGHTS hook
    .with_shafts(flares.source.clone()) // Lane V4-FLARES hook
    .with_shadows(scene_shadows) // Lane V3-SHADOWS hook
    .with_decals(Some(decals)) // Lane V4-DECALS hook
    .with_combat(combat, Rc::clone(&stats)) // Lane V4-COMBATFX hook
    .with_screen(Some(screen), Rc::clone(&stats)) // Lane V5-SCREENFX hook
    .with_view_model(view_model) // Lane V2-VIEWMODEL hook
    .with_slot_views(held_slot, slot_views) // Lane R4-LOADOUT hook
    .with_timed_shots(window.screenshot.as_deref()); // BL2_MMO fork: OW_PLAY_SHOTS
    // Lane R2-UPSTREAM (upstream A3): the Wwise audio router; headless (no output device opened) for a scripted run.
    let audio = if scripted {
        ow_host::audio::cues::PlayAudioBridge::new_headless(Some(&install.cooked), 48_000, &map)
    } else {
        ow_host::audio::cues::PlayAudioBridge::new(&install.cooked, &map)
    };
    let audio_stats = audio.stats();
    let audio_weapon = combat_sources.weapon.as_deref().and_then(ow_host::audio::cues::WeaponAudioHud::from_definition);
    println!(
        "audio: {} ({} cues resolved, {} clips prewarmed, ambience {}, weapon routing {})",
        if scripted { "headless (scripted)" } else if audio_stats.has_output_device { "live output" } else { "silent (no output device)" },
        audio_stats.resolved_cues,
        audio_stats.prewarmed_clips,
        if audio_stats.ambience_active { "on" } else { "off" },
        audio_weapon.as_ref().map_or("pistol (default)", |w| w.weapon_family.label()),
    );
    let drawer = drawer.with_audio(audio, audio_weapon);
    let mut sim = PlayWorld::new(collision.world, mover, script, Rc::clone(&stats));
    sim = match loadout {
        Some(l) => sim.with_loadout(l, labels, !scripted), // Lane R4-LOADOUT hook
        None => sim.with_gun(gun, labels, !scripted),
    };
    sim = sim.with_action_skill(action_skill); // Lane R5-PHASELOCK hook
    if let Some(a) = actions_read.take() {
        sim = sim.with_actions(a); // Lane R5-MELEE-GRENADE hook
    }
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
    sim = sim.with_level_collision(level_collision); // Lane R2-UPSTREAM
    let options = RunOptions { frames: None, vsync: window.vsync && ow_host::settings::loaded_vsync(), time_limit: None }; // V7-OPTIONS
    let code = match app::run_play(options, sim, Some(Box::new(drawer)), InputCollector::new(!scripted)) {
        Ok(report) => print_run(&report, options),
        Err(e) => {
            eprintln!("ow-host: {e}");
            ExitCode::from(1)
        }
    };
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
