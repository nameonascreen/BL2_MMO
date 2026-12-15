//! Owner: BL2_MMO fork. Bringing the play world up for play in the host, as `ow-cli`'s combat map route does: the
//! world's globals, the engine's local player, the game info, the begin-play pass and the local player's play actor
//! (`ow_world::world::mapload::{bringup, game_info, player}`, upstream's own rules from NATIVE_MAP_LOAD.md).
//!
//! AI-assisted (Claude Code, BL2_MMO fork).
//!
//! **What the fork adds** is the call site only: upstream wrote and tested the routines, and its play world never
//! called them, so the map stayed "not begun". Here, in `ParityMode::Off`, [`set_up_before_load`] runs before the map
//! load and [`bring_up`] after it. Every failure the bring-up records (an event that hits an unwritten native, per
//! actor) is counted and gone past, as upstream's routine already does; the counts go into the load summary
//! ([`BringUpReport::lines`]). A refusal of the whole bring-up, or of the play-actor spawn, is reported too and leaves
//! the world as the map load placed it: the world still ticks.
//!
//! **Harness inputs** (as the CLI's map route; UNVERIFIED in game): the globals object from class defaults with
//! `TheGlobalsDefinition` set to [`GLOBALS_DEFINITION`]; one [`LOCAL_PLAYER_CLASS`] made from class defaults; the game
//! info class from the install's configured default; the play-actor spawn with the map's name as URL, the empty net id
//! and the simulated-proxy remote role.

use std::path::Path;

use ow_core::ObjectPath;
use ow_object::ids::{ObjRef, PropAddr};
use ow_object::value::Value;
use ow_vm::error::VmError;
use ow_world::actors::ROLE_SIMULATED_PROXY;
use ow_world::world::World;
use ow_world::world::mapload::LevelReport;
use ow_world::world::mapload::bringup::{BringUpOptions, RouteMode, bring_up_map_for_play};
use ow_world::world::mapload::game_info::{GameInfoInput, installed_default_game};
use ow_world::world::mapload::player::{NetIdAnswer, PlayActorInput, PlayActorOutcome, make_local_player, spawn_play_actor};

/// The globals definition the map route installs (as `ow-cli`'s).
pub const GLOBALS_DEFINITION: &str = "GD_Globals.General.Globals";
/// The engine's local-player class.
pub const LOCAL_PLAYER_CLASS: &str = "Engine.LocalPlayer";

/// What the bring-up did, as plain data for the load summary.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BringUpReport {
    pub lines: Vec<String>,
    /// BL2_MMO fork: the NATIVE_MAP_LOAD.md sections (2, 3, 4) whose step this bring-up ran, so the load summary
    /// stops listing them as pending.
    pub done_sections: Vec<u8>,
}

fn script(message: String) -> VmError {
    VmError::Script { function: "the host's map route".into(), message }
}

/// Each placed actor's `WorldInfo` field: the world's one world info (the persistent level's, index 0), on every actor
/// in the world's list whose field holds None. Returns how many were set.
///
/// `Actor.WorldInfo` is declared `const transient`, so no level file carries it and the engine sets it natively.
/// NATIVE_ENGINE_CORE.md ("Lookups") records that the field is the same object as the world's world info, which
/// fixes the value. **When** the engine writes it for a loaded actor (at load, or as the level is initialized before
/// begin play) is not read; here it is written before the begin-play pass, which is the first reader (UNVERIFIED).
pub fn set_world_info(world: &mut World) -> Result<usize, VmError> {
    let list: Vec<ObjRef> = world.actors().borrow().list().to_vec();
    let Some(&info) = list.first() else { return Ok(0) };
    let space = &mut world.vm.space;
    let mut n = 0;
    for o in list {
        let class = space.heap.get(o)?.class;
        let Some(p) = space.prop(class, "WorldInfo") else { continue };
        if matches!(space.read(o, PropAddr::scalar(p))?, Value::Object(None)) {
            space.write(o, PropAddr::scalar(p), Value::Object(Some(info)))?;
            n += 1;
        }
    }
    Ok(n)
}

/// The levels' navigation, cover and pylon lists joined onto the world's (`ow_world::world::nav_join`, NATIVE_MAP_LOAD.md
/// section 5), for each level whose pairs the map load located (`mapload::locate_list_pairs`, a fitted search checked
/// by structural oracles: UNVERIFIED). Before the begin-play pass, as the note's schedule puts the persistent level's
/// join; the streamed levels join after it in `StreamingLevels` order, each in front (the note leaves the order at load
/// open: UNVERIFIED). A level not located is reported and not joined.
pub fn join_lists(world: &mut World, levels: &[LevelReport], report: &mut BringUpReport) {
    let Some(&info) = world.actors().borrow().list().first() else { return };
    let (mut joined, mut empty) = (0, 0);
    for level in levels {
        match &level.list_pairs {
            Some(lists) => match ow_world::world::nav_join::join_level_lists(&mut world.vm, info, lists) {
                Ok(_) => joined += 1,
                Err(e) => report.lines.push(format!("bring-up: level {} lists not joined: {e}", level.name)),
            },
            None => {
                empty += 1;
                report.lines.push(format!("bring-up: level {} lists: {}", level.name, level.list_pairs_note));
            }
        }
    }
    report.lines.push(format!("bring-up: navigation lists joined for {joined} levels, {empty} not located"));
}

/// The native packs and engine set-up the CLI's combat world registers beyond the host's (Off only).
pub fn register_packs(world: &mut World) -> Result<(), VmError> {
    use ow_vm::api::NativePack;
    // The skeletal mesh data layer, over the meshes' own package exports (`super::skeleton`).
    if world.vm.service::<ow_world::world::skeletal::SkeletalMeshes>().is_none() {
        ow_world::world::skeletal::SkeletalMeshes::install(&mut world.vm, Box::new(super::skeleton::PackageSkeletons))?;
    }
    // Decision 2026-12-13-10: the static meshes' stored bounds, from the mesh exports' own native headers.
    if world.vm.service::<ow_world::world::static_bounds::StaticMeshBounds>().is_none() {
        ow_world::world::static_bounds::StaticMeshBounds::install(
            &mut world.vm,
            Box::new(|pkg, index| {
                let class = pkg.object(index).ok().and_then(|e| pkg.path_of(e.class).ok()).unwrap_or_default();
                if !class.ends_with(".StaticMesh") {
                    return Ok(None);
                }
                let prefix = ow_object::prefix::PropertyPrefix::Ordinary.bytes();
                let mesh = ow_assets::mesh::read_mesh(pkg, index, prefix, &ow_package::props::NoArrayTypes).map_err(|e| e.to_string())?;
                let h = mesh.header_floats;
                Ok(Some(([h[0], h[1], h[2]], [h[3], h[4], h[5]])))
            }),
        )?;
    }
    if world.vm.service::<ow_world::world::aim_profiles::AimProfiles>().is_none() {
        ow_world::world::aim_profiles::AimProfiles::install(&mut world.vm, Box::new(super::skeleton::AssetProfiles))?;
    }
    // BL2_MMO fork (decision 2026-12-11-07): `Behavior_TriggerDialogEvent` through the dialog port
    // (`ow_mission::dialog`, NATIVE_DIALOG.md) instead of its script, which stops at the unbound native. No line
    // player is set, so a triggered line does not start and the behavior's Finished output fires at once, the note's
    // rule for a line that cannot play (no audio for dialog yet).
    let has_dialog = ow_behavior::registry::install(&mut world.vm)?
        .try_borrow()
        .map_err(|_| VmError::ServiceBorrowed("ow_behavior::registry::Registry"))?
        .contains(ow_mission::dialog::BEHAVIOR_CLASS);
    if !has_dialog {
        let dialog = std::rc::Rc::new(std::cell::RefCell::new(ow_mission::dialog::DialogSystem::new(None)));
        ow_mission::dialog::register(&mut world.vm, dialog.clone())?;
        // Decision 2026-12-12-15: the host's line player (Wwise audio when the play mode has it).
        super::dialog::install(&mut world.vm, dialog)?;
    }
    // No mission started yet: the behavior kernel's mission conditions answer from that (`ow_mission::conditions`).
    ow_mission::conditions::install_no_missions(&mut world.vm)?;
    // Upstream's harness setting for a world with no collision service: no touch begins or ends (hub ruling on
    // review of #802), logged as a harness input.
    if world.vm.service::<ow_world::world::proxy_natives::NothingTouched>().is_none() {
        ow_world::world::proxy_natives::enable_nothing_touched(&mut world.vm)?;
    }
    // Upstream's two Off harness settings for a world without the presentation and touch layers (hub ruling
    // 2026-12-04-05): `SetHidden` on an actor with components and `SetRotation`/`NoFailSetPawnLocation` on a colliding
    // actor go ahead, each logged (the log is tallied per frame, `world::step`).
    if world.vm.service::<ow_combat::bleed_natives::HeadlessPresentation>().is_none() {
        ow_combat::bleed_natives::enable_headless_presentation(&mut world.vm)?;
    }
    if world.vm.service::<ow_combat::bleed_natives::HeadlessNoGeometryTeleport>().is_none() {
        ow_combat::bleed_natives::enable_headless_no_geometry_teleport(&mut world.vm)?;
    }
    // The fork's counted pawn spawn fallback (`ow_world::fork_spawn`): on in the host.
    if world.vm.service::<ow_world::world::anim_tree_copy::InheritedFixUps>().is_none() {
        world.vm.add_service(ow_world::world::anim_tree_copy::InheritedFixUps::default())?;
    }
    // BL2_MMO fork (decision 2026-12-06-02): the loot natives (`ItemPool.SpawnBalancedInventoryFromPool` and its
    // set-up, NATIVE_LOOT.md through `ow_combat::loot`), which upstream binds for its combat run only, so chests and
    // item spawners can roll their pools. A key another pack bound first keeps its binding (the error is reported).
    if let Err(e) = ow_combat::loot::enable(&mut world.vm) {
        world.vm.log.push(format!("bring-up: the loot natives not bound: {e}"));
    }
    if world.vm.service::<ow_world::fork_spawn::SpawnFallbacks>().is_none() {
        world.vm.add_service(ow_world::fork_spawn::SpawnFallbacks::default())?;
        world.vm.add_service(ow_world::fork_spawn::BuiltBodies::default())?;
    }
    ow_combat::hit::Pack.register(&mut world.vm)?;
    // Lane R6-DAMAGE: the host's reading of WillowCoopGameInfo.IsFriendlyFire's four unnamed parts (logged harness
    // input, UNVERIFIED; `ow_combat::link34::CoopFriendlyFireReading`), so play's hits on world pawns get past the
    // friendly-fire test of `Pawn.TakeDamage`.
    if world.vm.service::<ow_combat::link34::CoopFriendlyFireReading>().is_none() {
        ow_combat::link34::enable_coop_friendly_fire_reading(&mut world.vm)?;
    }
    super::damage::register(&mut world.vm)?; // Lane R6-DAMAGE: the knockback body getter (a reading)
    // Lane R6-DAMAGE: a kill's XP presentation and telemetry hooks answer by the hub-ruled headless stand-in
    // (decision 2026-12-04-26, `ow_combat::xp`), as upstream's combat run enables it.
    ow_combat::xp::enable_headless_xp_presentation_no_op(&mut world.vm)?;
    // Lane R6-DAMAGE: the host keeps no damage statistics (`ow_combat::links1314::DamageStatsNotKept`, counted).
    if world.vm.service::<ow_combat::links1314::DamageStatsNotKept>().is_none() {
        ow_combat::links1314::enable_damage_stats_not_kept(&mut world.vm)?;
    }
    ow_skills::action_skill::manager::Pack.register(&mut world.vm)?;
    // Upstream's skill natives (IsSkillActive, the grade test, modifier values, skill state): a save load reaches them.
    if let Err(e) = ow_skills::action_skill::Pack.register(&mut world.vm) {
        eprintln!("ow-host: upstream's skill natives did not bind whole: {e}");
    }
    ow_world::world::pawn_data::Pack.register(&mut world.vm)?;
    ow_skills::tree::init::Pack.register(&mut world.vm)?;
    // Upstream's skill tree natives (Initialize, UpgradeSkill, SetSkillGrade, points spent, the action skill): a save
    // load and the skill tree reach them.
    if let Err(e) = ow_skills::tree::Pack.register(&mut world.vm) {
        eprintln!("ow-host: upstream's skill tree natives did not bind whole: {e}");
    }
    ow_world::world::online::register_offline_engine(&mut world.vm)?;
    // BL2_MMO fork (decision 2026-12-14-08): with Steam signed in, the engine's subsystem is Steamworks'.
    super::steam_online::install(&mut world.vm)?;
    super::steam_online::register(&mut world.vm)?;
    super::steam_sessions::register(&mut world.vm)?;
    ow_world::world::physx_level::set_physx_level(&mut world.vm, ow_world::world::physx_level::HARNESS_PHYSX_LEVEL)?;
    // Upstream's whole inventory pack (the manager, equip, pickup and spawn natives) when it binds cleanly; otherwise
    // only the pieces the host bound before (BL2_MMO fork: loading a save reaches the manager's natives).
    if let Err(e) = ow_inventory::manager::Pack.register(&mut world.vm) {
        eprintln!("ow-host: upstream's inventory pack did not bind whole: {e}");
    }
    ow_inventory::equip::material_instances::register(&mut world.vm)?;
    ow_inventory::attach_mesh::bind_engine_attach(&mut world.vm)?;
    ow_inventory::globals::register(&mut world.vm)?;
    ow_behavior::kernel::natives::register_kernel_getter(&mut world.vm)?;
    super::fov::register(&mut world.vm)?;
    super::host_noops::register(&mut world.vm)?;
    super::controller::register(&mut world.vm)?;
    super::pause_ticker::register(&mut world.vm)?;
    super::region_stage::register(&mut world.vm)?;
    super::actor_natives::register(&mut world.vm)?;
    super::intrinsic_props::register(&mut world.vm)?;
    super::touch::register(&mut world.vm)?;
    crate::population::natives::register(&mut world.vm)?; // Lane R12-POPULATION
    crate::population::loot::register(&mut world.vm)?; // Lane R13-LOOT
    Ok(())
}

fn set_up_globals(world: &mut World) -> Result<(), VmError> {
    let vm = &mut world.vm;
    let class = vm.find_class("WillowGame.WillowGlobals")?;
    let globals = ow_vm::interp::instantiate_from_defaults(vm, class)?;
    let path = ObjectPath::parse(GLOBALS_DEFINITION).map_err(|e| script(format!("{GLOBALS_DEFINITION}: {e}")))?;
    let found = vm.defs.find(&mut vm.space, &path);
    vm.log.extend(vm.defs.take_log());
    let definition = found?.ok_or_else(|| script(format!("{GLOBALS_DEFINITION}: no package holds it")))?;
    let loaded = vm.defs.ensure_loaded(&mut vm.space, definition);
    vm.log.extend(vm.defs.take_log());
    loaded?;
    ow_inventory::globals::globals_schemas(vm, globals, "the host's globals set-up")?;
    let p = vm
        .space
        .prop(class, "TheGlobalsDefinition")
        .ok_or_else(|| script("WillowGlobals declares no TheGlobalsDefinition".into()))?;
    vm.space.write(globals, PropAddr::scalar(p), Value::Object(Some(definition)))?;
    world.query().try_borrow_mut().map_err(|_| VmError::ServiceBorrowed("WorldQuery"))?.set_globals(globals);
    ow_world::world::pawn_data::set_up(&mut world.vm, globals)?;
    super::damage::install_awareness(&mut world.vm, definition)?; // Lane R6-DAMAGE: the AI's senses for the hit chain
    Ok(())
}

/// Before the map load: the packs, the globals and the local player. Returns the local player, or why there is none
/// (the bring-up then runs without the play-actor step).
pub fn set_up_before_load(world: &mut World, report: &mut BringUpReport) -> Option<ObjRef> {
    if let Err(e) = register_packs(world) {
        report.lines.push(format!("bring-up: native packs: {e}"));
    }
    // The code of interfaces the begin-play natives read tables of, loaded up front (a code load is a store write,
    // which those natives may not make): `AnimNodeSpecialMoveBlend`'s owner check reads SpecialMoveInterface's.
    for path in ["GearboxFramework.SpecialMoveInterface", "WillowGame.IGearLikenessConsumer"] {
        if let Err(e) = world.vm.find_class(path) {
            report.lines.push(format!("bring-up: the code of {path} not loaded: {e}"));
        }
        let keyed = world.vm.space.classes.by_path(path).and_then(|c| world.vm.defs.code().key_of(c)).is_some();
        if !keyed {
            report.lines.push(format!("bring-up: {path} has no code key after its load"));
        }
    }
    if let Err(e) = set_up_globals(world) {
        report.lines.push(format!("bring-up: globals set-up refused: {e}"));
    }
    match make_local_player(world, LOCAL_PLAYER_CLASS) {
        Ok(p) => {
            if let Err(e) = super::controller::set_up_engine_players(&mut world.vm, p) {
                report.lines.push(format!("bring-up: the engine's player objects not set up: {e}"));
            }
            Some(p)
        }
        Err(e) => {
            report.lines.push(format!("bring-up: local player not made: {e}"));
            None
        }
    }
}

/// After the map load: the game info, the begin-play pass and the play actor (module notes).
pub fn bring_up(
    world: &mut World,
    cooked: &Path,
    map: &str,
    player: Option<ObjRef>,
    levels: &[LevelReport],
    report: &mut BringUpReport,
) {
    let default_game = cooked
        .parent()
        .and_then(Path::parent)
        .map(installed_default_game)
        .transpose()
        .unwrap_or_else(|e| {
            report.lines.push(format!("bring-up: the configured default game does not read: {e}"));
            None
        })
        .flatten();
    let input = GameInfoInput { options: "", default_game: default_game.as_deref() };
    // BL2_MMO fork: the steps' end times, for diagnosing loads.
    let bt = std::time::Instant::now();
    let mut steps: Vec<(&str, u128)> = Vec::new();
    match set_world_info(world) {
        Ok(n) => report.lines.push(format!("bring-up: WorldInfo set on {n} placed actors (a const transient field)")),
        Err(e) => report.lines.push(format!("bring-up: WorldInfo not set on the placed actors: {e}")),
    }
    join_lists(world, levels, report);
    steps.push(("world info and lists", bt.elapsed().as_millis()));
    // Every loaded class's interface table resolved now (a set-up step; `CodeIndex::resolve_interfaces` is a load,
    // which the natives that read the tables may not make). The player's classes are loaded first so theirs are too.
    // BL2_MMO fork (decision 2026-12-05-63): `Engine.MaterialInstanceConstant` too, which
    // `GetInstancedMaterialInstanceConstant` makes objects of and may not load itself.
    for path in [
        "WillowGame.WillowPlayerPawn",
        "WillowGame.WillowPlayerController",
        "WillowGame.WillowAIPawn",
        "Engine.MaterialInstanceConstant",
        // The flag expression evaluator's interface test (decision 2026-12-06-02).
        "GearboxFramework.IRuleEngineOwner",
        "GearboxFramework.IFlagProvider",
    ] {
        if let Err(e) = world.vm.find_class(path) {
            report.lines.push(format!("bring-up: class {path} not loaded: {e}"));
        }
    }
    // Its class default too (the instance natives require it built).
    let mic = "Engine.MaterialInstanceConstant";
    let made = world.vm.defs.class_default(&mut world.vm.space, mic);
    let log = world.vm.defs.take_log();
    world.vm.log.extend(log);
    if let Err(e) = made {
        report.lines.push(format!("bring-up: the class default of {mic} not built: {e}"));
    }
    {
        let (code, store) = world.vm.defs.code_mut();
        let keys: Vec<_> = code.classes().map(|(k, _)| k).collect();
        let resolved: usize = keys.into_iter().map(|k| code.resolve_interfaces(store, k)).sum();
        report.lines.push(format!("bring-up: {resolved} interface table entries resolved"));
    }
    steps.push(("classes and interfaces", bt.elapsed().as_millis()));
    if let Ok(name) = ow_core::PackageName::parse(map) {
        let found = super::controller::find_game_sequence(&mut world.vm, &name);
        if let Err(why) = &found {
            report.lines.push(format!("bring-up: the root Kismet sequence not found: {why}"));
        }
        if let Some(g) = world.vm.service::<super::controller::GameSequence>() {
            if let Ok(mut g) = g.try_borrow_mut() {
                g.0 = found;
            }
        }
    }
    steps.push(("game sequence", bt.elapsed().as_millis()));
    // BL2_MMO fork (decision 2026-12-11-15): the pickups' set-up (lane R11-INVENTORY's harness inputs) before begin
    // play, not at the population's start: the levels' own begin-play and load-time behaviors spawn items too (the
    // Echo challenge pickups), and stopped at `SpawnPickupParticles`' missing preload, leaving those pickups unplaced.
    for line in crate::inventory::natives_r11::pickup_world_setup(&mut world.vm) {
        report.lines.push(format!("bring-up: {line}"));
    }
    // BL2_MMO fork (decision 2026-12-13-07): the script sounds go to the Wwise bridge (after the inventory's
    // registrations, whose audio refusals and no-ops these replace).
    if let Err(e) = super::sound::register(&mut world.vm) {
        report.lines.push(format!("bring-up: script sounds not registered: {e}"));
    }
    let up = match bring_up_map_for_play(world, &input, BringUpOptions { reset_time: true, mode: RouteMode::EveryActor }) {
        Ok(up) => up,
        Err(e) => {
            report.lines.push(format!("bring-up refused: {e}"));
            return;
        }
    };
    steps.push(("begin play", bt.elapsed().as_millis()));
    let r = &up.bring_up.routed;
    report.lines.push(format!(
        "bring-up: game info {}; InitGame {}; init pass {}, PreBeginPlay {}, PostBeginPlay {}, SetInitialState {}, \
         static marked {}, destroyed {}; failures {}",
        up.game_info.class,
        if r.init_game { "ran" } else { "not run" },
        r.init_pass,
        r.pre_begin_play,
        r.post_begin_play,
        r.set_initial_state,
        r.marked_static,
        r.destroyed,
        up.bring_up.failures.len()
    ));
    // The begin-play pass (section 2) has run (its failures are counted on the line above); the game info (section 3)
    // counts once its `InitGame` ran.
    report.done_sections.push(2);
    if r.init_game {
        report.done_sections.push(3);
    }
    // Failures by step and first line, with counts, so a run shows what to write next.
    let mut by: ow_core::DetMap<String, (usize, String)> = ow_core::DetMap::new();
    for f in &up.bring_up.failures {
        let text: String = f.text.lines().next().unwrap_or_default().chars().take(220).collect();
        let key = format!("{} {}", f.step, text);
        by.entry(key).or_insert((0, f.class.clone())).0 += 1;
    }
    let mut rows: Vec<_> = by.into_iter().collect();
    rows.sort_by(|a, b| b.1.0.cmp(&a.1.0).then(a.0.cmp(&b.0)));
    for (key, (n, class)) in rows.iter().take(40) {
        report.lines.push(format!("bring-up failure x{n} (first on {class}): {key}"));
    }
    // BL2_MMO fork, a diagnostic: `OW_STATION_TRACE=1` lists the level's travel stations (class, place, flags).
    if std::env::var_os("OW_STATION_TRACE").is_some()
        && let Ok(ts) = world.vm.find_class("WillowGame.TravelStation")
    {
        let list = ow_world::actors::actors_of(&mut world.vm).ok().and_then(|a| a.try_borrow().ok().map(|a| a.list().to_vec())).unwrap_or_default();
        for o in list {
            let Ok(x) = world.vm.space.heap.get(o) else { continue };
            if !world.vm.space.classes.is_child_of(x.class, ts) {
                continue;
            }
            let b = |n: &str| world.vm.space.prop(x.class, n).and_then(|p| world.vm.space.read(o, ow_object::ids::PropAddr::scalar(p)).ok().cloned());
            report.lines.push(format!(
                "station {} at {:?}: bIsCurrentlyActive {:?}, bShouldBeActive {:?}, TravelDefinition {:?}",
                ow_attr::eval::class_path(&world.vm.space, o),
                b("Location").map(|v| format!("{v:?}").chars().filter(|c| c.is_ascii_digit() || *c == '-' || *c == '.' || *c == ',').collect::<String>()),
                b("bIsCurrentlyActive"),
                b("bShouldBeActive"),
                b("TravelDefinition").map(|v| match v { Value::Object(Some(d)) => ow_attr::eval::class_path(&world.vm.space, d), other => format!("{other:?}") })
            ));
        }
    }
    let Some(player) = player else { return };
    // The script player's login runs by default; `OW_NO_SCRIPT_PLAYER=1` turns it off (a way back if it misbehaves on
    // a player's machine). Its pawn spawns and the host's mover drives it (docs/fork/FORK_NOTES.md).
    if std::env::var_os("OW_NO_SCRIPT_PLAYER").is_some() {
        report.lines.push("bring-up: the script player's login not run (OW_NO_SCRIPT_PLAYER is set)".into());
        return;
    }
    // The character the login starts as (`character`), before the login spawns the controller.
    match super::character::choose(&mut world.vm, up.game_info.game) {
        Ok(line) => report.lines.push(format!("bring-up: {line}")),
        Err(e) => report.lines.push(format!("bring-up: character choice refused: {e}")),
    }
    let players = [player];
    let given = PlayActorInput {
        url: map,
        game_players: &players,
        net_id: NetIdAnswer::Empty,
        remote_role: Some(ROLE_SIMULATED_PROXY),
    };
    steps.push(("character", bt.elapsed().as_millis()));
    let steps_line = |steps: &Vec<(&str, u128)>| format!("bring-up steps (ms, end times): {}", steps.iter().map(|(n, t)| format!("{n} {t}")).collect::<Vec<_>>().join(", "));
    match spawn_play_actor(world, player, &given) {
        Ok(PlayActorOutcome::Spawned(c)) => {
            let class = ow_attr::eval::class_path(&world.vm.space, c.controller);
            report.lines.push(format!("bring-up: local player logged in, play actor {class}"));
            report.done_sections.push(4);
        }
        Ok(other) => report.lines.push(format!("bring-up: the local-player spawn answered {other:?}")),
        Err(e) => report.lines.push(format!("bring-up: the local-player spawn refused: {e}")),
    }    steps.push(("player login", bt.elapsed().as_millis()));
    report.lines.push(steps_line(&steps));
}
