//! Owner: lane V4-MAPFX (BL2_MMO fork, visual parity plan). What turns the map's placed particle components on and
//! off: the start state of every placed `Emitter` (whatever its `bAutoActivate`), the source that activates the ones
//! that start off, and, in play, the world's emitter flags followed into [`super::sim::ParticleWorld`].
//!
//! AI-assisted (Claude Code). Decision: `docs/decisions/2026-12/*-placed-map-effects*`. **All of it is UNVERIFIED
//! against the running game** ("the host drew this"; no bl-sdk live read and no REA were available, neither being
//! installed here).
//!
//! **Toggle at load** ([`LoadScan::bind`]). Lane V2-MOVERS's load pass (`crate::draw::movers`) runs every level-load
//! event of the loaded levels through `ow_mission`'s executor. This module binds `Engine.SeqAct_Toggle` there: each
//! activation records its input's description ("Turn On", "Turn Off", "Toggle") for every `Target` variable's object,
//! then fires output 0 (so what follows the toggle runs too, as it would in the game). An emitter's start state is
//! its component's `bAutoActivate` with those actions applied in the order they ran ([`apply_actions`]): stock UE3's
//! `Emitter.OnToggle` activates or deactivates the component and keeps `bCurrentlyActive`, and the emitter starts with
//! `bCurrentlyActive` as its component's `bAutoActivate`, both read from public UE3 behaviour, UNVERIFIED for BL2.
//!
//! **The source of the rest** ([`LoadScan::scan`], [`Activation::classify`]). Every op of every sequence is scanned
//! for variable links whose object is a placed actor, and the level's Kismet graph is read backwards (output links;
//! a remote-event action to the remote events of its name in the same level; a subsequence's activation event to its
//! sequence) to the events an impulse into that op can come from. An emitter that stays off is counted by the first
//! of: a mission event upstream (`mission-driven`), a touch or use event upstream (`interaction-driven`), a load
//! event upstream that the load pass does not reach through (an op it does not run stands between, `load path not
//! run`), another event class (`other event`, named), no event at all (`no event upstream`), and no Kismet op that
//! names it (`no Kismet reference`). A Matinee op (`Engine.SeqAct_Interp`) that names it through a group is counted
//! apart (`matinee`, with whether that group has an `InterpTrackToggle`), since the track's keys, not the op's input,
//! decide.
//!
//! **Play** ([`EmitterReader`], [`PlayActivation`]). The world's actors of class `Engine.Emitter` are read back after
//! every tick (`bCurrentlyActive`, the flag the world's Matinee toggle track writes, and its Kismet's
//! `SeqAct_Toggle` hook, `crate::world::kismet`). A flag that changes from its first read-back spawns the emitter's
//! system (on) or stops its emitters spawning (off: [`super::sim::ParticleWorld::deactivate`]; the live particles
//! finish their lives). Only a change from the previous read-back acts: the first read-back is not applied, the
//! load-time state above already holding it.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::sync::Arc;

use ow_assets::particles::ParticleSystemDef;
use ow_assets::placement::Affine;
use ow_core::{DetMap, DetSet};
use ow_mission::kismet::{Kismet, property};
use ow_object::cdo::instantiate_export;
use ow_object::decode::ValueCx;
use ow_object::heap::{ObjectSpace, Origin};
use ow_object::ids::ObjRef;
use ow_object::prefix::PropertyPrefix;
use ow_object::value::Value;
use ow_package::PackageId;

/// The Kismet op that turns an actor on and off.
pub const TOGGLE_CLASS: &str = "Engine.SeqAct_Toggle";
/// The Matinee op.
pub const MATINEE_CLASS: &str = "Engine.SeqAct_Interp";
/// The placed actor class whose `bCurrentlyActive` play follows.
pub const EMITTER_CLASS: &str = "Engine.Emitter";
/// The class of a Matinee track that turns an emitter on and off.
pub const TOGGLE_TRACK_CLASS: &str = "Engine.InterpTrackToggle";

/// A node of a level's Kismet graph: the op's package and export index.
pub type Node = (PackageId, i32);

/// An emitter's state after `actions` ("turn on", "turn off", "toggle", any case; others leave it) from `start`.
pub fn apply_actions(start: bool, actions: &[String]) -> bool {
    actions.iter().fold(start, |on, a| match a.to_ascii_lowercase().as_str() {
        "turn on" => true,
        "turn off" => false,
        "toggle" => !on,
        _ => on,
    })
}

/// One Kismet op that names a placed actor through a variable link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActorRef {
    pub op: Node,
    /// The op's class path and its path in the file.
    pub class: String,
    pub path: String,
    /// The variable link's `LinkDesc`.
    pub desc: String,
    /// For a Matinee op: whether the group the link names has a toggle track (`None`: not read).
    pub toggle_track: Option<bool>,
}

/// What a load pass found for the placed emitters (module documentation); kept in
/// `crate::draw::movers::StartVisibility`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Activation {
    /// By (level index, actor path in its file): the load pass's toggle actions on it, in order.
    pub at_load: DetMap<(u32, String), Vec<String>>,
    /// By (level index, actor path in its file): the ops that name it.
    pub refs: DetMap<(u32, String), Vec<ActorRef>>,
    /// For each op, the ops an impulse into it can come from.
    pub sources: DetMap<Node, DetSet<Node>>,
    /// The event ops, with their class paths.
    pub events: DetMap<Node, String>,
    /// The ops the load pass ran (the executor's trace, by node).
    pub ran: DetSet<Node>,
    /// Report lines.
    pub lines: Vec<String>,
}

/// Why an emitter starts as it does, or what could turn it on later.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Source {
    /// Its component's `bAutoActivate`, unchanged at load.
    AutoActivate,
    /// The load pass's `SeqAct_Toggle` actions (the state they leave is the start state), with what else names the
    /// emitter (the label of the source it would have without them; `None`: nothing else).
    ToggledAtLoad { later: Option<String> },
    /// A Matinee op names it; `toggle` when its group has a toggle track. With the bucket of that op's start.
    Matinee { toggle: bool, start: &'static str },
    /// Kismet that a mission event starts.
    Mission,
    /// Kismet that a touch or use starts.
    Interaction,
    /// A load event reaches the op, but the load pass did not run it (an op it does not run stands between).
    LoadPathNotRun,
    /// The load pass ran the op, but it is not a toggle (it names the emitter for something else).
    RanAtLoadNotToggle(String),
    /// Kismet started by an event of another class.
    OtherEvent(String),
    /// Ops name it, but no event reaches them.
    NoEventUpstream,
    /// No Kismet op names it.
    NoReference,
}

impl Source {
    pub fn label(&self) -> String {
        match self {
            Source::AutoActivate => "bAutoActivate".into(),
            Source::ToggledAtLoad { later: None } => "SeqAct_Toggle at load".into(),
            Source::ToggledAtLoad { later: Some(l) } => format!("SeqAct_Toggle at load; also named by: {l}"),
            Source::Matinee { toggle, start } => {
                format!("matinee ({}), {start}", if *toggle { "toggle track" } else { "no toggle track" })
            }
            Source::Mission => "mission-driven".into(),
            Source::Interaction => "interaction-driven".into(),
            Source::LoadPathNotRun => "load path not run by the load pass".into(),
            Source::RanAtLoadNotToggle(c) => format!("run at load by a {c}, not a toggle"),
            Source::OtherEvent(c) => format!("other event {c}"),
            Source::NoEventUpstream => "no event upstream".into(),
            Source::NoReference => "unknown: no Kismet reference".into(),
        }
    }
}

/// The bucket of one event class (module documentation): `load`, `mission`, `interaction` or `other`.
pub fn event_bucket(class: &str) -> &'static str {
    let lower = class.to_ascii_lowercase();
    if crate::world::matinee::LOAD_EVENTS.iter().any(|l| l.eq_ignore_ascii_case(class)) {
        "load"
    } else if lower.contains("mission") {
        "mission"
    } else if lower.ends_with("seqevent_touch") || lower.contains("used") || lower.contains("interactive") {
        "interaction"
    } else {
        "other"
    }
}

impl Activation {
    /// Every op an impulse into `op` can come from, directly or not.
    pub fn upstream(&self, op: Node) -> DetSet<Node> {
        let mut seen = DetSet::new();
        let mut todo = vec![op];
        while let Some(o) = todo.pop() {
            for &s in self.sources.get(&o).into_iter().flatten() {
                if seen.insert(s) {
                    todo.push(s);
                }
            }
        }
        seen
    }

    /// The buckets of the events upstream of `op` (and `op` itself, if an event), with the other classes named.
    fn buckets(&self, op: Node) -> (BTreeSet<&'static str>, BTreeSet<String>) {
        let mut up = self.upstream(op);
        up.insert(op);
        let mut buckets = BTreeSet::new();
        let mut others = BTreeSet::new();
        for n in up {
            if let Some(class) = self.events.get(&n) {
                let b = event_bucket(class);
                buckets.insert(b);
                if b == "other" {
                    others.insert(class.rsplit('.').next().unwrap_or(class).to_string());
                }
            }
        }
        (buckets, others)
    }

    fn start_bucket(&self, op: Node, class: &str) -> (Source, &'static str) {
        let (buckets, others) = self.buckets(op);
        if buckets.contains("mission") {
            (Source::Mission, "mission-driven")
        } else if buckets.contains("interaction") {
            (Source::Interaction, "interaction-driven")
        } else if buckets.contains("load") {
            if self.ran.contains(&op) {
                (Source::RanAtLoadNotToggle(class.rsplit('.').next().unwrap_or(class).to_string()), "started at load")
            } else {
                (Source::LoadPathNotRun, "load path not run")
            }
        } else if let Some(c) = others.iter().next() {
            (Source::OtherEvent(c.clone()), "other event")
        } else {
            (Source::NoEventUpstream, "no event upstream")
        }
    }

    /// The start state and source of an emitter of level `level` at `actor` whose component's `bAutoActivate` is
    /// `auto` (module documentation).
    pub fn classify(&self, level: Option<u32>, actor: &str, auto: bool) -> (bool, Source) {
        let key = level.map(|l| (l, actor.to_string()));
        if let Some(actions) = key.as_ref().and_then(|k| self.at_load.get(k)) {
            let later = match self.from_refs(key.as_ref()) {
                Source::NoReference => None,
                other => Some(other.label()),
            };
            return (apply_actions(auto, actions), Source::ToggledAtLoad { later });
        }
        if auto {
            return (true, Source::AutoActivate);
        }
        (false, self.from_refs(key.as_ref()))
    }

    /// The source the ops that name the actor give, whatever the load pass did.
    fn from_refs(&self, key: Option<&(u32, String)>) -> Source {
        // The toggles the load pass ran are not "later" sources.
        let Some(refs) = key.and_then(|k| self.refs.get(k)).filter(|r| r.iter().any(|r| !self.ran.contains(&r.op) || r.class != TOGGLE_CLASS))
        else {
            return Source::NoReference;
        };
        // A Matinee op that names it is reported first: its track keys decide.
        if let Some(m) = refs.iter().find(|r| r.class.eq_ignore_ascii_case(MATINEE_CLASS)) {
            let (_, start) = self.start_bucket(m.op, &m.class);
            return Source::Matinee { toggle: m.toggle_track.unwrap_or(false), start };
        }
        let mut best: Option<Source> = None;
        for r in refs.iter().filter(|r| !(self.ran.contains(&r.op) && r.class == TOGGLE_CLASS)) {
            let (s, _) = self.start_bucket(r.op, &r.class);
            if best.as_ref().is_none_or(|b| s < *b) {
                best = Some(s);
            }
        }
        best.unwrap_or(Source::NoEventUpstream)
    }
}

/// A struct field (any case) of a decoded value.
fn field<'v>(space: &ObjectSpace, v: &'v Value, name: &str) -> Option<&'v Value> {
    let s = v.as_struct()?;
    let (entry, _) = space.classes.struct_layout(s.ty)?.field(space.names.find(name)?)?;
    s.fields.get(usize::try_from(entry).ok()?)
}

fn text(space: &ObjectSpace, v: &Value) -> Option<String> {
    match v {
        Value::Name(n) => Some(space.names.text(*n).into_owned()),
        Value::Str(s) => Some(s.to_string()),
        _ => None,
    }
}

fn origin(space: &ObjectSpace, o: ObjRef) -> Option<Node> {
    match space.heap.get(o).ok()?.origin {
        Origin::Resource { package, index } | Origin::Export { package, index } => Some((package, index)),
        _ => None,
    }
}

/// One toggle action of the load pass, before its package is mapped to a level.
#[derive(Debug, Clone)]
struct Toggled {
    package: PackageId,
    actor: String,
    desc: String,
}

/// The load pass's side of this lane (module documentation): bind the toggle op, scan each sequence, then
/// [`LoadScan::finish`].
#[derive(Default)]
pub struct LoadScan {
    toggled: Rc<RefCell<Vec<Toggled>>>,
    refs: Vec<(PackageId, String, ActorRef)>,
    sources: DetMap<Node, DetSet<Node>>,
    events: DetMap<Node, String>,
    remote_actions: Vec<(Node, String)>,
    remote_events: Vec<(Node, String)>,
    ran: DetSet<Node>,
    unread: BTreeMap<String, usize>,
}

impl LoadScan {
    /// Binds `Engine.SeqAct_Toggle` on `k`: records each target's action, then fires output 0.
    pub fn bind(&self, k: &mut Kismet) {
        let sink = Rc::clone(&self.toggled);
        k.handle(
            TOGGLE_CLASS,
            Rc::new(move |k: &mut Kismet, cx: &mut ValueCx<'_>, op: usize, input: i32| {
                let desc = k.input_desc(cx, op, input)?;
                for var in k.variables(cx, op, "Target")? {
                    let Some(Value::Object(Some(o))) = property(cx.space, var, "ObjValue")? else { continue };
                    if let Some((package, index)) = origin(cx.space, o)
                        && let Ok(actor) = cx.store.get(package).path_of(index)
                    {
                        sink.borrow_mut().push(Toggled { package, actor, desc: desc.clone() });
                    }
                }
                let _ = k.fire(cx, op, 0);
                Ok(())
            }),
        );
    }

    /// Scans `k`'s ops (module documentation): their output links, events, remote-event names, activation events,
    /// and the actors their variable links name. Call before the load pass runs `k`.
    pub fn scan(&mut self, k: &mut Kismet, cx: &mut ValueCx<'_>) {
        let package = k.package();
        let class = |cx: &mut ValueCx<'_>, path: &str| cx.code.find_class(cx.store, path).ok();
        let event_class = class(cx, "Engine.SequenceEvent");
        let remote_event = class(cx, crate::world::matinee::REMOTE_EVENT);
        let remote_action = class(cx, crate::world::matinee::REMOTE_ACTION);
        let activated = class(cx, crate::world::matinee::SEQUENCE_ACTIVATED_EVENT);
        let matinee = class(cx, MATINEE_CLASS);
        let ops: Vec<(ObjRef, i32, ow_object::reflect::ClassKey, String, String)> =
            k.ops().iter().map(|o| (o.object, o.index, o.class, o.cls.clone(), o.path.clone())).collect();
        for (pos, (object, index, cls, cls_path, path)) in ops.into_iter().enumerate() {
            let node = (package, index);
            let is_matinee = matinee.is_some_and(|c| cx.code.is_child_of(cls, c));
            let is = |c: Option<ow_object::reflect::ClassKey>| c.is_some_and(|c| cx.code.is_child_of(cls, c));
            // Output links.
            if let Ok(Some(Value::Array(outputs))) = property(cx.space, object, "OutputLinks") {
                for out in outputs.iter() {
                    let Some(Value::Array(links)) = field(cx.space, out, "Links") else { continue };
                    for link in links.iter() {
                        if let Some(Value::Object(Some(t))) = field(cx.space, link, "LinkedOp")
                            && let Some(target) = origin(cx.space, *t)
                        {
                            self.sources.entry(target).or_default().insert(node);
                        }
                    }
                }
            }
            if is(event_class) {
                self.events.insert(node, cls_path.clone());
            }
            let event_name = || match property(cx.space, object, "EventName") {
                Ok(Some(v)) => text(cx.space, &v),
                _ => None,
            };
            if is(remote_event) {
                match event_name() {
                    Some(n) => self.remote_events.push((node, n)),
                    None => *self.unread.entry("a remote event with no EventName".into()).or_default() += 1,
                }
            }
            if is(remote_action) {
                match event_name() {
                    Some(n) => self.remote_actions.push((node, n)),
                    None => *self.unread.entry("a remote-event action with no EventName".into()).or_default() += 1,
                }
            }
            if is(activated) {
                let outer = cx.store.get(package).object(index).map(|o| o.outer).unwrap_or(0);
                if outer > 0 {
                    self.sources.entry(node).or_default().insert((package, outer));
                }
            }
            // The actors its variable links name.
            let descs: Vec<String> = match property(cx.space, object, "VariableLinks") {
                Ok(Some(Value::Array(links))) => {
                    links.iter().filter_map(|l| field(cx.space, l, "LinkDesc").and_then(|d| text(cx.space, d))).collect()
                }
                _ => Vec::new(),
            };
            let mut seen = BTreeSet::new();
            for desc in descs {
                if !seen.insert(desc.to_ascii_lowercase()) {
                    continue;
                }
                let Ok(vars) = k.variables(cx, pos, &desc) else {
                    *self.unread.entry(format!("{cls_path}: variables of link {desc} did not read")).or_default() += 1;
                    continue;
                };
                for var in vars {
                    let Ok(Some(Value::Object(Some(o)))) = property(cx.space, var, "ObjValue") else { continue };
                    let Some((p, i)) = origin(cx.space, o) else { continue };
                    let Ok(actor) = cx.store.get(p).path_of(i) else { continue };
                    let toggle_track = if is_matinee && !desc.eq_ignore_ascii_case("data") {
                        group_has_toggle(k, cx, pos, &desc)
                    } else {
                        None
                    };
                    let r = ActorRef { op: node, class: cls_path.clone(), path: path.clone(), desc: desc.clone(), toggle_track };
                    self.refs.push((p, actor, r));
                }
            }
        }
    }

    /// Records the ops `k`'s load pass ran (from its trace, `"<op name> <- <input>"`). Call after the pass.
    pub fn ran(&mut self, k: &Kismet) {
        let package = k.package();
        for line in &k.trace {
            let Some((name, _)) = line.split_once(" <- ") else { continue };
            if let Some(op) = k.ops().iter().find(|o| o.name == name) {
                self.ran.insert((package, op.index));
            }
        }
    }

    /// The result, with the packages mapped to level indices.
    pub fn finish(mut self, levels: &DetMap<PackageId, u32>) -> Activation {
        let mut out = Activation::default();
        for (event, name) in &self.remote_events {
            for (action, action_name) in &self.remote_actions {
                if action.0 == event.0 && action_name.eq_ignore_ascii_case(name) {
                    self.sources.entry(*event).or_default().insert(*action);
                }
            }
        }
        for t in self.toggled.borrow().iter() {
            if let Some(&li) = levels.get(&t.package) {
                out.at_load.entry((li, t.actor.clone())).or_default().push(t.desc.clone());
            }
        }
        for (p, actor, r) in self.refs {
            if let Some(&li) = levels.get(&p) {
                out.refs.entry((li, actor)).or_default().push(r);
            }
        }
        out.sources = self.sources;
        out.events = self.events;
        out.ran = self.ran;
        for (why, n) in &self.unread {
            out.lines.push(format!("particle activation scan: {why} x{n}"));
        }
        out.lines.push(format!(
            "particle activation scan: {} SeqAct_Toggle target action(s) at load over {} actor(s); {} actor(s) named by \
             Kismet variable links; {} events; {} remote-event links",
            out.at_load.values().map(Vec::len).sum::<usize>(),
            out.at_load.len(),
            out.refs.len(),
            out.events.len(),
            self.remote_events.len()
        ));
        out
    }
}

/// Whether the Matinee op at `pos` has, in the group its link `group` names, an `InterpTrackToggle` (`None`: its
/// data does not read). The op's `Data` variable is its `InterpData`; its `InterpGroups` are read by `GroupName`.
fn group_has_toggle(k: &mut Kismet, cx: &mut ValueCx<'_>, pos: usize, group: &str) -> Option<bool> {
    let data = k.variables(cx, pos, "Data").ok()?.into_iter().next()?;
    let Ok(Some(Value::Array(groups))) = property(cx.space, data, "InterpGroups") else { return None };
    let prefix = PropertyPrefix::from_bytes(4)?;
    for g in groups.iter() {
        let Value::Object(Some(g)) = g else { continue };
        let (package, index) = origin(cx.space, *g)?;
        let g = instantiate_export(cx, package, index, prefix).ok()?.object;
        let name = property(cx.space, g, "GroupName").ok().flatten().and_then(|v| text(cx.space, &v));
        if !name.is_some_and(|n| n.eq_ignore_ascii_case(group)) {
            continue;
        }
        let Ok(Some(Value::Array(tracks))) = property(cx.space, g, "InterpTracks") else { return Some(false) };
        let pkg = cx.store.get(package);
        let toggle = tracks.iter().any(|t| {
            let Value::Object(Some(t)) = t else { return false };
            origin(cx.space, *t)
                .and_then(|(p, i)| (p == package).then_some(i))
                .and_then(|i| pkg.object(i).ok().map(|o| o.class))
                .and_then(|c| pkg.path_of(c).ok())
                .is_some_and(|c| c.ends_with("InterpTrackToggle"))
        });
        return Some(toggle);
    }
    Some(false)
}

/// One placed emitter play can turn on and off.
#[derive(Debug, Clone)]
pub struct PlayEntry {
    pub template: Arc<ParticleSystemDef>,
    pub affine: Affine,
    pub label: String,
    /// Its spawned system, if any.
    pub system: Option<usize>,
    pub active: bool,
}

/// The placed emitters by the world's actor path (`<level package>.<path in the file>`), and the world's last
/// read-back of each (module documentation).
#[derive(Debug, Default)]
pub struct PlayActivation {
    pub entries: BTreeMap<String, Vec<PlayEntry>>,
    last: BTreeMap<String, bool>,
    pub turned_on: usize,
    pub turned_off: usize,
}

impl PlayActivation {
    pub fn add(&mut self, actor: String, entry: PlayEntry) {
        self.entries.entry(actor).or_default().push(entry);
    }

    /// Applies the world's emitter flags (path, `bCurrentlyActive`) to `world` (module documentation).
    pub fn hear(&mut self, flags: &[(String, bool)], world: &mut super::sim::ParticleWorld) {
        for (path, on) in flags {
            // The first read-back stands for the load-time state; only a change from the last read-back acts.
            let last = self.last.insert(path.clone(), *on);
            if last.is_none_or(|l| l == *on) {
                continue;
            }
            let Some(entries) = self.entries.get_mut(path) else { continue };
            for e in entries.iter_mut() {
                let want = *on;
                if want == e.active {
                    continue;
                }
                e.active = want;
                match (want, e.system) {
                    (true, Some(i)) => {
                        world.activate(i);
                        self.turned_on += 1;
                    }
                    (true, None) => {
                        e.system = Some(world.spawn(&e.template, e.affine, &e.label));
                        self.turned_on += 1;
                    }
                    (false, Some(i)) => {
                        world.deactivate(i);
                        self.turned_off += 1;
                    }
                    (false, None) => {}
                }
            }
        }
    }
}

/// Reads the world's `Engine.Emitter` actors' `bCurrentlyActive` after a tick (module documentation).
#[derive(Default)]
pub struct EmitterReader {
    list: Option<Vec<(ObjRef, String)>>,
}

impl EmitterReader {
    pub fn read(&mut self, vm: &ow_vm::api::Vm) -> Vec<(String, bool)> {
        if self.list.is_none() {
            let mut list = Vec::new();
            if let Ok(actors) = ow_world::actors::actors_of(vm)
                && let Ok(actors) = actors.try_borrow()
            {
                for &o in actors.list() {
                    if ow_attr::eval::class_path(&vm.space, o) == EMITTER_CLASS
                        && let Some((package, index)) = origin(&vm.space, o)
                    {
                        let pkg = vm.defs.packages().get(package);
                        if let Ok(p) = pkg.path_of(index) {
                            list.push((o, format!("{}.{p}", pkg.name)));
                        }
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
            let Some(p) = space.prop(object.class, "bCurrentlyActive") else { continue };
            let on = matches!(space.read(*o, ow_object::ids::PropAddr::scalar(p)), Ok(Value::Bool(true)));
            out.push((path.clone(), on));
        }
        out
    }
}

/// Lane V4-MAPFX: the colour texture of a particle material that names none (module documentation of `render`,
/// "Look"), from package evidence. Each rule is a reading of a stripped graph: UNVERIFIED, counted by its label.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnnamedPick {
    /// The graph's only texture parameter (any name, not an opacity name), its default texture.
    SoleParameter(String),
    /// The cooked list's texture whose name carries the emitter's SubUV grid (`2X2` for a 2 by 2 grid).
    CookedGrid(String),
    /// The cooked list's first `_Dif` texture that is not a SubUV sheet (the emitter has no SubUV grid), or the
    /// first `_Dif` at all.
    CookedFirstDif(String),
    /// No texture in the chain or the cooked list, and only parameter expressions survive: the graph computes the
    /// shape (`Math_Based_Spark`, `_Procedural`). Drawn untextured with the round falloff ([`needs_falloff`]), a host
    /// stand-in.
    Procedural,
}

impl UnnamedPick {
    pub fn texture(&self) -> Option<&str> {
        match self {
            UnnamedPick::SoleParameter(t) | UnnamedPick::CookedGrid(t) | UnnamedPick::CookedFirstDif(t) => Some(t),
            UnnamedPick::Procedural => None,
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            UnnamedPick::SoleParameter(_) => "sole texture parameter (V4-MAPFX, UNVERIFIED)",
            UnnamedPick::CookedGrid(_) => "cooked texture named for the emitter's SubUV grid (V4-MAPFX, UNVERIFIED)",
            UnnamedPick::CookedFirstDif(_) => "first cooked _Dif (V4-MAPFX, UNVERIFIED)",
            UnnamedPick::Procedural => "no texture, round falloff stand-in (V4-MAPFX, UNVERIFIED)",
        }
    }
}

fn is_stub(path: &str) -> bool {
    path.to_ascii_lowercase().contains("common_textures.stub.")
}

/// The `NxM` grid a texture's name carries (`SubUV_2X2_...` gives (2, 2)), from its last path segment.
pub fn name_grid(path: &str) -> Option<(u32, u32)> {
    let name = path.rsplit('.').next().unwrap_or(path).to_ascii_lowercase();
    for part in name.split('_') {
        if let Some((h, v)) = part.split_once('x')
            && let (Ok(h), Ok(v)) = (h.parse::<u32>(), v.parse::<u32>())
            && h > 0
            && v > 0
        {
            return Some((h, v));
        }
    }
    None
}

fn is_sheet(path: &str) -> bool {
    path.to_ascii_lowercase().contains("subuv") || name_grid(path).is_some_and(|(h, v)| h * v > 1)
}

/// Picks the colour texture of a material with no named one: `parameters` are the chain's (parameter name, texture
/// path) pairs, `cooked` the base's cooked texture list in order, `expressions` the classes of its surviving
/// expressions, `grid` the SubUV grid of an emitter that draws it. Rules in order: the sole texture parameter; the
/// cooked `_Dif` named for the grid; the first cooked `_Dif` that is not a sheet (no grid) or the first `_Dif`;
/// with no texture anywhere and only parameter expressions, the procedural stand-in. `None`: no rule applies.
pub fn pick_unnamed(
    parameters: &[(String, String)],
    cooked: &[String],
    expressions: &[String],
    grid: Option<(u32, u32)>,
) -> Option<UnnamedPick> {
    let opacity = super::render::OPACITY_PARAMETERS;
    let mut named: Vec<&str> = parameters
        .iter()
        .filter(|(p, t)| !p.is_empty() && !is_stub(t) && !opacity.contains(&p.to_ascii_lowercase().as_str()))
        .map(|(_, t)| t.as_str())
        .collect();
    named.sort_unstable();
    named.dedup();
    if let [only] = named.as_slice() {
        return Some(UnnamedPick::SoleParameter((*only).to_string()));
    }
    let difs: Vec<&String> = cooked
        .iter()
        .filter(|t| !is_stub(t) && crate::material::is_diffuse_name(t) && !crate::material::is_auxiliary_name(t))
        .collect();
    match grid.filter(|(h, v)| h * v > 1) {
        Some(g) => {
            if let Some(t) = difs.iter().find(|t| name_grid(t) == Some(g)) {
                return Some(UnnamedPick::CookedGrid((*t).clone()));
            }
        }
        None => {
            if let Some(t) = difs.iter().find(|t| !is_sheet(t)) {
                return Some(UnnamedPick::CookedFirstDif((*t).clone()));
            }
        }
    }
    if let Some(t) = difs.first() {
        return Some(UnnamedPick::CookedFirstDif((*t).clone()));
    }
    let only_parameters = expressions.iter().all(|c| c.contains("Parameter"));
    if cooked.iter().all(|t| is_stub(t)) && parameters.iter().all(|(_, t)| is_stub(t)) && only_parameters {
        return Some(UnnamedPick::Procedural);
    }
    None
}

/// Whether an unnamed pick's look takes the round falloff (`render::Look::falloff`): no texture at all, or a texture
/// named as a tiling sheet (`Tiling_`) with no alpha channel, which has no edge of its own: the stripped graph masks
/// it with something not read here (name-based, UNVERIFIED).
pub fn needs_falloff(texture: Option<&str>, has_alpha: bool) -> bool {
    match texture {
        None => true,
        Some(t) => !has_alpha && t.rsplit('.').next().unwrap_or(t).to_ascii_lowercase().contains("tiling"),
    }
}
