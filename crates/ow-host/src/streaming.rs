//! Owner: lane V2-STREAMING (BL2_MMO visual parity plan). Level streaming: which of a map's streamed levels are drawn
//! when play starts, and which are shown and hidden during play.
//!
//! AI-assisted (Claude Code, BL2_MMO fork). Decision: `docs/decisions/2026-12/2026-12-06-18-*`.
//!
//! A map is its persistent level plus the levels its `Engine.LevelStreaming` objects name (`PackageName`). The scene
//! loads every one of them ([`crate::scene`]); this module decides which are visible and toggles their instances. Nothing
//! is loaded or unloaded: a hidden level's instances are zero matrices (no pixel), as the movers lane hides an actor.
//!
//! **What is read** ([`read`], from the start-visibility load pass of `crate::draw::movers`, in its store):
//! - each streaming object of each loaded level: its class (kind: [`Kind`]), `PackageName`, `bShouldBeLoaded`,
//!   `bShouldBeVisible`, `bShouldBeVisibleInEditorOnLoad`, `MinTimeBetweenVolumeUnloadRequests`, and for a distance
//!   level `Origin` and `MaxDistance` (read from 4 bytes in, [`PropertyPrefix::Ordinary`], the prefix the definition
//!   store derives for them; class defaults applied);
//! - each `Engine.LevelStreamingVolume` actor (from 26 bytes in, [`PropertyPrefix::PlacedActor`]): `StreamingLevels`,
//!   `Usage`, `bDisabled`, `Location`, `Rotation`, `DrawScale`, `DrawScale3D`, and its `BrushComponent`'s convex hulls
//!   (`ow_assets::collision::read_brush_aggregate`, the reader `world/touch.rs` uses for trigger volumes; placed at
//!   the volume's `Location`, a rotated or scaled volume is not read, as there);
//! - the load pass's level ops ([`handle_ops`]): `Engine.SeqAct_LevelStreaming` and `Engine.SeqAct_MultiLevelStreaming`
//!   (inputs "Load", "Unload"; `bMakeVisibleAfterLoad`) and `Engine.SeqAct_LevelVisibility` ("Make Visible", "Hide"),
//!   each naming its level by `LevelName` (or `Levels[].LevelName`); and every such op of the loaded levels, run or
//!   not ([`scan_ops`]).
//!
//! **Start visibility** ([`decide_start`]), per streamed level, from public UE3 behaviour except where said
//! (UNVERIFIED for BL2 throughout; no live read was possible here):
//! 1. `LevelStreamingAlwaysLoaded`: visible.
//! 2. A level named by an enabled, readable streaming volume: the volumes decide at the first player start (loaded
//!    when a volume contains it, visible when a containing volume's usage is `SVB_LoadingAndVisibility` or
//!    `SVB_VisibilityBlockingOnLoad`). A level one of whose volumes does not read is left to the rules below, and
//!    reported.
//! 3. `LevelStreamingDistance`: visible when the first player start is within `MaxDistance` of `Origin`.
//! 4. Otherwise (`LevelStreamingKismet` and any other kind): the serialized `bShouldBeLoaded` / `bShouldBeVisible`,
//!    changed in order by the level ops the load pass reaches. With no such op: visible when both are set; hidden when
//!    a `SeqAct_LevelVisibility` op of the loaded levels names the level (the V2-MOVERS rule, which hides the Episode
//!    8 `Sanctuary_Outer` set); otherwise **visible, a stand-in**: every Kismet level of Sanctuary, Glacial and Frost
//!    serializes neither flag (both default false) and no op the load pass reaches streams them (Sanctuary's only
//!    stream op is in its play-in-editor sequence), no script function writes either flag (a scan of the code
//!    packages' script), yet the shipped game draws these levels. What loads them is native and not read.
//!
//! **In play** ([`Streamer`]): a level is *dynamic* when play can change it: a volume or distance level, or a level some
//! level op of the loaded levels names. Its instances are recorded ([`PlanLevels`]); one hidden at start is uploaded
//! as zero matrices. Each frame the view location drives the volume and distance levels (a volume level is hidden only
//! after it has been outside its volumes for `MinTimeBetweenVolumeUnloadRequests` seconds), and the world's Kismet
//! level requests ([`KismetAction`], recorded by `world/kismet.rs`) drive the others; a change rewrites the level's
//! instances through the movers lane's instance path, and the mover animator hides the level's movers.
//!
//! Not done: blocking loads (`bShouldBlockOnLoad`, the `Blocking` usages) have no effect, since everything is resident;
//! a hidden level's BSP and terrain are still drawn (counted in [`Streaming::lines`]); actors spawned by a level's
//! Kismet or its pawns are not hidden with it.

use std::cell::RefCell;
use std::rc::Rc;

use ow_core::{DetMap, DetSet};
use ow_mission::kismet::{Kismet, property};
use ow_object::cdo::instantiate_export;
use ow_object::decode::ValueCx;
use ow_object::heap::{ObjectSpace, Origin};
use ow_object::ids::ObjRef;
use ow_object::layout::PropKind;
use ow_object::prefix::PropertyPrefix;
use ow_object::reflect::ClassKey;
use ow_object::value::Value;

use crate::draw::movers::{InstanceSink, zero_instance};
use crate::draw::{BatchKey, Instance};
use crate::scene::Scene;

/// The base class of every streaming object.
pub const LEVEL_STREAMING_CLASS: &str = "Engine.LevelStreaming";
/// The streaming volume actor class.
pub const VOLUME_CLASS: &str = "Engine.LevelStreamingVolume";
/// The Kismet ops that load, unload, show and hide a streamed level.
pub const STREAM_OPS: [&str; 3] =
    ["Engine.SeqAct_LevelStreaming", "Engine.SeqAct_MultiLevelStreaming", "Engine.SeqAct_LevelVisibility"];
/// The op whose naming a level hides it at start when no load-time op runs (the V2-MOVERS rule).
pub const VISIBILITY_OP: &str = "Engine.SeqAct_LevelVisibility";

/// A streaming object's kind, by class.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    AlwaysLoaded,
    Kismet,
    /// `Origin` (uu) and `MaxDistance` (uu).
    Distance { origin: [f64; 3], max_distance: f64 },
    /// Another `LevelStreaming` subclass (its class path), treated as Kismet.
    Other(String),
    /// No streaming object of the loaded levels names the level.
    Unnamed,
}

impl Kind {
    pub fn text(&self) -> String {
        match self {
            Kind::AlwaysLoaded => "LevelStreamingAlwaysLoaded".into(),
            Kind::Kismet => "LevelStreamingKismet".into(),
            Kind::Distance { origin, max_distance } => {
                format!("LevelStreamingDistance (origin {origin:?}, max distance {max_distance})")
            }
            Kind::Other(c) => c.clone(),
            Kind::Unnamed => "no streaming object".into(),
        }
    }
}

/// A level's streaming flags: drawn when both hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LevelState {
    pub loaded: bool,
    pub visible: bool,
}

impl LevelState {
    pub const SHOWN: LevelState = LevelState { loaded: true, visible: true };

    pub fn shown(self) -> bool {
        self.loaded && self.visible
    }

    /// The state after `action` (public UE3: "Make Visible" also loads; "Unload" also hides).
    pub fn apply(self, action: Action) -> LevelState {
        match action {
            Action::Load { make_visible } => LevelState { loaded: true, visible: self.visible || make_visible },
            Action::Unload => LevelState { loaded: false, visible: false },
            Action::Show => LevelState { loaded: true, visible: true },
            Action::Hide => LevelState { loaded: self.loaded, visible: false },
        }
    }
}

/// What a level op's input asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Load { make_visible: bool },
    Unload,
    Show,
    Hide,
}

impl Action {
    /// The action of an input by its `LinkDesc` (any case); `None` for another input.
    pub fn from_input(desc: &str, make_visible_after_load: bool) -> Option<Action> {
        match desc.to_ascii_lowercase().as_str() {
            "load" => Some(Action::Load { make_visible: make_visible_after_load }),
            "unload" => Some(Action::Unload),
            "make visible" => Some(Action::Show),
            "hide" => Some(Action::Hide),
            _ => None,
        }
    }

    pub fn text(self) -> &'static str {
        match self {
            Action::Load { make_visible: true } => "Load (visible after load)",
            Action::Load { make_visible: false } => "Load (not visible)",
            Action::Unload => "Unload",
            Action::Show => "Make Visible",
            Action::Hide => "Hide",
        }
    }
}

/// One level op's request for one level, in the order the ops ran.
#[derive(Debug, Clone, PartialEq)]
pub struct KismetAction {
    pub level: String,
    /// The op's class path.
    pub op: String,
    pub action: Action,
}

/// A streaming volume's `Usage` (`EStreamingVolumeUsage`, by value name).
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq)]
pub enum Usage {
    Loading,
    LoadingAndVisibility,
    VisibilityBlockingOnLoad,
    BlockingOnLoad,
    LoadingNotVisible,
    Other(String),
}

impl Usage {
    pub fn from_name(name: &str) -> Usage {
        match name {
            "SVB_Loading" => Usage::Loading,
            "SVB_LoadingAndVisibility" => Usage::LoadingAndVisibility,
            "SVB_VisibilityBlockingOnLoad" => Usage::VisibilityBlockingOnLoad,
            "SVB_BlockingOnLoad" => Usage::BlockingOnLoad,
            "SVB_LoadingNotVisible" => Usage::LoadingNotVisible,
            other => Usage::Other(other.to_string()),
        }
    }

    /// Whether a volume of this usage makes the levels it contains the view in visible (public UE3).
    pub fn makes_visible(&self) -> bool {
        matches!(self, Usage::LoadingAndVisibility | Usage::VisibilityBlockingOnLoad)
    }
}

/// One convex hull as face planes (outward normal, offset): a point is inside when `n . p - d <= 0` for every face.
pub type Hull = Vec<([f64; 3], f64)>;

/// A streaming volume (module documentation).
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq)]
pub struct Volume {
    /// Level package name, then its path in the file.
    pub path: String,
    pub usage: Usage,
    pub disabled: bool,
    /// The level names its `StreamingLevels` objects give.
    pub levels: Vec<String>,
    pub hulls: Vec<Hull>,
    /// Why the brush did not read, when it did not.
    pub unread: Option<String>,
}

impl Volume {
    pub fn new(path: &str, usage: Usage, levels: Vec<String>, hulls: Vec<Hull>) -> Volume {
        Volume { path: path.to_string(), usage, disabled: false, levels, hulls, unread: None }
    }

    pub fn names(&self, level: &str) -> bool {
        self.levels.iter().any(|l| l.eq_ignore_ascii_case(level))
    }

    /// Whether `p` (uu) is inside one of its hulls.
    pub fn contains(&self, p: [f64; 3]) -> bool {
        self.hulls.iter().any(|h| !h.is_empty() && h.iter().all(|(n, d)| n[0] * p[0] + n[1] * p[1] + n[2] * p[2] - d <= 1e-6))
    }
}

/// The face planes of a hull's `vertices` (placed already) from its `triangles`, oriented away from the vertices'
/// centre; a hull with no triangles (a box element: its corners) gives its bounding box's six faces.
pub fn hull_planes(vertices: &[[f64; 3]], triangles: &[[u32; 3]]) -> Hull {
    if vertices.is_empty() {
        return Vec::new();
    }
    if triangles.is_empty() {
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for v in vertices {
            for k in 0..3 {
                lo[k] = lo[k].min(v[k]);
                hi[k] = hi[k].max(v[k]);
            }
        }
        let mut out = Vec::new();
        for k in 0..3 {
            let mut n = [0.0; 3];
            n[k] = 1.0;
            out.push((n, hi[k]));
            n[k] = -1.0;
            out.push((n, -lo[k]));
        }
        return out;
    }
    let count = vertices.len() as f64;
    let c = vertices.iter().fold([0.0; 3], |s, v| [s[0] + v[0] / count, s[1] + v[1] / count, s[2] + v[2] / count]);
    let mut out = Vec::new();
    for t in triangles {
        let (Some(a), Some(b), Some(e)) = (vertices.get(t[0] as usize), vertices.get(t[1] as usize), vertices.get(t[2] as usize)) else {
            continue;
        };
        let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let w = [e[0] - a[0], e[1] - a[1], e[2] - a[2]];
        let mut n = [u[1] * w[2] - u[2] * w[1], u[2] * w[0] - u[0] * w[2], u[0] * w[1] - u[1] * w[0]];
        let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        if len < 1e-9 {
            continue;
        }
        n = [n[0] / len, n[1] / len, n[2] / len];
        let mut d = n[0] * a[0] + n[1] * a[1] + n[2] * a[2];
        if n[0] * c[0] + n[1] * c[1] + n[2] * c[2] - d > 0.0 {
            n = [-n[0], -n[1], -n[2]];
            d = -d;
        }
        out.push((n, d));
    }
    out
}

/// What the volumes naming `level` give at `view`: `None` when no enabled volume names it, or when one of those does
/// not read (the level is then left to the other rules).
pub fn volume_state(volumes: &[Volume], level: &str, view: [f64; 3]) -> Option<LevelState> {
    let naming: Vec<&Volume> = volumes.iter().filter(|v| !v.disabled && v.names(level)).collect();
    if naming.is_empty() || naming.iter().any(|v| v.unread.is_some()) {
        return None;
    }
    let mut state = LevelState::default();
    for v in naming.iter().filter(|v| v.contains(view)) {
        state.loaded = true;
        state.visible |= v.usage.makes_visible();
    }
    Some(state)
}

/// Whether `view` is within a distance level's range (public UE3: distance at most `MaxDistance`).
pub fn within(origin: [f64; 3], max_distance: f64, view: [f64; 3]) -> bool {
    let d2: f64 = (0..3).map(|k| (view[k] - origin[k]).powi(2)).sum();
    d2 <= max_distance * max_distance
}

/// One streamed level of the map (module documentation).
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq)]
pub struct StreamingLevel {
    pub name: String,
    /// Its place in [`Scene::levels`].
    pub scene: u32,
    /// The streaming object naming it: level package name, then its path in the file (empty when unnamed).
    pub object: String,
    pub kind: Kind,
    /// The serialized (or class default) `bShouldBeLoaded` and `bShouldBeVisible`.
    pub serialized: LevelState,
    pub visible_on_load_flag: bool,
    /// `MinTimeBetweenVolumeUnloadRequests`, seconds.
    pub min_unload_seconds: f64,
    /// Driven by streaming volumes.
    pub volume_driven: bool,
    /// Play can change it (module documentation).
    pub dynamic: bool,
    pub start: LevelState,
    pub why: String,
}

impl StreamingLevel {
    pub fn new(name: &str, scene: u32, kind: Kind) -> StreamingLevel {
        StreamingLevel {
            name: name.to_string(),
            scene,
            object: String::new(),
            kind,
            serialized: LevelState::default(),
            visible_on_load_flag: false,
            min_unload_seconds: 0.0,
            volume_driven: false,
            dynamic: false,
            start: LevelState::default(),
            why: String::new(),
        }
    }
}

/// The map's streaming as read (module documentation).
#[non_exhaustive]
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Streaming {
    pub levels: Vec<StreamingLevel>,
    pub volumes: Vec<Volume>,
    /// Scene level indices of the dynamic levels.
    pub dynamic: DetSet<u32>,
    pub lines: Vec<String>,
}

impl Streaming {
    pub fn level(&self, name: &str) -> Option<&StreamingLevel> {
        self.levels.iter().find(|l| l.name.eq_ignore_ascii_case(name))
    }
}

/// Per level name (lower case): the level ops of the loaded levels naming it, by op class.
pub type Named = DetMap<String, DetMap<String, usize>>;

/// The start state of `level` and why (module documentation, "Start visibility"). `actions` are the load pass's
/// actions on it in order; `named` the level ops naming it; `view` the first player start.
pub fn decide_start(
    level: &StreamingLevel,
    actions: &[Action],
    named: Option<&DetMap<String, usize>>,
    volumes: &[Volume],
    view: Option<[f64; 3]>,
) -> (LevelState, String) {
    if level.kind == Kind::AlwaysLoaded {
        return (LevelState::SHOWN, "always loaded".into());
    }
    if let Some(view) = view
        && let Some(s) = volume_state(volumes, &level.name, view)
    {
        return (s, format!("streaming volumes at the player start {view:?}"));
    }
    if let Kind::Distance { origin, max_distance } = level.kind {
        return match view {
            Some(v) if within(origin, max_distance, v) => (LevelState::SHOWN, "the player start is within MaxDistance".into()),
            Some(_) => (LevelState::default(), "the player start is beyond MaxDistance".into()),
            None => (LevelState::default(), "no player start to measure from".into()),
        };
    }
    if !actions.is_empty() {
        let s = actions.iter().fold(level.serialized, |s, a| s.apply(*a));
        let list: Vec<&str> = actions.iter().map(|a| a.text()).collect();
        return (s, format!("load-time Kismet [{}]", list.join(", ")));
    }
    if level.serialized.shown() {
        return (level.serialized, "serialized bShouldBeLoaded and bShouldBeVisible".into());
    }
    if let Some(n) = named.and_then(|n| n.get(VISIBILITY_OP)) {
        return (LevelState::default(), format!("{n} SeqAct_LevelVisibility op(s) name it and none runs at load"));
    }
    (
        LevelState::SHOWN,
        format!(
            "stand-in for the native map load (no load-time op streams it; bShouldBeVisibleInEditorOnLoad {})",
            level.visible_on_load_flag
        ),
    )
}

// ------------------------------------------------------------------------------------------------- reading

fn name_text(space: &ObjectSpace, v: &Value) -> Option<String> {
    let t = match v {
        Value::Name(n) => space.names.get(*n)?.into_owned(),
        Value::Str(s) => s.to_string(),
        _ => return None,
    };
    (!t.is_empty() && t != "None").then_some(t)
}

fn field<'v>(space: &ObjectSpace, v: &'v Value, name: &str) -> Option<&'v Value> {
    let s = v.as_struct()?;
    let (entry, _) = space.classes.struct_layout(s.ty)?.field(space.names.find(name)?)?;
    s.fields.get(usize::try_from(entry).ok()?)
}

fn prop(space: &ObjectSpace, o: ObjRef, name: &str) -> Option<Value> {
    property(space, o, name).ok().flatten()
}

fn boolean(space: &ObjectSpace, o: ObjRef, name: &str) -> Option<bool> {
    match prop(space, o, name)? {
        Value::Bool(b) => Some(b),
        _ => None,
    }
}

fn float(space: &ObjectSpace, o: ObjRef, name: &str) -> Option<f64> {
    match prop(space, o, name)? {
        Value::Float(f) => Some(f64::from(f)),
        _ => None,
    }
}

fn vec3(space: &ObjectSpace, v: &Value, axes: [&str; 3]) -> Option<[f64; 3]> {
    let mut out = [0.0; 3];
    for (k, a) in axes.iter().enumerate() {
        match field(space, v, a)? {
            Value::Float(f) => out[k] = f64::from(*f),
            Value::Int(n) => out[k] = f64::from(*n),
            _ => return None,
        }
    }
    Some(out)
}

/// The level names a level op holds: `LevelName`, else its `Level` object's `PackageName`, and each entry of `Levels`.
pub fn op_levels(space: &ObjectSpace, op: ObjRef) -> Vec<String> {
    let mut out = Vec::new();
    match prop(space, op, "LevelName").as_ref().and_then(|v| name_text(space, v)) {
        Some(n) => out.push(n),
        None => {
            if let Some(Value::Object(Some(l))) = prop(space, op, "Level")
                && let Some(n) = prop(space, l, "PackageName").as_ref().and_then(|v| name_text(space, v))
            {
                out.push(n);
            }
        }
    }
    if let Some(Value::Array(levels)) = prop(space, op, "Levels") {
        for entry in levels.iter() {
            if let Some(n) = field(space, entry, "LevelName").and_then(|v| name_text(space, v)) {
                out.push(n);
            }
        }
    }
    out
}

fn derives(cx: &ValueCx<'_>, class: ClassKey, path: &str) -> bool {
    cx.code.super_chain(class).any(|c| cx.code.class(c).path.eq_ignore_ascii_case(path))
}

/// The level op class `class` derives from, if any.
fn stream_op(cx: &ValueCx<'_>, class: ClassKey) -> Option<&'static str> {
    // Nearest first: a subclass of one op is counted as that op.
    cx.code.super_chain(class).find_map(|c| STREAM_OPS.iter().copied().find(|p| cx.code.class(c).path.eq_ignore_ascii_case(p)))
}

/// Counts every level op of `k` by the levels it names, run or not.
pub fn scan_ops(k: &Kismet, cx: &ValueCx<'_>, named: &mut Named) {
    for op in k.ops() {
        let Some(class) = stream_op(cx, op.class) else { continue };
        for level in op_levels(cx.space, op.object) {
            *named.entry(level.to_ascii_lowercase()).or_default().entry(class.to_string()).or_default() += 1;
        }
    }
}

/// Binds the level ops of `k` for a load pass: each run records its actions into `sink` and fires output 0.
pub fn handle_ops(k: &mut Kismet, sink: &Rc<RefCell<Vec<KismetAction>>>) {
    for class in STREAM_OPS {
        let sink = Rc::clone(sink);
        k.handle(
            class,
            Rc::new(move |k: &mut Kismet, cx: &mut ValueCx<'_>, op: usize, input: i32| {
                let desc = k.input_desc(cx, op, input)?;
                let object = k.ops()[op].object;
                let op_class = stream_op(cx, k.ops()[op].class).unwrap_or(class).to_string();
                let visible = boolean(cx.space, object, "bMakeVisibleAfterLoad").unwrap_or(false);
                if let Some(action) = Action::from_input(&desc, visible) {
                    for level in op_levels(cx.space, object) {
                        sink.borrow_mut().push(KismetAction { level, op: op_class.clone(), action });
                    }
                }
                let _ = k.fire(cx, op, 0);
                Ok(())
            }),
        );
    }
}

/// The value name of byte property `name` of `o`, through its declared enum.
fn enum_name(space: &ObjectSpace, o: ObjRef, name: &str) -> Option<String> {
    let class = space.heap.get(o).ok()?.class;
    let p = space.prop(class, name)?;
    let Some(Value::Byte(b)) = prop(space, o, name) else { return None };
    let PropKind::Byte { enum_: Some(e) } = &space.classes.decl(p)?.kind else { return None };
    let value = *space.classes.enum_layout(*e)?.values().get(usize::from(b))?;
    Some(space.names.text(value).into_owned())
}

/// The (package name, path) an object value names, lower case.
fn reference(cx: &ValueCx<'_>, o: ObjRef) -> Option<(String, String)> {
    match cx.space.heap.get(o).ok()?.origin {
        Origin::Export { package, index } | Origin::Resource { package, index } => {
            let pkg = cx.store.shared(package);
            Some((pkg.name.to_ascii_lowercase(), pkg.path_of(index).ok()?.to_ascii_lowercase()))
        }
        _ => None,
    }
}

fn read_volume(cx: &mut ValueCx<'_>, o: ObjRef, path: String, objects: &DetMap<(String, String), String>) -> Volume {
    let space = &*cx.space;
    let usage = enum_name(space, o, "Usage").map_or(Usage::Other("unread".into()), |n| Usage::from_name(&n));
    let disabled = boolean(space, o, "bDisabled").unwrap_or(false);
    let mut levels = Vec::new();
    if let Some(Value::Array(refs)) = prop(space, o, "StreamingLevels") {
        for r in refs.iter() {
            if let Value::Object(Some(l)) = r
                && let Some(key) = reference(cx, *l)
                && let Some(name) = objects.get(&key)
            {
                levels.push(name.clone());
            }
        }
    }
    let mut volume = Volume { path, usage, disabled, levels, hulls: Vec::new(), unread: None };
    let space = &*cx.space;
    let location = prop(space, o, "Location").and_then(|v| vec3(space, &v, ["X", "Y", "Z"])).unwrap_or([0.0; 3]);
    let rotated = prop(space, o, "Rotation")
        .and_then(|v| vec3(space, &v, ["Pitch", "Yaw", "Roll"]))
        .is_some_and(|r| r != [0.0; 3]);
    let scaled = float(space, o, "DrawScale").is_some_and(|s| s != 1.0)
        || prop(space, o, "DrawScale3D").and_then(|v| vec3(space, &v, ["X", "Y", "Z"])).is_some_and(|s| s != [1.0; 3]);
    if rotated || scaled {
        volume.unread = Some("a rotated or scaled volume is not placed".into());
        return volume;
    }
    let brush = match prop(space, o, "BrushComponent") {
        Some(Value::Object(Some(b))) => b,
        _ => {
            volume.unread = Some("no BrushComponent".into());
            return volume;
        }
    };
    let Ok(Origin::Export { package, index } | Origin::Resource { package, index }) = cx.space.heap.get(brush).map(|b| b.origin) else {
        volume.unread = Some("the BrushComponent is no export".into());
        return volume;
    };
    match ow_assets::collision::read_brush_aggregate(&cx.store.shared(package), index) {
        Ok(body) => {
            for h in &body.hulls {
                let placed: Vec<[f64; 3]> =
                    h.vertices.iter().map(|v| [v[0] + location[0], v[1] + location[1], v[2] + location[2]]).collect();
                volume.hulls.push(hull_planes(&placed, &h.triangles));
            }
            if volume.hulls.iter().all(Vec::is_empty) {
                volume.unread = Some("the brush has no hull".into());
            }
        }
        Err(e) => volume.unread = Some(format!("the brush does not read ({e:?})")),
    }
    volume
}

/// Reads the streaming objects and volumes of `scene`'s levels through `cx` and decides each streamed level's start
/// state (module documentation). `actions` are the load pass's level actions; `named` every level op's levels.
pub fn read(cx: &mut ValueCx<'_>, scene: &Scene, actions: &[KismetAction], named: &Named) -> Streaming {
    let mut out = Streaming::default();
    let Ok(streaming_class) = cx.code.find_class(cx.store, LEVEL_STREAMING_CLASS) else {
        out.lines.push(format!("streaming not read: {LEVEL_STREAMING_CLASS} does not resolve"));
        return out;
    };
    let volume_class = cx.code.find_class(cx.store, VOLUME_CLASS).ok();
    // Streaming objects by (package, path), and the level each names; then the volumes.
    let mut objects: DetMap<(String, String), String> = DetMap::new();
    let mut found: Vec<(String, StreamingLevel)> = Vec::new();
    let mut volume_exports = Vec::new();
    let mut unread = 0usize;
    for level in &scene.levels {
        let Ok(package) = cx.code.package(cx.store, &level.name) else { continue };
        let pkg = cx.store.shared(package);
        for (i, exported) in pkg.exports.iter().enumerate() {
            let index = i as i32 + 1;
            let Ok(Some(class)) = cx.code.class_at(cx.store, package, exported.class) else { continue };
            let is_volume = volume_class.is_some_and(|v| cx.code.is_child_of(class, v));
            if !is_volume && !cx.code.is_child_of(class, streaming_class) {
                continue;
            }
            let Ok(path) = pkg.path_of(index) else { continue };
            if is_volume {
                volume_exports.push((package, index, format!("{}.{path}", level.name)));
                continue;
            }
            let Ok(made) = instantiate_export(cx, package, index, PropertyPrefix::Ordinary) else {
                unread += 1;
                continue;
            };
            let o = made.object;
            let space = &*cx.space;
            let Some(name) = prop(space, o, "PackageName").as_ref().and_then(|v| name_text(space, v)) else { continue };
            objects.insert((pkg.name.to_ascii_lowercase(), path.to_ascii_lowercase()), name.clone());
            let kind = if derives(cx, class, "Engine.LevelStreamingAlwaysLoaded") {
                Kind::AlwaysLoaded
            } else if derives(cx, class, "Engine.LevelStreamingDistance") {
                let origin = prop(space, o, "Origin").and_then(|v| vec3(space, &v, ["X", "Y", "Z"])).unwrap_or([0.0; 3]);
                Kind::Distance { origin, max_distance: float(space, o, "MaxDistance").unwrap_or(0.0) }
            } else if derives(cx, class, "Engine.LevelStreamingKismet") {
                Kind::Kismet
            } else {
                Kind::Other(cx.code.class(class).path.clone())
            };
            let mut s = StreamingLevel::new(&name, 0, kind);
            s.object = format!("{}.{path}", level.name);
            s.serialized = LevelState {
                loaded: boolean(space, o, "bShouldBeLoaded").unwrap_or(false),
                visible: boolean(space, o, "bShouldBeVisible").unwrap_or(false),
            };
            s.visible_on_load_flag = boolean(space, o, "bShouldBeVisibleInEditorOnLoad").unwrap_or(false);
            s.min_unload_seconds = float(space, o, "MinTimeBetweenVolumeUnloadRequests").unwrap_or(0.0);
            found.push((name, s));
        }
    }
    for (package, index, path) in volume_exports {
        match instantiate_export(cx, package, index, PropertyPrefix::PlacedActor) {
            Ok(made) => out.volumes.push(read_volume(cx, made.object, path, &objects)),
            Err(e) => {
                let mut v = Volume::new(&path, Usage::Other("unread".into()), Vec::new(), Vec::new());
                v.unread = Some(format!("the actor does not read ({e:?})"));
                out.volumes.push(v);
            }
        }
    }
    let view = scene.player_starts.iter().next().map(|(_, s)| s.pose.location.map(f64::from));
    // Decisions, in scene level order (the persistent level is always drawn).
    for (li, level) in scene.levels.iter().enumerate().skip(1) {
        let mut s = found
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(&level.name))
            .map(|(_, s)| s.clone())
            .unwrap_or_else(|| StreamingLevel::new(&level.name, 0, Kind::Unnamed));
        s.name = level.name.clone();
        s.scene = li as u32;
        let mine: Vec<Action> =
            actions.iter().filter(|a| a.level.eq_ignore_ascii_case(&level.name)).map(|a| a.action).collect();
        let named_here = named.get(&level.name.to_ascii_lowercase());
        let (start, why) = decide_start(&s, &mine, named_here, &out.volumes, view);
        s.start = start;
        s.why = why;
        s.volume_driven = view.is_some_and(|v| volume_state(&out.volumes, &level.name, v).is_some());
        s.dynamic = s.volume_driven
            || matches!(s.kind, Kind::Distance { .. })
            || (matches!(s.kind, Kind::Kismet | Kind::Other(_)) && named_here.is_some_and(|n| !n.is_empty()));
        if s.dynamic {
            out.dynamic.insert(s.scene);
        }
        let ops: Vec<String> = named_here.into_iter().flatten().map(|(c, n)| format!("{n} x {c}")).collect();
        let bsp = scene.bsp.keys().filter(|k| k.level == s.scene).count();
        let terrain = scene.terrains.keys().filter(|k| k.level == s.scene).count();
        out.lines.push(format!(
            "streaming level {}: {} via {}; serialized loaded {} visible {}; ops naming it [{}]; start {} ({}){}{}",
            s.name,
            s.kind.text(),
            if s.object.is_empty() { "-" } else { s.object.as_str() },
            s.serialized.loaded,
            s.serialized.visible,
            ops.join(", "),
            if s.start.shown() { "visible" } else { "hidden" },
            s.why,
            if s.dynamic { "; dynamic in play" } else { "" },
            if !s.start.shown() && bsp + terrain > 0 {
                format!("; its {bsp} BSP model(s) and {terrain} terrain(s) are still drawn")
            } else {
                String::new()
            }
        ));
        out.levels.push(s);
    }
    for v in &out.volumes {
        out.lines.push(format!(
            "streaming volume {}: usage {:?}, disabled {}, levels [{}], {} hull(s){}",
            v.path,
            v.usage,
            v.disabled,
            v.levels.join(", "),
            v.hulls.len(),
            v.unread.as_ref().map_or(String::new(), |r| format!(", not used: {r}"))
        ));
    }
    let hidden = out.levels.iter().filter(|l| !l.start.shown()).count();
    out.lines.push(format!(
        "streaming: {} streamed levels ({} hidden at start, {} dynamic in play), {} volumes, {} load-time level actions, \
         {} streaming objects unread; start view {}",
        out.levels.len(),
        hidden,
        out.dynamic.len(),
        out.volumes.len(),
        actions.len(),
        unread,
        view.map_or("none (no player start)".to_string(), |v| format!("{v:?}"))
    ));
    out
}

// ------------------------------------------------------------------------------------------------- the plan's side

/// The plan's instances of the dynamic levels, to rewrite when a level is shown or hidden (movers excluded: the mover
/// animator hides those).
#[non_exhaustive]
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PlanLevels {
    /// By scene level index: each section instance's batch, slot and drawn instance.
    pub slots: DetMap<u32, Vec<(BatchKey, u32, Instance)>>,
    /// Names (lower case) of the dynamic levels hidden at start.
    pub hidden_at_start: DetSet<String>,
    /// The streaming the plan was built with (for [`Streamer::new`] in play).
    pub streaming: Streaming,
}

impl PlanLevels {
    pub fn record(&mut self, level: u32, batch: BatchKey, index: usize, instance: &Instance) {
        self.slots.entry(level).or_default().push((batch, u32::try_from(index).unwrap_or(u32::MAX), *instance));
    }

    /// Writes level `level`'s instances shown or hidden; returns the writes.
    pub fn show(&self, level: u32, shown: bool, sink: &mut dyn InstanceSink) -> u64 {
        let zero = zero_instance();
        let mut writes = 0;
        for (key, index, instance) in self.slots.get(&level).into_iter().flatten() {
            sink.write(key, *index, if shown { instance } else { &zero });
            writes += 1;
        }
        writes
    }

    pub fn instances(&self) -> usize {
        self.slots.values().map(Vec::len).sum()
    }
}

// ------------------------------------------------------------------------------------------------- play

/// One dynamic level in play.
#[derive(Debug, Clone)]
struct Live {
    level: StreamingLevel,
    kismet: LevelState,
    shown: bool,
    /// When the view left the level's volumes, seconds (volume levels).
    outside_since: Option<f64>,
}

/// What the streamer did over a run.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StreamerStats {
    pub dynamic: usize,
    pub shown_changes: u64,
    pub hidden_changes: u64,
    pub requests: u64,
    /// Requests naming no dynamic level.
    pub requests_unmatched: u64,
}

/// Shows and hides the dynamic levels in play (module documentation, "In play").
#[derive(Debug, Clone, Default)]
pub struct Streamer {
    live: Vec<Live>,
    volumes: Vec<Volume>,
    applied: usize,
    now: f64,
    pub stats: StreamerStats,
}

impl Streamer {
    pub fn new(streaming: &Streaming) -> Streamer {
        let live: Vec<Live> = streaming
            .levels
            .iter()
            .filter(|l| l.dynamic)
            .map(|l| Live { level: l.clone(), kismet: l.start, shown: l.start.shown(), outside_since: None })
            .collect();
        Streamer {
            stats: StreamerStats { dynamic: live.len(), ..StreamerStats::default() },
            live,
            volumes: streaming.volumes.clone(),
            applied: 0,
            now: 0.0,
        }
    }

    /// Advances by `dt` seconds with the view at `view` (uu) and the world's level requests so far (`requests`, a
    /// list that only grows); returns the levels whose drawn state changed: scene index, name, shown.
    pub fn update(&mut self, dt: f64, view: [f64; 3], requests: &[KismetAction]) -> Vec<(u32, String, bool)> {
        if dt.is_finite() && dt > 0.0 {
            self.now += dt;
        }
        for r in requests.iter().skip(self.applied) {
            self.stats.requests += 1;
            match self.live.iter_mut().find(|l| l.level.name.eq_ignore_ascii_case(&r.level)) {
                Some(l) => l.kismet = l.kismet.apply(r.action),
                None => self.stats.requests_unmatched += 1,
            }
        }
        self.applied = self.applied.max(requests.len());
        let mut changes = Vec::new();
        for l in &mut self.live {
            let want = if l.level.volume_driven {
                volume_state(&self.volumes, &l.level.name, view).is_some_and(LevelState::shown)
            } else if let Kind::Distance { origin, max_distance } = l.level.kind {
                within(origin, max_distance, view)
            } else {
                l.kismet.shown()
            };
            let next = if want {
                l.outside_since = None;
                true
            } else if l.level.volume_driven && l.shown {
                // Public UE3: no unload request sooner than MinTimeBetweenVolumeUnloadRequests (approximated here as
                // the time since the view left the volumes).
                let since = *l.outside_since.get_or_insert(self.now);
                self.now - since < l.level.min_unload_seconds
            } else {
                false
            };
            if next != l.shown {
                l.shown = next;
                if next {
                    self.stats.shown_changes += 1;
                } else {
                    self.stats.hidden_changes += 1;
                }
                changes.push((l.level.scene, l.level.name.clone(), next));
            }
        }
        changes
    }

    pub fn summary(&self) -> String {
        let s = self.stats;
        format!(
            "streaming in play: {} dynamic levels, {} shown and {} hidden during play, {} Kismet level requests ({} \
             naming no dynamic level)",
            s.dynamic, s.shown_changes, s.hidden_changes, s.requests, s.requests_unmatched
        )
    }
}

#[cfg(test)]
mod tests;
