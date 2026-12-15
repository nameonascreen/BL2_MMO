//! Owner: lane R6-TRAVEL (BL2_MMO fork). Loading a level for the play mode, at start-up and on a travel, and changing
//! level inside the running window behind a loading screen. AI-assisted (Claude Code). Decision
//! `docs/decisions/2026-12/2026-12-09-03-in-process-level-travel-behind-a-loading-screen.md`.
//!
//! **What a level is.** Everything `main.rs`'s play setup used to build once per process for its `--map`: the scene and
//! its collision, the player's spawn, the map as a world (VM, actors) on its own thread, and, with a window, the draw
//! plan with its materials, lights, fog, pawns, particles, decals, shadows, combat and screen effects and the view
//! model ([`load`]). What the player carries is not part of it and is built once by `main.rs`: the weapons and their
//! ammunition (`crate::loadout`), melee and grenades (`crate::melee`), the play script; and the window, the GPU device,
//! the audio device, the settings and the input belong to the window (`crate::app`).
//!
//! **What the game does** (read from the packages and the script with `research/script_disasm.py`; listings under
//! ignored `local/p2/r6-travel/`): a travel shows the loading movie (`WillowPlayerController.ClientFindPlayMovie`
//! calls `WillowClientShowLoadingMovie` with the destination level's name), travels to the level dependency list's
//! loader map (`Loader`), whose Kismet loads the kept persistent map (`WillowSeqAct_PrepareMapChangeFromDefinition`,
//! `SeqAct_CommitMapChange`), and the destination's `WillowHUD.InitHud`, in a map with no `SeqAct_PrepareMapChange`,
//! hides the movie with a keep-playing time of 0.1 s; `WillowGameInfo.PostLogin` also asks
//! `WillowClientDisableLoadingMovie` (half a second later, in native code not read). The movie itself is native
//! (`WillowShowLoadingMovie`): `BinkLoadingMovieName` "Loading.bik", or `ScaleformLoadingMovieName` "Generic.swf" when
//! the native `UseScaleformLoadingMovie` says so; neither file is in the packages, and the host has no Bink decoder.
//!
//! **What this does.** The host goes straight to the destination: the loader map is a black room (its one material is
//! `Master_Black`) whose script only loads the kept map, which the host loads itself; modelling it would build a
//! second world for a room the loading screen hides. A travel ([`LevelHost`]) then:
//! 1. drops the old level's world (its thread joined), collision, pawns and drawer (GPU resources, definition store,
//!    scene) before anything of the new one is read, keeping the audio router, the player's weapons and ammunition,
//!    the script and the run's stats;
//! 2. hands the character, the save and the map left over in-process (`crate::world::travel::hand_over`);
//! 3. builds the new level on its own thread (`ow-level`), the draw plan's GPU upload included, while the window
//!    presents the loading screen every frame ([`crate::loading_screen`]);
//! 4. enters it: the player arrives where `travel_arrival` puts them (the station leading back to the map left), and
//!    the loading screen closes [`KEEP_PLAYING`] after the game's player pawn is placed (the host's stand-in for
//!    `InitHud`'s hide, UNVERIFIED: when the HUD initialises in the running game is not seen).
//!
//! If the in-process load fails the host falls back to `crate::world::travel::relaunch` and says why.
//!
//! **Threads.** The level thread does the level's reads ([`load`]: the scene, the collision, the world, which builds on
//! a thread of its own, the materials, lights, pawns and the draw plan) and hands the parts ([`LevelParts`], all
//! `Send`) to the window's thread. The definition store and the scene are not `Send` (they hold `Rc` values), so they
//! stay on the level thread ([`TextureData`]), which then decodes the textures the GPU upload asks for over a channel
//! until the upload is done, and ends. The upload itself (`PlayDrawer`'s `attach`) runs on the window's thread, which
//! presents no frame while it runs; every other part of the load runs while the loading screen is presented.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use crate::args::PawnArg;
use crate::draw::DrawPlan;
use crate::lighting::SceneLights;
use crate::lightmap::{self, SceneLighting};
use crate::material::{MaterialLibrary, decode_texture};
use crate::movement::collide::CollisionWorld;
use crate::movement::mover::Mover;
use crate::play::{LoadedWorld, PlayDrawReport, PlayDrawer, PlayStats, PlayWorld};
use crate::render::{Drawer, Lighting};
use crate::sim::{HostCommand, SimError, Simulation, Snapshot};
use crate::stats::millis;
use crate::world::travel::TravelTo;

/// How long the loading screen stays after the destination's player is placed: `WillowHUD.InitHud`'s keep-playing
/// time when it hides the loading movie (0.1 s, read from the script).
pub const KEEP_PLAYING: Duration = Duration::from_millis(100);

/// The level thread's stack, as large as the main thread's usual 8 MiB twice over (the level's reads recurse).
const LEVEL_STACK: usize = 16 << 20;

/// The window-only parts of a play run (`--play`).
#[derive(Debug, Clone, Default)]
pub struct WindowParts {
    pub size: Option<(u32, u32)>,
    /// The start screenshot's path; a travel's arrival shot goes beside it (`<stem>_arrival.png`).
    pub screenshot: Option<PathBuf>,
    /// The UModel export folder of the first-person arms (lane H6-SKIN).
    pub arms: Option<PathBuf>,
    /// Third-person pawns (lane H-PAWNS).
    pub pawns: Vec<PawnArg>,
    /// UModel export folders for the loaded world's pawns (lane H-WORLD).
    pub world_pawns: Vec<PathBuf>,
}

/// What the level's reads need to know of the player's weapons (built once, `crate::loadout`).
#[derive(Debug, Clone, Default)]
pub struct WeaponSetup {
    /// What the combat effects read (lane V4-COMBATFX).
    pub combat: crate::particles::combat::Sources,
    /// The held weapon's manufacturer (the view model's hold gates).
    pub manufacturer: Option<String>,
    /// Every quick slot's weapon and the slot in hand (lane R4-LOADOUT; their view models are preloaded).
    pub slot_specs: Vec<(u8, crate::weapon::WeaponSpec)>,
    pub held_slot: u8,
}

/// What to load.
#[derive(Debug, Clone)]
pub struct LevelSpec {
    pub cooked: PathBuf,
    /// The map as given (`--map`, or a travel's destination); resolved against the install by [`load`].
    pub map: String,
    /// The map as a world (lane H-WORLD), else the scene alone (`--no-world`).
    pub on_world: bool,
    /// The window's parts; `None` for a headless run.
    pub window: Option<WindowParts>,
    pub weapons: WeaponSetup,
    /// Lane R6-TRAVEL: the start screenshot is the arrival shot (`<stem>_arrival.png`).
    pub arrival: bool,
}

/// Why a level did not load, and the exit code `main` gives for it.
#[derive(Debug, Clone)]
pub struct LoadError {
    pub code: u8,
    pub message: String,
}

fn fail(code: u8, message: String) -> LoadError {
    LoadError { code, message }
}

/// A loaded level's parts (module notes), all `Send`: they cross from the level thread to the window's.
pub struct LevelParts {
    /// The map as resolved against the install.
    pub map: String,
    pub collision: CollisionWorld,
    pub mover: Mover,
    /// Each brush's placement, by `Brush::source`, for the shot log.
    pub labels: Vec<String>,
    pub world: Option<(crate::world::WorldLink, Vec<crate::world::PawnActor>)>,
    /// The movers' collision toggle (lane R2-UPSTREAM), with a world.
    pub doors: Option<crate::doors::MoverCollision>,
    /// The hidden levels' collision (lane R2-UPSTREAM), with a window.
    pub level_collision: Option<crate::doors::LevelCollision>,
    /// Maya's action skill with the world's pawn archetypes (lane R5-PHASELOCK).
    pub action_skill: Option<crate::action_skill::ActionSkill>,
    /// With a window: what the level's drawer is made of ([`drawer`]).
    pub draw: Option<DrawParts>,
}

/// What a level's [`PlayDrawer`] is made of, read by [`load`].
pub struct DrawParts {
    plan: DrawPlan,
    lighting: Lighting,
    size: Option<(u32, u32)>,
    shot: Option<PathBuf>,
    end_shot: Option<PathBuf>,
    timed_shots: Option<PathBuf>,
    arms: Option<crate::anim::arms::ArmsLayer>,
    pawns: Option<crate::anim::pawns::PawnLayer>,
    particles: Option<crate::particles::ParticleLayer>,
    dynamic_lights: crate::lighting::dynamic::DynamicLights,
    shafts: Option<crate::flares::ShaftSource>,
    shadows: crate::lighting::shadows::SceneShadows,
    decals: crate::decals::DecalLayer,
    combat: Option<crate::particles::combat::CombatFx>,
    screen: crate::post::screen::ScreenFx,
    view_model: Option<crate::weapon::view::ViewModel>,
    held_slot: u8,
    slot_views: Vec<(u8, Option<crate::weapon::view::ViewModel>)>,
}

/// What the level's textures decode from: its definition store, scene, materials and baked lighting. Not `Send`; it
/// stays on the thread that loaded the level.
pub struct TextureData {
    defs: ow_defs::DefStore,
    scene: crate::scene::Scene,
    library: MaterialLibrary,
    baked: SceneLighting,
}

impl TextureData {
    /// R8-UPRENDER: the renderer's texture, PF_DXT1 / PF_DXT5 kept as blocks ([`texture_or_lighting_blocks`]).
    pub fn decode(&self, path: &str) -> Result<ow_assets::texture::TextureAsset, String> {
        texture_or_lighting_blocks(&self.defs, &self.scene, &self.library, &self.baked, path)
    }
}

/// A level ready to run on this thread: its parts with the drawer made ([`assemble`]).
pub struct Level {
    pub map: String,
    pub collision: CollisionWorld,
    pub mover: Mover,
    pub labels: Vec<String>,
    pub world: Option<LoadedWorld>,
    pub doors: Option<crate::doors::MoverCollision>,
    pub level_collision: Option<crate::doors::LevelCollision>,
    pub action_skill: Option<crate::action_skill::ActionSkill>,
    /// With a window: the renderer for the level, not attached yet.
    pub drawer: Option<PlayDrawer>,
    /// The run's stats the drawer reads, and the drawer's report.
    pub stats: Rc<RefCell<PlayStats>>,
    pub draw: Rc<RefCell<PlayDrawReport>>,
}

/// The drawer `parts` make, its textures decoded by `source`, reading the run's `stats` and reporting into `draw`.
pub fn drawer(parts: DrawParts, source: crate::render::TextureSource, stats: &Rc<RefCell<PlayStats>>, draw: &Rc<RefCell<PlayDrawReport>>) -> PlayDrawer {
    PlayDrawer::new(
        parts.plan,
        parts.lighting,
        source,
        parts.size,
        parts.shot.map(|p| (u64::from(crate::args::SCREENSHOT_FRAME), p)),
        parts.end_shot,
        Rc::clone(draw),
    )
    .with_arms(parts.arms)
    .with_pawns(parts.pawns)
    .with_movers(Rc::clone(stats)) // Lane V2-MOVERS hook
    .with_particles(parts.particles) // Lane V4-PSYSSIM hook
    .with_dynamic_lights(parts.dynamic_lights) // Lane V3-DYNLIGHTS hook
    .with_shafts(parts.shafts) // Lane V4-FLARES hook
    .with_shadows(parts.shadows) // Lane V3-SHADOWS hook
    .with_decals(Some(parts.decals)) // Lane V4-DECALS hook
    .with_combat(parts.combat, Rc::clone(stats)) // Lane V4-COMBATFX hook
    .with_screen(Some(parts.screen), Rc::clone(stats)) // Lane V5-SCREENFX hook
    .with_view_model(parts.view_model) // Lane V2-VIEWMODEL hook
    .with_slot_views(parts.held_slot, parts.slot_views) // Lane R4-LOADOUT hook
    .with_timed_shots(parts.timed_shots.as_deref()) // BL2_MMO fork: OW_PLAY_SHOTS
}

/// `parts` ready to run on this thread, the drawer's textures decoded from `textures` (both from [`load`]).
pub fn assemble(parts: LevelParts, textures: Option<TextureData>) -> Level {
    let stats = Rc::new(RefCell::new(PlayStats::default()));
    let draw = Rc::new(RefCell::new(PlayDrawReport::default()));
    let LevelParts { map, collision, mover, labels, world, doors, level_collision, action_skill, draw: parts } = parts;
    let drawer = match (parts, textures) {
        (Some(p), Some(t)) => Some(drawer(p, Box::new(move |path: &str| t.decode(path)), &stats, &draw)),
        _ => None,
    };
    Level {
        map,
        collision,
        mover,
        labels,
        world: world.map(|(link, pawns)| (Box::new(link) as Box<dyn crate::world::WorldTick>, pawns)),
        doors,
        level_collision,
        action_skill,
        drawer,
        stats,
        draw,
    }
}

/// A renderer texture: a lighting texture by its key ([`lightmap::KEY_PREFIX`]), else a material's.
pub fn texture_or_lighting(
    defs: &ow_defs::DefStore,
    scene: &crate::scene::Scene,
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

/// R8-UPRENDER: [`texture_or_lighting`] keeping PF_DXT1 / PF_DXT5 textures as their blocks, for the renderer's
/// block-compressed upload (`SceneRenderer::new` decodes them where the device cannot sample blocks).
pub fn texture_or_lighting_blocks(
    defs: &ow_defs::DefStore,
    scene: &crate::scene::Scene,
    library: &MaterialLibrary,
    baked: &SceneLighting,
    path: &str,
) -> Result<ow_assets::texture::TextureAsset, String> {
    if path.starts_with(lightmap::KEY_PREFIX) {
        baked.decode_blocks(defs, scene, path)
    } else {
        crate::material::decode_texture_blocks(defs, scene, library, path)
    }
}

/// `path`'s file name with `suffix` after its stem (`shot.png` -> `shot_arrival.png`).
pub fn beside(path: &Path, suffix: &str) -> PathBuf {
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    path.with_file_name(format!("{stem}_{suffix}.png"))
}

/// BL2_MMO fork (decision 2026-12-12-01): a world started before the level load, by install and resolved map.
static PRESTARTED: std::sync::Mutex<Option<(PathBuf, String, crate::world::PendingWorld)>> = std::sync::Mutex::new(None);

/// Starts building `map` as a world on its own thread now, for the next [`load`] of that map to take over: `main`
/// calls it before it builds the loadout, which the world's build does not read (the world gives the loadout when
/// it starts ticking). A map that does not resolve is left for [`load`] to report.
pub fn prestart_world(cooked: &Path, map: &str) {
    let Ok((name, _)) = crate::movement::sanctuary::resolve_map(cooked, map) else { return };
    let (c, n) = (cooked.to_path_buf(), name.clone());
    let build: crate::world::Builder = Box::new(move || crate::world::build_installed(c, n, ow_core::ParityMode::Off));
    if let Ok(pending) = crate::world::WorldLink::start(build)
        && let Ok(mut slot) = PRESTARTED.lock()
    {
        *slot = Some((cooked.to_path_buf(), name, pending));
    }
}

fn take_prestarted(cooked: &Path, map: &str) -> Option<crate::world::PendingWorld> {
    let mut slot = PRESTARTED.lock().ok()?;
    match slot.take() {
        Some((c, m, p)) if c == cooked && m == map => Some(p),
        other => {
            *slot = other; // a different map's: kept (not expected: `main` starts only the map it loads)
            None
        }
    }
}

/// Loads `spec`'s level (module notes): what `main.rs`'s play setup did for its `--map`, in the same order, with the
/// same printed lines. With a window, the textures decode from the [`TextureData`] that comes back with the parts.
pub fn load(spec: &LevelSpec) -> Result<(LevelParts, Option<TextureData>), LoadError> {
    use crate::movement::sanctuary;
    let cooked = &spec.cooked;
    crate::inventory::item_draw::set_cooked(cooked.clone()); // BL2_MMO fork: the item pickups' own store
    let (map, map_file) = sanctuary::resolve_map(cooked, &spec.map).map_err(|e| fail(1, e.to_string()))?;
    // BL2_MMO fork (AI-assisted, Claude Code): the map as a world (lane H-WORLD) starts building on its own thread
    // first, and is waited for below, after the particles and the scene are read here (the two share no state).
    // BL2_MMO fork (decision 2026-12-12-01): a world [`prestart_world`] already started for this map is taken over.
    let pending_world = if spec.on_world {
        match take_prestarted(cooked, &map) {
            Some(p) => Some(p),
            None => {
                let (cooked, name) = (cooked.clone(), map.clone());
                let build: crate::world::Builder = Box::new(move || crate::world::build_installed(cooked, name, ow_core::ParityMode::Off));
                Some(crate::world::WorldLink::start(build).map_err(|e| fail(1, format!("loading {map} as a world: {e}")))?)
            }
        }
    } else {
        None
    };
    // Lane V4-PSYSSIM hook: the placed particle systems, read (their store dropped) before the scene's store opens;
    // drawn only with a window.
    // BL2_MMO fork: read on a thread of its own while the scene loads here (its store is its own), joined below.
    let particles_job = spec.window.as_ref().map(|_| {
        let (cooked, map) = (cooked.clone(), map.clone());
        std::thread::Builder::new()
            .name("ow-particles".into())
            .spawn(move || crate::particles::PlacedParticles::read(&cooked, &map))
    });
    let mut loaded = sanctuary::load_at(cooked, &map, map_file.as_deref()).map_err(|e| fail(1, format!("loading {map}: {e}")))?;
    let mut particles = match particles_job {
        None => None,
        Some(Ok(job)) => Some(job.join().map_err(|_| fail(1, format!("reading {map}'s particle systems: the thread panicked")))?),
        // A thread that cannot start: read here, as before.
        Some(Err(_)) => Some(crate::particles::PlacedParticles::read(cooked, &map)),
    };
    print!("{}", loaded.text);
    // Lane R11-SKELPROPS hook: the levels' placed SkeletalMeshActors (crate::skelprops): their physics asset bodies
    // join the collision before the spawn is placed; with a window they are drawn with the pawns below.
    let (skel_props, skel_brushes, skel_lines) =
        crate::skelprops::read_all(&mut loaded.defs, &mut loaded.space, &mut loaded.scene);
    skel_lines.iter().for_each(|l| println!("{l}"));
    loaded.collision.world = crate::skelprops::with_brushes(&loaded.collision.world, skel_brushes);
    // Lane R3-MOVE: the player's movement numbers (sprint, crouch, jump and the rest) read from the packages.
    let movement = crate::movement::pawn_data::read_player(
        &mut loaded.defs,
        &mut loaded.space,
        &crate::player_class::class_path(), // BL2_MMO fork: the chosen class (decision 2026-12-15-13)
        crate::movement::MovementParams::maya(),
    );
    for line in &movement.lines {
        println!("{line}");
    }
    let mut spawn_text = String::new();
    // Lane R6-TRAVEL: the map left comes from the in-process travel when one handed it over, else the environment.
    let from = crate::world::travel::var(sanctuary::TRAVEL_FROM_ENV).unwrap_or_default();
    let mover = sanctuary::spawn_arriving(&loaded.scene, &loaded.collision.world, movement.params, &from, &mut spawn_text)
        .map_err(|e| fail(1, e))?;
    print!("{spawn_text}");
    let combat_sources = &spec.weapons.combat;
    // Each brush's placement, by `Brush::source` (the placement's ordinal), for the shot log.
    let labels: Vec<String> = loaded.scene.placements.values().map(|p| format!("{} ({})", p.path, p.mesh)).collect();
    // Lane V2-PAWNS: the scene is mutable, so the pawns' materials are read into it before the library.
    let sanctuary::Loaded { mut scene, mut defs, mut space, mut collision, .. } = loaded; // R2-UPSTREAM: mut collision
    // Lane R2-UPSTREAM: the movers' collision toggle (crate::doors), read while the scene's placements are as the
    // collision was built from them.
    let doors = spec.on_world.then(|| crate::doors::MoverCollision::from_scene(&scene, &collision.world));
    // The map as a world (lane H-WORLD), on its own thread, in Off: the slice gate counts only there.
    let mut populated: Vec<crate::population::PopulatedObject> = Vec::new(); // Lane R12-POPULATION hook
    let world = if let Some(pending) = pending_world {
        match pending.wait() {
            Ok((link, summary)) => {
                print!("{}", summary.text());
                let pawns = summary.pawns.clone();
                populated = summary.populated.clone(); // Lane R12-POPULATION hook
                Some((link, pawns))
            }
            Err(e) => return Err(fail(1, format!("loading {map} as a world: {e}"))),
        }
    } else {
        eprintln!("world: not loaded (--no-world): the play mode runs on the scene alone");
        None
    };
    // Lane R5-PHASELOCK hook: Maya's action skill, read from the packages with the world's pawn archetypes.
    let action_skill = {
        let archetypes: Vec<String> = world.as_ref().map(|(_, p)| p.iter().filter_map(|a| a.archetype.clone()).collect()).unwrap_or_default();
        let (skill, lines) = crate::action_skill::build(cooked, &archetypes);
        lines.iter().for_each(|l| println!("{l}"));
        skill
    };
    let Some(window) = &spec.window else {
        let parts = LevelParts { map, collision: collision.world, mover, labels, world, doors, level_collision: None, action_skill, draw: None };
        return Ok((parts, None));
    };
    // Third-person pawns, through the same store and object space (lane H-PAWNS), and the loaded world's placed
    // pawns from their archetypes (lane H-WORLD): the look is read through the scene's store, never the world's.
    // Lane V2-PAWNS: every placed pawn is loaded (meshes from the packages); `--world-pawns` folders only add the
    // AnimSets' clips. Loaded before the material library, so the pawns' materials are read with the scene's.
    let mut world_drawn = Vec::new();
    let mut world_not_drawn = Vec::new();
    // BL2_MMO fork (decision 2026-12-13-01): the Matinee groups' anim sets of each map file, added to the pawns they fit.
    let mut matinee_sets: ow_core::DetMap<String, Vec<(String, Vec<String>)>> = ow_core::DetMap::new();
    if let Some((_, placed)) = &world {
        for actor in placed {
            let Some(archetype) = &actor.archetype else {
                world_not_drawn.push(format!("{}: its export names no archetype", actor.path));
                continue;
            };
            let Some(at) = crate::anim::pawns::world_placement(actor.location, actor.rotation) else {
                world_not_drawn.push(format!("{}: its location is not finite", actor.path));
                continue;
            };
            match crate::anim::pawns::load_archetype(&mut defs, &mut space, &mut scene, &actor.path, archetype, &window.world_pawns, at) {
                Ok(mut pawn) => {
                    let file = actor.path.split('.').next().unwrap_or_default().to_string();
                    let sets = matinee_sets.entry(file.clone()).or_insert_with(|| {
                        let sets = crate::anim::pawns::matinee_group_sets(&mut defs, &mut space, &file);
                        println!(
                            "Matinee anim sets in {file}: {}",
                            sets.iter().map(|(p, b)| format!("{p} ({} bones)", b.len())).collect::<Vec<_>>().join(", ")
                        );
                        sets
                    });
                    for l in pawn.add_matinee_sets(&mut defs, &mut space, sets) {
                        println!("{l}");
                    }
                    world_drawn.push(pawn)
                }
                Err(e) => world_not_drawn.push(format!("{}: {e}", actor.path)),
            }
        }
    }
    // Lane R3-MENUBG hook: on the front end's map, the primary stand-in's figure, and the menu camera's rig checked
    // against the packages' stored poses (crate::menu::scene).
    if map.eq_ignore_ascii_case("Menumap") {
        let (figure, lines) = crate::menu::scene::load_stand_in(&mut defs, &mut space, &mut scene, &window.world_pawns);
        lines.iter().for_each(|l| println!("{l}"));
        world_drawn.extend(figure);
        match crate::menu::scene::capture_view(&mut defs, &mut space, &scene, 0.0) {
            Ok((_, line)) => println!("{}", line.replacen("capture menu", "menu scene", 1)),
            Err(e) => println!("menu scene (R3-MENUBG): the menu camera's rig did not read: {e}"),
        }
    }
    // BL2_MMO fork (decision 2026-12-13-02): skeletal mesh actors a Matinee animates get its group sets too.
    let mut skel_props = skel_props;
    for prop in &mut skel_props {
        let Some(file) = prop.world_path.as_deref().and_then(|p| p.split('.').next()).map(str::to_string) else { continue };
        let sets = matinee_sets.entry(file.clone()).or_insert_with(|| crate::anim::pawns::matinee_group_sets(&mut defs, &mut space, &file));
        for l in prop.add_matinee_sets(&mut defs, &mut space, sets) {
            println!("{l}");
        }
    }
    world_drawn.extend(skel_props); // Lane R11-SKELPROPS hook
    // Lane R12-POPULATION hook: the spawned interactive objects' skeletal components join the pawn layer.
    let (population_drawn, population_lines) = crate::population::draw::load(&mut defs, &mut space, &mut scene, &populated);
    population_lines.iter().for_each(|l| println!("{l}"));
    world_drawn.extend(population_drawn);
    let mut pawns = if window.pawns.is_empty() && world_drawn.is_empty() && world_not_drawn.is_empty() {
        None
    } else {
        let mut loaded = world_drawn;
        for arg in &window.pawns {
            let Some(kind) = crate::anim::pawns::kind(&arg.kind) else {
                return Err(fail(2, format!("--pawn {}: not a known pawn (bullymong, maya)", arg.kind)));
            };
            let Some(actor) = crate::anim::pawns::actor_placement(arg.location, arg.yaw_degrees) else {
                return Err(fail(2, format!("--pawn {}: the placement is not finite", arg.kind)));
            };
            match crate::anim::pawns::load(&mut defs, &mut space, &mut scene, kind, std::slice::from_ref(&arg.dir), actor) {
                Ok(pawn) => loaded.push(pawn),
                Err(e) => return Err(fail(1, format!("loading pawn {} from {}: {e}", arg.kind, arg.dir.display()))),
            }
        }
        let mut layer = crate::anim::pawns::PawnLayer::new(loaded);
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
    // BL2_MMO fork: each step's time, for diagnosing loads on the maintainer's machine.
    let mut laps: Vec<(&str, u128)> = Vec::new();
    let mut lap_at = Instant::now();
    let mut lap = |name: &'static str, laps: &mut Vec<(&str, u128)>| {
        laps.push((name, lap_at.elapsed().as_millis()));
        lap_at = Instant::now();
    };
    // Lane V4-DECALS hook: the placed decals, read before the library so their materials are read with the scene's.
    let decals_read = crate::decals::SceneDecals::read(&mut defs, &mut space, &mut scene);
    lap("decals", &mut laps);
    // Lane V4-COMBATFX hook: the combat effects' table, read when a weapon is named; its decal materials read into
    // the scene before the library.
    let combat_read = combat_sources.weapon.is_some().then(|| {
        let table = crate::particles::combat::CombatDefs::read(
            &mut defs,
            &mut space,
            &crate::particles::combat::placement_materials(&scene),
            combat_sources,
        );
        let decal_materials = crate::particles::combat::read_decal_materials(&table, &mut defs, &mut space, &mut scene);
        (table, decal_materials)
    });
    if combat_read.is_none() {
        println!("combat fx: not read (no weapon: --weapon or OW_COMBAT_WEAPON)");
    }
    lap("combat table", &mut laps);
    let library = MaterialLibrary::read(&mut defs, &mut space, &scene);
    lap("material library", &mut laps);
    // Lane V4-PSYSSIM hook: the emitters' material looks, read through a scene and library of their own.
    if let Some(p) = &mut particles {
        p.choose_looks(&mut defs, &mut space, &scene);
    }
    lap("particle looks", &mut laps);
    // Lane V4-COMBATFX hook: the systems the table names, read by a store of their own, and their looks.
    let (combat, combat_decals) = match combat_read {
        Some((table, decal_materials)) => {
            let (templates, refused) = crate::particles::combat::read_templates(cooked, &table.templates());
            if let Some(p) = &mut particles {
                crate::particles::combat::choose_looks(&templates, &mut p.looks, &mut defs, &mut space, &scene);
            }
            (Some(crate::particles::combat::CombatFx::new(table, templates, refused)), decal_materials)
        }
        None => (None, Vec::new()),
    };
    lap("combat templates", &mut laps);
    // Lane V5-SCREENFX hook: the screen overlays' definitions, their particle systems and looks; the census printed.
    let screen = crate::post::screen::load(cooked, &mut defs, &mut space, &scene, particles.as_mut().map(|p| &mut p.looks), crate::post::screen::Scan::Loaded);
    screen.census().iter().for_each(|l| println!("{l}"));
    lap("screen fx", &mut laps);
    let lights = SceneLights::read(&mut defs, &mut space, &scene);
    let mut lighting = Lighting::from_scene(&lights);
    lap("lights", &mut laps);
    // Lane V3-FOG hook: the levels' fog (crate::fog), its census printed.
    let fog = crate::fog::SceneFog::read(&mut defs, &mut space, &scene);
    for line in fog.census() {
        println!("{line}");
    }
    lighting.fog = fog.uniform().0;
    lap("fog", &mut laps);
    // Lane V3-DYNLIGHTS hook: the lights, which run at run time, the light and fog tracks (crate::lighting::dynamic).
    let dynamic_lights = crate::lighting::dynamic::DynamicLights::read(&mut defs, &mut space, &scene, &lights, &fog);
    for line in dynamic_lights.census().iter().take(8) {
        println!("{line}");
    }
    lap("dynamic lights", &mut laps);
    // Lane V4-FLARES hook: the lens flares and light shafts (crate::flares); the census's first lines.
    let flares = crate::flares::SceneFlares::read(&mut defs, &mut space, &scene, &lights, &dynamic_lights);
    for line in flares.census().iter().take(6) {
        println!("{line}");
    }
    lap("flares", &mut laps);
    let baked = SceneLighting::read(&defs, &scene, lights.sun.as_ref().and_then(|s| s.light_guid));
    lap("baked lighting", &mut laps);
    println!(
        "materials and lights steps (ms): {}",
        laps.iter().map(|(n, t)| format!("{n} {t}")).collect::<Vec<_>>().join(", ")
    );
    println!(
        "materials and lights read in {} ms: {} materials; exposure {}; {} components with baked lighting",
        millis(read_started.elapsed()),
        library.materials.len(),
        lighting.exposure,
        baked.components.len()
    );
    // Lane V2-PAWNS: each pawn section's diffuse, decoded while the store and the scene are still here.
    if let Some(layer) = &mut pawns {
        layer.choose_looks(&scene, &library, &mut |p| decode_texture(&defs, &scene, &library, p));
        for line in layer.report() {
            println!("{line}");
        }
    }
    // Lane V2-VIEWMODEL hook: with a weapon type named, the first-person view model from the packages (arms and gun,
    // crate::weapon::view); its arms replace the `--arms` layer (whose folder then only overrides clips).
    // BL2_MMO fork (decision 2026-12-15-13): the chosen class's body class (its arms and holds).
    let body_class = crate::player_class::body_class(&mut defs, &mut space);
    let view_model = combat_sources.weapon.as_ref().and_then(|t| {
        let sources = crate::weapon::view::ViewSources {
            body_class: body_class.clone(),
            weapon_type: Some(t.clone()),
            parts: combat_sources.parts.clone(),
            balance: None,
            manufacturer: spec.weapons.manufacturer.clone(),
        };
        let read = crate::weapon::view::ViewDefs::read(&mut defs, &mut space, &sources);
        let mut own = crate::scene::Scene::empty(&scene.map, scene.assets.clone());
        let roots: Vec<PathBuf> = window.arms.iter().cloned().collect();
        match crate::weapon::view::ViewModel::load(&mut defs, &mut space, &mut own, read, &roots) {
            Ok(vm) => Some(vm),
            Err(e) => {
                println!("view model: not drawn: {e}");
                None
            }
        }
    });
    // Lane R4-LOADOUT hook: the other slots' view models, preloaded now so a switch loads nothing.
    let held_slot = spec.weapons.held_slot;
    let slot_views: Vec<(u8, Option<crate::weapon::view::ViewModel>)> = spec
        .weapons
        .slot_specs
        .iter()
        .filter(|(slot, _)| *slot != held_slot && view_model.is_some())
        .map(|(slot, spec)| {
            let sources = crate::weapon::view::ViewSources {
                body_class: body_class.clone(),
                weapon_type: Some(spec.definition.clone()),
                parts: spec.parts.clone(),
                balance: None,
                manufacturer: spec.manufacturer.clone(),
            };
            let read = crate::weapon::view::ViewDefs::read(&mut defs, &mut space, &sources);
            let mut own = crate::scene::Scene::empty(&scene.map, scene.assets.clone());
            let roots: Vec<PathBuf> = window.arms.iter().cloned().collect();
            match crate::weapon::view::ViewModel::load(&mut defs, &mut space, &mut own, read, &roots) {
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
        Some(dir) => match crate::anim::arms::load(&mut defs, &mut space, std::slice::from_ref(dir)) {
            Ok(arms) => {
                println!(
                    "arms: {} bones, {} vertices, {} triangles, posed by {}",
                    arms.skeleton.bone_count(),
                    arms.mesh.vertices.len(),
                    arms.mesh.triangle_count(),
                    crate::anim::tree::report::HANDS_TREE
                );
                Some(crate::anim::arms::ArmsLayer::new(arms))
            }
            Err(e) => return Err(fail(1, format!("loading the arms from {}: {e}", dir.display()))),
        },
        None => None,
    };
    // Lane V2-MOVERS hook: the start visibility, and the movers kept for the world to move.
    let start = crate::draw::movers::read_start_visibility(cooked, &scene);
    let visibility = crate::draw::movers::Visibility::new(start, world.is_some());
    let plan = DrawPlan::build_visible(&scene, Some(&library), Some(&baked), Some(&visibility));
    for line in plan.movers.lines.iter().chain([&plan.movers.summary()]) {
        println!("{line}");
    }
    // Lane V4-PSYSSIM hook: the systems that start active and shown, spawned and warmed up; their census.
    let particles = particles.map(|p| {
        let mut layer = p.spawn(Some(&visibility.start), &scene);
        layer.world.warm_up(crate::particles::WARMUP_SECONDS, crate::capture::FRAME_SECONDS);
        for line in &layer.census {
            println!("{line}");
        }
        layer
    });
    // Lane V4-DECALS hook: the decals drawn at the start visibility, their looks, and the census.
    let mut decals = crate::decals::DecalLayer::new(&decals_read, Some(&visibility.start), &scene, &library, &mut |p| {
        decode_texture(&defs, &scene, &library, p)
    });
    // Lane V4-COMBATFX hook: looks for the combat decals, and the combat census.
    decals.prepare(&combat_decals, &scene, &library, &mut |p| decode_texture(&defs, &scene, &library, p));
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
        ow_core::fmt::fmt_f(crate::play::vertical_fov_deg(), 2),
        ow_core::fmt::fmt_f(crate::play::step_seconds(), 6),
        crate::play::MAX_STEPS_PER_FRAME
    );
    // Lane R2-UPSTREAM (upstream F1, in part): the levels hidden at start lose their placements' collision; with a
    // world, dynamic ones follow streaming in play.
    let level_collision = crate::doors::LevelCollision::new(
        &scene,
        &mut collision.world,
        &visibility.start.hidden_levels,
        world.is_some().then_some(&plan.movers.levels.streaming),
    );
    println!("{}", level_collision.summary());
    // Lane V3-SHADOWS hook: the dynamic shadow settings, the casters and their census (crate::lighting::shadows).
    let archetypes: Vec<String> = pawns.as_ref().map(|p| p.archetypes().iter().map(|a| a.to_string()).collect()).unwrap_or_default();
    let archetypes: Vec<&str> = archetypes.iter().map(String::as_str).collect();
    let scene_shadows = crate::lighting::shadows::SceneShadows::read(&mut defs, &mut space, &scene, &lights, &plan, &archetypes);
    for line in &scene_shadows.census {
        println!("{line}");
    }
    drop(space);
    let draw = DrawParts {
        plan,
        lighting,
        size: window.size.or_else(crate::settings::loaded_window_size), // V7-OPTIONS
        shot: window.screenshot.as_ref().map(|p| if spec.arrival { beside(p, "arrival") } else { p.clone() }),
        end_shot: window.screenshot.as_ref().map(|p| beside(p, "end")),
        timed_shots: window.screenshot.clone().filter(|_| !spec.arrival),
        arms,
        pawns,
        particles,
        dynamic_lights,
        shafts: flares.source.clone(),
        shadows: scene_shadows,
        decals,
        combat,
        screen,
        view_model,
        held_slot,
        slot_views,
    };
    let parts = LevelParts {
        map,
        collision: collision.world,
        mover,
        labels,
        world,
        doors,
        level_collision: Some(level_collision),
        action_skill,
        draw: Some(draw),
    };
    Ok((parts, Some(TextureData { defs, scene, library, baked })))
}

/// This process's resident memory, MiB (Linux `/proc/self/status` `VmRSS`; `None` elsewhere or unreadable).
pub fn resident_mib() -> Option<u64> {
    let text = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = text.lines().find(|l| l.starts_with("VmRSS:"))?;
    let kib: u64 = line.split_whitespace().nth(1)?.parse().ok()?;
    Some(kib / 1024)
}

/// [`resident_mib`] as text.
pub fn resident_text() -> String {
    resident_mib().map_or_else(|| "not read".to_string(), |m| format!("{m} MiB"))
}

/// Whether a headless run carries travels out in this process (`OW_TRAVEL_HEADLESS=1`); otherwise a headless run only
/// reports the travel the game asks for, as before (lane R6-TRAVEL).
pub fn headless_travel() -> bool {
    std::env::var("OW_TRAVEL_HEADLESS").is_ok_and(|v| v == "1")
}

/// Drops `sim`'s level (module notes, step 1) and hands `t`'s character, save and map left over (step 2). Prints the
/// memory before and after; returns the memory before.
fn leave(sim: &mut PlayWorld, t: &TravelTo) -> String {
    let before = resident_text();
    sim.leave_level();
    crate::world::movies::travel_reset();
    crate::menu::scene::clear_view();
    crate::world::cinematic::clear_director(); // BL2_MMO fork (decision 2026-12-13-02)
    crate::world::travel::hand_over(t);
    println!("travel: to {}; memory before {before}, after the old level was dropped {}", t.map, resident_text());
    before
}

/// Enters `level` into `sim` (module notes, step 4).
fn enter(sim: &mut PlayWorld, level: Level, pipelined: bool) -> (Option<PlayDrawer>, Rc<RefCell<PlayStats>>, Rc<RefCell<PlayDrawReport>>) {
    let Level { map, collision, mover, labels, world, doors, level_collision, action_skill, drawer, stats, draw } = level;
    sim.enter_level(&map, collision, mover, labels, Rc::clone(&stats), world, doors, level_collision, action_skill, pipelined);
    (drawer, stats, draw)
}

/// A headless run's loop with in-process travel ([`headless_travel`]): as `crate::play`'s headless loop, and a travel
/// asked for loads the destination in place (no loading screen without a window). Returns the run's stats.
pub fn run_headless(mut sim: PlayWorld, mut stats: Rc<RefCell<PlayStats>>, spec: &LevelSpec) -> Result<PlayStats, String> {
    let frames = &crate::play::HEADLESS_FRAMES[..];
    let pid = std::process::id();
    for i in 0..10_000_000usize {
        let snapshot = sim.step(&[], frames[i % frames.len()]).map_err(|e| e.to_string())?;
        if let Some(t) = sim.take_travel() {
            let started = Instant::now();
            leave(&mut sim, &t);
            let next = LevelSpec { map: t.map.clone(), arrival: true, ..spec.clone() };
            let (parts, textures) = load(&next).map_err(|e| format!("travel to {}: {}", t.map, e.message))?;
            let (_, s, _) = enter(&mut sim, assemble(parts, textures), false);
            stats = s;
            println!(
                "travel: entered {} in this process (pid {pid}) in {} ms; memory {}",
                t.map,
                millis(started.elapsed()),
                resident_text()
            );
            continue;
        }
        if snapshot.finished {
            break;
        }
    }
    let out = stats.borrow().clone();
    Ok(out)
}

/// A texture the window's upload asks the level thread for, and where to send it.
type TextureRequest = (String, mpsc::Sender<Result<ow_assets::texture::TextureAsset, String>>);

/// Loads `spec` on the level thread (module notes, "Threads"): the parts come back on the receiver; the thread then
/// decodes the textures asked for on `requests` until every sender of it is gone.
fn load_on_thread(spec: LevelSpec, requests: mpsc::Receiver<TextureRequest>) -> Result<mpsc::Receiver<Result<LevelParts, String>>, String> {
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new()
        .name("ow-level".into())
        .stack_size(LEVEL_STACK)
        .spawn(move || match load(&spec) {
            Ok((parts, textures)) => {
                let _ = tx.send(Ok(parts));
                if let Some(t) = textures {
                    for (path, reply) in requests {
                        let _ = reply.send(t.decode(&path));
                    }
                }
            }
            Err(e) => {
                let _ = tx.send(Err(e.message));
            }
        })
        .map_err(|e| format!("cannot start the level thread: {e}"))?;
    Ok(rx)
}

/// A texture source that asks the level thread (`requests`) for each texture and waits for it.
fn remote_textures(requests: mpsc::Sender<TextureRequest>) -> crate::render::TextureSource {
    Box::new(move |path: &str| {
        let (reply, answer) = mpsc::channel();
        requests.send((path.to_string(), reply)).map_err(|_| format!("{path}: the level thread is gone"))?;
        answer.recv().map_err(|_| format!("{path}: the level thread did not answer"))?
    })
}

/// Where a travel is (module notes, steps 3 and 4).
enum Phase {
    /// The level thread is building the destination; the sender asks it for textures during the upload.
    Building(mpsc::Receiver<Result<LevelParts, String>>, mpsc::Sender<TextureRequest>),
    /// The destination is entered and steps; the loading screen stays until the player is placed, then
    /// [`KEEP_PLAYING`] more.
    Closing(Option<Instant>),
}

/// A travel in progress.
struct Travel {
    to: TravelTo,
    phase: Phase,
    started: Instant,
    /// When the memory was last printed while building.
    last_note: Instant,
    /// Loading screen frames presented, and whether its screenshot was taken.
    presented: u64,
    shot_taken: bool,
    /// Lane R7-POLISH: the destination's loading picture and tip (`None`: the stand-in).
    art: Option<crate::loading_screen::LevelArt>,
}

/// What the window's level host keeps (module notes): the simulation and the level's drawer, a travel in progress,
/// the window's device, and what the next level is loaded from.
struct HostState {
    sim: PlayWorld,
    drawer: Option<PlayDrawer>,
    stats: Rc<RefCell<PlayStats>>,
    draw: Rc<RefCell<PlayDrawReport>>,
    travel: Option<Travel>,
    gpu: Option<(wgpu::Device, wgpu::Queue, wgpu::TextureFormat)>,
    screen: Option<crate::loading_screen::LoadingScreen>,
    spec: LevelSpec,
    /// The audio router while no level drawer holds it.
    audio: Option<(crate::audio::cues::PlayAudioBridge, Option<crate::audio::cues::WeaponAudioHud>)>,
    /// The loading screen's text: the install's `WillowGameViewportClient.LoadingMessage`.
    message: String,
    travels: u32,
    size: (u32, u32),
    last_step: u64,
    last_sim_time: Duration,
    /// BL2_MMO fork (decision 2026-12-12-13): the game's Bink movies; one on screen replaces the game's picture.
    movies: crate::bink::MoviePlayer,
    /// Frames presented while a movie is on screen, and whether its screenshot was taken (`<stem>_movie.png`).
    movie_frames: u64,
    movie_shot: bool,
}

/// The play window's level host: a [`Simulation`] ([`LevelHost::simulation`]) and a [`Drawer`]
/// ([`LevelHost::drawer`]) over the current level, which change level in place when a travel is asked for.
pub struct LevelHost(Rc<RefCell<HostState>>);

impl LevelHost {
    /// The host for the first level: `sim` (with in-process travel on) and its `drawer`, `stats` and `draw` (from the
    /// first [`load`]); later levels load from `spec` with the map replaced.
    pub fn new(sim: PlayWorld, drawer: PlayDrawer, stats: Rc<RefCell<PlayStats>>, draw: Rc<RefCell<PlayDrawReport>>, spec: LevelSpec) -> LevelHost {
        let message = crate::loading_screen::loading_message(&spec.cooked);
        // BL2_MMO fork (decision 2026-12-12-13): a window plays the game's movies.
        if spec.window.is_some() {
            crate::bink::enable(&spec.cooked);
        }
        LevelHost(Rc::new(RefCell::new(HostState {
            sim,
            drawer: Some(drawer),
            stats,
            draw,
            travel: None,
            gpu: None,
            screen: None,
            spec,
            audio: None,
            message,
            travels: 0,
            size: (0, 0),
            last_step: 0,
            last_sim_time: Duration::ZERO,
            movies: crate::bink::MoviePlayer::new(),
            movie_frames: 0,
            movie_shot: false,
        })))
    }

    pub fn simulation(&self) -> LevelSim {
        LevelSim(Rc::clone(&self.0))
    }

    pub fn drawer(&self) -> LevelDrawer {
        LevelDrawer(Rc::clone(&self.0))
    }

    /// The current level's stats and drawer report (after a travel, the destination's), and the travels taken.
    pub fn current(&self) -> (Rc<RefCell<PlayStats>>, Rc<RefCell<PlayDrawReport>>, u32) {
        let s = self.0.borrow();
        (Rc::clone(&s.stats), Rc::clone(&s.draw), s.travels)
    }
}

impl HostState {
    /// Starts a travel to `t` (module notes, steps 1 to 3).
    fn begin(&mut self, t: TravelTo) -> Result<(), SimError> {
        let started = Instant::now();
        // The audio router stays (its device open); the drawer's GPU resources and level go now.
        if let Some(mut d) = self.drawer.take() {
            self.audio = d.take_audio();
        }
        leave(&mut self.sim, &t);
        let spec = LevelSpec { map: t.map.clone(), arrival: true, ..self.spec.clone() };
        if self.gpu.is_none() {
            return Err(SimError { message: "travel: the window's device is not attached yet".into() });
        }
        // Lane R7-POLISH: the destination's loading picture and tip, read before the level (`crate::loading_screen`).
        let (art, art_lines) = crate::loading_screen::level_art(&spec.cooked, &t.map, u64::from(self.travels) + loose_hash(&t.map));
        for l in &art_lines {
            println!("travel: {l}");
        }
        if let (Some(screen), Some((device, queue, _))) = (self.screen.as_mut(), self.gpu.as_ref()) {
            screen.set_art(device, queue, art.as_ref());
        }
        let (requests, served) = mpsc::channel();
        let phase = match load_on_thread(spec, served) {
            Ok(rx) => Phase::Building(rx, requests),
            Err(e) => return fallback(&t, &e),
        };
        println!("travel: building {} on the level thread; the loading screen shows", t.map);
        self.travel = Some(Travel { to: t, phase, started, last_note: started, presented: 0, shot_taken: false, art });
        Ok(())
    }

    /// One frame of the travel: polls the level thread, or closes the loading screen when due.
    fn travel_step(&mut self) -> Result<(), SimError> {
        let Some(travel) = self.travel.as_mut() else { return Ok(()) };
        match &travel.phase {
            Phase::Building(rx, requests) => match rx.try_recv() {
                Ok(Ok(mut parts)) => {
                    let to = travel.to.clone();
                    let read = travel.started.elapsed();
                    // The upload, on this thread, its textures decoded by the level thread; then that thread ends.
                    let stats = Rc::new(RefCell::new(PlayStats::default()));
                    let draw = Rc::new(RefCell::new(PlayDrawReport::default()));
                    let mut level_drawer = parts.draw.take().map(|p| drawer(p, remote_textures(requests.clone()), &stats, &draw));
                    if let (Some(d), Some((device, queue, format))) = (level_drawer.as_mut(), self.gpu.as_ref()) {
                        let uploaded = d.attach(device, queue, *format);
                        d.release_textures();
                        if let Err(e) = uploaded {
                            return fallback(&to, &format!("the upload: {e}"));
                        }
                    }
                    let mut level = assemble(parts, None);
                    level.stats = stats;
                    level.draw = draw;
                    level.drawer = level_drawer;
                    let (drawer, stats, draw) = enter(&mut self.sim, level, true);
                    self.stats = stats;
                    self.draw = draw;
                    self.drawer = drawer.map(|d| match self.audio.take() {
                        Some((audio, weapon)) => d.with_audio(audio.for_map(&to.map), weapon),
                        None => d,
                    });
                    println!("travel: {} read in {} ms on the level thread, uploaded in {} ms", to.map, millis(read), millis(travel.started.elapsed() - read));
                    let took = travel.started.elapsed();
                    self.travels += 1;
                    println!(
                        "travel: entered {} in this process (pid {}) after {} ms; memory {}",
                        to.map,
                        std::process::id(),
                        millis(took),
                        resident_text()
                    );
                    if let Some(t) = self.travel.as_mut() {
                        t.phase = Phase::Closing(None);
                    }
                }
                Ok(Err(e)) => return fallback(&travel.to, &e),
                Err(mpsc::TryRecvError::Disconnected) => return fallback(&travel.to, "the level thread stopped without a level"),
                Err(mpsc::TryRecvError::Empty) => {
                    if travel.last_note.elapsed() >= Duration::from_secs(2) {
                        travel.last_note = Instant::now();
                        println!(
                            "travel: loading {}, {} s, memory {}",
                            travel.to.map,
                            ow_core::fmt::fmt_f(travel.started.elapsed().as_secs_f64(), 1),
                            resident_text()
                        );
                    }
                }
            },
            Phase::Closing(None) if self.sim.player_placed() => travel.phase = Phase::Closing(Some(Instant::now() + KEEP_PLAYING)),
            Phase::Closing(Some(at)) if Instant::now() >= *at => {
                println!(
                    "travel: the loading screen closed {} ms after the travel began ({} frames shown)",
                    millis(travel.started.elapsed()),
                    travel.presented
                );
                self.travel = None;
            }
            Phase::Closing(_) => {}
        }
        Ok(())
    }

    fn building(&self) -> bool {
        matches!(self.travel.as_ref().map(|t| &t.phase), Some(Phase::Building(..)))
    }

    /// The snapshot of a frame with no level to step (the loading screen alone).
    fn loading_snapshot(&self) -> Snapshot {
        Snapshot {
            step: self.last_step,
            sim_time: self.last_sim_time,
            viewport: self.size,
            clear: [0.0, 0.0, 0.0, 1.0],
            view: None,
            finished: false,
            shot: None,
            pawns: None,
            arms: Default::default(),
            door_audio_cues: Vec::new(),
            lifted: None,
            explosions: Vec::new(),
        }
    }
}

/// Lane R7-POLISH: a small fixed number from a map's name (FNV-1a), so the tip a travel shows varies by level.
fn loose_hash(map: &str) -> u64 {
    map.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b.to_ascii_lowercase())).wrapping_mul(0x0100_0000_01b3))
}

/// Whether two save paths name one file (compared canonically, else as written).
fn same_file(a: &std::path::Path, b: &std::path::Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(x), Ok(y)) => x == y,
        _ => a == b,
    }
}

/// The in-process load failed: the old way, a new process on the destination (`crate::world::travel::relaunch`).
fn fallback(t: &TravelTo, why: &str) -> Result<(), SimError> {
    eprintln!("ow-host: travel to {} in this process failed: {why}; starting again there (fallback)", t.map);
    match crate::world::travel::relaunch(t) {
        Ok(()) => std::process::exit(0),
        Err(e) => Err(SimError { message: format!("travel to {}: {why}; the fallback failed too: {e}", t.map) }),
    }
}

/// The level host as the window's [`Simulation`].
pub struct LevelSim(Rc<RefCell<HostState>>);

impl Simulation for LevelSim {
    fn step(&mut self, commands: &[HostCommand], real_dt: Duration) -> Result<Snapshot, SimError> {
        let mut s = self.0.borrow_mut();
        for c in commands {
            if let HostCommand::Resized { width, height } = c {
                s.size = (*width, *height);
            }
        }
        s.travel_step()?;
        if s.building() {
            return Ok(s.loading_snapshot());
        }
        // BL2_MMO fork (decision 2026-12-12-13): the level waits while a movie covers the window (the game's intro holds
        // play until it ends; how the native player pauses the game is not read, UNVERIFIED). A travel being built goes
        // on behind it (above).
        if crate::bink::on_screen() {
            return Ok(s.loading_snapshot());
        }
        let snapshot = s.sim.step(commands, real_dt)?;
        s.last_step = snapshot.step;
        s.last_sim_time = snapshot.sim_time;
        if let Some(t) = s.sim.take_travel() {
            // BL2_MMO fork (decision 2026-12-14-13): a travel with another save than the one the player's weapons and
            // gear came from (another character picked in the menu) starts the host again there, as the fallback
            // does, so the new process builds them from that save. The in-process travel keeps what was built.
            if let (Some(to), Some(from)) = (t.save.as_ref(), crate::loadout::built_from())
                && !same_file(to, &from)
            {
                return fallback(&t, &format!("the save {} is not the one the weapons came from ({})", to.display(), from.display()))
                    .map(|()| s.loading_snapshot());
            }
            s.begin(t)?;
            return Ok(s.loading_snapshot());
        }
        Ok(snapshot)
    }
}

/// BL2_MMO fork: a movie's screenshot is taken after this many of its frames are presented.
const MOVIE_SHOT_FRAME: u64 = 10;

/// The level host as the window's [`Drawer`]: the level's drawer, or the loading screen during a travel.
pub struct LevelDrawer(Rc<RefCell<HostState>>);

impl Drawer for LevelDrawer {
    fn window_size(&self) -> Option<(u32, u32)> {
        self.0.borrow().drawer.as_ref().and_then(Drawer::window_size)
    }

    fn attach(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Result<(), String> {
        let mut s = self.0.borrow_mut();
        if let Some(d) = s.drawer.as_mut() {
            d.attach(device, queue, format)?;
            d.release_textures();
        }
        s.screen = Some(crate::loading_screen::LoadingScreen::new(device, format));
        s.gpu = Some((device.clone(), queue.clone(), format));
        Ok(())
    }

    fn window_event(&mut self, event: &winit::event::WindowEvent) {
        let mut s = self.0.borrow_mut();
        // BL2_MMO fork (decisions 2026-12-12-13, 2026-12-14-01): while a movie is on screen, a skip key skips it as the
        // install's SkippableMovies / ConfirmSkipMovies say, and the game sees no keys.
        if s.movies.active() {
            if let winit::event::WindowEvent::KeyboardInput { event: k, .. } = event
                && k.state == winit::event::ElementState::Pressed
                && !k.repeat
                && crate::bink::is_skip_key(&k.logical_key)
            {
                s.movies.skip_key();
            }
            if matches!(event, winit::event::WindowEvent::KeyboardInput { .. } | winit::event::WindowEvent::MouseInput { .. }) {
                return;
            }
        }
        if let Some(d) = s.drawer.as_mut() {
            d.window_event(event);
        }
    }

    fn snapshot(&mut self, snapshot: &Snapshot) {
        let mut s = self.0.borrow_mut();
        if !s.building()
            && let Some(d) = s.drawer.as_mut()
        {
            d.snapshot(snapshot);
        }
    }

    fn mouse_motion(&mut self, dx: f64, dy: f64) {
        if let Some(d) = self.0.borrow_mut().drawer.as_mut() {
            d.mouse_motion(dx, dy);
        }
    }

    fn encode(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        size: (u32, u32),
        dt: Duration,
    ) -> Result<(), String> {
        let mut s = self.0.borrow_mut();
        let s = &mut *s;
        // BL2_MMO fork (decision 2026-12-12-13): a movie on screen replaces the game's picture.
        if s.movies.frame() {
            let format = s.gpu.as_ref().map_or(wgpu::TextureFormat::Bgra8UnormSrgb, |g| g.2);
            s.movies.encode(device, queue, encoder, target, format, size);
            return Ok(());
        }
        match (&s.travel, s.drawer.as_mut()) {
            (None, Some(d)) => d.encode(device, queue, encoder, target, size, dt),
            (travel, _) => {
                let progress = travel.as_ref().map(|t| t.started.elapsed());
                if let Some(screen) = &s.screen {
                    screen.encode(queue, encoder, target, size, &s.message, progress);
                }
                Ok(())
            }
        }
    }

    fn presented(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) -> Result<(), String> {
        let mut s = self.0.borrow_mut();
        let s = &mut *s;
        // BL2_MMO fork (decision 2026-12-12-13): a movie's screenshot, once it has shown a while.
        if s.movies.active() {
            s.movie_frames += 1;
            if !s.movie_shot
                && s.movie_frames >= MOVIE_SHOT_FRAME
                && let Some(base) = s.spec.window.as_ref().and_then(|w| w.screenshot.as_ref())
                && let Some((w, h, rgba)) = s.movies.current_rgba()
            {
                s.movie_shot = true;
                let path = beside(base, "movie");
                match ow_assets::png::encode(w, h, rgba).map_err(|e| e.to_string()).and_then(|png| std::fs::write(&path, png).map_err(|e| e.to_string())) {
                    Ok(()) => println!("movies: screenshot {}", path.display()),
                    Err(e) => println!("movies: the screenshot failed: {e}"),
                }
            }
            return Ok(());
        }
        match (s.travel.as_mut(), s.drawer.as_mut()) {
            (None, Some(d)) => d.presented(device, queue),
            (Some(t), _) => {
                t.presented += 1;
                // The loading screen's screenshot, beside the start shot, once it has shown a few frames.
                if !t.shot_taken
                    && t.presented >= crate::loading_screen::SHOT_FRAME
                    && let Some(base) = s.spec.window.as_ref().and_then(|w| w.screenshot.as_ref())
                {
                    t.shot_taken = true;
                    let path = beside(base, "loading");
                    if let Some(dir) = path.parent() {
                        let _ = std::fs::create_dir_all(dir);
                    }
                    // Lane R7-POLISH: with the level's picture when one read.
                    let rgba = match &t.art {
                        Some(a) => crate::loading_screen::rgba_art(s.size, &s.message, a, Some(t.started.elapsed())),
                        None => crate::loading_screen::rgba(s.size, &s.message, Some(t.started.elapsed())),
                    };
                    match ow_assets::png::encode(s.size.0, s.size.1, &rgba).map_err(|e| e.to_string()).and_then(|png| {
                        std::fs::write(&path, png).map_err(|e| e.to_string())
                    }) {
                        Ok(()) => println!("travel: loading screen screenshot {} (memory {})", path.display(), resident_text()),
                        Err(e) => println!("travel: the loading screen screenshot failed: {e}"),
                    }
                }
                Ok(())
            }
            (None, None) => Ok(()),
        }
    }
}
