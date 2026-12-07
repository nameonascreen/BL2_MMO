//! Owner: lane V2-MOVERS (BL2_MMO visual parity plan). Placed actors drawn where and whether the game draws them: the
//! start-of-play visibility of the static plan's placements, and the movers (InterpActors, interactive objects, wiring
//! actors) drawn each play frame at the pose the world simulation gives them.
//!
//! AI-assisted (Claude Code, BL2_MMO fork). Decision: `docs/decisions/2026-12/2026-12-06-14-*`.
//!
//! **Start visibility** ([`read_start_visibility`]). Besides a placement's serialized flags (component `HiddenGame`,
//! owner `bHidden`, [`crate::scene::Placement::is_hidden`]), two Kismet rules of the loaded levels decide what is
//! drawn when play starts:
//! - **Level visibility.** A streaming level that some `Engine.SeqAct_LevelVisibility` op of the loaded levels names
//!   (`LevelName`) is hidden at start, unless the load pass below leaves its last such action at "Make Visible". Stock
//!   UE3 shows a `LevelStreamingKismet` level only when Kismet asks; the levels no visibility op names are drawn as
//!   before (the game shows them, by whatever loads them: in Sanctuary only a play-in-editor sequence streams them).
//!   On Sanctuary this hides `Sanctuary_Outer`, the Episode 8 take-off set (the "teleported Sanctuary" copy of the
//!   town on `Prop_Skybox.Meshes.SanctuarySky`, `InterpActor_29` and its neighbours): its only "Make Visible" is fired
//!   by the mission remote event `SanctuaryFlying` of `GD_Episode08.M_Ep8_SanctuaryTakesOff`, and `SanctuaryGround`
//!   hides it again (both read with `ow-package --kismet-run`). UNVERIFIED in game.
//!   Lane V2-STREAMING: the level decision is now `crate::streaming`'s (this rule is its fourth step), and the load
//!   pass records every level op (`SeqAct_LevelStreaming`, `SeqAct_MultiLevelStreaming`, `SeqAct_LevelVisibility`).
//! - **Toggle Hidden at load.** `Engine.SeqAct_ToggleHidden` ops the load pass reaches set their `Target` actors'
//!   hidden state ("Hide", "UnHide", "Toggle"), applied in the order they run over the owner's serialized `bHidden`.
//!   UNVERIFIED in game.
//!
//! **The load pass.** Every `Engine.Sequence` export of each loaded level is run through `ow_mission`'s executor (a
//! store and object space of its own, so nothing is loaded into the scene's): each level-load event
//! (`crate::world::matinee::LOAD_EVENTS`) fires the outputs the world's Kismet runtime fires
//! (`crate::world::kismet::LOAD_OUTPUTS`, else output 0), then the executor runs, its clock advanced until idle (at most
//! [`DRAIN_STEPS`] steps of [`DRAIN_SECONDS`]). The two op classes above are recorded and fire their output 0; every
//! other world-acting op fires nothing, so a visibility action behind one (a Matinee's finish, a delay the executor
//! does not run) is not reached and is counted in [`StartVisibility::lines`] only as part of the executor's errors.
//! Links between sequences (a subsequence's activation) are not followed: each sequence runs on its own.
//!
//! **Movers** ([`PlanMovers`], [`MoverAnimator`]). In play, every drawn placement whose owner is one of
//! [`MOVER_CLASSES`] is recorded with its batch slots. A mover hidden at start by its owner's flags (not its level, nor
//! its component's `HiddenGame`, which the world does not change) is uploaded too, as a zero matrix that draws no
//! pixel, so the world can show it. Each frame the world's read-back ([`read_movers`]: `Location`, `Rotation`,
//! `DrawScale`, `DrawScale3D`, `bHidden`, `Base` of each mover actor) gives the actor's pose: the component's
//! serialized pose under the actor's current one ([`crate::draw::world_affine`]). An actor the world did not move whose
//! `Base` moved follows it rigidly (its start transform times the inverse of the base's start, times the base's
//! current; one level of base). Instances are rewritten only when their transform or hidden state changes. A pose that
//! would flip the instance's mirroring is not applied (counted). UNVERIFIED in game: the world's Matinee and Kismet are
//! the fork's (`crate::world::kismet`), and the game's attachment rules (`bHardAttach`, relative pose) are not read.

use std::path::Path;
use std::rc::Rc;
use std::cell::RefCell;

use ow_core::{DetMap, ParityMode};
use ow_mission::kismet::{Kismet, property};
use ow_object::decode::{DecodeState, ValueCx};
use ow_object::heap::{ObjectSpace, Origin};
use ow_object::ids::{ObjRef, PropAddr};
use ow_object::reflect::CodeIndex;
use ow_object::value::Value;
use ow_package::PackageId;
use ow_package::store::PackageStore;

use crate::draw::{BatchKey, Instance, world_affine};
use crate::frame::{Affine, Mat4};
use crate::scene::{ActorPose, ComponentPose, ExportKey, Placement, Pose, Scene};
use ow_core::units::Rotator;

/// The owner classes whose placements may move or be shown and hidden in play (exact class paths, as
/// [`crate::scene::PLACED_OWNER_CLASSES`] gives them; a static mesh actor is static).
pub const MOVER_CLASSES: [&str; 3] = [
    "Engine.InterpActor",
    "WillowGame.WillowInteractiveObject",
    "GearboxFramework.WiringActor",
];

/// The Kismet op that shows and hides a streaming level.
pub const LEVEL_VISIBILITY_CLASS: &str = "Engine.SeqAct_LevelVisibility";
/// The Kismet op that hides and shows actors.
pub const TOGGLE_HIDDEN_CLASS: &str = "Engine.SeqAct_ToggleHidden";
/// The executor's clock steps after a load pass, and their length in seconds.
pub const DRAIN_STEPS: usize = 30;
pub const DRAIN_SECONDS: f64 = 1.0;

/// Why a placement is not drawn at start.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum HiddenBy {
    /// Its component's serialized `HiddenGame`.
    ComponentFlag,
    /// Its owner's serialized `bHidden` (and no load-time "UnHide").
    OwnerFlag,
    /// Its level is hidden at start (level visibility rule).
    Level,
    /// A Toggle Hidden op of the load pass hid its owner.
    ToggledAtLoad,
}

impl HiddenBy {
    pub fn text(self) -> &'static str {
        match self {
            HiddenBy::ComponentFlag => "component HiddenGame",
            HiddenBy::OwnerFlag => "owner bHidden",
            HiddenBy::Level => "level hidden at start",
            HiddenBy::ToggledAtLoad => "Toggle Hidden at load",
        }
    }
}

/// What the load pass found (module documentation).
#[non_exhaustive]
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StartVisibility {
    /// By level index ([`Scene::levels`]): why the level is hidden at start.
    pub hidden_levels: DetMap<u32, String>,
    /// By (level index, actor path in its file): the owner's hidden state after the load pass's Toggle Hidden ops,
    /// as a list of actions applied in order ("hide", "unhide", "toggle").
    pub toggled: DetMap<(u32, String), Vec<String>>,
    /// Report lines: sequences run, visibility ops found, errors.
    pub lines: Vec<String>,
    /// Lane V2-STREAMING hook: the map's streamed levels, their start state and what play can change
    /// (`crate::streaming`); it decides [`StartVisibility::hidden_levels`].
    pub streaming: crate::streaming::Streaming,
    /// Lane V4-MAPFX hook: the load pass's `SeqAct_Toggle` actions and the Kismet that names each placed emitter
    /// (`crate::particles::placed`).
    pub particle_activation: crate::particles::placed::Activation,
}

/// One recorded world-acting op of a load pass.
#[derive(Debug, Clone)]
enum Recorded {
    Hidden { package: PackageId, actor: String, desc: String },
}

/// The decision for a level named by visibility ops: hidden unless its last load-pass action made it visible.
/// `actions` are the input descriptions of the load pass's actions on it, in order.
pub fn level_hidden_at_start(actions: &[String]) -> bool {
    !actions.last().is_some_and(|d| d.eq_ignore_ascii_case("make visible"))
}

/// The owner's hidden state after `actions` ("hide", "unhide", "toggle", any case; others leave it) from `serialized`.
pub fn apply_toggles(serialized: bool, actions: &[String]) -> bool {
    actions.iter().fold(serialized, |h, a| match a.to_ascii_lowercase().as_str() {
        "hide" => true,
        "unhide" => false,
        "toggle" => !h,
        _ => h,
    })
}

/// Reads the start visibility of `scene`'s levels from their Kismet, through a store of `cooked` of its own (module
/// documentation). Failures are reported in [`StartVisibility::lines`] and leave the levels as they were.
pub fn read_start_visibility(cooked: &Path, scene: &Scene) -> StartVisibility {
    let mut out = StartVisibility::default();
    let mut store = match PackageStore::open(cooked.to_path_buf()) {
        Ok(s) => s,
        Err(e) => {
            out.lines.push(format!("start visibility not read: {e}"));
            return out;
        }
    };
    let mut code = CodeIndex::new();
    let mut space = ObjectSpace::new();
    let mut state = DecodeState::new();
    let mut cx = ValueCx::new(&mut store, &mut code, &mut space, &mut state, ParityMode::Off);
    let (Ok(sequence_class), Ok(_visibility_class)) = (
        cx.code.find_class(cx.store, "Engine.Sequence"),
        cx.code.find_class(cx.store, LEVEL_VISIBILITY_CLASS),
    ) else {
        out.lines.push("start visibility not read: Engine.Sequence or the level visibility op does not resolve".into());
        return out;
    };
    // A load event class this install does not have is reported and left out.
    let mut load_classes = Vec::new();
    for class in crate::world::matinee::LOAD_EVENTS {
        match cx.code.find_class(cx.store, class) {
            Ok(c) => load_classes.push(c),
            Err(e) => out.lines.push(format!("start visibility: load event class {class} does not resolve ({e})")),
        }
    }
    // Lane V2-STREAMING hook: every level op's levels, and the load pass's level actions (`crate::streaming`).
    let mut named: crate::streaming::Named = DetMap::new();
    let level_actions: Rc<RefCell<Vec<crate::streaming::KismetAction>>> = Rc::default();
    let recorded: Rc<RefCell<Vec<Recorded>>> = Rc::default();
    let mut particle_scan = crate::particles::placed::LoadScan::default(); // Lane V4-MAPFX hook
    let mut level_packages: DetMap<PackageId, u32> = DetMap::new();
    let (mut sequences, mut unread, mut events, mut errors) = (0usize, 0usize, 0usize, 0usize);
    let mut error_kinds: DetMap<String, usize> = DetMap::new();
    for (li, level) in scene.levels.iter().enumerate() {
        let Ok(package) = cx.code.package(cx.store, &level.name) else {
            out.lines.push(format!("start visibility: level {} not found in the store", level.name));
            continue;
        };
        level_packages.insert(package, li as u32);
        let pkg = cx.store.shared(package);
        let mut paths = Vec::new();
        for (i, exported) in pkg.exports.iter().enumerate() {
            let Ok(Some(class)) = cx.code.class_at(cx.store, package, exported.class) else { continue };
            if cx.code.is_child_of(class, sequence_class)
                && let Ok(path) = pkg.path_of(i as i32 + 1)
            {
                paths.push(path);
            }
        }
        for path in paths {
            sequences += 1;
            let Ok(mut k) = Kismet::new(&mut cx, package, &path) else {
                unread += 1;
                continue;
            };
            // Lane V2-STREAMING hook: the level ops (visibility and streaming) are counted and recorded there.
            crate::streaming::scan_ops(&k, &cx, &mut named);
            crate::streaming::handle_ops(&mut k, &level_actions);
            // Lane V4-MAPFX hook: SeqAct_Toggle at load, and the ops that name placed emitters.
            particle_scan.bind(&mut k);
            particle_scan.scan(&mut k, &mut cx);
            let sink = Rc::clone(&recorded);
            k.handle(
                TOGGLE_HIDDEN_CLASS,
                Rc::new(move |k: &mut Kismet, cx: &mut ValueCx<'_>, op: usize, input: i32| {
                    let desc = k.input_desc(cx, op, input)?;
                    for var in k.variables(cx, op, "Target")? {
                        let Some(Value::Object(Some(o))) = property(cx.space, var, "ObjValue")? else { continue };
                        let Ok(object) = cx.space.heap.get(o) else { continue };
                        if let Origin::Resource { package, index } | Origin::Export { package, index } = object.origin
                            && let Ok(actor) = cx.store.get(package).path_of(index)
                        {
                            sink.borrow_mut().push(Recorded::Hidden { package, actor, desc: desc.clone() });
                        }
                    }
                    let _ = k.fire(cx, op, 0);
                    Ok(())
                }),
            );
            for op in 0..k.ops().len() {
                let class = k.ops()[op].class;
                if !load_classes.iter().any(|&c| cx.code.is_child_of(class, c)) {
                    continue;
                }
                events += 1;
                let mut fired = false;
                for desc in crate::world::kismet::LOAD_OUTPUTS {
                    if let Ok(Some(i)) = k.output_index(&cx, op, desc) {
                        let _ = k.fire(&mut cx, op, i);
                        fired = true;
                    }
                }
                if !fired {
                    let _ = k.fire(&mut cx, op, 0);
                }
            }
            if k.run(&mut cx).is_err() {
                errors += 1;
            }
            for _ in 0..DRAIN_STEPS {
                if k.idle() || k.tick(&mut cx, DRAIN_SECONDS).is_err() {
                    break;
                }
            }
            particle_scan.ran(&k); // Lane V4-MAPFX hook
            errors += k.errors.len();
            for e in &k.errors {
                // The error's kind: its text after the op's name.
                let kind = e.split_once(": ").map_or(e.as_str(), |(_, t)| t);
                let kind = kind.split_once(": ").map_or(kind, |(t, _)| t);
                let kind = kind.split_once(" (").map_or(kind, |(t, _)| t).to_string();
                *error_kinds.entry(kind).or_default() += 1;
            }
        }
    }
    // Lane V2-STREAMING hook: the streamed levels' start states decide which levels are hidden at start.
    let recorded = recorded.borrow();
    let streaming = crate::streaming::read(&mut cx, scene, &level_actions.borrow(), &named);
    for level in &streaming.levels {
        if !level.start.shown() {
            out.hidden_levels.insert(level.scene, level.why.clone());
        }
    }
    out.lines.extend(streaming.lines.iter().cloned());
    // Lane V4-MAPFX hook: the placed emitters' activation, by level index.
    out.particle_activation = particle_scan.finish(&level_packages);
    out.lines.extend(out.particle_activation.lines.iter().cloned());
    out.streaming = streaming;
    for r in recorded.iter() {
        if let Recorded::Hidden { package, actor, desc } = r
            && let Some(&li) = level_packages.get(package)
        {
            out.toggled.entry((li, actor.clone())).or_default().push(desc.clone());
        }
    }
    for ((li, actor), actions) in &out.toggled {
        let level = scene.levels.get(*li as usize).map_or("?", |l| l.name.as_str());
        out.lines.push(format!("Toggle Hidden at load: {level} {actor} [{}]", actions.join(", ")));
    }
    for (kind, n) in &error_kinds {
        out.lines.push(format!("load pass executor error x{n}: {kind}"));
    }
    out.lines.push(format!(
        "load pass: {sequences} sequences ({unread} unread), {events} load events, {} level op(s) over {} level(s), \
         {} Toggle Hidden target(s), {errors} executor error(s)",
        named.values().flat_map(|m| m.values()).sum::<usize>(),
        named.len(),
        out.toggled.len()
    ));
    out
}

/// The actor path of an attached placement (its component's outer), or `None` for a collection placement.
pub fn actor_path(p: &Placement) -> Option<&str> {
    match p.pose {
        Pose::Attached { .. } => p.path.rsplit_once('.').map(|(a, _)| a),
        Pose::Collection { .. } => None,
    }
}

/// How the plan treats one placement at start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartState {
    Drawn,
    /// Not drawn, and not uploaded.
    Hidden(HiddenBy),
    /// Not drawn at start, uploaded as a zero matrix so the world can show it (a mover in play).
    HiddenMover(HiddenBy),
}

/// The plan's options for this lane: the start visibility, and whether movers are kept for animation (play).
#[non_exhaustive]
#[derive(Debug, Clone, Default)]
pub struct Visibility {
    pub start: StartVisibility,
    pub animate: bool,
}

impl Visibility {
    pub fn new(start: StartVisibility, animate: bool) -> Visibility {
        Visibility { start, animate }
    }

    /// The start state of `p` at `key` (module documentation).
    pub fn state(&self, key: &ExportKey, p: &Placement) -> StartState {
        if p.hidden.hidden_game {
            return StartState::Hidden(HiddenBy::ComponentFlag);
        }
        if self.start.hidden_levels.contains_key(&key.level) {
            // Lane V2-STREAMING hook: in play, a level play can show is uploaded hidden (its own flags still apply).
            if self.streams(key.level) {
                return match self.owner_hidden(key, p) {
                    Some(why) => self.hidden(p, why),
                    None => StartState::HiddenMover(HiddenBy::Level),
                };
            }
            return StartState::Hidden(HiddenBy::Level);
        }
        match self.owner_hidden(key, p) {
            Some(why) => self.hidden(p, why),
            None => StartState::Drawn,
        }
    }

    /// Lane V2-STREAMING hook: whether play may show and hide level `level` (a dynamic level, and the plan animates).
    pub fn streams(&self, level: u32) -> bool {
        self.animate && self.start.streaming.dynamic.contains(&level)
    }

    /// Why `p`'s owner is hidden at start, whatever its level (its serialized flag and the load-time toggles).
    pub fn owner_hidden(&self, key: &ExportKey, p: &Placement) -> Option<HiddenBy> {
        let toggles = actor_path(p).and_then(|a| self.start.toggled.get(&(key.level, a.to_string())));
        let owner = match toggles {
            Some(t) => apply_toggles(p.hidden.owner_hidden, t).then_some(HiddenBy::ToggledAtLoad),
            None => p.hidden.owner_hidden.then_some(HiddenBy::OwnerFlag),
        };
        match owner {
            // A serialized bHidden toggled to the same state is still the owner flag's.
            Some(HiddenBy::ToggledAtLoad) if p.hidden.owner_hidden => Some(HiddenBy::OwnerFlag),
            other => other,
        }
    }

    fn hidden(&self, p: &Placement, why: HiddenBy) -> StartState {
        if self.animate && is_mover(p) {
            StartState::HiddenMover(why)
        } else {
            StartState::Hidden(why)
        }
    }
}

/// The start state of `p` with `visibility` when given, else by its serialized flags alone (the plan before this lane).
pub fn start_state(visibility: Option<&Visibility>, key: &ExportKey, p: &Placement) -> StartState {
    match visibility {
        Some(v) => v.state(key, p),
        None if p.hidden.hidden_game => StartState::Hidden(HiddenBy::ComponentFlag),
        None if p.hidden.owner_hidden => StartState::Hidden(HiddenBy::OwnerFlag),
        None => StartState::Drawn,
    }
}

/// An attached placement of a [`MOVER_CLASSES`] owner.
pub fn is_mover(p: &Placement) -> bool {
    matches!(p.pose, Pose::Attached { .. }) && MOVER_CLASSES.contains(&p.owner_class.as_str())
}

/// One mover placement of the plan.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq)]
pub struct MoverEntry {
    /// The owner's full path as the world names it: level package name, then its path in the file.
    pub actor: String,
    pub start: ActorPose,
    pub component: ComponentPose,
    /// Hidden at start (uploaded as a zero matrix).
    pub hidden_at_start: bool,
    /// Lane V2-STREAMING hook: its level's name, and whether its owner is hidden at start whatever its level.
    pub level: String,
    pub owner_hidden_at_start: bool,
    /// The start transform mirrors.
    pub mirrored: bool,
    /// Each section's batch and instance slot.
    pub slots: Vec<(BatchKey, u32)>,
}

/// What the plan recorded for this lane.
#[non_exhaustive]
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PlanMovers {
    pub entries: Vec<MoverEntry>,
    /// Placements not drawn at start, by reason.
    pub hidden: DetMap<HiddenBy, usize>,
    /// Hidden at start and uploaded for the world to show.
    pub hidden_movers: usize,
    /// The level visibility and load pass lines.
    pub lines: Vec<String>,
    /// Lane V2-STREAMING hook: the dynamic levels' instances (`crate::streaming`).
    pub levels: crate::streaming::PlanLevels,
    /// Lane V3-SHADOWS hook: every mover placement's section instances (component, batch, index), animated or not:
    /// the dynamic shadow casters (`crate::lighting::shadows`).
    pub casters: Vec<(ExportKey, BatchKey, u32)>,
}

impl PlanMovers {
    /// Counts a placement not drawn at start.
    pub fn count_hidden(&mut self, why: HiddenBy) {
        *self.hidden.entry(why).or_default() += 1;
    }

    /// Starts an entry for a drawn (or hidden-mover) placement of `scene` at `key`, when it is a mover and the plan
    /// animates; returns its index for [`PlanMovers::slot`].
    pub fn begin(&mut self, visibility: Option<&Visibility>, scene: &Scene, key: &ExportKey, p: &Placement, hidden: bool, mirrored: bool) -> Option<usize> {
        if !visibility.is_some_and(|v| v.animate) || !is_mover(p) {
            return None;
        }
        let Pose::Attached { actor, component } = p.pose else { return None };
        let level = scene.levels.get(key.level as usize)?;
        self.entries.push(MoverEntry {
            actor: format!("{}.{}", level.name, actor_path(p)?),
            start: actor,
            component,
            hidden_at_start: hidden,
            level: level.name.clone(),
            owner_hidden_at_start: visibility.is_some_and(|v| v.owner_hidden(key, p).is_some()),
            mirrored,
            slots: Vec::new(),
        });
        self.hidden_movers += usize::from(hidden);
        Some(self.entries.len() - 1)
    }

    /// Records a section instance of entry `entry`.
    pub fn slot(&mut self, entry: Option<usize>, batch: BatchKey, index: usize) {
        if let Some(e) = entry.and_then(|e| self.entries.get_mut(e)) {
            e.slots.push((batch, u32::try_from(index).unwrap_or(u32::MAX)));
        }
    }

    /// Lane V3-SHADOWS hook: records a section instance of a mover placement as a dynamic shadow caster.
    pub fn caster(&mut self, p: &Placement, key: &ExportKey, batch: BatchKey, index: usize) {
        if is_mover(p) {
            self.casters.push((*key, batch, u32::try_from(index).unwrap_or(u32::MAX)));
        }
    }

    /// One summary line.
    pub fn summary(&self) -> String {
        let hidden: Vec<String> = self.hidden.iter().map(|(k, n)| format!("{n} {}", k.text())).collect();
        format!(
            "movers: {} mover placements kept for animation ({} hidden at start, uploaded); not drawn at start: {}",
            self.entries.len(),
            self.hidden_movers,
            if hidden.is_empty() { "none".to_string() } else { hidden.join(", ") }
        )
    }
}

/// An instance that draws no pixel: every vertex at the origin.
pub fn zero_instance() -> Instance {
    let mut i = Instance::new(&Affine::IDENTITY);
    i.world = Mat4 { cols: [[0.0; 4]; 4] };
    i
}

/// One mover actor as the world's tick left it (module documentation).
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq)]
pub struct MoverActor {
    /// Level package name, then its path in the file (as [`crate::world::PawnActor::path`]).
    pub path: String,
    pub location: [f32; 3],
    pub rotation: Rotator,
    pub draw_scale: Option<f32>,
    pub draw_scale3d: Option<[f32; 3]>,
    pub hidden: bool,
    /// Its `Base` actor's path, when it has one.
    pub base: Option<String>,
}

impl MoverActor {
    pub fn new(path: &str, location: [f32; 3], rotation: Rotator) -> MoverActor {
        MoverActor { path: path.to_string(), location, rotation, draw_scale: None, draw_scale3d: None, hidden: false, base: None }
    }
}

/// Reads the world's mover actors each tick, their list found once (placed actors; actors spawned later are not
/// placements).
#[derive(Debug, Default)]
pub struct MoverReader {
    list: Option<Vec<(ObjRef, String)>>,
    /// The first read-back of each actor, by path.
    first: DetMap<String, MoverActor>,
    /// Paths that differed from their first read-back at least once.
    changed: ow_core::DetSet<String>,
}

fn read(space: &ObjectSpace, o: ObjRef, name: &str) -> Option<Value> {
    let class = space.heap.get(o).ok()?.class;
    let p = space.prop(class, name)?;
    space.read(o, PropAddr::scalar(p)).ok().cloned()
}

fn field<'v>(space: &ObjectSpace, v: &'v Value, name: &str) -> Option<&'v Value> {
    let s = v.as_struct()?;
    let (entry, _) = space.classes.struct_layout(s.ty)?.field(space.names.find(name)?)?;
    s.fields.get(usize::try_from(entry).ok()?)
}

fn floats3(space: &ObjectSpace, v: &Value, axes: [&str; 3]) -> Option<[f32; 3]> {
    let mut out = [0.0; 3];
    for (i, a) in axes.iter().enumerate() {
        match field(space, v, a)? {
            Value::Float(f) => out[i] = *f,
            _ => return None,
        }
    }
    Some(out)
}

fn object_path(vm: &ow_vm::api::Vm, o: ObjRef) -> Option<String> {
    match vm.space.heap.get(o).ok()?.origin {
        Origin::Export { package, index } | Origin::Resource { package, index } => {
            let pkg = vm.defs.packages().get(package);
            Some(format!("{}.{}", pkg.name, pkg.path_of(index).ok()?))
        }
        _ => None,
    }
}

impl MoverReader {
    /// How many actors have differed from their first read-back (pose or hidden flag) at least once, `movers`
    /// included.
    pub fn changed(&mut self, movers: &[MoverActor]) -> usize {
        for m in movers {
            match self.first.get(&m.path) {
                None => {
                    self.first.insert(m.path.clone(), m.clone());
                }
                Some(f) if f != m => {
                    self.changed.insert(m.path.clone());
                }
                Some(_) => {}
            }
        }
        self.changed.len()
    }

    /// The mover actors after a tick, in list order; those whose transform does not read are left out.
    pub fn read(&mut self, vm: &ow_vm::api::Vm) -> Vec<MoverActor> {
        if self.list.is_none() {
            let mut list = Vec::new();
            if let Ok(actors) = ow_world::actors::actors_of(vm)
                && let Ok(actors) = actors.try_borrow()
            {
                for &o in actors.list() {
                    let class = ow_attr::eval::class_path(&vm.space, o);
                    if MOVER_CLASSES.contains(&class.as_str())
                        && let Some(path) = object_path(vm, o)
                    {
                        list.push((o, path));
                    }
                }
            }
            self.list = Some(list);
        }
        let space = &vm.space;
        let mut out = Vec::new();
        for (o, path) in self.list.iter().flatten() {
            let Ok(object) = space.heap.get(*o) else { continue };
            if object.destroyed {
                continue;
            }
            let Some(location) = read(space, *o, "Location").and_then(|v| floats3(space, &v, ["X", "Y", "Z"])) else { continue };
            let Some(rotation) = read(space, *o, "Rotation").and_then(|v| {
                let mut r = [0i32; 3];
                for (i, a) in ["Pitch", "Yaw", "Roll"].iter().enumerate() {
                    match field(space, &v, a)? {
                        Value::Int(n) => r[i] = *n,
                        _ => return None,
                    }
                }
                Some(Rotator::new(r[0], r[1], r[2]))
            }) else {
                continue;
            };
            out.push(MoverActor {
                path: path.clone(),
                location,
                rotation,
                draw_scale: match read(space, *o, "DrawScale") {
                    Some(Value::Float(f)) => Some(f),
                    _ => None,
                },
                draw_scale3d: read(space, *o, "DrawScale3D").and_then(|v| floats3(space, &v, ["X", "Y", "Z"])),
                hidden: matches!(read(space, *o, "bHidden"), Some(Value::Bool(true))),
                base: match read(space, *o, "Base") {
                    Some(Value::Object(Some(b))) => object_path(vm, b),
                    _ => None,
                },
            });
        }
        out
    }
}

/// The inverse of an affine transform, or `None` for a flattened one.
pub fn inverse(a: &Affine) -> Option<Affine> {
    let det = a.determinant();
    if det == 0.0 || !det.is_finite() {
        return None;
    }
    let m = a.rows;
    let mut inv = [[0.0; 3]; 3];
    for (i, row) in inv.iter_mut().enumerate() {
        for (j, cell) in row.iter_mut().enumerate() {
            // inv[i][j] = cofactor(j, i) / det
            let (r0, r1) = ((j + 1) % 3, (j + 2) % 3);
            let (c0, c1) = ((i + 1) % 3, (i + 2) % 3);
            *cell = (m[r0][c0] * m[r1][c1] - m[r0][c1] * m[r1][c0]) / det;
        }
    }
    let t = a.translation;
    let mut translation = [0.0; 3];
    for (j, cell) in translation.iter_mut().enumerate() {
        *cell = -(t[0] * inv[0][j] + t[1] * inv[1][j] + t[2] * inv[2][j]);
    }
    Some(Affine { rows: inv, translation })
}

/// The actor pose a world actor gives, its scales falling back to `start`'s where the world gives none.
pub fn pose_of(actor: &MoverActor, start: &ActorPose) -> ActorPose {
    ActorPose {
        location: actor.location,
        rotation: actor.rotation,
        draw_scale: actor.draw_scale.unwrap_or(start.draw_scale),
        draw_scale3d: actor.draw_scale3d.unwrap_or(start.draw_scale3d),
    }
}

fn actor_affine(pose: &ActorPose) -> Option<Affine> {
    crate::frame::Placement::new(pose.location, pose.rotation, pose.draw_scale, pose.draw_scale3d).affine()
}

/// The transform and hidden state of `entry` given the world's actors (by path) and each actor's start pose (by
/// path: the plan's for its own entries, else the first one seen). `None` when its actor is not in the world.
pub fn entry_pose(entry: &MoverEntry, actors: &DetMap<&str, &MoverActor>, starts: &DetMap<String, ActorPose>) -> Option<(bool, Option<Affine>)> {
    let actor = actors.get(entry.actor.as_str())?;
    let now = pose_of(actor, &entry.start);
    let component = Pose::Attached { actor: now, component: entry.component };
    let mut affine = world_affine(&component);
    if now == entry.start
        && let Some(base) = actor.base.as_deref()
        && let (Some(b), Some(b_start)) = (actors.get(base), starts.get(base))
    {
        let b_now = pose_of(b, b_start);
        if b_now != *b_start
            && let (Some(own), Some(bs), Some(bn)) = (affine, actor_affine(b_start).and_then(|a| inverse(&a)), actor_affine(&b_now))
        {
            let moved = own.then(&bs).then(&bn);
            affine = moved.is_finite().then_some(moved);
        }
    }
    Some((actor.hidden, affine))
}

/// What the animator did over a run.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AnimatorStats {
    pub entries: usize,
    /// Entries whose actor the world reports.
    pub matched: usize,
    /// Entries whose transform changed at least once from the start.
    pub moved: usize,
    /// Entries shown or hidden at least once differently from the start.
    pub visibility_changed: usize,
    /// Instance rewrites.
    pub writes: u64,
    /// Poses not applied: they would flip mirroring, or their transform is not finite.
    pub refused: u64,
}

/// The per-frame side of [`PlanMovers`] in play (module documentation).
#[derive(Debug, Default)]
pub struct MoverAnimator {
    entries: Vec<MoverEntry>,
    /// Per entry: the last applied state (hidden, transform), and whether it ever moved or changed visibility.
    last: Vec<Option<(bool, Option<Affine>)>>,
    moved: Vec<bool>,
    shown: Vec<bool>,
    matched: Vec<bool>,
    starts: DetMap<String, ActorPose>,
    pending: Option<Vec<MoverActor>>,
    /// Lane V2-STREAMING hook: the hidden levels (lower case), the last actors heard, and whether a level changed.
    hidden_levels: ow_core::DetSet<String>,
    last_actors: Vec<MoverActor>,
    levels_changed: bool,
    pub stats: AnimatorStats,
}

/// Where the animator writes an instance: the renderer in play, a list in tests.
pub trait InstanceSink {
    fn write(&mut self, key: &BatchKey, index: u32, instance: &Instance);
}

/// The renderer as an [`InstanceSink`].
pub struct RenderSink<'a> {
    pub renderer: &'a mut crate::render::SceneRenderer,
    pub queue: &'a wgpu::Queue,
    /// Writes the renderer refused (a batch it did not upload).
    pub missed: u64,
}

impl InstanceSink for RenderSink<'_> {
    fn write(&mut self, key: &BatchKey, index: u32, instance: &Instance) {
        if !self.renderer.write_instance(self.queue, key, index, instance) {
            self.missed += 1;
        }
    }
}

impl MoverAnimator {
    pub fn new(plan: &PlanMovers) -> MoverAnimator {
        let n = plan.entries.len();
        let mut starts = DetMap::new();
        for e in &plan.entries {
            starts.entry(e.actor.clone()).or_insert(e.start);
        }
        MoverAnimator {
            entries: plan.entries.clone(),
            last: vec![None; n],
            moved: vec![false; n],
            shown: vec![false; n],
            matched: vec![false; n],
            starts,
            pending: None,
            hidden_levels: plan.levels.hidden_at_start.clone(),
            last_actors: Vec::new(),
            levels_changed: false,
            stats: AnimatorStats { entries: n, ..AnimatorStats::default() },
        }
    }

    /// Lane V2-STREAMING hook: hides or shows the movers of level `level` from the next [`MoverAnimator::apply`].
    pub fn set_level_hidden(&mut self, level: &str, hidden: bool) {
        let key = level.to_ascii_lowercase();
        let changed = if hidden { self.hidden_levels.insert(key) } else { self.hidden_levels.remove(&key) };
        self.levels_changed |= changed;
    }

    /// Keeps the world's latest movers for the next [`MoverAnimator::apply`].
    pub fn hear(&mut self, actors: &[MoverActor]) {
        self.pending = Some(actors.to_vec());
    }

    /// Writes every instance whose state changed since the last frame.
    pub fn apply(&mut self, sink: &mut dyn InstanceSink) {
        // Lane V2-STREAMING hook: a level change re-applies the last actors heard.
        let actors = match self.pending.take() {
            Some(a) => {
                self.last_actors.clone_from(&a);
                a
            }
            None if self.levels_changed => self.last_actors.clone(),
            None => return,
        };
        self.levels_changed = false;
        for a in &actors {
            self.starts.entry(a.path.clone()).or_insert(ActorPose {
                location: a.location,
                rotation: a.rotation,
                draw_scale: a.draw_scale.unwrap_or(1.0),
                draw_scale3d: a.draw_scale3d.unwrap_or([1.0; 3]),
            });
        }
        let by_path: DetMap<&str, &MoverActor> = actors.iter().map(|a| (a.path.as_str(), a)).collect();
        for (i, e) in self.entries.iter().enumerate() {
            // Lane V2-STREAMING hook: a mover of a hidden level is hidden; one the world does not report keeps its
            // start pose and owner flag.
            let level_hidden = self.hidden_levels.contains(&e.level.to_ascii_lowercase());
            let (hidden, affine) = match entry_pose(e, &by_path, &self.starts) {
                Some(s) => {
                    self.matched[i] = true;
                    s
                }
                None => (e.owner_hidden_at_start, world_affine(&Pose::Attached { actor: e.start, component: e.component })),
            };
            let hidden = hidden || level_hidden;
            let state = (hidden, affine);
            let start_state = self.last[i].unwrap_or((e.hidden_at_start, world_affine(&Pose::Attached { actor: e.start, component: e.component })));
            if self.last[i].is_none() && state == start_state {
                self.last[i] = Some(state);
                continue;
            }
            if self.last[i] == Some(state) {
                continue;
            }
            let instance = match (hidden, affine) {
                (true, _) => zero_instance(),
                (false, Some(a)) if a.mirrors() == e.mirrored => Instance::new(&a),
                _ => {
                    self.stats.refused += 1;
                    self.last[i] = Some(state);
                    continue;
                }
            };
            for (key, index) in &e.slots {
                sink.write(key, *index, &instance);
                self.stats.writes += 1;
            }
            if hidden != e.hidden_at_start {
                self.shown[i] = true;
            }
            if !hidden && affine != world_affine(&Pose::Attached { actor: e.start, component: e.component }) {
                self.moved[i] = true;
            }
            self.last[i] = Some(state);
        }
        self.stats.matched = self.matched.iter().filter(|&&m| m).count();
        self.stats.moved = self.moved.iter().filter(|&&m| m).count();
        self.stats.visibility_changed = self.shown.iter().filter(|&&m| m).count();
    }

    /// One summary line.
    pub fn summary(&self) -> String {
        let s = self.stats;
        format!(
            "movers animated: {} entries, {} matched a world actor ({} not: the world did not report their actor), {} \
             moved, {} changed visibility, {} instance writes, {} poses refused (mirroring flip or not finite)",
            s.entries,
            s.matched,
            s.entries - s.matched,
            s.moved,
            s.visibility_changed,
            s.writes,
            s.refused
        )
    }
}

#[cfg(test)]
mod tests;
