//! Owner: BL2_MMO fork. Kismet in the world: the level-load events fired once, impulses carried along the loaded
//! map's links, and the Matinee ops (`SeqAct_Interp`) played each tick, moving the actors they bind.
//!
//! AI-assisted (Claude Code, BL2_MMO fork). Behaviour notes: NATIVE_KISMET_MATINEE.md (own-words record of the op's
//! activation, update, step, apply and deactivation; the move-track curve rules are `super::matinee::track`'s).
//!
//! **Fork policy.** Upstream halts the world on the first `NotYet`. This runtime never halts it: an op or a Matinee
//! track it does not run is counted and reported ([`Kismet::report`]), its outputs are not fired, and the world
//! goes on. Nothing is stood in for silently: every op class and track class that did not run is named in the
//! report, with how often.
//!
//! **When it runs.** Once per world tick, before the actor pass, with the tick's dilated delta (`run` in
//! `super::step`). UNVERIFIED: where the game updates its sequences relative to the actor tick groups.
//!
//! **What runs.**
//! - Level-load events (`Engine.SeqEvent_LevelLoaded` and `Engine.SeqEvent_LevelStartup`): on the first tick, the
//!   outputs whose `LinkDesc` is "Beginning of Level" or "Loaded and Visible" (a level-reset output never fires
//!   here). An event whose outputs have no readable description fires output 0. UNVERIFIED in game.
//! - An event entered through a link (a remote event, a subsequence's activation event): its output 0.
//! - A sequence entered through input `i`: its `SeqEvent_SequenceActivated` children whose `InputLabel` is input
//!   `i`'s `LinkDesc`. A `SeqAct_FinishSequence`: the outer sequence's outputs whose `LinkDesc` is its `OutputLabel`.
//! - `SeqAct_ActivateRemoteEvent`: every `SeqEvent_RemoteEvent` of the loaded map with its `EventName`, then its own
//!   output 0.
//! - `SequenceEvent.CheckActivate(Originator, Instigator, bTest, ActivateIndices, bPushTop)` (native, called by
//!   script such as `Actor.TriggerGlobalEventClass`): refused when the event's `bEnabled` is false, when
//!   `MaxTriggerCount` is above 0 and `TriggerCount` has reached it, or when `ReTriggerDelay` is above 0 and less
//!   time than that has passed since `ActivationTime` (the originator's `WorldInfo.TimeSeconds`). With `bTest` it
//!   only answers. Otherwise it counts the trigger, sets `ActivationTime`, `Instigator` and `Originator` (when unset),
//!   and queues the event ([`PendingEvents`]): the next Kismet run fires the outputs named by `ActivateIndices`, or
//!   every output when the array is empty. UNVERIFIED in game: `bPlayerOnly`, `bClientSideOnly` and the originator
//!   filters are not checked (noted in the report as `CheckActivate unchecked filters`), and `bPushTop` is ignored.
//! - `SeqAct_Delay` (inputs Start, Stop, Pause; outputs Finished, Aborted) with its `Duration` property, or a linked
//!   `SeqVar_Float`'s value. A linked variable of any other class leaves the op not run.
//! - `SeqAct_Interp`: the record's Activated / UpdateOp / StepInterp / UpdateInterp / Deactivated, with move tracks
//!   (pose applied to the group actor) and event tracks (named op outputs). Other track classes are not played and are
//!   reported.
//!
//! **Links.** An output fires every link whose target input is not disabled, after the output's `ActivateDelay` plus
//! the target input's. Ops wait on a stack (the last queued runs first; one output's links are pushed last to first),
//! at most [`EXECUTION_LIMIT`] activations per tick, as `ow-mission`'s executor does.
//!
//! **Not done, reported or noted:** the script events `InterpolationStarted` / `InterpolationChanged` /
//! `InterpolationFinished` on bound actors (counted in the report), attachment ordering between groups, an actor's
//! `Base` (its pose is applied as if it had none; counted), whole-turn winding of the applied rotation, quaternion
//! interpolation, director groups, and every op class not listed above.

use ow_core::num;
use ow_core::units::Rotator;
use ow_core::{DetMap, DetSet};
use ow_object::heap::ObjectSpace;
use ow_object::ids::{ClassId, ObjRef, PropAddr};
use ow_object::value::Value;
use ow_vm::api::Vm;

use super::matinee::track::{Curve, MoveFrame, MoveTrack, RotMode, read_curve, read_move};
use super::matinee::{self, KismetGraph};
use super::{field, read, rotator_of, vector_of};

/// Activations per tick at most (as `ow-mission`'s executor).
pub const EXECUTION_LIMIT: usize = 1000;

const EPS: f32 = 0.0001;

/// The output descriptions of a level-load event that fire when the map starts.
pub const LOAD_OUTPUTS: [&str; 2] = ["Beginning of Level", "Loaded and Visible"];

// SeqAct_Interp inputs (script defaults, NATIVE_KISMET_MATINEE.md).
const PLAY: usize = 0;
const REVERSE: usize = 1;
const STOP: usize = 2;
const PAUSE: usize = 3;
const CHANGE_DIR: usize = 4;
const LAST_FRAME: usize = 5;

#[derive(Debug, Clone, Copy)]
struct Classes {
    event: Option<ClassId>,
    sequence: Option<ClassId>,
    finish: Option<ClassId>,
    remote_action: Option<ClassId>,
    interp: Option<ClassId>,
    delay: Option<ClassId>,
    move_track: Option<ClassId>,
    event_track: Option<ClassId>,
    toggle_track: Option<ClassId>,
    visibility_track: Option<ClassId>,
    float_prop: Option<ClassId>,
    vector_prop: Option<ClassId>,
    color_prop: Option<ClassId>,
    float_mat: Option<ClassId>,
    vector_mat: Option<ClassId>,
    director_group: Option<ClassId>,
    anim_control: Option<ClassId>,
    director_track: Option<ClassId>,
    fade_track: Option<ClassId>,
    ak_event_track: Option<ClassId>,
    slomo_track: Option<ClassId>,
    behaviors_track: Option<ClassId>,
    colour_scale_track: Option<ClassId>,
    float_var: Option<ClassId>,
    action: Option<ClassId>,
    object_var: Option<ClassId>,
}

impl Classes {
    fn find(vm: &mut Vm) -> Classes {
        let mut c = |p: &str| vm.find_class(p).ok();
        Classes {
            event: c(matinee::SEQUENCE_EVENT_CLASS),
            sequence: c(matinee::SEQUENCE_CLASS),
            finish: c(matinee::FINISH_SEQUENCE),
            remote_action: c(matinee::REMOTE_ACTION),
            interp: c(matinee::MATINEE_OP_CLASS),
            delay: c("Engine.SeqAct_Delay"),
            move_track: c("Engine.InterpTrackMove"),
            event_track: c("Engine.InterpTrackEvent"),
            toggle_track: c("Engine.InterpTrackToggle"),
            visibility_track: c("Engine.InterpTrackVisibility"),
            float_prop: c("Engine.InterpTrackFloatProp"),
            vector_prop: c("Engine.InterpTrackVectorProp"),
            color_prop: c("Engine.InterpTrackColorProp"),
            float_mat: c("Engine.InterpTrackFloatMaterialParam"),
            vector_mat: c("Engine.InterpTrackVectorMaterialParam"),
            director_group: c("Engine.InterpGroupDirector"),
            anim_control: c("Engine.InterpTrackAnimControl"),
            director_track: c("Engine.InterpTrackDirector"),
            fade_track: c("Engine.InterpTrackFade"),
            ak_event_track: c("AkAudio.InterpTrackAkEvent"),
            slomo_track: c("Engine.InterpTrackSlomo"),
            behaviors_track: c("WillowGame.InterpTrackBehaviors"),
            colour_scale_track: c("Engine.InterpTrackColorScale"),
            float_var: c("Engine.SeqVar_Float"),
            action: c("Engine.SequenceAction"),
            object_var: c("Engine.SeqVar_Object"),
        }
    }
}

fn is(space: &ObjectSpace, o: ObjRef, c: Option<ClassId>) -> bool {
    match (c, space.heap.get(o)) {
        (Some(c), Ok(obj)) => space.classes.is_child_of(obj.class, c),
        _ => false,
    }
}

fn text(vm: &Vm, v: &Value) -> Option<String> {
    match v {
        Value::Name(n) => Some(vm.space.names.text(*n).into_owned()),
        Value::Str(s) => Some(s.to_string()),
        _ => None,
    }
}

fn read_bool(space: &ObjectSpace, o: ObjRef, name: &str) -> Option<bool> {
    match read(space, o, name) {
        Some(Value::Bool(b)) => Some(b),
        _ => None,
    }
}

fn read_float(space: &ObjectSpace, o: ObjRef, name: &str) -> Option<f32> {
    match read(space, o, name) {
        Some(Value::Float(f)) => Some(f),
        _ => None,
    }
}

fn read_name(vm: &Vm, o: ObjRef, name: &str) -> Option<String> {
    read(&vm.space, o, name).and_then(|v| text(vm, &v))
}

fn read_enum(space: &ObjectSpace, o: ObjRef, name: &str) -> Option<String> {
    let v = match read(space, o, name)? {
        Value::Byte(b) => b,
        _ => return None,
    };
    let class = space.heap.get(o).ok()?.class;
    let p = space.prop(class, name)?;
    match space.classes.decl(p).map(|d| &d.kind) {
        Some(ow_object::layout::PropKind::Byte { enum_: Some(e) }) => space
            .classes
            .enum_layout(*e)
            .and_then(|l| l.values().get(usize::from(v)).map(|n| space.names.text(*n).into_owned())),
        _ => None,
    }
}

/// Writes property `name` of `o` when its class declares it; a missing property is left alone.
fn write(space: &mut ObjectSpace, o: ObjRef, name: &str, v: Value) {
    let Ok(obj) = space.heap.get(o) else { return };
    let class = obj.class;
    if let Some(p) = space.prop(class, name) {
        let _ = space.write(o, PropAddr::scalar(p), v);
    }
}

/// `v` with its struct fields `names` set to `values` (each written in the field's own kind: int or float).
fn with_fields(space: &ObjectSpace, v: &Value, names: &[&str], values: &[Value]) -> Option<Value> {
    let s = v.as_struct()?;
    let layout = space.classes.struct_layout(s.ty)?;
    let mut out = s.clone();
    for (name, value) in names.iter().zip(values) {
        let (entry, _) = layout.field(space.names.find(name)?)?;
        *out.fields.get_mut(usize::try_from(entry).ok()?)? = value.clone();
    }
    Some(Value::Struct(std::rc::Rc::new(out)))
}

fn objects(v: Option<&Value>) -> Vec<ObjRef> {
    match v {
        Some(Value::Array(a)) => a
            .iter()
            .filter_map(|x| match x {
                Value::Object(Some(o)) => Some(*o),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Transforms: UE3's rotation-translation matrix, row-vector convention (a point is p * M), in f64.

type Mat = [[f64; 4]; 4];

const UNIT: f64 = std::f64::consts::PI / 32768.0;

fn sin_cos(x: f64) -> (f64, f64) {
    (num::sin_f64(x), num::cos_f64(x))
}

fn matrix(loc: [f32; 3], r: Rotator) -> Mat {
    let (sp, cp) = sin_cos(f64::from(r.pitch) * UNIT);
    let (sy, cy) = sin_cos(f64::from(r.yaw) * UNIT);
    let (sr, cr) = sin_cos(f64::from(r.roll) * UNIT);
    [
        [cp * cy, cp * sy, sp, 0.0],
        [sr * sp * cy - cr * sy, sr * sp * sy + cr * cy, -sr * cp, 0.0],
        [-(cr * sp * cy + sr * sy), cy * sr - cr * sp * sy, cr * cp, 0.0],
        [f64::from(loc[0]), f64::from(loc[1]), f64::from(loc[2]), 1.0],
    ]
}

fn mul(a: &Mat, b: &Mat) -> Mat {
    let mut m = [[0.0; 4]; 4];
    for (i, row) in m.iter_mut().enumerate() {
        for (j, cell) in row.iter_mut().enumerate() {
            *cell = (0..4).map(|k| a[i][k] * b[k][j]).sum();
        }
    }
    m
}

/// The inverse of a rotation-translation matrix (the rotation's transpose, the origin carried back).
fn inverse_rigid(m: &Mat) -> Mat {
    let mut out = [[0.0; 4]; 4];
    for i in 0..3 {
        for j in 0..3 {
            out[i][j] = m[j][i];
        }
    }
    for j in 0..3 {
        out[3][j] = -(0..3).map(|k| m[3][k] * out[k][j]).sum::<f64>();
    }
    out[3][3] = 1.0;
    out
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// The rotator of a rotation matrix (stock UE3 `FMatrix::Rotator`), rounded to rotator units.
fn rotator_of_matrix(m: &Mat) -> Rotator {
    let x = [m[0][0], m[0][1], m[0][2]];
    let y = [m[1][0], m[1][1], m[1][2]];
    let z = [m[2][0], m[2][1], m[2][2]];
    let pitch = num::atan2_f64(x[2], num::sqrt_f64(x[0] * x[0] + x[1] * x[1]));
    let yaw = num::atan2_f64(x[1], x[0]);
    let to_units = |rad: f64| num::trunc_i32_f64(num::round_half_even(rad / UNIT));
    let (p, yw) = (to_units(pitch), to_units(yaw));
    let s = matrix([0.0; 3], Rotator::new(p, yw, 0));
    let sy = [s[1][0], s[1][1], s[1][2]];
    let roll = num::atan2_f64(dot(z, sy), dot(y, sy));
    Rotator::new(p, yw, to_units(roll))
}

// ---------------------------------------------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct EventKey {
    time: f32,
    name: String,
}

#[derive(Debug, Clone)]
enum TrackKind {
    Move { track: Box<MoveTrack>, initial: Option<Mat> },
    Event { keys: Vec<EventKey>, forwards: bool, backwards: bool, jump_forwards: bool, last: f32 },
    /// A toggle or visibility track: keyed actions (their enum names), fired by the event-track interval rules.
    Keyed { visibility: bool, keys: Vec<EventKey>, forwards: bool, backwards: bool, jump_forwards: bool, last: f32 },
    /// A float, vector or colour property track: the curve written to the group actor's `PropertyName` each update.
    Prop { path: String, curve: Curve, kind: PropKind },
    /// A float or vector material-parameter track: the curve written to each target material's parameter.
    MatParam { param: String, materials: Vec<ObjRef>, curve: Curve, vector: bool },
    /// BL2_MMO fork (decision 2026-12-13-01): an anim-control track's keys; each update poses the group's pawn by
    /// the key in effect ([`MatineeAnim`]).
    Anim { keys: Vec<AnimKey> },
    /// BL2_MMO fork (decision 2026-12-13-02): a director track's cuts (time, camera group name), and a fade track's
    /// curve (0 clear, 1 the fade colour).
    Director { cuts: Vec<(f32, String)> },
    Fade { curve: Curve },
    /// BL2_MMO fork (decision 2026-12-13-04): an AkEvent track's keys (time, event name); a key crossed while playing
    /// forwards posts its event.
    AkEvent { keys: Vec<EventKey>, last: f32 },
    /// BL2_MMO fork (decision 2026-12-13-04): a slomo track's curve (the world's time dilation) and a colour-scale
    /// track's curve (the camera's colour multiplier).
    Slomo { curve: Curve },
    ColourScale { curve: Curve },
    /// BL2_MMO fork (decision 2026-12-13-09): a Gearbox behavior track's keys (time, event name) and its provider (the
    /// track's `BehaviorProviderDefinition` as a kernel provider, its consumer the group's actor).
    Behaviors { keys: Vec<EventKey>, last: f32, provider: Option<std::rc::Rc<std::cell::RefCell<ow_behavior::kernel::Provider>>> },
    /// Not played (counted by class in the report).
    Other,
}

/// One `AnimSeqs` key of an `InterpTrackAnimControl` (BL2_MMO fork, decision 2026-12-13-01).
#[derive(Debug, Clone, PartialEq)]
struct AnimKey {
    start: f32,
    clip: String,
    start_offset: f32,
    end_offset: f32,
    rate: f32,
    looping: bool,
    reverse: bool,
}

/// What a Matinee anim-control track asks of a pawn now (BL2_MMO fork, decision 2026-12-13-01): play `clip`,
/// `elapsed` clip seconds after its key began (already scaled by the key's rate), inside the window that its start
/// and end offsets leave, looping or held at the window's end, forwards or reversed. The pawn layer, which knows the
/// clip's length, turns this into a clip time ([`MatineeAnim::clip_time`]). Public UE3's `InterpTrackAnimControl`
/// rule; BL2's is not read (UNVERIFIED).
#[derive(Debug, Clone, PartialEq)]
pub struct MatineeAnim {
    pub clip: String,
    pub elapsed: f32,
    pub start_offset: f32,
    pub end_offset: f32,
    pub looping: bool,
    pub reverse: bool,
}

impl MatineeAnim {
    /// The time into a clip `length` seconds long.
    pub fn clip_time(&self, length: f64) -> f64 {
        let start = f64::from(self.start_offset.max(0.0)).min(length);
        let end = (length - f64::from(self.end_offset.max(0.0))).max(start);
        let span = end - start;
        let e = f64::from(self.elapsed.max(0.0));
        let into = if self.looping && span > 1e-6 { e % span } else { e.min(span) };
        if self.reverse { end - into } else { start + into }
    }
}

/// The key in effect at `t`: the last whose start is at or before it (the first before any), and the clip seconds
/// since that key began.
fn anim_at(keys: &[AnimKey], t: f32) -> Option<MatineeAnim> {
    let k = keys.iter().rev().find(|k| k.start <= t).or(keys.first())?;
    Some(MatineeAnim {
        clip: k.clip.clone(),
        elapsed: (t - k.start).max(0.0) * k.rate,
        start_offset: k.start_offset,
        end_offset: k.end_offset,
        looping: k.looping,
        reverse: k.reverse,
    })
}

thread_local! {
    /// The pawns a Matinee anim-control track poses now, by actor (BL2_MMO fork, decision 2026-12-13-01): written by
    /// the world thread's Kismet updates and read when the world lists its pawns ([`matinee_anim`]).
    static MATINEE_ANIMS: std::cell::RefCell<DetMap<ObjRef, MatineeAnim>> = std::cell::RefCell::new(DetMap::new());
}

thread_local! {
    /// Actors a Matinee track has moved or posed this level (decision 2026-12-13-02): a skeletal mesh actor among them
    /// is listed with the world's pawns, so the drawer follows its transform and clip.
    static MATINEE_DRIVEN: std::cell::RefCell<DetSet<ObjRef>> = std::cell::RefCell::new(DetSet::new());
}

/// Whether a Matinee track has moved or posed actor `o`.
pub fn matinee_driven(o: ObjRef) -> bool {
    MATINEE_DRIVEN.with(|m| m.borrow().contains(&o))
}

/// Whether `actor` is a dominant directional light (decision 2026-12-13-05).
fn is_dominant_sun(vm: &mut Vm, actor: ObjRef) -> bool {
    vm.find_class("Engine.DominantDirectionalLight")
        .ok()
        .zip(vm.space.heap.get(actor).ok())
        .is_some_and(|(c, o)| vm.space.classes.is_child_of(o.class, c))
}

/// A light actor's component colour times brightness, linear: each `LightColor` byte over 255 to the power 2.2, as
/// `crate::lighting` reads the sun at load (decision 2026-12-13-05).
fn sun_light(vm: &mut Vm, actor: ObjRef) -> Option<[f32; 3]> {
    let Some(Value::Object(Some(c))) = read(&vm.space, actor, "LightComponent") else { return None };
    let _ = vm.defs.ensure_loaded(&mut vm.space, c);
    let brightness = read_float(&vm.space, c, "Brightness").unwrap_or(1.0);
    let colour = read(&vm.space, c, "LightColor")?;
    let byte = |n: &str| match field(&vm.space, &colour, n) {
        Some(Value::Byte(b)) => Some(*b),
        _ => None,
    };
    let rgb = crate::lighting::linear_color([byte("R")?, byte("G")?, byte("B")?]);
    Some(rgb.map(|v| v * brightness))
}

/// The world's WorldInfo (decision 2026-12-13-04).
fn world_info(vm: &Vm) -> Option<ObjRef> {
    vm.service::<ow_world::actors::Actors>().and_then(|a| a.try_borrow().ok().and_then(|a| a.world_info()))
}

/// What a Matinee asks of actor `o`'s animation now, if anything.
pub fn matinee_anim(o: ObjRef) -> Option<MatineeAnim> {
    MATINEE_ANIMS.with(|m| m.borrow().get(&o).cloned())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PropKind {
    Float,
    Vector,
    Color,
}

#[derive(Debug, Clone)]
struct TrackInst {
    disabled: bool,
    /// `TrackPlayDirection`: 0 both, 1 only forward, 2 only reverse.
    direction: u8,
    /// `ActiveCondition` allows this track with gore shown (gore is shown: a host choice, the game's default).
    active: bool,
    kind: TrackKind,
}

#[derive(Debug, Clone)]
struct GroupInst {
    /// BL2_MMO fork (decision 2026-12-13-02): the group's name, for the director's cuts.
    name: String,
    actor: Option<ObjRef>,
    tracks: Vec<TrackInst>,
}

#[derive(Debug, Clone, Default)]
struct Interp {
    built: bool,
    active: bool,
    impulses: [bool; 6],
    groups: Vec<GroupInst>,
    length: f32,
    position: f32,
    playing: bool,
    paused: bool,
    reverse: bool,
    skip_next_update: bool,
    last_frame_fired: bool,
}

/// Counts and first occurrences for the report.
#[derive(Debug, Clone, Default)]
pub struct KismetReport {
    /// Op classes entered but not run (their outputs not fired), with counts.
    pub ops_not_run: DetMap<String, usize>,
    /// Matinee track classes not played, with how many track instances.
    pub tracks_not_played: DetMap<String, usize>,
    /// Ops run, by class.
    pub ops_run: DetMap<String, usize>,
    /// Matinee ops started, and finished (Completed or Reversed fired).
    pub matinee_started: usize,
    pub matinee_finished: usize,
    /// Move-track poses applied, and actors moved.
    pub poses_applied: usize,
    pub actors_moved: DetSet<ObjRef>,
    /// Script events on bound actors not sent (InterpolationStarted / Changed / Finished).
    pub script_events_not_sent: usize,
    /// Poses applied to an actor with a `Base`, as if it had none.
    pub based_actor_poses: usize,
    /// BL2_MMO fork (decision 2026-12-13-01): anim-control track updates that posed a pawn.
    pub anim_poses: usize,
    /// BL2_MMO fork (decision 2026-12-13-02): director updates (a camera cut asked, or the player's view).
    pub director_updates: usize,
    /// BL2_MMO fork (decision 2026-12-13-04): AkEvent track keys posted.
    pub ak_events_posted: usize,
    /// BL2_MMO fork (decision 2026-12-13-09): behavior track keys fired.
    pub behavior_keys: usize,
    /// Latent ops released from their holders' `LatentActions` (decisions 2026-12-13-11 and -12).
    pub latent_finished: usize,
    pub walk_arrivals: usize,
    pub walk_ends: usize,
    pub walk_behaviors_skipped: usize,
    pub walk_events: usize,
    /// Activations cut by [`EXECUTION_LIMIT`].
    pub over_limit: usize,
    /// Toggle and visibility keys applied, and property or material-parameter values written.
    pub track_keys: usize,
    pub prop_writes: usize,
    /// One line per problem met, first occurrence only.
    pub notes: Vec<String>,
    /// BL2_MMO fork (host profiling): wall time and activations by op class, while [`Kismet::time_ops`] is on;
    /// taken and cleared by the host. Phases outside an activation are named in parentheses.
    pub op_times: DetMap<String, (std::time::Duration, u64)>,
    /// BL2_MMO fork (host profiling): one line per activation slower than [`SLOW_OP`] while `time_ops` is on: the op,
    /// its time and the functions it called most (the VM's call census); taken and cleared by the host.
    pub slow_ops: Vec<String>,
}

/// BL2_MMO fork: an activation at least this slow gets a [`KismetReport::slow_ops`] line.
pub const SLOW_OP: std::time::Duration = std::time::Duration::from_millis(100);

impl KismetReport {
    fn note(&mut self, line: String) {
        if !self.notes.contains(&line) {
            self.notes.push(line);
        }
    }

    /// The report as text lines (module notes).
    pub fn lines(&self) -> Vec<String> {
        let mut out = vec![format!(
            "kismet: {} op runs, {} Matinee started, {} finished, {} poses applied to {} actors, {} toggle/visibility keys, {} property writes, {} script events not sent, {} poses on based actors, {} activations over the limit",
            self.ops_run.values().sum::<usize>(),
            self.matinee_started,
            self.matinee_finished,
            self.poses_applied,
            self.actors_moved.len(),
            self.track_keys,
            self.prop_writes,
            self.script_events_not_sent,
            self.based_actor_poses,
            self.over_limit
        )];
        if self.anim_poses > 0 {
            out.push(format!("kismet anim-control poses: {}", self.anim_poses));
        }
        if self.walk_arrivals > 0 || self.walk_ends > 0 {
            out.push(format!(
                "kismet scripted walks (host stand-in): {} node arrivals, {} node events fired, {} walks ended, {} node behaviors not run",
                self.walk_arrivals, self.walk_events, self.walk_ends, self.walk_behaviors_skipped
            ));
        }
        if self.latent_finished > 0 {
            out.push(format!("kismet latent ops released: {}", self.latent_finished));
        }
        if self.behavior_keys > 0 {
            out.push(format!("kismet behavior track keys fired: {}", self.behavior_keys));
        }
        if self.ak_events_posted > 0 {
            out.push(format!("kismet AkEvent keys posted: {}", self.ak_events_posted));
        }
        if self.director_updates > 0 {
            out.push(format!("kismet director updates: {}", self.director_updates));
        }
        for (c, n) in &self.ops_run {
            out.push(format!("kismet ran {c}: {n}"));
        }
        for (c, n) in &self.ops_not_run {
            out.push(format!("kismet op not run {c}: {n}"));
        }
        for (c, n) in &self.tracks_not_played {
            out.push(format!("kismet track not played {c}: {n}"));
        }
        for n in &self.notes {
            out.push(format!("kismet note: {n}"));
        }
        out
    }
}

/// The VM service holding the runtime. The runtime is taken out of the slot for the length of a tick, so script it
/// calls (an action's handler) does not run while a service is borrowed.
#[derive(Debug, Default)]
pub struct KismetSlot(pub Option<Kismet>);

/// Events `SequenceEvent.CheckActivate` activated, with the output indices it was given, for the next Kismet run.
#[derive(Debug, Default)]
pub struct PendingEvents(pub Vec<(ObjRef, Vec<usize>)>);

/// Binds `Engine.SequenceEvent.CheckActivate` (module notes).
pub fn register(vm: &mut Vm) -> Result<(), ow_vm::error::VmError> {
    ow_combat::hit::bind_fn(vm, "Engine.SequenceEvent.CheckActivate", check_activate)?;
    ow_combat::hit::bind_fn(vm, "Engine.SequenceOp.PopulateLinkedVariableValues", populate_linked_variables)?;
    ow_combat::hit::bind_fn(vm, "Engine.SequenceOp.GetObjectVars", get_object_vars)?;
    ow_combat::hit::bind_fn(vm, "Engine.Actor.ActivateEventClass", activate_event_class)?;
    Ok(())
}

/// Appends `op` to `actor`'s `LatentActions` (when declared), as stock UE3's latent action does on activation.
fn add_latent_action(vm: &mut Vm, actor: ObjRef, op: ObjRef) {
    let list = match read(&vm.space, actor, "LatentActions") {
        Some(Value::Array(a)) => a,
        _ => return,
    };
    if list.iter().any(|v| matches!(v, Value::Object(Some(o)) if *o == op)) {
        return;
    }
    let mut v = (*list).clone();
    v.push(Value::Object(Some(op)));
    write(&mut vm.space, actor, "LatentActions", Value::Array(std::rc::Rc::new(v)));
}



/// `SequenceOp.GetObjectVars(out array<Object> objVars, optional string inDesc)` (BL2_MMO fork, decision
/// 2026-12-13-10): the objects of the op's variable links, only the links whose `LinkDesc` is `inDesc` when it is
/// given and not empty (public UE3's documented meaning). An object variable gives its `ObjValue`, an object list its
/// `ObjList`, a player variable the local player's controller (as the runner fills it); a named variable is followed
/// to the variables of that name when the map's runtime is at hand (between ticks), else skipped. Script Kismet
/// handlers (`OnAttachToActor` and the like) read their operands through it. UNVERIFIED in game.
fn get_object_vars(c: &mut ow_vm::api::NativeCall<'_>) -> Result<Value, ow_vm::error::VmError> {
    let Some(op) = c.this else { return Ok(Value::None) };
    let desc = if c.arg_count() > 1 {
        match c.arg(1)? {
            Value::Str(s) => Some(s.to_string()).filter(|s| !s.is_empty()),
            _ => None,
        }
    } else {
        None
    };
    let named = c.vm.service::<KismetSlot>().and_then(|s| s.try_borrow().ok().and_then(|s| s.0.as_ref().map(|k| k.named.clone())));
    let local_pc = c.vm.service::<ow_world::actors::Actors>().and_then(|a| a.try_borrow().ok().and_then(|a| a.local_players().first().copied()));
    let mut out: Vec<Value> = Vec::new();
    for (link_desc, vars) in raw_variable_links(c.vm, op) {
        if desc.as_ref().is_some_and(|d| link_desc.as_deref().is_none_or(|l| !l.eq_ignore_ascii_case(d))) {
            continue;
        }
        let mut stack = vars;
        while let Some(var) = stack.pop() {
            let _ = c.vm.defs.ensure_loaded(&mut c.vm.space, var);
            let class = ow_attr::eval::class_path(&c.vm.space, var);
            if class == NAMED_VARIABLE {
                let name = read_name(c.vm, var, "FindVarName").unwrap_or_default();
                if let Some(found) = named.as_ref().and_then(|n| n.get(&name)) {
                    stack.extend(found.iter().copied());
                }
            } else if class.ends_with("SeqVar_PrimaryLocalPlayer") || class == "Engine.SeqVar_Player" {
                out.extend(local_pc.map(|p| Value::Object(Some(p))));
            } else if let Some(Value::Array(list)) = read(&c.vm.space, var, "ObjList") {
                out.extend(list.iter().filter(|v| matches!(v, Value::Object(Some(_)))).cloned());
            } else if let Some(Value::Object(Some(o))) = read(&c.vm.space, var, "ObjValue") {
                out.push(Value::Object(Some(o)));
            }
        }
    }
    c.set_out(0, Value::Array(std::rc::Rc::new(out)))?;
    Ok(Value::None)
}

/// `SequenceOp.PopulateLinkedVariableValues` (BL2_MMO fork): the op's own properties copied out to the variables
/// linked to it, each link by its `PropertyName` (stock UE3's documented meaning: "copies the values from member
/// variables contained by this sequence op into any attached sequence variables"; the reverse of the copy the generic
/// action path makes before it runs). An object property goes to object variables' `ObjValue`, an int, float or bool
/// to the variable's `IntValue`, `FloatValue` or `bValue`, whichever it declares. A named variable is followed to the
/// variables of that name when the map's runtime is at hand (between ticks), else skipped. `GameInfo.RestartPlayer`
/// calls it on a `SeqEvent_PlayerSpawned` after setting its `SpawnPoint`. UNVERIFIED in game: conversions between
/// kinds are not made.
fn populate_linked_variables(c: &mut ow_vm::api::NativeCall<'_>) -> Result<Value, ow_vm::error::VmError> {
    let Some(op) = c.this else { return Ok(Value::None) };
    let vm = &mut *c.vm;
    let _ = vm.defs.ensure_loaded(&mut vm.space, op);
    let names: Vec<Option<String>> = match read(&vm.space, op, "VariableLinks") {
        Some(Value::Array(a)) => a.iter().map(|l| field(&vm.space, l, "PropertyName").and_then(|v| text(vm, v))).collect(),
        _ => Vec::new(),
    };
    let named: DetMap<String, Vec<ObjRef>> = vm
        .service::<KismetSlot>()
        .and_then(|s| s.try_borrow().ok().and_then(|s| s.0.as_ref().map(|k| k.named.clone())))
        .unwrap_or_default();
    for (i, (_, vars)) in raw_variable_links(vm, op).into_iter().enumerate() {
        let Some(prop) = names.get(i).cloned().flatten().filter(|p| p != "None") else { continue };
        let Some(value) = read(&vm.space, op, &prop) else { continue };
        let mut targets = Vec::new();
        for var in vars {
            let _ = vm.defs.ensure_loaded(&mut vm.space, var);
            if ow_attr::eval::class_path(&vm.space, var) == NAMED_VARIABLE {
                let name = read_name(vm, var, "FindVarName").unwrap_or_default();
                targets.extend(named.get(&name).into_iter().flatten().copied());
            } else {
                targets.push(var);
            }
        }
        for var in targets {
            let slot = match &value {
                Value::Object(_) => "ObjValue",
                Value::Int(_) => "IntValue",
                Value::Float(_) => "FloatValue",
                Value::Bool(_) => "bValue",
                _ => continue,
            };
            if read(&vm.space, var, slot).is_some_and(|v| std::mem::discriminant(&v) == std::mem::discriminant(&value)) {
                write(&mut vm.space, var, slot, value.clone());
            }
        }
    }
    Ok(Value::None)
}

fn check_activate(c: &mut ow_vm::api::NativeCall<'_>) -> Result<Value, ow_vm::error::VmError> {
    let Some(event) = c.this else { return Ok(Value::Bool(false)) };
    let originator = match c.arg(0)? {
        Value::Object(o) => *o,
        _ => None,
    };
    let instigator = match c.arg(1)? {
        Value::Object(o) => *o,
        _ => None,
    };
    let test = ow_combat::hit::arg_truth(c, 2)?;
    let indices = int_list(c.arg(3)?);
    Ok(Value::Bool(check_activate_on(c.vm, event, originator, instigator, test, indices)?))
}

fn int_list(v: &Value) -> Vec<usize> {
    match v {
        Value::Array(a) => a
            .iter()
            .filter_map(|v| match v {
                Value::Int(i) => usize::try_from(*i).ok(),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// `Actor.ActivateEventClass(class InClass, Actor InInstigator, const out array<SequenceEvent> EventList, optional
/// const array<int> ActivateIndices, optional bool bTest, optional out array<SequenceEvent> ActivatedEvents)` (BL2_MMO
/// fork, decision 2026-12-13-12): `CheckActivate` (the rule above) on each event of `EventList` of that class or
/// below, with the receiver as originator; the events that activated (or would, with `bTest`) go to
/// `ActivatedEvents`; true when any did. Stock UE3's documented meaning; `Actor.TriggerEventClass` (script) calls it
/// with the actor's `GeneratedEvents`. UNVERIFIED.
fn activate_event_class(c: &mut ow_vm::api::NativeCall<'_>) -> Result<Value, ow_vm::error::VmError> {
    let me = c.this;
    let class = match c.arg(0)? {
        Value::Class(k) => *k,
        _ => None,
    };
    let instigator = match c.arg(1)? {
        Value::Object(o) => *o,
        _ => None,
    };
    let list: Vec<ObjRef> = match c.arg(2)? {
        Value::Array(a) => a.iter().filter_map(|v| if let Value::Object(Some(o)) = v { Some(*o) } else { None }).collect(),
        _ => Vec::new(),
    };
    let indices = if c.arg_count() > 3 { int_list(c.arg(3)?) } else { Vec::new() };
    let test = c.arg_count() > 4 && ow_combat::hit::arg_truth(c, 4)?;
    let mut activated = Vec::new();
    for ev in list {
        let _ = c.vm.defs.ensure_loaded(&mut c.vm.space, ev);
        let fits = match class {
            Some(k) => c.vm.space.heap.get(ev).is_ok_and(|o| c.vm.space.classes.is_child_of(o.class, k)),
            None => false,
        };
        if fits && check_activate_on(c.vm, ev, me, instigator, test, indices.clone())? {
            activated.push(Value::Object(Some(ev)));
        }
    }
    let any = !activated.is_empty();
    if c.arg_count() > 5 {
        let _ = c.set_out(5, Value::Array(std::rc::Rc::new(activated)));
    }
    Ok(Value::Bool(any))
}

fn check_activate_on(
    vm: &mut Vm,
    event: ObjRef,
    originator: Option<ObjRef>,
    instigator: Option<ObjRef>,
    test: bool,
    indices: Vec<usize>,
) -> Result<bool, ow_vm::error::VmError> {
    let _ = vm.defs.ensure_loaded(&mut vm.space, event);
    if read_bool(&vm.space, event, "bEnabled") == Some(false) {
        return Ok(false);
    }
    let int = |space: &ObjectSpace, name: &str| match read(space, event, name) {
        Some(Value::Int(i)) => i,
        _ => 0,
    };
    let max = int(&vm.space, "MaxTriggerCount");
    let count = int(&vm.space, "TriggerCount");
    if max > 0 && count >= max {
        return Ok(false);
    }
    let now = originator
        .and_then(|o| match read(&vm.space, o, "WorldInfo") {
            Some(Value::Object(Some(wi))) => read_float(&vm.space, wi, "TimeSeconds"),
            _ => None,
        })
        .unwrap_or(0.0);
    let delay = read_float(&vm.space, event, "ReTriggerDelay").unwrap_or(0.0);
    let last = read_float(&vm.space, event, "ActivationTime").unwrap_or(0.0);
    if delay > 0.0 && count > 0 && now - last < delay {
        return Ok(false);
    }
    if test {
        return Ok(true);
    }
    write(&mut vm.space, event, "TriggerCount", Value::Int(count.saturating_add(1)));
    write(&mut vm.space, event, "ActivationTime", Value::Float(now));
    write(&mut vm.space, event, "Instigator", Value::Object(instigator));
    if matches!(read(&vm.space, event, "Originator"), Some(Value::Object(None)) | None) {
        write(&mut vm.space, event, "Originator", Value::Object(originator));
    }
    let cell = match vm.service::<PendingEvents>() {
        Some(cell) => cell,
        None => vm.add_service(PendingEvents::default())?,
    };
    cell.borrow_mut().0.push((event, indices));
    Ok(true)
}

/// Kismet over the loaded map (module notes).
#[derive(Debug, Clone)]
pub struct Kismet {
    classes: Classes,
    ops: DetMap<ObjRef, String>,
    load_events: Vec<ObjRef>,
    remote_events: DetMap<String, Vec<ObjRef>>,
    activation_events: DetMap<ObjRef, Vec<ObjRef>>,
    started: bool,
    queue: Vec<(ObjRef, usize)>,
    delayed: Vec<(f32, ObjRef, usize)>,
    delays: DetMap<ObjRef, (f32, bool)>,
    /// BL2_MMO fork (decision 2026-12-12-14): outputs of latent ops due later: (seconds left, op, output index).
    timed_outputs: Vec<(f32, ObjRef, usize)>,
    /// Kismet dialog actions waiting for their line to end (decision 2026-12-12-15).
    dialogs: Vec<(ObjRef, ow_mission::dialog::Handle)>,
    /// `SeqAct_AkPostEvent`s waiting for their sounds: (op, tracked event ids, seconds left once every length is in).
    /// (op, ids whose length is not in yet, the longest length so far, seconds left once every length is in).
    ak_posts: Vec<(ObjRef, Vec<i32>, f64, Option<f32>)>,
    /// Latent ops held by actors until `ClearLatentAction` releases them: (op, holders left, aborted).
    latents: Vec<(ObjRef, Vec<ObjRef>, bool)>,
    /// The scripted walks of the minds holding a `WillowSeqAct_AIScripted` (decision 2026-12-13-12).
    walks: super::scripted_walk::Walks,
    /// The map's Kismet events by their `Originator` (decision 2026-12-13-12; the scripted walk's node events).
    by_originator: DetMap<ObjRef, Vec<ObjRef>>,
    /// While a director group's tracks are built: the local player's controller (decision 2026-12-13-14).
    director_consumer: Option<ObjRef>,
    /// The time dilation each slomo-playing Matinee found (decision 2026-12-13-04), put back when it stops.
    slomo_saved: DetMap<ObjRef, f32>,
    interps: DetMap<ObjRef, Interp>,
    /// Every variable of the loaded map files with a `VarName`, by that name (for `SeqVar_Named`).
    named: DetMap<String, Vec<ObjRef>>,
    /// Actors a Matinee op of this map binds (physics leaves their pose to this runtime).
    pub bound: DetSet<ObjRef>,
    pub report: KismetReport,
    /// Lane V2-STREAMING hook: every level request the level ops made, in order (`crate::streaming`).
    pub level_requests: Vec<crate::streaming::KismetAction>,
    /// BL2_MMO fork: time each activation by op class into `report.op_times` (host profiling).
    pub time_ops: bool,
    /// BL2_MMO fork: the last generic action's phase times while `time_ops` is on (for the slow-op line).
    phases: Vec<(&'static str, std::time::Duration)>,
}

impl Kismet {
    /// The runtime over `graph` (read by [`matinee::read_graph`] from the loaded map's level files).
    pub fn new(
        vm: &mut Vm,
        graph: &KismetGraph,
        packages: &DetSet<ow_package::PackageId>,
        bound: DetSet<ObjRef>,
    ) -> Kismet {
        let classes = Classes::find(vm);
        let mut remote_events: DetMap<String, Vec<ObjRef>> = DetMap::new();
        let mut activation_events: DetMap<ObjRef, Vec<ObjRef>> = DetMap::new();
        let remote_class = vm.find_class(matinee::REMOTE_EVENT).ok();
        for &op in graph.ops.keys() {
            if is(&vm.space, op, remote_class)
                && let Some(name) = read_name(vm, op, "EventName")
            {
                remote_events.entry(name).or_default().push(op);
            }
            if graph.activation_events.contains(&op)
                && let Some(outer) = vm.space.heap.get(op).ok().and_then(|o| o.outer)
            {
                activation_events.entry(outer).or_default().push(op);
            }
        }
        let mut by_originator: DetMap<ObjRef, Vec<ObjRef>> = DetMap::new();
        if let Ok(event_class) = vm.find_class("Engine.SequenceEvent") {
            for &op in graph.ops.keys() {
                if !is(&vm.space, op, Some(event_class)) {
                    continue;
                }
                if let Some(Value::Object(Some(o))) = read(&vm.space, op, "Originator") {
                    by_originator.entry(o).or_default().push(op);
                }
            }
        }
        let named = named_variables(vm, packages);
        // BL2_MMO fork: `OW_KISMET_MATINEES=1` lists each Matinee op with a director group and what can start it.
        if std::env::var_os("OW_KISMET_MATINEES").is_some() {
            for &op in graph.ops.keys() {
                if !is(&vm.space, op, classes.interp) {
                    continue;
                }
                for (_, vars) in raw_variable_links(vm, op) {
                    for var in vars {
                        let _ = vm.defs.ensure_loaded(&mut vm.space, var);
                        if ow_attr::eval::class_path(&vm.space, var) != "Engine.InterpData" {
                            continue;
                        }
                        let groups = objects(read(&vm.space, var, "InterpGroups").as_ref());
                        let director = groups.iter().any(|&g| {
                            let _ = vm.defs.ensure_loaded(&mut vm.space, g);
                            is(&vm.space, g, classes.director_group)
                        });
                        if director {
                            eprintln!(
                                "kismet matinee with a director: {} ({}), start {:?}",
                                ow_attr::eval::object_path(&vm.space, op),
                                ow_attr::eval::object_path(&vm.space, var),
                                matinee::start_of(graph, op)
                            );
                        }
                    }
                }
            }
        }
        Kismet {
            classes,
            named,
            ops: graph.ops.clone(),
            load_events: graph.load_events.iter().copied().collect(),
            remote_events,
            activation_events,
            started: false,
            queue: Vec::new(),
            delayed: Vec::new(),
            delays: DetMap::new(),
            timed_outputs: Vec::new(),
            dialogs: Vec::new(),
            ak_posts: Vec::new(),
            latents: Vec::new(),
            walks: super::scripted_walk::Walks::default(),
            by_originator,
            director_consumer: None,
            slomo_saved: DetMap::new(),
            interps: DetMap::new(),
            bound,
            report: KismetReport::default(),
            level_requests: Vec::new(),
            time_ops: false,
            phases: Vec::new(),
        }
    }

    /// `op`'s variable links, each named variable replaced by the variables it names (none when no variable has its
    /// `FindVarName`; counted in the report's notes).
    fn variable_links(&mut self, vm: &mut Vm, op: ObjRef) -> Vec<(Option<String>, Vec<ObjRef>)> {
        let mut links = raw_variable_links(vm, op);
        for (_, vars) in &mut links {
            let mut out = Vec::new();
            for &var in vars.iter() {
                let _ = vm.defs.ensure_loaded(&mut vm.space, var);
                if ow_attr::eval::class_path(&vm.space, var) == NAMED_VARIABLE {
                    let name = read_name(vm, var, "FindVarName").unwrap_or_default();
                    match self.named.get(&name) {
                        Some(found) => out.extend(found.iter().copied()),
                        None => self.report.note(format!("a named variable finds no variable named {name}")),
                    }
                } else {
                    out.push(var);
                }
            }
            *vars = out;
        }
        links
    }

    fn class_of(&self, vm: &Vm, op: ObjRef) -> String {
        self.ops.get(&op).cloned().unwrap_or_else(|| ow_attr::eval::class_path(&vm.space, op))
    }

    /// One tick of Kismet (module notes): the load events on the first, due delayed links, the activations, the
    /// latent ops' updates, then the activations those raised.
    pub fn run(&mut self, vm: &mut Vm, dt: f32) {
        if !self.started {
            self.started = true;
            for event in self.load_events.clone() {
                let t = self.time_ops.then(std::time::Instant::now);
                self.fire_load_event(vm, event);
                self.time_op(t, "(load event outputs)".to_string());
            }
            // BL2_MMO fork (debugging): `OW_KISMET_ACTIVATE=<name>[,<name>]` fires input 0 of each op whose path ends
            // with a name, as if a link reached it (to see a cutscene that a mission starts).
            if let Ok(list) = std::env::var("OW_KISMET_ACTIVATE") {
                for name in list.split(',').map(str::trim).filter(|n| !n.is_empty()) {
                    // `@director`: every Matinee op whose data has a director group.
                    let found: Vec<ObjRef> = if name == "@director" {
                        let ops: Vec<ObjRef> = self.ops.keys().copied().filter(|&o| is(&vm.space, o, self.classes.interp)).collect();
                        ops.into_iter().filter(|&o| self.has_director(vm, o)).collect()
                    } else {
                        self.ops
                            .keys()
                            .copied()
                            .filter(|&o| ow_attr::eval::object_path(&vm.space, o).ends_with(name))
                            .collect()
                    };
                    eprintln!("kismet: OW_KISMET_ACTIVATE {name}: {} op(s)", found.len());
                    for op in found {
                        self.queue.push((op, 0));
                    }
                }
            }
        }
        let mut due = Vec::new();
        self.delayed.retain_mut(|(left, op, input)| {
            *left -= dt;
            if *left <= 0.0 {
                due.push((*op, *input));
                false
            } else {
                true
            }
        });
        for d in due.into_iter().rev() {
            self.queue.push(d);
        }
        let t = self.time_ops.then(std::time::Instant::now);
        self.take_pending(vm);
        self.time_op(t, "(pending CheckActivate events)".to_string());
        self.drain(vm);
        let t = self.time_ops.then(std::time::Instant::now);
        self.update_latent(vm, dt);
        self.time_op(t, "(latent updates: delays, Matinee)".to_string());
        self.drain(vm);
    }

    /// BL2_MMO fork: adds the time since `started` (Some only while `time_ops` is on) to `name`.
    fn time_op(&mut self, started: Option<std::time::Instant>, name: String) {
        if let Some(started) = started {
            let e = self.report.op_times.entry(name).or_default();
            e.0 += started.elapsed();
            e.1 += 1;
        }
    }

    /// Fires the events `CheckActivate` queued since the last run (module notes).
    fn take_pending(&mut self, vm: &mut Vm) {
        let Some(cell) = vm.service::<PendingEvents>() else { return };
        let pending = std::mem::take(&mut cell.borrow_mut().0);
        for (event, indices) in pending {
            self.report.note("CheckActivate unchecked filters (bPlayerOnly, bClientSideOnly, originator)".to_string());
            if indices.is_empty() {
                let n = output_descs(vm, event).len();
                for i in (0..n).rev() {
                    self.fire_output(vm, event, i);
                }
            } else {
                for &i in indices.iter().rev() {
                    self.fire_output(vm, event, i);
                }
            }
            self.ran(vm, event);
        }
    }

    fn drain(&mut self, vm: &mut Vm) {
        let mut runs = 0;
        while let Some((op, input)) = self.queue.pop() {
            if runs == EXECUTION_LIMIT {
                self.report.over_limit += self.queue.len() + 1;
                self.queue.clear();
                break;
            }
            runs += 1;
            let t = self.time_ops.then(std::time::Instant::now);
            // BL2_MMO fork: a call census around the activation, unless someone else has one running.
            let own_census = self.time_ops && vm.census.is_none();
            let own_times = self.time_ops && vm.call_times.is_none();
            if own_census {
                vm.census = Some(Default::default());
            }
            if own_times {
                vm.call_times = Some(Default::default());
            }
            self.phases.clear();
            self.activate(vm, op, input);
            let census = if own_census { vm.census.take() } else { None };
            let call_times = if own_times { vm.call_times.take() } else { None };
            if let Some(started) = t {
                let took = started.elapsed();
                let class = self.class_of(vm, op);
                self.time_op(t, class.clone());
                if took >= SLOW_OP {
                    let path = ow_attr::eval::object_path(&vm.space, op);
                    let calls = census.map(|c| {
                        let mut all: Vec<(String, u64)> = c
                            .script_calls
                            .into_iter()
                            .chain(c.native_calls)
                            .chain(c.stub_calls.into_iter().map(|(k, n)| (format!("{k} (stub)"), n)))
                            .collect();
                        let total: u64 = all.iter().map(|(_, n)| n).sum();
                        all.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
                        let top: Vec<String> = all.iter().take(15).map(|(k, n)| format!("{k} x{n}")).collect();
                        format!("{total} calls; most: {}", top.join(", "))
                    });
                    let slowest = call_times.map(|t| {
                        let mut all: Vec<(String, std::time::Duration, u64)> =
                            t.into_iter().map(|(k, (d, n))| (k, d, n)).collect();
                        all.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
                        let top: Vec<String> = all
                            .iter()
                            .take(10)
                            .map(|(k, d, n)| format!("{k} {:.0} ms x{n}", d.as_secs_f64() * 1000.0))
                            .collect();
                        format!("slowest (inclusive): {}", top.join(", "))
                    });
                    self.report.slow_ops.push(format!(
                        "{path} ({class}) took {:.0} ms; {}; {}",
                        took.as_secs_f64() * 1000.0,
                        calls.unwrap_or_else(|| "no census (another one was running)".to_string()),
                        slowest.unwrap_or_default()
                    ));
                    if !self.phases.is_empty() {
                        let p: Vec<String> = self
                            .phases
                            .iter()
                            .map(|(n, d)| format!("{n} {:.0} ms", d.as_secs_f64() * 1000.0))
                            .collect();
                        if let Some(last) = self.report.slow_ops.last_mut() {
                            last.push_str(&format!("; phases: {}", p.join(", ")));
                        }
                    }
                }
            }
        }
    }

    fn fire_load_event(&mut self, vm: &mut Vm, event: ObjRef) {
        let descs = output_descs(vm, event);
        let mut fired = false;
        for (i, d) in descs.iter().enumerate() {
            if d.as_deref().is_some_and(|d| LOAD_OUTPUTS.contains(&d)) {
                self.fire_output(vm, event, i);
                fired = true;
            }
        }
        if !fired && descs.iter().all(Option::is_none) && !descs.is_empty() {
            self.report.note(format!("{}: no output description reads; output 0 fired", self.class_of(vm, event)));
            self.fire_output(vm, event, 0);
        }
        *self.report.ops_run.entry(self.class_of(vm, event)).or_default() += 1;
    }

    /// Fires output `index` of `op` (module notes, "Links").
    fn fire_output(&mut self, vm: &mut Vm, op: ObjRef, index: usize) {
        let Some(Value::Array(outputs)) = read(&vm.space, op, "OutputLinks") else { return };
        let Some(output) = outputs.get(index) else { return };
        if matches!(field(&vm.space, output, "bDisabled"), Some(Value::Bool(true))) {
            return;
        }
        let out_delay = match field(&vm.space, output, "ActivateDelay") {
            Some(Value::Float(f)) => *f,
            _ => 0.0,
        };
        let Some(Value::Array(links)) = field(&vm.space, output, "Links") else { return };
        let mut targets = Vec::new();
        for link in links.iter() {
            let Some(Value::Object(Some(target))) = field(&vm.space, link, "LinkedOp") else { continue };
            let input = match field(&vm.space, link, "InputLinkIdx") {
                Some(Value::Int(i)) => usize::try_from(*i).unwrap_or(0),
                _ => 0,
            };
            targets.push((*target, input));
        }
        let mut now = Vec::new();
        for (target, input) in targets {
            let _ = vm.defs.ensure_loaded(&mut vm.space, target);
            let (disabled, in_delay) = match read(&vm.space, target, "InputLinks") {
                Some(Value::Array(inputs)) => match inputs.get(input) {
                    Some(i) => (
                        matches!(field(&vm.space, i, "bDisabled"), Some(Value::Bool(true))),
                        match field(&vm.space, i, "ActivateDelay") {
                            Some(Value::Float(f)) => *f,
                            _ => 0.0,
                        },
                    ),
                    None => (false, 0.0),
                },
                _ => (false, 0.0),
            };
            if disabled {
                continue;
            }
            let delay = out_delay + in_delay;
            if delay > 0.0 {
                self.delayed.push((delay, target, input));
            } else {
                now.push((target, input));
            }
        }
        // The first link's target runs next.
        for t in now.into_iter().rev() {
            self.queue.push(t);
        }
    }

    fn fire_outputs_named(&mut self, vm: &mut Vm, op: ObjRef, name: &str) -> bool {
        let mut any = false;
        for (i, d) in output_descs(vm, op).iter().enumerate() {
            if d.as_deref() == Some(name) {
                self.fire_output(vm, op, i);
                any = true;
            }
        }
        any
    }

    fn ran(&mut self, vm: &Vm, op: ObjRef) {
        *self.report.ops_run.entry(self.class_of(vm, op)).or_default() += 1;
    }

    fn activate(&mut self, vm: &mut Vm, op: ObjRef, input: usize) {
        let _ = vm.defs.ensure_loaded(&mut vm.space, op);
        // BL2_MMO fork: `OW_KISMET_TRACE=1` prints each activated op (path, input), and for an op that is not run its
        // outputs and the ops they lead to.
        if std::env::var_os("OW_KISMET_TRACE").is_some() {
            eprintln!("kismet: {} <- input {input} ({:?})", ow_attr::eval::object_path(&vm.space, op), input_descs(vm, op).get(input).cloned().flatten());
        }
        let c = self.classes;
        let space = &vm.space;
        if is(space, op, c.sequence) {
            let label = input_descs(vm, op).get(input).cloned().flatten();
            for event in self.activation_events.get(&op).cloned().unwrap_or_default() {
                if read_name(vm, event, "InputLabel") == label {
                    self.queue.push((event, 0));
                }
            }
            self.ran(vm, op);
        } else if is(space, op, c.event) {
            self.fire_output(vm, op, 0);
            self.ran(vm, op);
        } else if is(space, op, c.finish) {
            let label = read_name(vm, op, "OutputLabel");
            let outer = vm.space.heap.get(op).ok().and_then(|o| o.outer);
            if let (Some(label), Some(outer)) = (label, outer) {
                self.fire_outputs_named(vm, outer, &label);
            }
            self.ran(vm, op);
        } else if is(space, op, c.remote_action) {
            if let Some(name) = read_name(vm, op, "EventName") {
                for event in self.remote_events.get(&name).cloned().unwrap_or_default() {
                    self.queue.push((event, 0));
                }
            }
            self.fire_output(vm, op, 0);
            self.ran(vm, op);
        } else if is(space, op, c.interp) {
            self.interp_activated(vm, op, input);
            self.ran(vm, op);
        } else if is(space, op, c.delay) {
            self.delay_activated(vm, op, input);
        } else if let Some(done) = self.logic_op(vm, op, input) {
            if done {
                self.ran(vm, op);
            } else {
                let class = self.class_of(vm, op);
                *self.report.ops_not_run.entry(format!("{class} (a variable not read)")).or_default() += 1;
            }
        } else if is(&vm.space, op, c.action) {
            self.generic_action(vm, op, input);
        } else {
            let class = self.class_of(vm, op);
            if std::env::var_os("OW_KISMET_TRACE").is_some() {
                trace_outputs(vm, op, &format!("not run {class}"));
            }
            *self.report.ops_not_run.entry(class).or_default() += 1;
        }
    }

    // --- Any other action: stock UE3's generic path -------------------------------------------------------------
    //
    // The op's linked variables are copied into the properties their links name (`SeqVarLink.PropertyName`), the
    // input's `bHasImpulse` is set, the op's own script event `Activated` runs if its class has one, then the op's
    // `HandlerName` function is called on every target (`bCallHandler`) with the op as its argument, the impulse is
    // cleared, and, unless the op is latent, every enabled output fires (`bAutoActivateOutputLinks`). UNVERIFIED in
    // game: the order and the output rule are stock UE3's as the fork reads them. A script call that fails (a native
    // not written yet) is counted in the report by op class and what failed; the op's outputs still follow the rule.

    fn generic_action(&mut self, vm: &mut Vm, op: ObjRef, input: usize) {
        let mut mark = self.time_ops.then(std::time::Instant::now);
        let mut phase = |me: &mut Self, name: &'static str| {
            if let Some(m) = mark.as_mut() {
                me.phases.push((name, m.elapsed()));
                *m = std::time::Instant::now();
            }
        };
        self.phases.clear();
        let class = self.class_of(vm, op);
        let links = self.variable_links(vm, op);
        phase(self, "variable links");
        let targets = self.populate(vm, op, &raw_variable_links(vm, op), &links);
        phase(self, "populate");
        if std::env::var_os("OW_KISMET_TRACE").is_some() {
            let local = vm.service::<ow_world::actors::Actors>().and_then(|a| a.try_borrow().ok().map(|a| a.local_players().len()));
            eprintln!("kismet:   {class}: {} targets {:?} (local players {local:?})", targets.len(), targets.iter().map(|t| ow_attr::eval::class_path(&vm.space, *t)).collect::<Vec<_>>());
        }
        // Decision 2026-12-13-14: the targets' and linked objects' components loaded before the handlers run (in
        // the game every placed actor's components are loaded; a lazy handle is the host's deferred load, which
        // natives such as `GetBoundingCylinder` refuse rather than load).
        let mut touched: Vec<ObjRef> = targets.clone();
        for (_, vars) in raw_variable_links(vm, op) {
            for var in vars {
                let _ = vm.defs.ensure_loaded(&mut vm.space, var);
                if let Some(Value::Object(Some(o))) = read(&vm.space, var, "ObjValue") {
                    touched.push(o);
                }
            }
        }
        for o in touched {
            let _ = vm.defs.ensure_loaded(&mut vm.space, o);
            for comp in objects(read(&vm.space, o, "Components").as_ref()) {
                let _ = vm.defs.ensure_loaded(&mut vm.space, comp);
            }
        }
        set_input_impulse(vm, op, input, true);
        let mut failed = false;
        let handles_activated = {
            let obj_class = vm.space.heap.get(op).map(|o| o.class).ok();
            obj_class.is_some_and(|c| vm.find_method(c, "Activated", None).ok().flatten().is_some())
        };
        if handles_activated {
            if let Err(e) = ow_world::actors::send_event(vm, op, "Activated", vec![]) {
                failed = true;
                self.report.note(format!("{class}.Activated: {}", first_line(&e.to_string())));
            }
        }
        phase(self, "Activated");
        let call_handler = read_bool(&vm.space, op, "bCallHandler").unwrap_or(true);
        // BL2_MMO fork (decision 2026-12-12-14): an action with no stored `HandlerName` takes the engine's default,
        // "On" + its class name after the first underscore (`SeqAct_ToggleCinematicMode` -> `OnToggleCinematicMode`,
        // `WillowSeqAct_ToggleCinematicModeAffectsAll` -> `OnToggleCinematicModeAffectsAll`): stock UE3's naming of
        // Kismet handlers (UNVERIFIED in BL2's build). Before this the handler was simply not called.
        let handler = read_name(vm, op, "HandlerName").filter(|h| h != "None").or_else(|| default_handler(&class));
        let mut handled = 0usize;
        let mut handlers: Vec<ObjRef> = Vec::new();
        // Decision 2026-12-13-11: a pawn target's controller gets the handler too, after the pawns (stock UE3's
        // Kismet rule; NATIVE_KISMET_MATINEE.md: `WillowSeqAct_AIScripted` reaches each target pawn's mind through
        // `WillowMind.OnAIScripted`). UNVERIFIED in BL2's build.
        let mut targets = targets;
        let controllers: Vec<ObjRef> = targets
            .iter()
            .filter_map(|&t| match read(&vm.space, t, "Controller") {
                Some(Value::Object(Some(c))) if !targets.contains(&c) => Some(c),
                _ => None,
            })
            .collect();
        for c in controllers {
            if !targets.contains(&c) {
                targets.push(c);
            }
        }
        if call_handler && let Some(h) = handler.as_deref() {
            for t in &targets {
                let _ = vm.defs.ensure_loaded(&mut vm.space, *t);
                match ow_world::actors::send_event(vm, *t, h, vec![Value::Object(Some(op))]) {
                    Ok(true) => {
                        handled += 1;
                        handlers.push(*t);
                    }
                    Ok(false) => {}
                    Err(e) => {
                        failed = true;
                        let tc = ow_attr::eval::class_path(&vm.space, *t);
                        self.report.note(format!("{class}: {tc}.{h}: {}", first_line(&e.to_string())));
                    }
                }
            }
        }
        phase(self, "handlers");
        if std::env::var_os("OW_KISMET_TRACE").is_some() {
            for &t in &targets {
                eprintln!(
                    "kismet:   after {class}.{}: handled {handled}, target bCinematicMode {:?}, Role {:?}",
                    handler.as_deref().unwrap_or("-"),
                    read(&vm.space, t, "bCinematicMode"),
                    read(&vm.space, t, "Role")
                );
            }
        }
        set_input_impulse(vm, op, input, false);
        if failed {
            *self.report.ops_not_run.entry(format!("{class} (a script call failed)")).or_default() += 1;
        } else {
            self.ran(vm, op);
        }
        if handled == 0 && !targets.is_empty() && !handles_activated && call_handler {
            self.report.note(format!("{class}: no target has a {} handler", handler.unwrap_or_default()));
        }
        let latent = read_bool(&vm.space, op, "bLatentExecution").unwrap_or(false);
        if latent {
            if std::env::var_os("OW_KISMET_TRACE").is_some() {
                eprintln!("kismet:   latent {class}: outputs {:?}, Seconds {:?}", output_descs(vm, op), read_float(&vm.space, op, "Seconds"));
                trace_outputs(vm, op, &class);
            }
            // BL2_MMO fork (decision 2026-12-12-14): latent ops whose wait the host has nothing to wait for. UNVERIFIED
            // as the natives' timing.
            match class.as_str() {
                // Every texture is resident in the host, so the wait is over at once: "All Loaded", then "Out" (its
                // `Seconds`, 25 in Glacial's intro, read as the most it waits: the scene it starts does not open on
                // 25 s of black in the game).
                "Engine.SeqAct_StreamInTextures" => {
                    self.fire_outputs_named(vm, op, "All Loaded");
                    self.timed_outputs.push((0.0, op, 0));
                }
                // The host's audio loads banks when an event asks for them: finished now.
                "AkAudio.SeqAct_AkLoadBank" => {
                    self.fire_outputs_named(vm, op, "Finished");
                }
                // Decision 2026-12-12-15: the line plays through the dialog port; the output fires when it ends
                // (at once when nothing started), NATIVE_DIALOG.md's note on the action. UNVERIFIED.
                "GearboxFramework.GearboxSeqAct_TriggerDialog" | "GearboxFramework.GearboxSeqAct_TriggerDialogName" => {
                    match super::dialog::kismet_trigger(vm, op, targets.first().copied()) {
                        Some(h) => self.dialogs.push((op, h)),
                        None => self.timed_outputs.push((0.0, op, 0)),
                    }
                }
                // Decision 2026-12-13-10: the op's `Event` posted on each target where it stands (the 2D sound when
                // it has none), "Out" at once and "Finished" when the longest of them ends, public UE3 AkAudio's
                // reading of the action's two outputs. The targets declare no handler for it, so the host posts.
                // UNVERIFIED in game; with no audio bridge "Finished" fires now.
                "AkAudio.SeqAct_AkPostEvent" => {
                    let ev = read(&vm.space, op, "Event").unwrap_or(Value::None);
                    let mut ids = Vec::new();
                    if let Some((name, radius)) = super::sound::event(vm, &ev) {
                        let places: Vec<Option<[f32; 3]>> = if targets.is_empty() {
                            vec![None]
                        } else {
                            targets.iter().map(|&t| super::sound::actor_location(vm, t)).collect()
                        };
                        for at in places {
                            self.report.ak_events_posted += 1;
                            ids.extend(super::dialog::play_event_tracked(&name, at.map(|p| (p, radius))));
                        }
                    } else {
                        self.report.note("AkAudio.SeqAct_AkPostEvent: no Event set; Finished fires now".to_string());
                    }
                    self.fire_outputs_named(vm, op, "Out");
                    if ids.is_empty() {
                        self.fire_outputs_named(vm, op, "Finished");
                    } else {
                        self.ak_posts.push((op, ids, 0.0, None));
                    }
                }
                // Decision 2026-12-13-11: stock UE3's latent bookkeeping. The op is put on the `LatentActions` of the
                // actors whose handler took it (the AI mind for `WillowSeqAct_AIScripted`; a target with no handler
                // would never release it), and finishes when `Actor.ClearLatentAction` has released it on all of them:
                // "Aborted" when a release was an abort and the op has such an output, else the first output.
                // UNVERIFIED in BL2's build (which actors hold it).
                _ if !handlers.is_empty() => {
                    write(&mut vm.space, op, "bAborted", Value::Bool(false));
                    // The op's own `LatentActors` (which the native `AbortFor` checks) lists its holders.
                    let actors = handlers.iter().map(|&h| Value::Object(Some(h))).collect();
                    write(&mut vm.space, op, "LatentActors", Value::Array(std::rc::Rc::new(actors)));
                    for &a in &handlers {
                        add_latent_action(vm, a, op);
                    }
                    self.latents.push((op, handlers.clone(), false));
                }
                // Decision 2026-12-13-17: a scripted AI action (completed only through its holders' release,
                // NATIVE_KISMET_MATINEE.md) that no actor took, because its target pawn is absent: stock UE3's latent
                // update finds no latent actor and finishes it on the next update ("Finished"). UNVERIFIED.
                c if c.starts_with("WillowGame.WillowSeqAct_AIScripted") => {
                    write(&mut vm.space, op, "bAborted", Value::Bool(false));
                    self.latents.push((op, Vec::new(), false));
                }
                _ => self.report.note(format!("{class}: latent; its completion is not tracked, outputs not fired")),
            }
        } else if read_bool(&vm.space, op, "bAutoActivateOutputLinks").unwrap_or(true) {
            for i in 0..output_descs(vm, op).len() {
                self.fire_output(vm, op, i);
            }
        }
        phase(self, "outputs");
    }

    /// Copies linked variables into the op's properties by `PropertyName` (object variables as objects, an array
    /// property as the array of every linked value, plain variables as numbers); returns the targets (`Targets`).
    fn populate(
        &mut self,
        vm: &mut Vm,
        op: ObjRef,
        raw: &[(Option<String>, Vec<ObjRef>)],
        resolved: &[(Option<String>, Vec<ObjRef>)],
    ) -> Vec<ObjRef> {
        let names: Vec<Option<String>> = match read(&vm.space, op, "VariableLinks") {
            Some(Value::Array(a)) => {
                a.iter().map(|l| field(&vm.space, l, "PropertyName").and_then(|v| text(vm, v))).collect()
            }
            _ => Vec::new(),
        };
        let _ = raw;
        let mut targets = Vec::new();
        for (i, (_, vars)) in resolved.iter().enumerate() {
            let Some(prop) = names.get(i).cloned().flatten().filter(|p| p != "None") else { continue };
            let mut objs = Vec::new();
            let mut nums = Vec::new();
            for &var in vars {
                let _ = vm.defs.ensure_loaded(&mut vm.space, var);
                let vc = ow_attr::eval::class_path(&vm.space, var);
                if vc.ends_with("SeqVar_PrimaryLocalPlayer") || vc == "Engine.SeqVar_Player" {
                    // BL2_MMO fork (decision 2026-12-12-14): the engine fills a player variable with the local
                    // player's controller when it is read (as `SeqAct_ApplyBehavior` below takes it); its stored
                    // `ObjValue` is empty. One local player here, so `bAllPlayers` gives the same one.
                    let pc = vm.service::<ow_world::actors::Actors>().and_then(|a| a.try_borrow().ok().and_then(|a| a.local_players().first().copied()));
                    objs.extend(pc);
                } else if is(&vm.space, var, self.classes.object_var) {
                    if let Some(Value::Object(Some(o))) = read(&vm.space, var, "ObjValue") {
                        objs.push(o);
                    }
                } else if let Some(n) = var_number(vm, var) {
                    nums.push(n);
                }
            }
            if prop == "Targets" {
                targets.extend(objs.iter().copied());
                write(
                    &mut vm.space,
                    op,
                    "Targets",
                    Value::array(objs.iter().map(|o| Value::Object(Some(*o))).collect()),
                );
                continue;
            }
            match read(&vm.space, op, &prop) {
                Some(Value::Object(_)) => {
                    if let Some(o) = objs.first() {
                        write(&mut vm.space, op, &prop, Value::Object(Some(*o)));
                    }
                }
                Some(Value::Array(_)) if !objs.is_empty() => {
                    write(&mut vm.space, op, &prop, Value::array(objs.iter().map(|o| Value::Object(Some(*o))).collect()));
                }
                Some(Value::Float(_)) => {
                    if let Some(n) = nums.first() {
                        write(&mut vm.space, op, &prop, Value::Float(*n as f32));
                    }
                }
                Some(Value::Int(_)) => {
                    if let Some(n) = nums.first() {
                        write(&mut vm.space, op, &prop, Value::Int(*n as i32));
                    }
                }
                Some(Value::Bool(_)) => {
                    if let Some(n) = nums.first() {
                        write(&mut vm.space, op, &prop, Value::Bool(*n != 0.0));
                    }
                }
                _ => {}
            }
        }
        targets
    }

    // --- Pure-logic ops ----------------------------------------------------------------------------------------
    //
    // Stock UE3 sequence semantics, as `ow-mission`'s executor implements them where it has them (Gate, SetBool,
    // CompareBool); the rest the same way. UNVERIFIED in game. `None`: not a logic op this runtime knows; `Some(false)`:
    // a variable it needs did not read, nothing written and nothing fired.

    fn logic_op(&mut self, vm: &mut Vm, op: ObjRef, input: usize) -> Option<bool> {
        let class = self.class_of(vm, op);
        let input_desc = || input_descs(vm, op).get(input).cloned().flatten().unwrap_or_default().to_lowercase();
        match class.as_str() {
            // BL2_MMO fork (decision 2026-12-12-14): native and not read. HOST STAND-IN, UNVERIFIED: "Yes" (output 0)
            // for a character with no story progress (the local player's cached save is none, or no mission of any
            // playthrough has left `MS_NotStarted`), else "No" (output 1). `OW_NEW_GAME_CINEMATICS=1` / `0` forces it.
            "WillowGame.WillowSeqCond_ShouldStartNewGameCinematics" => {
                let yes = match std::env::var("OW_NEW_GAME_CINEMATICS").ok().as_deref() {
                    Some("1") => true,
                    Some("0") => false,
                    _ => new_game_without_progress(vm),
                };
                self.fire_output(vm, op, if yes { 0 } else { 1 });
                Some(true)
            }
            "Engine.SeqAct_Gate" => {
                let desc = input_desc();
                let open = read_bool(&vm.space, op, "bOpen")?;
                match desc.as_str() {
                    "open" => write(&mut vm.space, op, "bOpen", Value::Bool(true)),
                    "close" => write(&mut vm.space, op, "bOpen", Value::Bool(false)),
                    "toggle" => write(&mut vm.space, op, "bOpen", Value::Bool(!open)),
                    "in" if open => {
                        self.fire_output(vm, op, 0);
                        let limit = match read(&vm.space, op, "AutoCloseCount") {
                            Some(Value::Int(n)) => n,
                            _ => 0,
                        };
                        if limit > 0 {
                            let next = match read(&vm.space, op, "CurrentCloseCount") {
                                Some(Value::Int(n)) => n.saturating_add(1),
                                _ => 1,
                            };
                            if next >= limit {
                                write(&mut vm.space, op, "bOpen", Value::Bool(false));
                                write(&mut vm.space, op, "CurrentCloseCount", Value::Int(0));
                            } else {
                                write(&mut vm.space, op, "CurrentCloseCount", Value::Int(next));
                            }
                        }
                    }
                    _ => {}
                }
                Some(true)
            }
            "Engine.SeqAct_SetFloat" | "Engine.SeqAct_SetInt" => {
                // `Value` is an array property: the linked Value variables when any, else the op's own elements;
                // the target is their sum (UNVERIFIED: stock UE3's reading of a multi-value set).
                let links = self.variable_links(vm, op);
                let linked_values = self.linked_numbers(vm, &links, "Value")?;
                let values: Vec<f64> = if linked(&links, "Value").is_empty() {
                    match read(&vm.space, op, "Value") {
                        Some(Value::Array(a)) => a
                            .iter()
                            .filter_map(|v| match v {
                                Value::Int(n) => Some(f64::from(*n)),
                                Value::Float(f) => Some(f64::from(*f)),
                                _ => None,
                            })
                            .collect(),
                        _ => return Some(false),
                    }
                } else {
                    linked_values
                };
                let value: f64 = values.iter().sum();
                let as_int = class.ends_with("SetInt");
                let v = if as_int { value.trunc() } else { value };
                write(&mut vm.space, op, "Target", if as_int { Value::Int(v as i32) } else { Value::Float(v as f32) });
                for var in linked(&links, "Target") {
                    if !set_var_number(vm, var, v) {
                        let vc = ow_attr::eval::class_path(&vm.space, var);
                        self.report.note(format!("{class}: a Target variable of class {vc} holds no number"));
                        return Some(false);
                    }
                }
                self.fire_output(vm, op, 0);
                Some(true)
            }
            "Engine.SeqAct_SetBool" => {
                let mut value = match read(&vm.space, op, "DefaultValue") {
                    Some(Value::Bool(b)) => f64::from(u8::from(b)),
                    Some(Value::Int(n)) => f64::from(n),
                    Some(Value::Float(f)) => f64::from(f),
                    _ => return Some(false),
                };
                let links = self.variable_links(vm, op);
                if let Some(v) = self.linked_numbers(vm, &links, "Value")?.first() {
                    value = *v;
                }
                for var in linked(&links, "Target") {
                    if !set_var_number(vm, var, value) {
                        let vc = ow_attr::eval::class_path(&vm.space, var);
                        self.report.note(format!("{class}: a Target variable of class {vc} holds no number"));
                        return Some(false);
                    }
                }
                self.fire_output(vm, op, 0);
                Some(true)
            }
            // BL2_MMO fork: `SeqAct_ApplyBehavior` (a native op, not read; stand-in, UNVERIFIED): each behavior in
            // `Behaviors` is applied to each object on the op's variable links through its script
            // `ApplyBehaviorToContext(ContextObject, ...)`, the other context arguments left at zero. A
            // `SeqVar_Player` (and its `SeqVar_PrimaryLocalPlayer`) stands for the primary local player's controller,
            // as the engine fills it when read; any other object variable gives its `ObjValue`. Then `Out`.
            "Engine.SeqAct_ApplyBehavior" => {
                let links = self.variable_links(vm, op);
                let mut targets = Vec::new();
                for (_, vars) in &links {
                    for &var in vars {
                        let vc = ow_attr::eval::class_path(&vm.space, var);
                        if vc.ends_with("SeqVar_PrimaryLocalPlayer") || vc == "Engine.SeqVar_Player" {
                            let pc = vm
                                .service::<ow_world::actors::Actors>()
                                .and_then(|a| a.try_borrow().ok().and_then(|a| a.local_players().first().copied()));
                            targets.extend(pc);
                        } else if let Some(Value::Object(Some(o))) = read(&vm.space, var, "ObjValue") {
                            targets.push(o);
                        }
                    }
                }
                let behaviors: Vec<ObjRef> = match read(&vm.space, op, "Behaviors") {
                    Some(Value::Array(items)) => items.iter().filter_map(|v| if let Value::Object(Some(o)) = v { Some(*o) } else { None }).collect(),
                    _ => Vec::new(),
                };
                for &b in &behaviors {
                    let _ = vm.defs.ensure_loaded(&mut vm.space, b);
                    if std::env::var_os("OW_KISMET_TRACE").is_some() {
                        let ts: Vec<String> = targets.iter().map(|&t| ow_attr::eval::class_path(&vm.space, t)).collect();
                        eprintln!("kismet:   apply behavior {} to {ts:?}", ow_attr::eval::object_path(&vm.space, b));
                    }
                    for &t in &targets {
                        match ow_world::actors::send_event(vm, b, "ApplyBehaviorToContext", vec![Value::Object(Some(t))]) {
                            Ok(true) => {}
                            Ok(false) => self.report.note(format!("{class}: {} has no ApplyBehaviorToContext", ow_attr::eval::class_path(&vm.space, b))),
                            Err(e) => self.report.note(format!("{class}: ApplyBehaviorToContext: {}", first_line(&e.to_string()))),
                        }
                    }
                }
                if targets.is_empty() {
                    self.report.note(format!("{class}: no target object"));
                }
                self.fire_outputs_named(vm, op, "Out");
                Some(true)
            }
            // BL2_MMO fork: the two front-end conditions of Menumap (native ops, not read; stand-ins, UNVERIFIED).
            // GoStraightToMainMenu: "Yes" when the registry's `GoStraightToMainMenu` holds "1" (the press-start movie
            // writes it, "0" on the title screen), else "No".
            "WillowGame.WillowSeqCond_GoStraightToMainMenu" => {
                let yes = super::controller::registry_string(vm, "GoStraightToMainMenu").is_some_and(|v| v == "1");
                self.report.note(format!("{class}: answered {} from the registry (stand-in)", if yes { "Yes" } else { "No" }));
                self.fire_outputs_named(vm, op, if yes { "Yes" } else { "No" });
                Some(true)
            }
            // HasValidSaveGame: "No": the host reads no save game yet (decision D9).
            "WillowGame.SeqCond_HasValidSaveGame" => {
                self.report.note(format!("{class}: answered No (no save game is read yet, decision D9)"));
                self.fire_outputs_named(vm, op, "No");
                Some(true)
            }
            "Engine.SeqCond_CompareBool" => {
                let links = self.variable_links(vm, op);
                let values = self.linked_numbers(vm, &links, "Bool")?;
                if values.is_empty() {
                    return Some(false);
                }
                let result = values.iter().all(|v| *v != 0.0);
                write(&mut vm.space, op, "bResult", Value::Bool(result));
                self.fire_outputs_named(vm, op, if result { "True" } else { "False" });
                Some(true)
            }
            "Engine.SeqCond_CompareFloat" | "Engine.SeqCond_CompareInt" => {
                let links = self.variable_links(vm, op);
                let a = self.operand(vm, op, &links, "A", "ValueA")?;
                let b = self.operand(vm, op, &links, "B", "ValueB")?;
                let tests: [(&str, bool); 5] =
                    [("A <= B", a <= b), ("A > B", a > b), ("A == B", a == b), ("A < B", a < b), ("A >= B", a >= b)];
                for (name, holds) in tests {
                    if holds {
                        self.fire_outputs_named(vm, op, name);
                    }
                }
                Some(true)
            }
            // Decision 2026-12-13-15: public UE3's increment conditions: A (the "Counter" link, else `ValueA`) plus
            // `IncrementAmount`, written back to the linked counter variables and to `ValueA`; then "A <= B" or
            // "A > B" against B (the "Comparison" link, else `ValueB`). UNVERIFIED for BL2.
            // Decision 2026-12-13-17: "is play-in-editor": never, in a shipped game: its "False" output.
            "Engine.SeqCond_IsPIE" => {
                self.fire_outputs_named(vm, op, "False");
                Some(true)
            }
            "Engine.SeqCond_IncrementFloat" | "Engine.SeqCond_IncrementInt" => {
                let links = self.variable_links(vm, op);
                let a_desc = if !linked(&links, "Counter").is_empty() { "Counter" } else { "A" };
                let b_desc = if !linked(&links, "Comparison").is_empty() { "Comparison" } else { "B" };
                let a = self.operand(vm, op, &links, a_desc, "ValueA")?;
                let b = self.operand(vm, op, &links, b_desc, "ValueB")?;
                let step = match read(&vm.space, op, "IncrementAmount") {
                    Some(Value::Int(n)) => f64::from(n),
                    Some(Value::Float(f)) => f64::from(f),
                    _ => 1.0,
                };
                let r = a + step;
                for var in linked(&links, a_desc) {
                    set_var_number(vm, var, r);
                }
                if class.ends_with("Int") {
                    write(&mut vm.space, op, "ValueA", Value::Int(r as i32));
                } else {
                    write(&mut vm.space, op, "ValueA", Value::Float(r as f32));
                }
                self.fire_outputs_named(vm, op, if r <= b { "A <= B" } else { "A > B" });
                Some(true)
            }
            "Engine.SeqAct_AddFloat" | "Engine.SeqAct_SubtractFloat" | "Engine.SeqAct_MultiplyFloat"
            | "Engine.SeqAct_DivideFloat" | "Engine.SeqAct_AddInt" | "Engine.SeqAct_SubtractInt"
            | "Engine.SeqAct_MultiplyInt" | "Engine.SeqAct_DivideInt" => {
                let links = self.variable_links(vm, op);
                let a = self.operand(vm, op, &links, "A", "ValueA")?;
                let b = self.operand(vm, op, &links, "B", "ValueB")?;
                let r = if class.contains("Add") {
                    a + b
                } else if class.contains("Subtract") {
                    a - b
                } else if class.contains("Multiply") {
                    a * b
                } else if b != 0.0 {
                    a / b
                } else {
                    return Some(false);
                };
                for var in linked(&links, "FloatResult") {
                    set_var_number(vm, var, r);
                }
                for var in linked(&links, "IntResult") {
                    set_var_number(vm, var, r.trunc());
                }
                self.fire_output(vm, op, 0);
                Some(true)
            }
            "Engine.SeqAct_RandomSwitch" => {
                let n = output_descs(vm, op).len();
                let disabled = |vm: &Vm, i: usize| match read(&vm.space, op, "OutputLinks") {
                    Some(Value::Array(a)) => {
                        a.get(i).is_some_and(|o| matches!(field(&vm.space, o, "bDisabled"), Some(Value::Bool(true))))
                    }
                    _ => true,
                };
                let open: Vec<usize> = (0..n).filter(|&i| !disabled(vm, i)).collect();
                if open.is_empty() {
                    return Some(true);
                }
                // UNVERIFIED: the game's random stream for Kismet is not read; the engine-seeded stream stands in.
                use ow_core::rand::ScriptRng;
                let limit = i32::try_from(open.len()).unwrap_or(i32::MAX);
                let pick = usize::try_from(vm.rng.engine_seeded().rand_limit(limit)).unwrap_or(0);
                let index = open[pick.min(open.len() - 1)];
                // Decision 2026-12-13-11: the picked output is disabled, so the switch picks each once (public UE3's
                // meaning of the flag; its re-enable is the op's own `Reset` input, not handled here). UNVERIFIED.
                if read_bool(&vm.space, op, "bAutoDisableLinks").unwrap_or(false) {
                    let updated = match read(&vm.space, op, "OutputLinks") {
                        Some(Value::Array(a)) => a.get(index).and_then(|l| with_fields(&vm.space, l, &["bDisabled"], &[Value::Bool(true)])).map(|l| {
                            let mut v = (*a).clone();
                            v[index] = l;
                            Value::Array(std::rc::Rc::new(v))
                        }),
                        _ => None,
                    };
                    match updated {
                        Some(v) => write(&mut vm.space, op, "OutputLinks", v),
                        None => self.report.note(format!("{class}: bAutoDisableLinks: the link could not be disabled")),
                    }
                }
                self.fire_output(vm, op, index);
                Some(true)
            }
            "Engine.SeqAct_ToggleHidden" => {
                let desc = input_desc();
                let links = self.variable_links(vm, op);
                for var in linked(&links, "Target") {
                    let _ = vm.defs.ensure_loaded(&mut vm.space, var);
                    let Some(Value::Object(Some(actor))) = read(&vm.space, var, "ObjValue") else { continue };
                    let hidden = read_bool(&vm.space, actor, "bHidden").unwrap_or(false);
                    let new = match desc.as_str() {
                        "hide" => true,
                        "unhide" => false,
                        "toggle" => !hidden,
                        _ => hidden,
                    };
                    write(&mut vm.space, actor, "bHidden", Value::Bool(new));
                }
                self.report.note(format!("{class}: bHidden written; components not refreshed"));
                self.fire_output(vm, op, 0);
                Some(true)
            }
            // Lane V4-MAPFX hook: "Turn On", "Turn Off", "Toggle" on each target, as a toggle track key does (an
            // emitter's `bCurrentlyActive`, a light's `bEnabled`); the host's particles follow the emitter flag
            // (`crate::particles::placed`). UNVERIFIED in game.
            "Engine.SeqAct_Toggle" => {
                let desc = input_desc();
                let action = match desc.as_str() {
                    "turn on" => "ETTA_On",
                    "turn off" => "ETTA_Off",
                    "toggle" => "ETTA_Toggle",
                    _ => "",
                };
                let links = self.variable_links(vm, op);
                for var in linked(&links, "Target") {
                    let _ = vm.defs.ensure_loaded(&mut vm.space, var);
                    let Some(Value::Object(Some(actor))) = read(&vm.space, var, "ObjValue") else { continue };
                    self.apply_toggle(vm, actor, action);
                }
                self.fire_output(vm, op, 0);
                Some(true)
            }
            // Lane V2-STREAMING hook: the level ops record a request for the drawer (`crate::streaming`); every level
            // is resident, so "Finished" (output 0) fires at once. UNVERIFIED: the game fires it when the load ends.
            "Engine.SeqAct_LevelStreaming" | "Engine.SeqAct_MultiLevelStreaming" | "Engine.SeqAct_LevelVisibility" => {
                let make_visible = read_bool(&vm.space, op, "bMakeVisibleAfterLoad").unwrap_or(false);
                if let Some(action) = crate::streaming::Action::from_input(&input_desc(), make_visible) {
                    for level in crate::streaming::op_levels(&vm.space, op) {
                        self.level_requests.push(crate::streaming::KismetAction { level, op: class.clone(), action });
                    }
                } else {
                    self.report.note(format!("{class}: an input that is not Load, Unload, Make Visible or Hide"));
                }
                self.fire_output(vm, op, 0);
                Some(true)
            }
            _ => None,
        }
    }

    /// The numbers held by the variables linked under `desc`; `None` if one of them does not read as a number.
    fn linked_numbers(&mut self, vm: &mut Vm, links: &[(Option<String>, Vec<ObjRef>)], desc: &str) -> Option<Vec<f64>> {
        let mut out = Vec::new();
        for var in linked(links, desc) {
            match var_number(vm, var) {
                Some(v) => out.push(v),
                None => {
                    let class = ow_attr::eval::class_path(&vm.space, var);
                    self.report.note(format!("a {desc} variable of class {class} does not read as a number"));
                    return None;
                }
            }
        }
        Some(out)
    }

    /// The first variable linked under `desc`, else the op's property `prop`.
    fn operand(&mut self, vm: &mut Vm, op: ObjRef, links: &[(Option<String>, Vec<ObjRef>)], desc: &str, prop: &str) -> Option<f64> {
        if let Some(v) = self.linked_numbers(vm, links, desc)?.first() {
            return Some(*v);
        }
        match read(&vm.space, op, prop)? {
            Value::Int(n) => Some(f64::from(n)),
            Value::Float(f) => Some(f64::from(f)),
            _ => None,
        }
    }

    // --- SeqAct_Delay -------------------------------------------------------------------------------------------

    fn delay_activated(&mut self, vm: &mut Vm, op: ObjRef, input: usize) {
        match input {
            0 => {
                let Some(duration) = self.delay_duration(vm, op) else {
                    let class = self.class_of(vm, op);
                    *self.report.ops_not_run.entry(format!("{class} (a linked duration variable not read)")).or_default() += 1;
                    return;
                };
                self.delays.insert(op, (duration, false));
                self.ran(vm, op);
            }
            1 => {
                if self.delays.remove(&op).is_some() {
                    self.fire_output(vm, op, 1);
                }
                self.ran(vm, op);
            }
            2 => {
                if let Some(d) = self.delays.get_mut(&op) {
                    d.1 = !d.1;
                }
                self.ran(vm, op);
            }
            _ => {}
        }
    }

    fn delay_duration(&mut self, vm: &mut Vm, op: ObjRef) -> Option<f32> {
        let mut value = read_float(&vm.space, op, "Duration");
        for (desc, vars) in self.variable_links(vm, op) {
            if desc.as_deref() != Some("Duration") {
                continue;
            }
            for var in vars {
                let _ = vm.defs.ensure_loaded(&mut vm.space, var);
                let class = ow_attr::eval::class_path(&vm.space, var);
                if is(&vm.space, var, self.classes.float_var) && class == "Engine.SeqVar_Float" {
                    value = read_float(&vm.space, var, "FloatValue");
                } else if class == "Engine.SeqVar_RandomFloat" {
                    // Decision 2026-12-13-10: a random duration between `Min` and `Max` (public UE3's
                    // `SeqVar_RandomFloat`, drawn when read; the VM's random stream, UNVERIFIED for BL2).
                    let (lo, hi) = (read_float(&vm.space, var, "Min").unwrap_or(0.0), read_float(&vm.space, var, "Max").unwrap_or(1.0));
                    use ow_core::rand::ScriptRng;
                    let r = vm.rng.engine_seeded().frand();
                    value = Some(lo + (hi - lo) * r);
                } else if let Some(n) = var_number(vm, var) {
                    // Decision 2026-12-13-10: another number variable (an int, a float subclass) as its number.
                    value = Some(n as f32);
                } else {
                    self.report.note(format!("a SeqAct_Delay duration variable of class {class} does not read as a number"));
                    return None;
                }
            }
        }
        value
    }

    fn update_latent(&mut self, vm: &mut Vm, dt: f32) {
        let mut finished = Vec::new();
        for (&op, (left, paused)) in self.delays.iter_mut() {
            if !*paused {
                *left -= dt;
                if *left <= 0.0 {
                    finished.push(op);
                }
            }
        }
        for op in finished {
            self.delays.remove(&op);
            self.fire_output(vm, op, 0);
        }
        let mut due = Vec::new();
        self.timed_outputs.retain_mut(|(left, op, i)| {
            *left -= dt;
            if *left <= 0.0 {
                due.push((*op, *i));
                false
            } else {
                true
            }
        });
        for (op, i) in due {
            self.fire_output(vm, op, i);
        }
        let mut ended = Vec::new();
        self.dialogs.retain(|&(op, h)| {
            if super::dialog::is_active(vm, h) {
                true
            } else {
                ended.push(op);
                false
            }
        });
        for op in ended {
            self.fire_output(vm, op, 0);
        }
        let minds: Vec<ObjRef> = self
            .latents
            .iter()
            .filter(|(op, _, _)| self.class_of(vm, *op) == "WillowGame.WillowSeqAct_AIScripted")
            .flat_map(|(_, h, _)| h.iter().copied())
            .collect();
        if !minds.is_empty() || !self.walks.is_idle() {
            self.walks.step(vm, &minds, dt);
            for n in std::mem::take(&mut self.walks.notes) {
                self.report.note(format!("scripted walk: {n}"));
            }
            for (node, class, instigator) in std::mem::take(&mut self.walks.triggers) {
                let Ok(k) = vm.find_class(class) else { continue };
                for ev in self.by_originator.get(&node).cloned().unwrap_or_default() {
                    if !vm.space.heap.get(ev).is_ok_and(|o| vm.space.classes.is_child_of(o.class, k)) {
                        continue;
                    }
                    match check_activate_on(vm, ev, Some(node), Some(instigator), false, Vec::new()) {
                        Ok(true) => self.report.walk_events += 1,
                        Ok(false) => {}
                        Err(e) => self.report.note(format!("scripted walk {class}: {}", first_line(&e.to_string()))),
                    }
                }
            }
        }
        // Decision 2026-12-13-12: BL2's `Actor.ClearLatentAction` is script; it removes the op from the actor's
        // `LatentActions` (calling `AbortFor` first when aborting). An op no holder still lists is released;
        // aborted when its `bAborted` is set.
        for (op, holders, aborted) in self.latents.iter_mut() {
            holders.retain(|&h| match read(&vm.space, h, "LatentActions") {
                Some(Value::Array(a)) => a.iter().any(|v| matches!(v, Value::Object(Some(o)) if o == op)),
                _ => false,
            });
            if holders.is_empty() {
                *aborted |= read_bool(&vm.space, *op, "bAborted").unwrap_or(false);
            }
        }
        let mut done = Vec::new();
        self.latents.retain(|(op, left, aborted)| {
            if left.is_empty() {
                done.push((*op, *aborted));
                false
            } else {
                true
            }
        });
        self.report.walk_arrivals = self.walks.arrivals;
        self.report.walk_ends = self.walks.ends;
        self.report.walk_behaviors_skipped = self.walks.behaviors_skipped;
        for (op, aborted) in done {
            self.report.latent_finished += 1;
            if std::env::var_os("OW_KISMET_TRACE").is_some() {
                eprintln!("kismet:   latent {} released (aborted {aborted})", self.class_of(vm, op));
            }
            if !(aborted && self.fire_outputs_named(vm, op, "Aborted")) {
                self.fire_output(vm, op, 0);
            }
        }
        let mut posted = Vec::new();
        self.ak_posts.retain_mut(|(op, ids, longest, left)| {
            if left.is_none() {
                // Lengths arrive one by one; the wait starts when the last is in, from the longest.
                ids.retain(|&id| match super::dialog::take_event_length(id) {
                    Some(l) => {
                        *longest = longest.max(l);
                        false
                    }
                    None => true,
                });
                if ids.is_empty() {
                    *left = Some(*longest as f32);
                }
            }
            match left {
                Some(l) => {
                    *l -= dt;
                    if *l <= 0.0 {
                        posted.push(*op);
                        false
                    } else {
                        true
                    }
                }
                None => true,
            }
        });
        for op in posted {
            self.fire_outputs_named(vm, op, "Finished");
        }
        let active: Vec<ObjRef> = self.interps.iter().filter(|(_, i)| i.active).map(|(o, _)| *o).collect();
        for op in active {
            self.interp_update_op(vm, op, dt);
        }
    }

    // --- SeqAct_Interp ------------------------------------------------------------------------------------------

    fn interp_activated(&mut self, vm: &mut Vm, op: ObjRef, input: usize) {
        if input > LAST_FRAME {
            return;
        }
        let mut st = self.interps.remove(&op).unwrap_or_default();
        st.impulses[input] = true;
        let first = !st.active;
        st.active = true;
        if first && !st.playing && matches!(input, PLAY | REVERSE | CHANGE_DIR | LAST_FRAME) {
            let rewind = read_bool(&vm.space, op, "bRewindOnPlay").unwrap_or(false);
            if input == PLAY && rewind {
                st.position = 0.0;
            }
            if input == LAST_FRAME {
                st.last_frame_fired = true;
                st.skip_next_update = true;
            }
            self.init_interp(vm, op, &mut st);
            match input {
                PLAY => self.play_action(vm, op, &mut st),
                REVERSE => {
                    st.playing = true;
                    st.reverse = true;
                    st.paused = false;
                }
                CHANGE_DIR => {
                    st.playing = true;
                    st.paused = false;
                    st.reverse = !st.reverse;
                }
                _ => {}
            }
            self.report.matinee_started += 1;
            self.report.script_events_not_sent += st.groups.iter().filter(|g| g.actor.is_some()).count();
            if input == LAST_FRAME {
                let length = st.length;
                self.update_interp(vm, op, &mut st, length, true);
                st.playing = false;
            }
        }
        self.write_state(vm, op, &st);
        self.interps.insert(op, st);
    }

    fn play_action(&mut self, vm: &mut Vm, op: ObjRef, st: &mut Interp) {
        let force = read_bool(&vm.space, op, "bForceStartPos").unwrap_or(false);
        let rewind = read_bool(&vm.space, op, "bRewindOnPlay").unwrap_or(false);
        let rewind_playing = read_bool(&vm.space, op, "bRewindIfAlreadyPlaying").unwrap_or(false);
        if force && !st.playing {
            let at = read_float(&vm.space, op, "ForceStartPosition").unwrap_or(0.0);
            self.update_interp(vm, op, st, at, true);
        } else if rewind && (!st.playing || rewind_playing) {
            if read_bool(&vm.space, op, "bNoResetOnRewind").unwrap_or(false) {
                for g in &mut st.groups {
                    let actor = g.actor;
                    for t in &mut g.tracks {
                        if let TrackKind::Move { track, initial } = &mut t.kind {
                            *initial = capture_initial(&vm.space, actor, track, 0.0);
                        }
                    }
                }
            }
            self.update_interp(vm, op, st, 0.0, true);
        }
        st.playing = true;
        st.paused = false;
        st.reverse = false;
    }

    /// Returns whether the op is done (it then deactivates).
    fn interp_update_op(&mut self, vm: &mut Vm, op: ObjRef, dt: f32) {
        let Some(mut st) = self.interps.remove(&op) else { return };
        let done = 'update: {
            if st.skip_next_update {
                st.skip_next_update = false;
                break 'update false;
            }
            let imp = st.impulses;
            if st.playing && imp[PAUSE] {
                st.paused = !st.paused;
            } else if imp[PLAY] {
                self.play_action(vm, op, &mut st);
            } else if imp[REVERSE] {
                st.playing = true;
                st.reverse = true;
                st.paused = false;
            } else if imp[STOP] {
                st.playing = false;
                st.paused = false;
            } else if imp[CHANGE_DIR] {
                st.playing = true;
                st.paused = false;
                st.reverse = !st.reverse;
            } else if !st.playing {
                break 'update true;
            }
            for i in 0..=CHANGE_DIR {
                st.impulses[i] = false;
            }
            self.step_interp(vm, op, &mut st, dt);
            false
        };
        if done {
            self.interp_deactivated(vm, op, &mut st);
        }
        self.write_state(vm, op, &st);
        self.interps.insert(op, st);
    }

    fn interp_deactivated(&mut self, vm: &mut Vm, op: ObjRef, st: &mut Interp) {
        if st.built {
            if st.position >= EPS {
                if st.position > st.length - EPS {
                    let suppress = st.last_frame_fired
                        && !read_bool(&vm.space, op, "bFireCompleteEventWhenJumpToLastFrame").unwrap_or(false);
                    if !suppress {
                        self.fire_output(vm, op, 0);
                        self.report.matinee_finished += 1;
                    }
                }
            } else {
                self.fire_output(vm, op, 1);
                self.report.matinee_finished += 1;
            }
        }
        // Decision 2026-12-13-02: the director lets the view and the fade go (and, 2026-12-13-05, the sun).
        super::cinematic::release_director(op);
        // Decision 2026-12-13-04: the slomo track puts the time dilation back.
        if let Some(old) = self.slomo_saved.remove(&op)
            && let Some(wi) = world_info(vm)
        {
            write(&mut vm.space, wi, "TimeDilation", Value::Float(old));
        }
        // Decision 2026-12-13-01: the anim-control tracks let their pawns go back to their own trees.
        for g in &st.groups {
            if let Some(actor) = g.actor
                && g.tracks.iter().any(|t| matches!(t.kind, TrackKind::Anim { .. }))
            {
                MATINEE_ANIMS.with(|m| m.borrow_mut().remove(&actor));
            }
        }
        st.last_frame_fired = false;
        st.skip_next_update = false;
        st.impulses[LAST_FRAME] = false;
        st.active = false;
        self.report.script_events_not_sent += st.groups.iter().filter(|g| g.actor.is_some()).count();
    }

    fn step_interp(&mut self, vm: &mut Vm, op: ObjRef, st: &mut Interp, dt: f32) {
        if !st.playing || st.paused || !st.built {
            return;
        }
        let rate = read_float(&vm.space, op, "PlayRate").unwrap_or(1.0);
        let looping = read_bool(&vm.space, op, "bLooping").unwrap_or(false);
        let len = st.length;
        let mut finished = false;
        if !st.reverse {
            let mut new = st.position + rate * dt;
            if new <= len {
                self.update_interp(vm, op, st, new, false);
            } else if !looping || len <= 0.0 {
                self.update_interp(vm, op, st, len, false);
                finished = true;
            } else {
                self.update_interp(vm, op, st, len, false);
                self.update_interp(vm, op, st, 0.0, true);
                while new > len {
                    new -= len;
                }
                self.update_interp(vm, op, st, new, false);
            }
        } else {
            let mut new = st.position - rate * dt;
            if new >= 0.0 {
                self.update_interp(vm, op, st, new, false);
            } else if !looping || len <= 0.0 {
                self.update_interp(vm, op, st, 0.0, false);
                finished = true;
            } else {
                self.update_interp(vm, op, st, 0.0, false);
                self.update_interp(vm, op, st, len, true);
                while new < 0.0 {
                    new += len;
                }
                self.update_interp(vm, op, st, new, false);
            }
        }
        if finished {
            st.playing = false;
            st.paused = false;
        }
    }

    fn update_interp(&mut self, vm: &mut Vm, op: ObjRef, st: &mut Interp, new: f32, jump: bool) {
        if !st.built {
            return;
        }
        let new = new.clamp(0.0, st.length.max(0.0));
        let reverse = st.reverse;
        let playing = st.playing;
        let length = st.length;
        let mut groups = std::mem::take(&mut st.groups);
        groups.retain(|g| g.actor.is_none_or(|a| vm.space.heap.get(a).is_ok_and(|o| !o.destroyed)));
        // Decision 2026-12-13-09: each group's actor by group name, for a look-at track's target.
        let group_actors: Vec<(String, Option<ObjRef>)> = groups.iter().map(|g| (g.name.clone(), g.actor)).collect();
        // Decision 2026-12-13-05: a dominant directional light a property track wrote this update.
        let mut sun_actor: Option<ObjRef> = None;
        // Decision 2026-12-13-02: what the director group asks this update (`None`: no director track).
        let mut cut: Option<Option<String>> = None;
        let mut fade: Option<f32> = None;
        for g in &mut groups {
            for t in &mut g.tracks {
                if t.disabled {
                    continue;
                }
                let dir_ok = match t.direction {
                    1 => !reverse,
                    2 => reverse,
                    _ => true,
                };
                if !(t.active && dir_ok) {
                    continue;
                }
                match &mut t.kind {
                    TrackKind::Move { track, initial } => {
                        if let Some(actor) = g.actor {
                            let target = track.look_at.as_ref().and_then(|n| group_actors.iter().find(|(g, _)| g == n).and_then(|(_, a)| *a));
                            self.apply_move(vm, actor, track, initial.as_ref(), new, target);
                        }
                    }
                    TrackKind::Event { keys, forwards, backwards, jump_forwards, last } => {
                        let fire = crossed(keys, last, new, length, reverse, jump, playing, *forwards, *backwards, *jump_forwards);
                        for name in fire {
                            self.fire_outputs_named(vm, op, &name);
                        }
                    }
                    TrackKind::Keyed { visibility, keys, forwards, backwards, jump_forwards, last } => {
                        let fire = crossed(keys, last, new, length, reverse, jump, playing, *forwards, *backwards, *jump_forwards);
                        if let Some(actor) = g.actor {
                            for action in fire {
                                if *visibility {
                                    self.apply_visibility(vm, actor, &action);
                                } else {
                                    self.apply_toggle(vm, actor, &action);
                                }
                            }
                        }
                    }
                    // Lane R3-MENUBG: a curve with no keys leaves the property as it is (public UE3: an empty
                    // `FInterpCurve` evaluates to the caller's default, the current value); before, it wrote 0
                    // (the menu camera's empty FOVAngle track set its FOV to 0). UNVERIFIED for BL2.
                    TrackKind::Prop { curve, .. } | TrackKind::MatParam { curve, .. } if curve.keys.is_empty() => {}
                    TrackKind::Prop { path, curve, kind } => {
                        if let Some(actor) = g.actor {
                            let v = curve.eval(new);
                            self.apply_prop(vm, actor, path, v, *kind);
                            sun_actor = sun_actor.or_else(|| is_dominant_sun(vm, actor).then_some(actor));
                        }
                    }
                    TrackKind::MatParam { param, materials, curve, vector } => {
                        let v = curve.eval(new);
                        for &m in materials.iter() {
                            self.apply_mat_param(vm, m, param, v, *vector);
                        }
                    }
                    TrackKind::Behaviors { keys, last, provider } => {
                        let advanced = (new - *last).max(0.0);
                        let fire = crossed(keys, last, new, length, reverse, jump, playing, true, false, false);
                        if let Some(p) = provider.as_ref()
                            && let Ok(mut p) = p.try_borrow_mut()
                        {
                            // The provider's clock runs with the Matinee's forward position (its delayed links).
                            let dt = advanced;
                            for name in fire {
                                match p.fire_event(vm, &name, &DetMap::new(), -1, &[]) {
                                    Ok(()) => self.report.behavior_keys += 1,
                                    Err(e) => self.report.note(format!("InterpTrackBehaviors event {name}: {e}")),
                                }
                            }
                            if dt > 0.0
                                && let Err(e) = p.tick(vm, f64::from(dt))
                            {
                                self.report.note(format!("InterpTrackBehaviors tick: {e}"));
                            }
                        }
                    }
                    TrackKind::AkEvent { keys, last } => {
                        let fire = crossed(keys, last, new, length, reverse, jump, playing, true, false, false);
                        for name in fire {
                            super::dialog::play_event(&name);
                            self.report.ak_events_posted += 1;
                        }
                    }
                    // Decision 2026-12-13-04: public UE3's rules for the two tracks (UNVERIFIED for BL2): slomo
                    // sets the WorldInfo's TimeDilation (the old value kept and put back when the op stops); the
                    // colour scale multiplies the frame.
                    TrackKind::Slomo { curve } if !curve.keys.is_empty() => {
                        let v = curve.eval(new)[0];
                        if v.is_finite() && v > 0.0 {
                            if let Some(wi) = world_info(vm) {
                                if !self.slomo_saved.contains_key(&op) {
                                    let old = read_float(&vm.space, wi, "TimeDilation").unwrap_or(1.0);
                                    self.slomo_saved.insert(op, old);
                                }
                                write(&mut vm.space, wi, "TimeDilation", Value::Float(v));
                            }
                        }
                    }
                    TrackKind::ColourScale { curve } if !curve.keys.is_empty() => {
                        let v = curve.eval(new);
                        super::cinematic::set_colour_scale(op, v);
                    }
                    TrackKind::Slomo { .. } | TrackKind::ColourScale { .. } => {}
                    TrackKind::Director { cuts } => {
                        // The last cut at or before now (none before the first: the player's view).
                        cut = Some(cuts.iter().rev().find(|(t, _)| *t <= new).map(|(_, g)| g.clone()));
                    }
                    TrackKind::Fade { curve } => {
                        if !curve.keys.is_empty() {
                            fade = Some(curve.eval(new)[0].clamp(0.0, 1.0));
                        }
                    }
                    TrackKind::Anim { keys } => {
                        if let Some(actor) = g.actor
                            && let Some(anim) = anim_at(keys, new)
                        {
                            MATINEE_ANIMS.with(|m| m.borrow_mut().insert(actor, anim));
                            MATINEE_DRIVEN.with(|m| m.borrow_mut().insert(actor));
                            self.report.anim_poses += 1;
                        }
                    }
                    TrackKind::Other => {}
                }
            }
        }
        // Decision 2026-12-13-05: the sun's colour times brightness as the tracks left its component.
        if let Some(sun) = sun_actor
            && let Some(rgb) = sun_light(vm, sun)
        {
            if std::env::var_os("OW_CINEMATIC_TRACE").is_some() && super::cinematic::sun() != Some(rgb) {
                eprintln!("matinee sun at {new:?}: {rgb:?}");
            }
            super::cinematic::set_sun(op, rgb);
        }
        // Decision 2026-12-13-02: the director's camera, read after this update moved it, is the view; the fade
        // track's value is the screen fade.
        if let Some(cut) = cut {
            let camera = cut.and_then(|name| groups.iter().find(|g| g.name == name).and_then(|g| g.actor));
            let view = camera.and_then(|c| super::cinematic::camera_view(vm, c));
            if std::env::var_os("OW_CINEMATIC_TRACE").is_some() {
                let names: Vec<&str> = groups.iter().map(|g| g.name.as_str()).collect();
                eprintln!("director at {new:?}: camera {:?} view {view:?} fade {fade:?} (groups {names:?})", camera.map(|_| ()));
            }
            super::cinematic::set_director(op, view, fade);
            super::cinematic::set_post(op, camera.and_then(|c| super::cinematic::camera_post(vm, c)));
            self.report.director_updates += 1;
        } else if let Some(f) = fade {
            super::cinematic::set_director(op, None, Some(f));
        }
        st.groups = groups;
        st.position = new;
    }

    fn apply_move(&mut self, vm: &mut Vm, actor: ObjRef, track: &MoveTrack, initial: Option<&Mat>, t: f32, look_target: Option<ObjRef>) {
        let (loc, rot) = track.key_pose(t);
        let key = matrix(loc, rot);
        let world = match (track.frame, initial) {
            (MoveFrame::World, _) => key,
            (MoveFrame::RelativeToInitial, Some(init)) => mul(&key, init),
            (MoveFrame::RelativeToInitial, None) => return,
        };
        if matches!(read(&vm.space, actor, "Base"), Some(Value::Object(Some(_)))) {
            self.report.based_actor_poses += 1;
        }
        let location = [world[3][0] as f32, world[3][1] as f32, world[3][2] as f32];
        if let Some(cur) = read(&vm.space, actor, "Location")
            && let Some(v) = with_fields(
                &vm.space,
                &cur,
                &["X", "Y", "Z"],
                &[Value::Float(location[0]), Value::Float(location[1]), Value::Float(location[2])],
            )
        {
            write(&mut vm.space, actor, "Location", v);
        }
        // Decision 2026-12-13-09: a look-at track faces its target group's actor (yaw and pitch toward its current
        // location, no roll: UE3's look-at rotation, UNVERIFIED for BL2); with no target it keeps its rotation.
        let look = match (track.rot_mode, look_target) {
            (RotMode::LookAtGroup, Some(target)) => read(&vm.space, target, "Location").and_then(|l| {
                let f = |n: &str| match field(&vm.space, &l, n) {
                    Some(Value::Float(x)) => Some(f64::from(*x)),
                    _ => None,
                };
                let d = [f("X")? - f64::from(location[0]), f("Y")? - f64::from(location[1]), f("Z")? - f64::from(location[2])];
                let units = |rad: f64| ow_core::num::trunc_i32_f64(rad * 32768.0 / std::f64::consts::PI);
                let flat = ow_core::num::sqrt_f64(d[0] * d[0] + d[1] * d[1]);
                Some(Rotator::new(units(ow_core::num::atan2_f64(d[2], flat)), units(ow_core::num::atan2_f64(d[1], d[0])), 0))
            }),
            _ => None,
        };
        if track.rot_mode == RotMode::Keyframed || look.is_some() {
            let r = look.unwrap_or_else(|| rotator_of_matrix(&world));
            if let Some(cur) = read(&vm.space, actor, "Rotation")
                && let Some(v) = with_fields(
                    &vm.space,
                    &cur,
                    &["Pitch", "Yaw", "Roll"],
                    &[Value::Int(r.pitch), Value::Int(r.yaw), Value::Int(r.roll)],
                )
            {
                write(&mut vm.space, actor, "Rotation", v);
            }
        }
        self.report.poses_applied += 1;
        self.report.actors_moved.insert(actor);
        MATINEE_DRIVEN.with(|m| m.borrow_mut().insert(actor));
    }

    /// A visibility key's action (`EVTA_Hide`, `EVTA_Show`, `EVTA_Toggle`) on the actor's `bHidden`.
    fn apply_visibility(&mut self, vm: &mut Vm, actor: ObjRef, action: &str) {
        let hidden = read_bool(&vm.space, actor, "bHidden").unwrap_or(false);
        let new = match action {
            "EVTA_Hide" => true,
            "EVTA_Show" => false,
            "EVTA_Toggle" => !hidden,
            _ => return,
        };
        write(&mut vm.space, actor, "bHidden", Value::Bool(new));
        self.report.track_keys += 1;
    }

    /// A toggle key's action (`ETTA_On`, `ETTA_Off`, `ETTA_Toggle`, `ETTA_Trigger`): a light's component and
    /// `bEnabled`, an emitter's `bCurrentlyActive`. Other actors are noted. UNVERIFIED in game; the component is not
    /// re-registered (the renderer reads the flag).
    fn apply_toggle(&mut self, vm: &mut Vm, actor: ObjRef, action: &str) {
        let (flag_owner, flag) = if let Some(Value::Object(Some(c))) = read(&vm.space, actor, "LightComponent") {
            (Some(c), "bEnabled")
        } else if read(&vm.space, actor, "bCurrentlyActive").is_some() {
            (None, "bCurrentlyActive")
        } else {
            let class = ow_attr::eval::class_path(&vm.space, actor);
            self.report.note(format!("a toggle track key on a {class}, which is neither a light nor an emitter"));
            return;
        };
        let target = flag_owner.unwrap_or(actor);
        let _ = vm.defs.ensure_loaded(&mut vm.space, target);
        let cur = read_bool(&vm.space, target, flag).unwrap_or(false);
        let new = match action {
            "ETTA_On" | "ETTA_Trigger" => true,
            "ETTA_Off" => false,
            "ETTA_Toggle" => !cur,
            _ => return,
        };
        write(&mut vm.space, target, flag, Value::Bool(new));
        if flag_owner.is_some() {
            write(&mut vm.space, actor, "bEnabled", Value::Bool(new));
        }
        self.report.track_keys += 1;
    }

    /// Writes a property track's value to `PropertyName` on the actor; a dotted name walks object properties first
    /// (`LightComponent.Brightness`). A colour is converted from linear 0..1 to bytes with the 2.2 gamma of stock UE3's
    /// `ToFColor(true)` as the fork reads it (UNVERIFIED).
    fn apply_prop(&mut self, vm: &mut Vm, actor: ObjRef, path: &str, v: [f32; 3], kind: PropKind) {
        // Decision 2026-12-13-16: `Struct.Field` where the first part is a struct property of the actor (a camera's
        // `CamOverridePostProcess.DOF_FocusDistance`): the field inside the struct, a float or a vector/colour of
        // floats. Stock UE3's property track on a struct member; the `bOverride_` flags are left as the data has
        // them. UNVERIFIED.
        if let Some((head, member)) = path.split_once('.')
            && !member.contains('.')
            && let Some(cur @ Value::Struct(_)) = read(&vm.space, actor, head)
            && let Some(inner) = field(&vm.space, &cur, member).cloned()
        {
            let value = match (kind, &inner) {
                (PropKind::Float, Value::Float(_)) => Some(Value::Float(v[0])),
                (PropKind::Vector | PropKind::Color, Value::Struct(_)) => {
                    let xyz = with_fields(&vm.space, &inner, &["X", "Y", "Z"], &[Value::Float(v[0]), Value::Float(v[1]), Value::Float(v[2])]);
                    xyz.or_else(|| with_fields(&vm.space, &inner, &["R", "G", "B"], &[Value::Float(v[0]), Value::Float(v[1]), Value::Float(v[2])]))
                }
                _ => None,
            };
            match value.and_then(|val| with_fields(&vm.space, &cur, &[member], &[val])) {
                Some(n) => {
                    write(&mut vm.space, actor, head, n);
                    self.report.prop_writes += 1;
                }
                None => self.report.note(format!("a property track's {path} is not of the track's kind")),
            }
            return;
        }
        let Some((target, last)) = resolve_prop_path(vm, actor, path) else {
            let class = ow_attr::eval::class_path(&vm.space, actor);
            // Name the first component that does not load, the usual cause.
            let objs: Vec<ObjRef> = vm.space.heap.get(actor).map(|o| o.slots.iter().filter_map(|v| match v {
                Value::Object(Some(c)) => Some(*c),
                _ => None,
            }).collect()).unwrap_or_default();
            let why = objs.into_iter().find_map(|c| vm.defs.ensure_loaded(&mut vm.space, c).err().map(|e| first_line(&e.to_string())));
            match why {
                Some(e) => self.report.note(format!("a property track names {path} on a {class}, whose component does not load: {e}")),
                None => self.report.note(format!("a property track names {path} on a {class}, which does not resolve")),
            }
            return;
        };
        let last = last.as_str();
        let Some(cur) = read(&vm.space, target, last) else { return };
        let new = match (kind, &cur) {
            (PropKind::Float, Value::Float(_)) => Some(Value::Float(v[0])),
            (PropKind::Vector, Value::Struct(_)) => {
                with_fields(&vm.space, &cur, &["X", "Y", "Z"], &[Value::Float(v[0]), Value::Float(v[1]), Value::Float(v[2])])
            }
            (PropKind::Color, Value::Struct(_)) => {
                let byte = |c: f32| {
                    let g = num::pow_f64(f64::from(c.clamp(0.0, 1.0)), 1.0 / 2.2);
                    Value::Byte(num::trunc_i32_f64(num::round_half_even(g * 255.0)).clamp(0, 255) as u8)
                };
                with_fields(&vm.space, &cur, &["R", "G", "B"], &[byte(v[0]), byte(v[1]), byte(v[2])])
            }
            _ => None,
        };
        match new {
            Some(n) => {
                write(&mut vm.space, target, last, n);
                self.report.prop_writes += 1;
            }
            None => self.report.note(format!("a property track's {path} is not of the track's kind")),
        }
    }

    /// Writes a material-parameter track's value to a constant material instance's parameter entry of that name.
    fn apply_mat_param(&mut self, vm: &mut Vm, mat: ObjRef, param: &str, v: [f32; 3], vector: bool) {
        let _ = vm.defs.ensure_loaded(&mut vm.space, mat);
        let list = if vector { "VectorParameterValues" } else { "ScalarParameterValues" };
        let Some(Value::Array(entries)) = read(&vm.space, mat, list) else {
            let class = ow_attr::eval::class_path(&vm.space, mat);
            self.report.note(format!("a material parameter track targets a {class}, which has no {list}"));
            return;
        };
        let mut changed = (*entries).clone();
        let mut found = false;
        for e in changed.iter_mut() {
            let name = field(&vm.space, e, "ParameterName").and_then(|n| text(vm, n));
            if name.as_deref() != Some(param) {
                continue;
            }
            let value = if vector {
                field(&vm.space, e, "ParameterValue").and_then(|c| {
                    with_fields(&vm.space, c, &["R", "G", "B"], &[Value::Float(v[0]), Value::Float(v[1]), Value::Float(v[2])])
                })
            } else {
                Some(Value::Float(v[0]))
            };
            if let Some(value) = value
                && let Some(n) = with_fields(&vm.space, e, &["ParameterValue"], &[value])
            {
                *e = n;
                found = true;
            }
        }
        if !found {
            // Stock UE3's Set*ParameterValue adds the entry when the instance has none of that name; the new entry
            // is built from an existing one's shape, so an instance with no entry of that kind at all is noted.
            let model = changed.first().cloned().or_else(|| {
                let class = vm.space.heap.get(mat).ok()?.class;
                let p = vm.space.prop(class, list)?;
                match &vm.space.classes.decl(p)?.kind {
                    ow_object::layout::PropKind::Array(inner) => Some(vm.space.classes.zero_value(inner)),
                    _ => None,
                }
            });
            let Some(model) = model else {
                self.report.note(format!("a material parameter track's {param}: its material has no {list}"));
                return;
            };
            let Some(name) = vm.space.names.find(param) else { return };
            let value = if vector {
                field(&vm.space, &model, "ParameterValue").and_then(|c| {
                    with_fields(&vm.space, c, &["R", "G", "B", "A"], &[Value::Float(v[0]), Value::Float(v[1]), Value::Float(v[2]), Value::Float(1.0)])
                })
            } else {
                Some(Value::Float(v[0]))
            };
            let Some(value) = value else { return };
            let Some(entry) = with_fields(&vm.space, &model, &["ParameterName", "ParameterValue"], &[Value::Name(name), value]) else {
                return;
            };
            changed.push(entry);
        }
        write(&mut vm.space, mat, list, Value::array(changed));
        self.report.prop_writes += 1;
    }

    fn write_state(&self, vm: &mut Vm, op: ObjRef, st: &Interp) {
        write(&mut vm.space, op, "Position", Value::Float(st.position));
        write(&mut vm.space, op, "bIsPlaying", Value::Bool(st.playing));
        write(&mut vm.space, op, "bPaused", Value::Bool(st.paused));
        write(&mut vm.space, op, "bReversePlayback", Value::Bool(st.reverse));
    }

    /// The record's InitInterp: one group instance per group and bound actor (or one with no actor), each track's
    /// instance, a move track's initial transform captured from the actor's current pose at the op's position.
    fn init_interp(&mut self, vm: &mut Vm, op: ObjRef, st: &mut Interp) {
        st.groups.clear();
        st.built = false;
        let links = self.variable_links(vm, op);
        let mut data = None;
        let mut actors_by_desc: DetMap<String, Vec<ObjRef>> = DetMap::new();
        for (desc, vars) in &links {
            for &var in vars {
                let _ = vm.defs.ensure_loaded(&mut vm.space, var);
                let class = ow_attr::eval::class_path(&vm.space, var);
                if class == "Engine.InterpData" {
                    data = Some(var);
                } else if let Some(Value::Object(Some(actor))) = read(&vm.space, var, "ObjValue") {
                    if let Some(d) = desc {
                        actors_by_desc.entry(d.clone()).or_default().push(actor);
                    }
                }
            }
        }
        let Some(data) = data else {
            self.report.note(format!("{}: no InterpData linked; the op plays nothing", self.class_of(vm, op)));
            return;
        };
        st.length = read_float(&vm.space, data, "InterpLength").unwrap_or(0.0);
        let groups = objects(read(&vm.space, data, "InterpGroups").as_ref());
        if std::env::var_os("OW_KISMET_TRACE").is_some() {
            eprintln!("kismet:   matinee {} length {} groups {}", ow_attr::eval::object_path(&vm.space, data), st.length, groups.len());
            for &g in &groups {
                let _ = vm.defs.ensure_loaded(&mut vm.space, g);
                let name = read_name(vm, g, "GroupName").unwrap_or_default();
                let tracks: Vec<String> = objects(read(&vm.space, g, "InterpTracks").as_ref())
                    .iter()
                    .map(|&t| {
                        let _ = vm.defs.ensure_loaded(&mut vm.space, t);
                        ow_attr::eval::class_path(&vm.space, t).rsplit('.').next().unwrap_or("").to_string()
                    })
                    .collect();
                let actors: Vec<String> = actors_by_desc
                    .get(&name)
                    .map(|a| {
                        a.iter()
                            .map(|&x| {
                                let at = read(&vm.space, x, "Location").map(|l| {
                                    ["X", "Y", "Z"].map(|f| match field(&vm.space, &l, f) {
                                        Some(Value::Float(v)) => *v,
                                        _ => f32::NAN,
                                    })
                                });
                                format!("{} at {at:?}", ow_attr::eval::class_path(&vm.space, x))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                eprintln!("kismet:     group {name} ({}) actors {actors:?} tracks {tracks:?}", ow_attr::eval::class_path(&vm.space, g));
            }
        }
        let mut out = Vec::new();
        for group in groups {
            let _ = vm.defs.ensure_loaded(&mut vm.space, group);
            if read_bool(&vm.space, group, "bIsFolder").unwrap_or(false) {
                continue;
            }
            let director = is(&vm.space, group, self.classes.director_group);
            let name = read_name(vm, group, "GroupName").unwrap_or_default();
            let actors: Vec<Option<ObjRef>> = match actors_by_desc.get(&name) {
                Some(a) if !director && !a.is_empty() => a.iter().copied().map(Some).collect(),
                _ => vec![None],
            };
            let tracks = objects(read(&vm.space, group, "InterpTracks").as_ref());
            for actor in actors {
                if let Some(a) = actor {
                    let _ = vm.defs.ensure_loaded(&mut vm.space, a);
                }
                let mut insts = Vec::new();
                // Decision 2026-12-13-14: a director group's actor is the local player's controller in stock UE3;
                // its behavior track takes that controller as the provider's consumer. UNVERIFIED for BL2.
                self.director_consumer = if director {
                    vm.service::<ow_world::actors::Actors>().and_then(|a| a.try_borrow().ok().and_then(|a| a.local_players().first().copied()))
                } else {
                    None
                };
                for &track in &tracks {
                    let _ = vm.defs.ensure_loaded(&mut vm.space, track);
                    insts.push(self.track_inst(vm, track, actor, st.position));
                }
                self.director_consumer = None;
                out.push(GroupInst { name: name.clone(), actor, tracks: insts });
            }
        }
        st.groups = out;
        st.built = true;
        self.place_on_stage_marks(vm, op, data, &actors_by_desc);
    }

    /// Whether Matinee op `op`'s data has a director group (debugging: `OW_KISMET_ACTIVATE=@director`).
    fn has_director(&self, vm: &mut Vm, op: ObjRef) -> bool {
        for (_, vars) in raw_variable_links(vm, op) {
            for var in vars {
                let _ = vm.defs.ensure_loaded(&mut vm.space, var);
                if ow_attr::eval::class_path(&vm.space, var) != "Engine.InterpData" {
                    continue;
                }
                for g in objects(read(&vm.space, var, "InterpGroups").as_ref()) {
                    let _ = vm.defs.ensure_loaded(&mut vm.space, g);
                    if is(&vm.space, g, self.classes.director_group) {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// BL2_MMO fork (decision 2026-12-13-01): an `InterpGroupAI` group's pawn takes its stage mark's location and
    /// rotation when the Matinee starts: the actor that the group named by the group's `StageMarkGroup` is bound to.
    /// Its anim-control clip then plays from there. Public UE3's `InterpGroupAI` rule, read from the property names;
    /// BL2's native is not read (UNVERIFIED). Glacial's intro needs it: the stage mark is beside the player start,
    /// Claptrap's placed pawn 130 m away.
    fn place_on_stage_marks(&mut self, vm: &mut Vm, op: ObjRef, data: ObjRef, actors_by_desc: &DetMap<String, Vec<ObjRef>>) {
        for group in objects(read(&vm.space, data, "InterpGroups").as_ref()) {
            let Some(mark_group) = read_name(vm, group, "StageMarkGroup").filter(|n| !n.is_empty() && n != "None") else { continue };
            let name = read_name(vm, group, "GroupName").unwrap_or_default();
            let Some(mark) = actors_by_desc.get(&mark_group).and_then(|a| a.first().copied()) else {
                self.report.note(format!("{}: group {name}'s stage mark {mark_group} has no actor", self.class_of(vm, op)));
                continue;
            };
            let (Some(loc), rot) = (read(&vm.space, mark, "Location"), read(&vm.space, mark, "Rotation")) else { continue };
            for &pawn in actors_by_desc.get(&name).map(Vec::as_slice).unwrap_or_default() {
                write(&mut vm.space, pawn, "Location", loc.clone());
                if let Some(r) = rot.clone() {
                    write(&mut vm.space, pawn, "Rotation", r);
                }
                if std::env::var_os("OW_KISMET_TRACE").is_some() {
                    eprintln!("kismet:     group {name}: its pawn stands on stage mark {mark_group} at {loc:?} rotation {rot:?}");
                }
                self.report.poses_applied += 1;
                self.report.actors_moved.insert(pawn);
            }
        }
    }

    fn track_inst(&mut self, vm: &mut Vm, track: ObjRef, actor: Option<ObjRef>, position: f32) -> TrackInst {
        // Decision 2026-12-13-09: a move track's sub-tracks are their own objects; loaded before they are read.
        for sub in objects(read(&vm.space, track, "SubTracks").as_ref()) {
            let _ = vm.defs.ensure_loaded(&mut vm.space, sub);
        }
        let space = &vm.space;
        let disabled = read_bool(space, track, "bDisableTrack").unwrap_or(false);
        let direction = match read_enum(space, track, "TrackPlayDirection").as_deref() {
            Some("ETPD_PlayOnlyForward" | "ETPD_Forward") => 1,
            Some("ETPD_PlayOnlyReverse" | "ETPD_Reverse") => 2,
            _ => 0,
        };
        let active = !matches!(read_enum(space, track, "ActiveCondition").as_deref(), Some("ETAC_GoreDisabled"));
        let class = ow_attr::eval::class_path(space, track);
        let kind = if is(space, track, self.classes.move_track) {
            match read_move(space, track) {
                Ok(m) => {
                    let initial = capture_initial(space, actor, &m, position);
                    TrackKind::Move { track: Box::new(m), initial }
                }
                Err(e) => {
                    self.report.note(format!("{class}: {e}"));
                    *self.report.tracks_not_played.entry(format!("{class} (not read)")).or_default() += 1;
                    TrackKind::Other
                }
            }
        } else if is(space, track, self.classes.director_track) {
            // Decision 2026-12-13-02: `CutTrack` keys (`Time`, `TargetCamGroup`), by property name.
            let mut cuts = Vec::new();
            if let Some(Value::Array(a)) = read(space, track, "CutTrack") {
                for k in a.iter() {
                    let Some(Value::Float(time)) = field(space, k, "Time").cloned() else { continue };
                    let Some(group) = field(space, k, "TargetCamGroup").and_then(|v| text(vm, v)) else { continue };
                    cuts.push((time, group));
                }
            }
            cuts.sort_by(|a, b| a.0.total_cmp(&b.0));
            TrackKind::Director { cuts }
        } else if is(space, track, self.classes.ak_event_track) {
            // Decision 2026-12-13-04: `AkEvents` keys, a float time then an AkEvent object (read by position: the
            // struct's field names are not in the notes).
            let mut keys = Vec::new();
            if let Some(Value::Array(a)) = read(space, track, "AkEvents") {
                for k in a.iter() {
                    let Value::Struct(sv) = k else { continue };
                    let time = sv.fields.iter().find_map(|f| if let Value::Float(t) = f { Some(*t) } else { None });
                    let event = sv.fields.iter().find_map(|f| if let Value::Object(Some(o)) = f { Some(*o) } else { None });
                    let (Some(time), Some(event)) = (time, event) else { continue };
                    let path = ow_attr::eval::object_path(&vm.space, event);
                    let name = path.rsplit('.').next().unwrap_or(&path).to_string();
                    keys.push(EventKey { time, name });
                }
            }
            keys.sort_by(|a, b| a.time.total_cmp(&b.time));
            TrackKind::AkEvent { keys, last: position }
        } else if is(space, track, self.classes.behaviors_track) {
            // Decision 2026-12-13-09: `BehaviorEvents` keys, an event name then a time (read by position: the cooked
            // struct carries the name before `KeyTime`).
            let mut keys = Vec::new();
            if let Some(Value::Array(a)) = read(space, track, "BehaviorEvents") {
                for k in a.iter() {
                    let Value::Struct(sv) = k else { continue };
                    let time = sv.fields.iter().find_map(|f| if let Value::Float(t) = f { Some(*t) } else { None });
                    let name = sv.fields.iter().find_map(|f| if let Value::Name(n) = f { Some(space.names.text(*n).into_owned()) } else { None });
                    let (Some(time), Some(name)) = (time, name) else { continue };
                    keys.push(EventKey { time, name });
                }
            }
            keys.sort_by(|a, b| a.time.total_cmp(&b.time));
            let definition = match read(space, track, "BehaviorProviderDefinition") {
                Some(Value::Object(Some(d))) => Some(d),
                _ => None,
            };
            let provider = definition.and_then(|d| {
                let _ = vm.defs.ensure_loaded(&mut vm.space, d);
                match ow_behavior::kernel::Provider::new(vm, d) {
                    Ok(mut p) => {
                        p.set_consumer(actor.or(self.director_consumer));
                        if let Err(e) = p.register_consumer(vm) {
                            self.report.note(format!("{class}: the provider did not register: {e}"));
                        }
                        Some(std::rc::Rc::new(std::cell::RefCell::new(p)))
                    }
                    Err(e) => {
                        self.report.note(format!("{class}: the provider does not decode: {e}"));
                        None
                    }
                }
            });
            TrackKind::Behaviors { keys, last: position, provider }
        } else if is(space, track, self.classes.slomo_track) || is(space, track, self.classes.colour_scale_track) {
            let slomo = is(space, track, self.classes.slomo_track);
            match read_curve(&vm.space, track, if slomo { "FloatTrack" } else { "VectorTrack" }) {
                Ok(curve) if slomo => TrackKind::Slomo { curve },
                Ok(curve) => TrackKind::ColourScale { curve },
                Err(e) => {
                    self.report.note(format!("{class}: {e}"));
                    *self.report.tracks_not_played.entry(format!("{class} (curve not read)")).or_default() += 1;
                    TrackKind::Other
                }
            }
        } else if is(space, track, self.classes.fade_track) {
            match read_curve(&vm.space, track, "FloatTrack") {
                Ok(curve) => TrackKind::Fade { curve },
                Err(e) => {
                    self.report.note(format!("{class}: {e}"));
                    *self.report.tracks_not_played.entry(format!("{class} (curve not read)")).or_default() += 1;
                    TrackKind::Other
                }
            }
        } else if is(space, track, self.classes.anim_control) {
            // Decision 2026-12-13-01: the keys, by property name (public UE3's `AnimControlTrackKey`).
            let mut keys = Vec::new();
            if let Some(Value::Array(a)) = read(space, track, "AnimSeqs") {
                for k in a.iter() {
                    let float = |name: &str, default: f32| match field(space, k, name) {
                        Some(Value::Float(f)) => *f,
                        _ => default,
                    };
                    let flag = |name: &str| matches!(field(space, k, name), Some(Value::Bool(true)));
                    let Some(clip) = field(space, k, "AnimSeqName").and_then(|v| text(vm, v)) else { continue };
                    keys.push(AnimKey {
                        start: float("StartTime", 0.0),
                        clip,
                        start_offset: float("AnimStartOffset", 0.0),
                        end_offset: float("AnimEndOffset", 0.0),
                        rate: float("AnimPlayRate", 1.0),
                        looping: flag("bLooping"),
                        reverse: flag("bReverse"),
                    });
                }
            }
            keys.sort_by(|a, b| a.start.total_cmp(&b.start));
            if std::env::var_os("OW_KISMET_TRACE").is_some() {
                eprintln!("kismet:     anim control keys {keys:?}");
            }
            TrackKind::Anim { keys }
        } else if is(space, track, self.classes.event_track) {
            let mut keys = Vec::new();
            if let Some(Value::Array(a)) = read(space, track, "EventTrack") {
                for k in a.iter() {
                    let time = match field(space, k, "Time") {
                        Some(Value::Float(f)) => *f,
                        _ => continue,
                    };
                    let Some(name) = field(space, k, "EventName").and_then(|v| text(vm, v)) else { continue };
                    keys.push(EventKey { time, name });
                }
            }
            TrackKind::Event {
                keys,
                forwards: read_bool(space, track, "bFireEventsWhenForwards").unwrap_or(true),
                backwards: read_bool(space, track, "bFireEventsWhenBackwards").unwrap_or(true),
                jump_forwards: read_bool(space, track, "bFireEventsWhenJumpingForwards").unwrap_or(false),
                last: position,
            }
        } else if is(space, track, self.classes.toggle_track) || is(space, track, self.classes.visibility_track) {
            let visibility = is(space, track, self.classes.visibility_track);
            let (array, action) = if visibility { ("VisibilityTrack", "Action") } else { ("ToggleTrack", "ToggleAction") };
            let mut keys = Vec::new();
            if let Some(Value::Array(a)) = read(space, track, array) {
                for k in a.iter() {
                    let Some(Value::Float(time)) = field(space, k, "Time").cloned() else { continue };
                    let Some(name) = struct_enum(space, k, action) else { continue };
                    keys.push(EventKey { time, name });
                }
            }
            TrackKind::Keyed {
                visibility,
                keys,
                forwards: read_bool(space, track, "bFireEventsWhenForwards").unwrap_or(true),
                backwards: read_bool(space, track, "bFireEventsWhenBackwards").unwrap_or(true),
                jump_forwards: read_bool(space, track, "bFireEventsWhenJumpingForwards").unwrap_or(false),
                last: position,
            }
        } else if let Some(kind) = [
            (self.classes.float_prop, PropKind::Float, "FloatTrack"),
            (self.classes.vector_prop, PropKind::Vector, "VectorTrack"),
            (self.classes.color_prop, PropKind::Color, "VectorTrack"),
        ]
        .into_iter()
        .find(|(c, _, _)| is(space, track, *c))
        .map(|(_, k, curve_name)| (k, curve_name))
        {
            let path = read_name(vm, track, "PropertyName").unwrap_or_default();
            match read_curve(&vm.space, track, kind.1) {
                Ok(curve) if !path.is_empty() && path != "None" => TrackKind::Prop { path, curve, kind: kind.0 },
                Ok(_) => {
                    *self.report.tracks_not_played.entry(format!("{class} (no PropertyName)")).or_default() += 1;
                    TrackKind::Other
                }
                Err(e) => {
                    self.report.note(format!("{class}: {e}"));
                    *self.report.tracks_not_played.entry(format!("{class} (curve not read)")).or_default() += 1;
                    TrackKind::Other
                }
            }
        } else if is(space, track, self.classes.float_mat) || is(space, track, self.classes.vector_mat) {
            let vector = is(space, track, self.classes.vector_mat);
            let param = read_name(vm, track, "ParamName").unwrap_or_default();
            let mut materials = Vec::new();
            if let Some(Value::Object(Some(m))) = read(&vm.space, track, "Material") {
                materials.push(m);
            }
            if let Some(Value::Array(a)) = read(&vm.space, track, "Materials") {
                for e in a.iter() {
                    if let Some(Value::Object(Some(m))) = field(&vm.space, e, "TargetMaterial") {
                        materials.push(*m);
                    }
                }
            }
            materials.sort_unstable();
            materials.dedup();
            match read_curve(&vm.space, track, if vector { "VectorTrack" } else { "FloatTrack" }) {
                Ok(curve) => TrackKind::MatParam { param, materials, curve, vector },
                Err(e) => {
                    self.report.note(format!("{class}: {e}"));
                    *self.report.tracks_not_played.entry(format!("{class} (curve not read)")).or_default() += 1;
                    TrackKind::Other
                }
            }
        } else {
            if std::env::var_os("OW_KISMET_TRACE").is_some()
                && let Ok(h) = vm.space.heap.get(track)
                && let Ok(props) = vm.space.classes.props(h.class)
            {
                let names: Vec<String> = props.iter().map(|(_, d)| vm.space.names.text(d.name).into_owned()).collect();
                eprintln!("kismet:     track {class} not played; properties {names:?}");
            }
            *self.report.tracks_not_played.entry(class.clone()).or_default() += 1;
            TrackKind::Other
        };
        TrackInst { disabled, direction, active, kind }
    }
}

/// The record's InitTrackInst for a move track: inverse(KeyTransform(t0)) x ActorTransform (relative frame only).
fn capture_initial(space: &ObjectSpace, actor: Option<ObjRef>, track: &MoveTrack, t0: f32) -> Option<Mat> {
    if track.frame != MoveFrame::RelativeToInitial {
        return None;
    }
    let actor = actor?;
    let loc = read(space, actor, "Location").and_then(|v| vector_of(space, &v))?;
    let rot = read(space, actor, "Rotation").and_then(|v| rotator_of(space, &v))?;
    let (kl, kr) = track.key_pose(t0);
    Some(mul(&inverse_rigid(&matrix(kl, kr)), &matrix(loc, rot)))
}

/// The keys an update from `last` to `new` crosses, by the record's event-track rules (half-open intervals, the end
/// nudged by `EPS` so a key at the end or at 0 fires, direction and jump gating); `last` becomes `new`.
#[allow(clippy::too_many_arguments)]
fn crossed(
    keys: &[EventKey],
    last: &mut f32,
    new: f32,
    length: f32,
    reverse: bool,
    jump: bool,
    playing: bool,
    forwards: bool,
    backwards: bool,
    jump_forwards: bool,
) -> Vec<String> {
    let backward = reverse || (jump && !playing && new < *last);
    let mut fire = Vec::new();
    if !backward {
        let to = if new >= length { new + EPS } else { new };
        let ok = if jump { jump_forwards } else { forwards };
        if ok {
            fire.extend(keys.iter().filter(|k| *last <= k.time && k.time < to).map(|k| k.name.clone()));
        }
    } else {
        let to = if new <= 0.0 { new - EPS } else { new };
        if backwards && !jump {
            fire.extend(keys.iter().filter(|k| to < k.time && k.time <= *last).map(|k| k.name.clone()));
        }
    }
    *last = new;
    fire
}

/// Stock UE3's property-track lookup as the fork reads it: a dotted path's leading parts name object properties or,
/// failing that, one of the actor's components by object name; a bare name is the actor's property, or failing that
/// the first component's that has it. Returns the object and the property name.
fn resolve_prop_path(vm: &mut Vm, actor: ObjRef, path: &str) -> Option<(ObjRef, String)> {
    let mut parts: Vec<&str> = path.split('.').collect();
    let last = parts.pop()?.to_string();
    // The actor's components: its Components array, then every object its slots hold whose class is a component
    // (each loaded first, so its class and properties read).
    let component_class = vm.find_class("Engine.ActorComponent").ok();
    let components = |vm: &mut Vm, o: ObjRef| -> Vec<ObjRef> {
        let mut cands = objects(read(&vm.space, o, "Components").as_ref());
        if let Ok(obj) = vm.space.heap.get(o) {
            for v in &obj.slots {
                if let Value::Object(Some(c)) = v {
                    cands.push(*c);
                }
            }
        }
        let mut out = Vec::new();
        for c in cands {
            let _ = vm.defs.ensure_loaded(&mut vm.space, c);
            if is(&vm.space, c, component_class) && !out.contains(&c) {
                out.push(c);
            }
        }
        out
    };
    let mut target = actor;
    for p in parts {
        let next = match read(&vm.space, target, p) {
            Some(Value::Object(Some(o))) => Some(o),
            _ => {
                let cs = components(vm, target);
                cs.into_iter().find(|c| {
                    vm.space.heap.get(*c).is_ok_and(|obj| vm.space.names.text(obj.name).eq_ignore_ascii_case(p))
                })
            }
        }?;
        let _ = vm.defs.ensure_loaded(&mut vm.space, next);
        target = next;
    }
    if read(&vm.space, target, &last).is_some() {
        return Some((target, last));
    }
    for c in components(vm, target) {
        if read(&vm.space, c, &last).is_some() {
            return Some((c, last));
        }
    }
    None
}

/// Struct field `name` of `v` as its byte enum's value name.
fn struct_enum(space: &ObjectSpace, v: &Value, name: &str) -> Option<String> {
    let s = v.as_struct()?;
    let layout = space.classes.struct_layout(s.ty)?;
    let (entry, decl) = layout.field(space.names.find(name)?)?;
    let ow_object::layout::PropKind::Byte { enum_: Some(e) } = decl.kind else { return None };
    let Value::Byte(b) = s.fields.get(usize::try_from(entry).ok()?)? else { return None };
    space.classes.enum_layout(e)?.values().get(usize::from(*b)).map(|n| space.names.text(*n).into_owned())
}

fn first_line(s: &str) -> String {
    let line = s.lines().next().unwrap_or_default();
    line.chars().take(240).collect()
}

/// Sets `bHasImpulse` of input `input` of `op` (handlers read it to tell which input fired).
fn set_input_impulse(vm: &mut Vm, op: ObjRef, input: usize, on: bool) {
    let Some(Value::Array(inputs)) = read(&vm.space, op, "InputLinks") else { return };
    let Some(link) = inputs.get(input) else { return };
    let Some(new_link) = with_fields(&vm.space, link, &["bHasImpulse"], &[Value::Bool(on)]) else { return };
    let mut list = (*inputs).clone();
    list[input] = new_link;
    write(&mut vm.space, op, "InputLinks", Value::array(list));
}

fn linked(links: &[(Option<String>, Vec<ObjRef>)], desc: &str) -> Vec<ObjRef> {
    links.iter().filter(|(d, _)| d.as_deref() == Some(desc)).flat_map(|(_, v)| v.iter().copied()).collect()
}

/// The class of a named variable (a reference to the map's variables whose `VarName` is its `FindVarName`).
pub const NAMED_VARIABLE: &str = "Engine.SeqVar_Named";

/// Every `SequenceVariable` export of `packages` with a `VarName` other than `None`, by name; named variables
/// themselves are left out. Stock UE3 resolves a named variable against the level's whole sequence tree; here, every
/// loaded map file's variables (UNVERIFIED: across streaming levels).
fn named_variables(vm: &mut Vm, packages: &DetSet<ow_package::PackageId>) -> DetMap<String, Vec<ObjRef>> {
    let mut out: DetMap<String, Vec<ObjRef>> = DetMap::new();
    let Ok(var_class) = vm.find_class("Engine.SequenceVariable") else { return out };
    for &package in packages {
        let mut candidates = Vec::new();
        {
            let pkg = vm.defs.packages().get(package);
            for (i, entry) in pkg.exports.iter().enumerate() {
                if entry.class == 0 {
                    continue;
                }
                if let (Ok(class), Ok(index)) = (pkg.path_of(entry.class), i32::try_from(i + 1)) {
                    candidates.push((index, class));
                }
            }
        }
        for (index, class) in candidates {
            if class == NAMED_VARIABLE {
                continue;
            }
            let Ok(c) = vm.find_class(&class) else { continue };
            if !vm.space.classes.is_child_of(c, var_class) {
                continue;
            }
            let Ok(Some(o)) = vm.defs.resolve_ref(&mut vm.space, package, index) else { continue };
            let _ = vm.defs.ensure_loaded(&mut vm.space, o);
            if let Some(name) = read_name(vm, o, "VarName")
                && name != "None"
            {
                out.entry(name).or_default().push(o);
            }
        }
    }
    out
}

/// The number a plain variable holds (`SeqVar_Bool.bValue`, `SeqVar_Int.IntValue`, `SeqVar_Float.FloatValue`).
fn var_number(vm: &mut Vm, var: ObjRef) -> Option<f64> {
    let _ = vm.defs.ensure_loaded(&mut vm.space, var);
    for name in ["bValue", "IntValue", "FloatValue"] {
        match read(&vm.space, var, name) {
            Some(Value::Bool(b)) => return Some(f64::from(u8::from(b))),
            Some(Value::Int(n)) => return Some(f64::from(n)),
            Some(Value::Float(f)) => return Some(f64::from(f)),
            Some(_) => return None,
            None => {}
        }
    }
    None
}

/// Writes `value` to a plain variable in its own kind; false when the variable holds no number.
fn set_var_number(vm: &mut Vm, var: ObjRef, value: f64) -> bool {
    let _ = vm.defs.ensure_loaded(&mut vm.space, var);
    for name in ["bValue", "IntValue", "FloatValue"] {
        let v = match read(&vm.space, var, name) {
            Some(Value::Bool(_)) => Value::Bool(value != 0.0),
            Some(Value::Int(_)) => Value::Int(value as i32),
            Some(Value::Float(_)) => Value::Float(value as f32),
            Some(_) => return false,
            None => continue,
        };
        write(&mut vm.space, var, name, v);
        return true;
    }
    false
}

fn output_descs(vm: &Vm, op: ObjRef) -> Vec<Option<String>> {
    match read(&vm.space, op, "OutputLinks") {
        Some(Value::Array(a)) => a.iter().map(|o| field(&vm.space, o, "LinkDesc").and_then(|v| text(vm, v))).collect(),
        _ => Vec::new(),
    }
}

fn input_descs(vm: &Vm, op: ObjRef) -> Vec<Option<String>> {
    match read(&vm.space, op, "InputLinks") {
        Some(Value::Array(a)) => a.iter().map(|o| field(&vm.space, o, "LinkDesc").and_then(|v| text(vm, v))).collect(),
        _ => Vec::new(),
    }
}

fn raw_variable_links(vm: &Vm, op: ObjRef) -> Vec<(Option<String>, Vec<ObjRef>)> {
    match read(&vm.space, op, "VariableLinks") {
        Some(Value::Array(a)) => a
            .iter()
            .map(|l| {
                (
                    field(&vm.space, l, "LinkDesc").and_then(|v| text(vm, v)),
                    objects(field(&vm.space, l, "LinkedVariables")),
                )
            })
            .collect(),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: &Mat, b: &Mat) -> bool {
        a.iter().flatten().zip(b.iter().flatten()).all(|(x, y)| (x - y).abs() < 1e-9)
    }

    #[test]
    fn a_rigid_inverse_undoes_its_matrix() {
        let m = matrix([10.0, -20.0, 30.0], Rotator::new(1000, 20000, -3000));
        let id = mul(&m, &inverse_rigid(&m));
        let identity = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]];
        assert!(close(&id, &identity), "{id:?}");
    }

    #[test]
    fn a_rotator_survives_its_matrix() {
        for r in [Rotator::new(0, 0, 0), Rotator::new(4000, -12000, 2500), Rotator::new(-8000, 30000, -16000)] {
            assert_eq!(rotator_of_matrix(&matrix([0.0; 3], r)), r);
        }
    }

    fn keys(times: &[f32]) -> Vec<EventKey> {
        times.iter().map(|t| EventKey { time: *t, name: format!("k{t}") }).collect()
    }

    #[test]
    fn a_forward_step_fires_the_half_open_interval_and_the_end_key() {
        let k = keys(&[0.0, 1.0, 2.0]);
        let mut last = 0.0;
        // 0 <= t < 0.5: the key at 0 fires on the first step of a run from 0.
        assert_eq!(crossed(&k, &mut last, 0.5, 2.0, false, false, true, true, true, false), ["k0"]);
        assert_eq!(crossed(&k, &mut last, 1.0, 2.0, false, false, true, true, true, false), Vec::<String>::new());
        // Reaching the length nudges the end so the last key fires.
        assert_eq!(crossed(&k, &mut last, 2.0, 2.0, false, false, true, true, true, false), ["k1", "k2"]);
    }

    #[test]
    fn a_reverse_step_to_zero_fires_the_key_at_zero_and_a_jump_needs_its_flag() {
        let k = keys(&[0.0, 1.5]);
        let mut last = 2.0;
        assert_eq!(crossed(&k, &mut last, 0.0, 2.0, true, false, true, true, true, false), ["k0", "k1.5"]);
        let mut last = 0.0;
        assert!(crossed(&k, &mut last, 2.0, 2.0, false, true, false, true, true, false).is_empty());
        let mut last = 0.0;
        assert_eq!(crossed(&k, &mut last, 2.0, 2.0, false, true, false, true, true, true), ["k0", "k1.5"]);
    }

    #[test]
    fn yaw_turns_x_towards_y() {
        // A quarter turn of yaw carries the X axis onto Y (UE3's left-handed, Z-up frame).
        let m = matrix([0.0; 3], Rotator::new(0, 16384, 0));
        assert!((m[0][0]).abs() < 1e-9 && (m[0][1] - 1.0).abs() < 1e-9, "{m:?}");
    }
}

/// BL2_MMO fork (decision 2026-12-12-14): whether the local player has no story progress: no cached save, or no
/// mission of any playthrough with a `Status` above 0 (`MS_NotStarted`). The stand-in for the native
/// `WillowSeqCond_ShouldStartNewGameCinematics` (UNVERIFIED).
fn new_game_without_progress(vm: &mut Vm) -> bool {
    let Some((pc, _)) = super::player_pawn(vm) else { return true };
    let save = match crate::inventory::natives::call_method(vm, pc, "GetCachedSaveGame", Vec::new()) {
        Some(Value::Object(Some(s))) => s,
        _ => return true,
    };
    let Some(Value::Array(playthroughs)) = read(&vm.space, save, "MissionPlaythroughs") else { return true };
    !playthroughs.iter().any(|pt| match field(&vm.space, pt, "MissionData") {
        Some(Value::Array(missions)) => missions.iter().any(|m| match field(&vm.space, m, "Status") {
            Some(Value::Byte(b)) => *b > 0,
            Some(Value::Int(i)) => *i > 0,
            _ => false,
        }),
        _ => false,
    })
}

/// BL2_MMO fork: for `OW_KISMET_TRACE`, each output of `op` and the ops it links to.
fn trace_outputs(vm: &Vm, op: ObjRef, what: &str) {
    let outs = output_descs(vm, op);
    let Some(Value::Array(outputs)) = read(&vm.space, op, "OutputLinks") else { return };
    for (i, o) in outputs.iter().enumerate() {
        let to: Vec<String> = match field(&vm.space, o, "Links") {
            Some(Value::Array(l)) => l
                .iter()
                .filter_map(|x| match field(&vm.space, x, "LinkedOp") {
                    Some(Value::Object(Some(t))) => Some(ow_attr::eval::object_path(&vm.space, *t)),
                    _ => None,
                })
                .collect(),
            _ => Vec::new(),
        };
        eprintln!("kismet:   {what}: output {i} {:?} -> {to:?}", outs.get(i).cloned().flatten());
    }
}

/// BL2_MMO fork (decision 2026-12-12-14): an action class's default handler name, "On" + the class's own name after its
/// first underscore (`Engine.SeqAct_CameraFade` -> `OnCameraFade`); `None` for a name with no underscore.
fn default_handler(class: &str) -> Option<String> {
    let short = class.rsplit('.').next()?;
    let (_, rest) = short.split_once('_')?;
    (!rest.is_empty()).then(|| format!("On{rest}"))
}

#[cfg(test)]
mod handler_tests {
    use super::default_handler;

    #[test]
    fn the_default_handler_drops_the_prefix_up_to_the_first_underscore() {
        assert_eq!(default_handler("Engine.SeqAct_ToggleCinematicMode").as_deref(), Some("OnToggleCinematicMode"));
        assert_eq!(default_handler("WillowGame.WillowSeqAct_ToggleCinematicModeAffectsAll").as_deref(), Some("OnToggleCinematicModeAffectsAll"));
        assert_eq!(default_handler("Engine.SeqAct_Toggle_Thing").as_deref(), Some("OnToggle_Thing"));
        assert_eq!(default_handler("Engine.NoUnderscore"), None);
    }
}

#[cfg(test)]
mod anim_tests {
    use super::{AnimKey, MatineeAnim, anim_at};

    fn key(start: f32, clip: &str, rate: f32, looping: bool) -> AnimKey {
        AnimKey { start, clip: clip.into(), start_offset: 0.0, end_offset: 0.0, rate, looping, reverse: false }
    }

    #[test]
    fn the_last_key_started_is_in_effect_and_the_first_before_any() {
        let keys = [key(1.0, "A", 1.0, false), key(4.0, "B", 2.0, false)];
        assert_eq!(anim_at(&keys, 0.5).map(|a| (a.clip, a.elapsed)), Some(("A".into(), 0.0)));
        assert_eq!(anim_at(&keys, 2.5).map(|a| (a.clip, a.elapsed)), Some(("A".into(), 1.5)));
        assert_eq!(anim_at(&keys, 5.0).map(|a| (a.clip, a.elapsed)), Some(("B".into(), 2.0)));
        assert_eq!(anim_at(&[], 1.0), None);
    }

    #[test]
    fn clip_time_holds_loops_and_reverses_inside_the_offsets() {
        let mut a = MatineeAnim { clip: "A".into(), elapsed: 5.0, start_offset: 1.0, end_offset: 1.0, looping: false, reverse: false };
        assert_eq!(a.clip_time(4.0), 3.0); // held at the window's end (4 - 1)
        a.looping = true;
        assert_eq!(a.clip_time(4.0), 2.0); // 5 % 2 = 1, from 1
        a.reverse = true;
        assert_eq!(a.clip_time(4.0), 2.0); // 3 - 1
        a.elapsed = 0.5;
        assert_eq!(a.clip_time(4.0), 2.5);
    }
}
