//! Lane R12-POPULATION: the population driver on the world thread (module notes in [`crate::population`]).
//!
//! [`start`] runs once, after the world's begin play and before the load summary: it registers the [`Population`]
//! service, finds the opportunities in the world's actor list, spawns every enabled point's actor and plans the dens'
//! spawns (each planned spawn's candidate is drawn now, so the summary can list its archetype for the drawer). [`tick`]
//! runs after each world tick and spawns the dens' planned actors by the den gate.

use ow_core::OrderedMap;
use ow_object::ids::{ObjRef, PropAddr};
use ow_object::value::Value;
use ow_vm::api::Vm;

use super::{LABEL_PREFIX, PopulatedObject, kind_of, set_label};

/// The opportunity base class and its two spawning kinds.
pub const OPPORTUNITY_CLASS: &str = "GearboxFramework.PopulationOpportunity";
pub const POINT_CLASS: &str = "GearboxFramework.PopulationOpportunityPoint";
pub const DEN_CLASS: &str = "WillowGame.PopulationOpportunityDen";
/// The interactive object class (spawned objects of this class are drawn by [`super::draw`]).
pub const INTERACTIVE_CLASS: &str = "WillowGame.WillowInteractiveObject";

/// `DenHeight`'s class default as the note gives it (NATIVE_BEHAVIOR_POPULATION.md E3), used where the den's own
/// property does not read.
pub const DEN_HEIGHT_DEFAULT: f64 = 1024.0;
/// The most planned den spawns the summary lists for the drawer (a host limit for memory: each is a loaded pawn look);
/// the dens nearest the player's start are planned first. `OW_POPULATION_PAWNS` overrides it.
pub const PLANNED_PAWNS_DEFAULT: usize = 24;
/// The env input that moves the planning anchor (the play mode's own test input for the player's start).
pub const SPAWN_AT_ENV: &str = "OW_SPAWN_AT";

/// One candidate of a population definition: its factory and weight (E3's product).
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    pub factory: ObjRef,
    pub factory_class: String,
    pub weight: f64,
    /// The pawn archetype a balanced AI pawn factory names (its balance's `AIPawnArchetype`), as an object path.
    pub archetype: Option<String>,
    /// What it makes, by the census's words.
    pub kind: &'static str,
    /// The target's path (definition, balance or archetype), for the report.
    pub target: String,
}

/// A planned den spawn.
#[derive(Debug, Clone)]
pub struct Slot {
    pub candidate: Candidate,
    pub label: String,
    pub actor: Option<ObjRef>,
}

/// One opportunity of the world.
#[derive(Debug, Clone)]
pub struct Opportunity {
    pub actor: ObjRef,
    pub path: String,
    pub class: String,
    pub den: bool,
    pub candidates: Vec<Candidate>,
    pub slots: Vec<Slot>,
    pub next_slot: usize,
    pub point_cursor: usize,
    pub next_spawn_time: f64,
    pub total: u32,
    /// Why the den last waited (counted when it changes).
    pub waiting: Option<&'static str>,
}

/// The population's state and report (a VM service).
#[derive(Debug, Default)]
pub struct Population {
    pub opportunities: Vec<Opportunity>,
    /// The master object the factories' script is given (a `WillowPopulationMaster` made by the host).
    pub master: Option<ObjRef>,
    /// Counts by key: placed, spawned, drawn input, skipped by reason, stand-ins taken.
    pub counts: OrderedMap<String, usize>,
    /// Lines not yet reported.
    pub lines: Vec<String>,
    /// The actor the master's spawn made during the current factory call.
    pub last_spawned: Option<ObjRef>,
    /// The spawned interactive objects, in spawn order, with the census kind of what spawned them.
    pub objects: Vec<(ObjRef, String, &'static str)>,
}

impl Population {
    pub fn count(&mut self, key: impl Into<String>) {
        let key = key.into();
        let n = self.counts.get(&key).copied().unwrap_or(0);
        self.counts.insert(key, n + 1);
    }

    /// The report's lines (counts, then the lines kept).
    pub fn report(&self) -> Vec<String> {
        let mut out: Vec<String> = self.counts.iter().map(|(k, n)| format!("population {k}: {n}")).collect();
        out.extend(self.lines.iter().cloned());
        out
    }
}

/// Counts `key` in the population service, if there is one.
pub fn count(vm: &Vm, key: impl Into<String>) {
    if let Some(p) = vm.service::<Population>()
        && let Ok(mut p) = p.try_borrow_mut()
    {
        p.count(key);
    }
}

// ------------------------------------------------------------------------------------------------- reading helpers

pub(crate) fn read(vm: &Vm, o: ObjRef, n: &str) -> Option<Value> {
    let c = vm.space.heap.get(o).ok()?.class;
    let p = vm.space.prop(c, n)?;
    vm.space.read(o, PropAddr::scalar(p)).ok().cloned()
}

pub(crate) fn write(vm: &mut Vm, o: ObjRef, n: &str, v: Value) -> bool {
    let Ok(c) = vm.space.heap.get(o).map(|x| x.class) else { return false };
    let Some(p) = vm.space.prop(c, n) else { return false };
    vm.space.write(o, PropAddr::scalar(p), v).is_ok()
}

/// Property `n` of `o` as an object, loaded.
pub(crate) fn object(vm: &mut Vm, o: ObjRef, n: &str) -> Option<ObjRef> {
    let r = match read(vm, o, n)? {
        Value::Object(Some(r)) | Value::Interface(Some(r)) => r,
        _ => return None,
    };
    loaded(vm, r);
    Some(r)
}

pub(crate) fn loaded(vm: &mut Vm, r: ObjRef) {
    if vm.defs.is_unloaded(&vm.space, r) {
        let _ = vm.defs.ensure_loaded(&mut vm.space, r);
        let log = vm.defs.take_log();
        vm.log.extend(log);
    }
}

pub(crate) fn number_of(v: &Value) -> Option<f64> {
    match v {
        Value::Float(x) => Some(f64::from(*x)),
        Value::Int(x) => Some(f64::from(*x)),
        Value::Byte(x) => Some(f64::from(*x)),
        _ => None,
    }
}

pub(crate) fn number(vm: &Vm, o: ObjRef, n: &str) -> Option<f64> {
    number_of(&read(vm, o, n)?)
}

fn flag(vm: &Vm, o: ObjRef, n: &str) -> Option<bool> {
    match read(vm, o, n)? {
        Value::Bool(b) => Some(b),
        _ => None,
    }
}

fn field(vm: &Vm, v: &Value, n: &str) -> Option<Value> {
    crate::world::damage::struct_field(&vm.space, v, n)
}

pub(crate) fn path_of(vm: &Vm, o: ObjRef) -> String {
    vm.defs
        .handle_path(o)
        .or_else(|| ow_vm::path_name::path_name(vm, o).ok())
        .unwrap_or_else(|| format!("@{}", o.index()))
}

pub(crate) fn class_path(vm: &Vm, o: ObjRef) -> String {
    ow_attr::eval::class_path(&vm.space, o)
}

fn is_a(vm: &mut Vm, o: ObjRef, class: &str) -> bool {
    let Ok(base) = vm.find_class(class) else { return false };
    vm.space.heap.get(o).is_ok_and(|x| vm.space.classes.is_child_of(x.class, base))
}

/// An `AttributeInitializationData`'s constant part (`BaseValueConstant` times `BaseValueScaleConstant`), and whether
/// it names an attribute or an initialization definition this reading does not evaluate.
pub fn constant_of(vm: &Vm, v: &Value) -> (f64, bool) {
    let c = field(vm, v, "BaseValueConstant").and_then(|x| number_of(&x)).unwrap_or(0.0);
    let s = field(vm, v, "BaseValueScaleConstant").and_then(|x| number_of(&x)).unwrap_or(1.0);
    let named = |n: &str| matches!(field(vm, v, n), Some(Value::Object(Some(_))));
    (c * s, named("BaseValueAttribute") || named("InitializationDefinition"))
}

// ------------------------------------------------------------------------------------------------- candidates

/// The candidates of population definition `pop` (E3's weights; entries whose weight is not above 0 are dropped and
/// counted).
pub fn candidates(vm: &mut Vm, pop: ObjRef) -> Vec<Candidate> {
    loaded(vm, pop);
    let entries: Vec<Value> = match read(vm, pop, "ActorArchetypeList") {
        Some(Value::Array(items)) => items.iter().cloned().collect(),
        _ => {
            count(vm, "skipped: a population definition with no ActorArchetypeList");
            return Vec::new();
        }
    };
    let mut out = Vec::new();
    for e in entries {
        let Some(Value::Object(Some(factory))) = field(vm, &e, "SpawnFactory") else {
            count(vm, "skipped: an entry with no SpawnFactory");
            continue;
        };
        loaded(vm, factory);
        let (weight, named) = field(vm, &e, "Probability").map_or((1.0, false), |p| constant_of(vm, &p));
        if named {
            count(vm, "stand-in: an entry weight that names an attribute (its constant part taken, UNVERIFIED)");
        }
        let factory_class = class_path(vm, factory);
        // E3: a balanced AI pawn factory's game-stage probability is its balance's modifier, always 1.0; with no
        // balance definition it is 0. Other factory classes: 1.0 (not read, UNVERIFIED).
        let mut archetype = None;
        let mut target = String::new();
        let mut factor = 1.0;
        if let Some(balance) = object(vm, factory, "PawnBalanceDefinition") {
            target = path_of(vm, balance);
            archetype = object(vm, balance, "AIPawnArchetype").map(|a| path_of(vm, a));
            if let Some(a) = &archetype {
                target = a.clone();
            }
        } else if read(vm, factory, "PawnBalanceDefinition").is_some() {
            factor = 0.0;
        }
        if let Some(d) = object(vm, factory, "ObjectDefinition") {
            target = path_of(vm, d);
        } else if let Some(b) = object(vm, factory, "ObjectBalanceDefinition") {
            target = object(vm, b, "DefaultInteractiveObject").map_or_else(|| path_of(vm, b), |d| path_of(vm, d));
        }
        let weight = weight * factor;
        if weight <= 0.0 {
            count(vm, "skipped: a candidate whose weight is not above 0");
            continue;
        }
        let kind = kind_of(&factory_class, &target);
        out.push(Candidate { factory, factory_class, weight, archetype, kind, target });
    }
    out
}

/// The point's pick (host stand-in): the highest weight, the first on a tie.
pub fn highest(cands: &[Candidate]) -> Option<usize> {
    let mut best: Option<usize> = None;
    for (i, c) in cands.iter().enumerate() {
        if best.is_none_or(|b| c.weight > cands[b].weight) {
            best = Some(i);
        }
    }
    best
}

/// The den's draw (host choice: the weights by a seeded stream): the index whose cumulative weight passes `u` times
/// the total, `u` in `[0, 1)`.
pub fn weighted(weights: &[f64], u: f64) -> Option<usize> {
    let total: f64 = weights.iter().filter(|w| **w > 0.0).sum();
    if total <= 0.0 {
        return None;
    }
    let mut acc = 0.0;
    let target = u * total;
    for (i, w) in weights.iter().enumerate() {
        if *w <= 0.0 {
            continue;
        }
        acc += w;
        if target < acc {
            return Some(i);
        }
    }
    weights.iter().rposition(|w| *w > 0.0)
}

/// A host stream for the den draw: `u` in `[0, 1)` from a seed (splitmix64; a host choice, not the game's stream).
pub fn host_unit(seed: u64) -> f64 {
    let mut z = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    #[allow(clippy::cast_precision_loss)]
    let u = (z >> 11) as f64 / (1u64 << 53) as f64;
    u
}

// ------------------------------------------------------------------------------------------------- the den gate

/// What the den gate reads (NATIVE_BEHAVIOR_POPULATION.md E3), as plain values.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DenGate {
    pub enabled: bool,
    pub den: [f64; 3],
    pub spawn_radius: f64,
    pub den_height: f64,
    pub now: f64,
    pub next_spawn_time: f64,
    pub active: u32,
    pub max_active: u32,
    pub total: u32,
    /// 0 is unlimited.
    pub max_total: u32,
}

/// Whether the den may spawn now with the player's pawn at `player` (`None`: no pawn), or why not.
pub fn den_gate(g: &DenGate, player: Option<[f64; 3]>) -> Result<(), &'static str> {
    if !g.enabled {
        return Err("den disabled");
    }
    let Some(p) = player else { return Err("no player pawn") };
    let (dx, dy) = (p[0] - g.den[0], p[1] - g.den[1]);
    if dx * dx + dy * dy > g.spawn_radius * g.spawn_radius || (p[2] - g.den[2]).abs() > g.den_height {
        return Err("no player within the den's range");
    }
    if g.now <= g.next_spawn_time {
        return Err("before NextSpawnTime");
    }
    if g.active >= g.max_active {
        return Err("MaxActiveActors alive");
    }
    if g.max_total > 0 && g.total >= g.max_total {
        return Err("MaxTotalActors reached");
    }
    Ok(())
}

// ------------------------------------------------------------------------------------------------- start

fn anchor(vm: &mut Vm, actors: &[ObjRef]) -> Option<[f64; 3]> {
    if let Ok(at) = std::env::var(SPAWN_AT_ENV) {
        let v: Vec<f64> = at.split(',').filter_map(|x| x.trim().parse().ok()).collect();
        if v.len() == 3 {
            return Some([v[0], v[1], v[2]]);
        }
    }
    for &a in actors {
        if is_a(vm, a, "Engine.PlayerStart") {
            return read(vm, a, "Location").and_then(|l| ow_world::fork_pose::vector(&l));
        }
    }
    None
}

fn planned_cap() -> usize {
    std::env::var("OW_POPULATION_PAWNS").ok().and_then(|v| v.parse().ok()).unwrap_or(PLANNED_PAWNS_DEFAULT)
}

/// The opportunity's game stage (module notes): the region's, clamped to the opportunity's range; else its minimum.
fn game_stage(vm: &mut Vm, opp: ObjRef) -> i32 {
    #[allow(clippy::cast_possible_truncation)]
    let min = number(vm, opp, "MinimumGameStageForRegion").map(|x| x as i32);
    #[allow(clippy::cast_possible_truncation)]
    let max = number(vm, opp, "MaximumGameStageForRegion").map(|x| x as i32);
    let region = object(vm, opp, "GameStageRegion");
    let mut stage = None;
    if let Some(r) = region {
        let class = vm.space.heap.get(r).map(|x| x.class);
        if let Ok(class) = class
            && let Ok(Some(f)) = vm.find_method(class, "GetRegionGameStage", None)
        {
            let zeros: Vec<Value> = vm
                .function(f)
                .map(|d| d.params.iter().map(|p| vm.space.classes.zero_value(&p.kind)).collect())
                .unwrap_or_default();
            match vm.call(f, Some(r), zeros) {
                Ok(res) => stage = res.outs.first().and_then(number_of),
                Err(_) => count(vm, "stand-in: GetRegionGameStage stopped, the opportunity's minimum taken"),
            }
        }
    }
    #[allow(clippy::cast_possible_truncation)]
    let mut s = stage.map(|x| x as i32).or(min).unwrap_or(1);
    if let (Some(lo), Some(hi)) = (min, max)
        && lo > 0
        && hi >= lo
    {
        s = s.clamp(lo, hi);
    }
    s.max(1)
}

fn master(vm: &mut Vm) -> Option<ObjRef> {
    if let Some(m) = vm.service::<Population>().and_then(|p| p.borrow().master) {
        return Some(m);
    }
    let class = vm.find_class("WillowGame.WillowPopulationMaster").or_else(|_| vm.find_class("GearboxFramework.PopulationMaster")).ok()?;
    let m = ow_vm::interp::instantiate_from_defaults(vm, class).ok()?;
    if let Some(p) = vm.service::<Population>() {
        p.borrow_mut().master = Some(m);
    }
    Some(m)
}

/// Starts the population (module notes): returns the report lines.
pub fn start(vm: &mut Vm) -> Vec<String> {
    if vm.service::<Population>().is_none() && vm.add_service(Population::default()).is_err() {
        return vec!["population: the service did not register".into()];
    }
    let Ok(base) = vm.find_class(OPPORTUNITY_CLASS) else {
        return vec![format!("population: no {OPPORTUNITY_CLASS} class")];
    };
    // Lane R14-LOOT: the pickups a chest's loot or a death drop spawns need the play world's pickup set-up a drop
    // gets (lane R11-INVENTORY's harness inputs, `crate::inventory::natives_r11::pickup_world_setup`), made here, after
    // begin play (the globals definition exists by now) and before any spawned object is used. It runs once.
    for line in crate::inventory::natives_r11::pickup_world_setup(vm) {
        count(vm, format!("R14-LOOT {line}"));
    }
    let actors: Vec<ObjRef> = match ow_world::actors::actors_of(vm) {
        Ok(a) => a.try_borrow().map(|a| a.list().to_vec()).unwrap_or_default(),
        Err(_) => return vec!["population: no actor list".into()],
    };
    let mut opps = Vec::new();
    for &a in &actors {
        let Ok(x) = vm.space.heap.get(a) else { continue };
        if x.destroyed || !vm.space.classes.is_child_of(x.class, base) {
            continue;
        }
        let class = class_path(vm, a);
        let den = is_a(vm, a, DEN_CLASS);
        let point = is_a(vm, a, POINT_CLASS);
        count(vm, format!("placed {}", class.rsplit('.').next().unwrap_or(&class)));
        if !den && !point {
            count(vm, "skipped: an opportunity that is neither a point nor a den (an encounter)");
            continue;
        }
        let path = crate::world::damage::actor_path(vm, a).unwrap_or_default();
        let candidates = match object(vm, a, "PopulationDef") {
            Some(pop) => candidates(vm, pop),
            None => {
                count(vm, "skipped: no PopulationDef");
                continue;
            }
        };
        if candidates.is_empty() {
            count(vm, "skipped: no candidate");
            continue;
        }
        opps.push(Opportunity { actor: a, path, class, den, candidates, slots: Vec::new(), next_slot: 0, point_cursor: 0, next_spawn_time: 0.0, total: 0, waiting: None });
    }
    if let Some(p) = vm.service::<Population>() {
        p.borrow_mut().opportunities = opps.clone();
    }
    // Points: one spawn each, now (host stand-in for the point's native DoSpawning).
    for (i, o) in opps.iter().enumerate() {
        if o.den {
            continue;
        }
        if !flag(vm, o.actor, "IsEnabled").unwrap_or(true) {
            count(vm, "skipped: point disabled (IsEnabled false)");
            continue;
        }
        let Some(c) = highest(&o.candidates).map(|k| o.candidates[k].clone()) else { continue };
        let label = format!("{LABEL_PREFIX}.{}", o.path);
        let _ = spawn(vm, i, o.actor, &c, label);
    }
    // Dens: plan their spawns, nearest the anchor first, up to the cap.
    let at = anchor(vm, &actors);
    let mut order: Vec<(f64, usize)> = opps
        .iter()
        .enumerate()
        .filter(|(_, o)| o.den)
        .map(|(i, o)| {
            let d = read(vm, o.actor, "Location").and_then(|l| ow_world::fork_pose::vector(&l)).zip(at).map_or(f64::MAX, |(l, a)| {
                (l[0] - a[0]).powi(2) + (l[1] - a[1]).powi(2) + (l[2] - a[2]).powi(2)
            });
            (d, i)
        })
        .collect();
    order.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let cap = planned_cap();
    let mut planned = 0usize;
    for (_, i) in order {
        let o = &opps[i];
        let max_active = number(vm, o.actor, "MaxActiveActorsIsNormal").unwrap_or(1.0).max(0.0);
        let max_total = read(vm, o.actor, "MaxTotalActorsFormula").map_or(0.0, |v| constant_of(vm, &v).0).max(0.0);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let mut n = max_active as usize;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        if max_total > 0.0 {
            n = n.min(max_total as usize);
        }
        let weights: Vec<f64> = o.candidates.iter().map(|c| c.weight).collect();
        let mut slots = Vec::new();
        for k in 0..n {
            if planned >= cap {
                count(vm, "skipped: a den spawn past the host's planning cap (OW_POPULATION_PAWNS)");
                continue;
            }
            let u = host_unit(((i as u64) << 16) ^ k as u64);
            let Some(ci) = weighted(&weights, u) else { continue };
            let c = o.candidates[ci].clone();
            if c.archetype.is_none() {
                count(vm, format!("skipped: a den candidate that is not a balanced AI pawn ({})", c.factory_class.rsplit('.').next().unwrap_or("")));
                continue;
            }
            slots.push(Slot { label: format!("{LABEL_PREFIX}.{}#{k}", o.path), candidate: c, actor: None });
            planned += 1;
            count(vm, "den spawns planned");
        }
        if let Some(p) = vm.service::<Population>() {
            p.borrow_mut().opportunities[i].slots = slots;
        }
    }
    vm.service::<Population>().map(|p| p.borrow().report()).unwrap_or_default()
}

/// Runs factory `c`'s `CreatePopulationActor` for opportunity `index` at `point` (the opportunity itself for a point,
/// a spawn point for a den); the spawned actor, labelled `label`, or the reason none came.
fn spawn(vm: &mut Vm, index: usize, point: ObjRef, c: &Candidate, label: String) -> Result<ObjRef, String> {
    let opp = vm.service::<Population>().and_then(|p| p.borrow().opportunities.get(index).map(|o| o.actor)).ok_or("no opportunity")?;
    let Some(m) = master(vm) else {
        count(vm, "skipped: no population master object");
        return Err("no master".into());
    };
    let stage = game_stage(vm, opp);
    let location = read(vm, point, "Location").ok_or("the spawn point has no Location")?;
    let rotation = read(vm, point, "Rotation").ok_or("the spawn point has no Rotation")?;
    let class = vm.space.heap.get(c.factory).map_err(|e| e.to_string())?.class;
    let Ok(Some(f)) = vm.find_method(class, "CreatePopulationActor", None) else {
        count(vm, "skipped: the factory has no CreatePopulationActor");
        return Err("no CreatePopulationActor".into());
    };
    let params: Vec<(String, ow_object::layout::PropKind)> = vm
        .function(f)
        .map(|d| d.params.iter().map(|p| (vm.space.names.text(p.name).into_owned(), p.kind.clone())).collect())
        .unwrap_or_default();
    let args: Vec<Value> = params
        .iter()
        .map(|(n, k)| match n.as_str() {
            "Master" => Value::Object(Some(m)),
            "Opportunity" => Value::Object(Some(opp)),
            "SpawnLocationContextObject" => Value::Object(Some(point)),
            "SpawnLocation" => location.clone(),
            "SpawnRotation" => rotation.clone(),
            "GameStage" => Value::Int(stage),
            "AwesomeLevel" => Value::Int(0),
            _ => vm.space.classes.zero_value(k),
        })
        .collect();
    if let Some(p) = vm.service::<Population>() {
        p.borrow_mut().last_spawned = None;
    }
    let short = c.factory_class.rsplit('.').next().unwrap_or("").to_string();
    let result = vm.call(f, Some(c.factory), args);
    let made = vm.service::<Population>().and_then(|p| p.borrow_mut().last_spawned.take());
    let returned = match &result {
        Ok(r) => match r.ret {
            Value::Object(Some(a)) => Some(a),
            _ => None,
        },
        Err(_) => None,
    };
    let actor = returned.or(made);
    if let Err(e) = &result {
        let text: String = e.to_string().lines().next().unwrap_or_default().chars().take(150).collect();
        count(vm, format!("factory script stopped ({short}): {text}"));
        if actor.is_some() {
            count(vm, "spawned with its factory script stopped after the spawn");
        }
    }
    let Some(actor) = actor else {
        count(vm, format!("skipped: the factory made no actor ({short}, {})", c.kind));
        return Err("no actor".into());
    };
    set_label(actor, label.clone());
    count(vm, format!("spawned {} ({short})", c.kind));
    if is_a(vm, actor, crate::world::PAWN_CLASS) {
        settle_pawn(vm, actor, c, stage);
    } else if is_a(vm, actor, INTERACTIVE_CLASS) {
        settle_trigger(vm, actor);
        if let Some(p) = vm.service::<Population>() {
            p.borrow_mut().objects.push((actor, label, c.kind));
        }
    }
    if let Some(p) = vm.service::<Population>()
        && let Some(o) = p.borrow_mut().opportunities.get_mut(index)
    {
        o.total += 1;
    }
    Ok(actor)
}

/// R7-ENEMY's settle of a possessed pawn ([`crate::population`] module notes), at level `stage` (a host reading).
fn settle_pawn(vm: &mut Vm, pawn: ObjRef, c: &Candidate, stage: i32) {
    if let Some(a) = c.archetype.as_deref().and_then(|p| ow_core::ObjectPath::parse(p).ok()) {
        let found = vm.defs.find(&mut vm.space, &a);
        vm.log.extend(vm.defs.take_log());
        if let Ok(Some(arch)) = found {
            if let Ok(h) = vm.space.heap.get_mut(pawn) {
                h.archetype = Some(arch);
            }
            let _ = ow_combat::hit::record_archetype(vm, pawn, arch);
        }
    }
    // The combat state's world is the world's own WorldInfo, deaths on (as R7-ENEMY's test enemy).
    let world_info = ow_world::actors::actors_of(vm).ok().and_then(|a| a.try_borrow().ok()?.world_info());
    if let Some(wi) = world_info {
        let _ = ow_combat::hit::with_state(vm, |s| {
            if s.world.is_none() {
                s.world = Some(wi);
            }
        });
        let _ = ow_combat::death::enable_deaths(vm);
    }
    match ow_combat::hit::settle_possessed(vm, pawn, stage, stage) {
        Ok(_) => count(vm, "pawn settled (R7-ENEMY's settle_possessed)"),
        Err(e) => {
            let text: String = e.to_string().lines().next().unwrap_or_default().chars().take(120).collect();
            count(vm, format!("pawn settle stopped: {text}"));
        }
    }
}

// ------------------------------------------------------------------------------------------------- tick

fn player_location(vm: &Vm) -> Option<[f64; 3]> {
    let pc = vm.service::<ow_world::actors::Actors>()?.try_borrow().ok()?.local_players().first().copied()?;
    let pawn = match read(vm, pc, "Pawn")? {
        Value::Object(Some(p)) => p,
        _ => return None,
    };
    ow_world::fork_pose::vector(&read(vm, pawn, "Location")?)
}

fn alive(vm: &Vm, o: ObjRef) -> bool {
    !ow_world::actors::is_destroyed(&vm.space, o).unwrap_or(true)
        && read(vm, o, "Health").and_then(|h| number_of(&h)).is_none_or(|h| h > 0.0)
}

/// One master tick (module notes): each den with a planned spawn left may spawn one actor.
pub fn tick(vm: &mut Vm) {
    let Some(cell) = vm.service::<Population>() else { return };
    let n = cell.borrow().opportunities.len();
    let now = ow_world::actors::actors_of(vm)
        .ok()
        .and_then(|a| a.try_borrow().ok()?.world_info())
        .and_then(|wi| number(vm, wi, "TimeSeconds"))
        .unwrap_or(0.0);
    let player = player_location(vm);
    for i in 0..n {
        let (den, actor, next_slot, slots, next_time, total, alive_n) = {
            let p = cell.borrow();
            let o = &p.opportunities[i];
            let alive_n = o.slots.iter().filter_map(|s| s.actor).filter(|&a| alive(vm, a)).count();
            (o.den, o.actor, o.next_slot, o.slots.len(), o.next_spawn_time, o.total, alive_n)
        };
        if !den || next_slot >= slots {
            continue;
        }
        let at = read(vm, actor, "Location").and_then(|l| ow_world::fork_pose::vector(&l)).unwrap_or([0.0; 3]);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let gate = DenGate {
            enabled: flag(vm, actor, "IsEnabled").unwrap_or(true),
            den: at,
            spawn_radius: number(vm, actor, "SpawnRadius").unwrap_or(0.0),
            den_height: number(vm, actor, "DenHeight").unwrap_or(DEN_HEIGHT_DEFAULT),
            now,
            next_spawn_time: next_time,
            active: alive_n as u32,
            max_active: number(vm, actor, "MaxActiveActorsIsNormal").unwrap_or(1.0).max(0.0) as u32,
            total,
            max_total: read(vm, actor, "MaxTotalActorsFormula").map_or(0.0, |v| constant_of(vm, &v).0).max(0.0) as u32,
        };
        if let Err(why) = den_gate(&gate, player) {
            let changed = cell.borrow().opportunities[i].waiting != Some(why);
            if changed {
                cell.borrow_mut().opportunities[i].waiting = Some(why);
                count(vm, format!("den waits: {why}"));
            }
            continue;
        }
        cell.borrow_mut().opportunities[i].waiting = None;
        // The spawn point: the den's SpawnPoints in turn (host choice), else the den itself.
        let points: Vec<ObjRef> = match read(vm, actor, "SpawnPoints") {
            Some(Value::Array(items)) => items.iter().filter_map(|v| if let Value::Object(Some(o)) = v { Some(*o) } else { None }).collect(),
            _ => Vec::new(),
        };
        let cursor = cell.borrow().opportunities[i].point_cursor;
        let point = if points.is_empty() {
            count(vm, "stand-in: a den with no SpawnPoints spawns at its own location");
            actor
        } else {
            points[cursor % points.len()]
        };
        let slot = cell.borrow().opportunities[i].slots[next_slot].clone();
        {
            let mut p = cell.borrow_mut();
            let o = &mut p.opportunities[i];
            o.next_slot += 1;
            o.point_cursor += 1;
        }
        let made = spawn(vm, i, point, &slot.candidate, slot.label.clone());
        let delay = number(vm, actor, "RespawnDelay").unwrap_or(0.0);
        let mut p = cell.borrow_mut();
        let o = &mut p.opportunities[i];
        if delay > 0.0 {
            o.next_spawn_time = now + delay;
        }
        if let Ok(a) = made {
            o.slots[next_slot].actor = Some(a);
            let line = format!("population: den {} spawned {} as {}", o.path, slot.candidate.target, slot.label);
            p.lines.push(line);
        }
    }
}

/// Takes the lines not yet reported.
pub fn take_lines(vm: &Vm) -> Vec<String> {
    vm.service::<Population>().map(|p| std::mem::take(&mut p.borrow_mut().lines)).unwrap_or_default()
}

/// The report (counts and kept lines), without taking.
pub fn report(vm: &Vm) -> Vec<String> {
    vm.service::<Population>().map(|p| p.borrow().report()).unwrap_or_default()
}

/// The planned den spawns not made yet, as world pawns far below the map (for the drawer, as R7-ENEMY's placeholder).
pub fn placeholders(vm: &Vm) -> Vec<crate::world::PawnActor> {
    let Some(p) = vm.service::<Population>() else { return Vec::new() };
    let p = p.borrow();
    p.opportunities
        .iter()
        .flat_map(|o| o.slots.iter())
        .filter(|s| s.actor.is_none())
        .map(|s| crate::world::PawnActor {
            path: s.label.clone(),
            class: "WillowGame.WillowAIPawn".to_string(),
            archetype: s.candidate.archetype.clone(),
            location: [0.0, 0.0, -1.0e6],
            rotation: ow_core::units::Rotator::new(0, 0, 0),
            vitals: crate::world::damage::PawnVitals::default(),
            matinee_anim: None, hidden: false,
        })
        .collect()
}

/// The spawned interactive objects as plain data for the drawer.
pub fn populated(vm: &mut Vm) -> Vec<PopulatedObject> {
    let objects: Vec<(ObjRef, String, &'static str)> = vm.service::<Population>().map(|p| p.borrow().objects.clone()).unwrap_or_default();
    let skel = vm.find_class("Engine.SkeletalMeshComponent").ok();
    let stat = vm.find_class("Engine.StaticMeshComponent").ok();
    let mut out = Vec::new();
    for (o, label, kind) in objects {
        if ow_world::actors::is_destroyed(&vm.space, o).unwrap_or(true) {
            continue;
        }
        let location = read(vm, o, "Location").and_then(|l| ow_world::fork_pose::vector(&l)).unwrap_or([0.0; 3]);
        let rotation = read(vm, o, "Rotation").and_then(|r| ow_world::fork_pose::rotation(&r)).unwrap_or((0, 0, 0));
        let draw_scale3d = read(vm, o, "DrawScale3D").and_then(|l| ow_world::fork_pose::vector(&l)).unwrap_or([1.0; 3]);
        let components: Vec<ObjRef> = match read(vm, o, "Components") {
            Some(Value::Array(items)) => items.iter().filter_map(|v| if let Value::Object(Some(c)) = v { Some(*c) } else { None }).collect(),
            _ => Vec::new(),
        };
        let mut skeletal = Vec::new();
        let mut statics = Vec::new();
        let mut built_unnamed = 0usize;
        for c in components {
            let Ok(cc) = vm.space.heap.get(c).map(|x| x.class) else { continue };
            if skel.is_some_and(|k| vm.space.classes.is_child_of(cc, k)) {
                if !matches!(read(vm, c, "SkeletalMesh"), Some(Value::Object(Some(_)))) {
                    continue;
                }
                // The template the component was made from (its archetype), by path; else marked for the
                // definition's body composition below.
                match vm.space.heap.get(c).ok().and_then(|x| x.archetype).and_then(|a| vm.defs.handle_path(a)) {
                    Some(t) => skeletal.push(t),
                    None => built_unnamed += 1,
                }
            } else if stat.is_some_and(|k| vm.space.classes.is_child_of(cc, k))
                && let Some(Value::Object(Some(m))) = read(vm, c, "StaticMesh")
            {
                // Lane R13-LOOT: the component's pose and overrides, for the drawer.
                let vec3 = |n: &str, d: [f32; 3]| {
                    #[allow(clippy::cast_possible_truncation)]
                    read(vm, c, n).and_then(|l| ow_world::fork_pose::vector(&l)).map_or(d, |v| v.map(|x| x as f32))
                };
                let rot = read(vm, c, "Rotation").and_then(|r| ow_world::fork_pose::rotation(&r)).unwrap_or((0, 0, 0));
                let materials = match read(vm, c, "Materials") {
                    Some(Value::Array(items)) => items.iter().map(|v| if let Value::Object(Some(x)) = v { Some(path_of(vm, *x)) } else { None }).collect(),
                    _ => Vec::new(),
                };
                #[allow(clippy::cast_possible_truncation)]
                statics.push(super::SpawnedStatic {
                    mesh: path_of(vm, m),
                    translation: vec3("Translation", [0.0; 3]),
                    rotation: [rot.0, rot.1, rot.2],
                    scale: number(vm, c, "Scale").unwrap_or(1.0) as f32,
                    scale3d: vec3("Scale3D", [1.0; 3]),
                    materials,
                    hidden: flag(vm, c, "HiddenGame").unwrap_or(false),
                });
            }
        }
        // The touch the use needs (`crate::world::touch`): the actor's flag and its cylinder, for the report.
        let cyl = object(vm, o, "CylinderComponent");
        let cyl_text = cyl.map_or_else(
            || "no CylinderComponent".to_string(),
            |cy| {
                format!(
                    "cylinder radius {} height {}, CollideActors {}, BlockActors {}",
                    number(vm, cy, "CollisionRadius").unwrap_or(-1.0),
                    number(vm, cy, "CollisionHeight").unwrap_or(-1.0),
                    flag(vm, cy, "CollideActors").unwrap_or(false),
                    flag(vm, cy, "BlockActors").unwrap_or(false)
                )
            },
        );
        let meshes: Vec<String> = match read(vm, o, "Components") {
            Some(Value::Array(items)) => items
                .iter()
                .filter_map(|v| if let Value::Object(Some(c)) = v { Some(*c) } else { None })
                .map(|c| format!("{}={}", class_path(vm, c).rsplit('.').next().unwrap_or(""), match read(vm, c, "SkeletalMesh").or_else(|| read(vm, c, "StaticMesh")) {
                    Some(Value::Object(Some(m))) => path_of(vm, m),
                    _ => "-".into(),
                }))
                .collect(),
            _ => Vec::new(),
        };
        let line = format!(
            "population object {label}: Role {:?}, bCollideActors {}, {cyl_text}; components [{}]",
            read(vm, o, "Role"),
            flag(vm, o, "bCollideActors").unwrap_or(false),
            meshes.join(", ")
        );
        if let Some(p) = vm.service::<Population>() {
            p.borrow_mut().lines.push(line);
        }
        // A built skeletal component that names no template: the skeletal templates of the definition's body
        // composition (`BodyComposition.Attachments[].Data.ComponentData.Component`), which the build copied.
        if built_unnamed > 0 {
            let templates = body_templates(vm, o, skel);
            count(vm, format!("drawn look: {} skeletal templates taken from the definition's body composition", templates.len()));
            skeletal.extend(templates.into_iter().take(built_unnamed));
        }
        #[allow(clippy::cast_possible_truncation)]
        out.push(PopulatedObject {
            path: label,
            class: class_path(vm, o),
            definition: match read(vm, o, "InteractiveObjectDefinition") {
                Some(Value::Object(Some(d))) => path_of(vm, d),
                _ => "None".into(),
            },
            kind: kind.to_string(),
            location: location.map(|x| x as f32),
            rotation: [rotation.0, rotation.1, rotation.2],
            draw_scale: number(vm, o, "DrawScale").unwrap_or(1.0) as f32,
            draw_scale3d: draw_scale3d.map(|x| x as f32),
            hidden: flag(vm, o, "bHidden").unwrap_or(false),
            skeletal,
            statics,
        });
    }
    out
}

/// The skeletal mesh component templates of `o`'s definition's body composition that name a mesh, by path.
fn body_templates(vm: &mut Vm, o: ObjRef, skel: Option<ow_object::ids::ClassId>) -> Vec<String> {
    let Some(def) = object(vm, o, "InteractiveObjectDefinition") else {
        count(vm, "body templates: no definition");
        return Vec::new();
    };
    let Some(body) = read(vm, def, "BodyComposition") else {
        count(vm, "body templates: no BodyComposition");
        return Vec::new();
    };
    let items: Vec<Value> = match field(vm, &body, "Attachments") {
        Some(v) => v.elements().map(<[Value]>::to_vec).unwrap_or_default(),
        None => {
            count(vm, "body templates: no Attachments field");
            return Vec::new();
        }
    };
    let mut out = Vec::new();
    for it in items {
        let comp = field(vm, &it, "Data").and_then(|d| field(vm, &d, "ComponentData")).and_then(|cd| field(vm, &cd, "Component"));
        let t = match comp {
            Some(Value::Object(Some(t))) => t,
            Some(Value::Object(None)) => continue,
            other => {
                count(vm, format!("body templates: an attachment's component reads as {}", other.map_or("nothing", |v| v.kind_name())));
                continue;
            }
        };
        loaded(vm, t);
        let Ok(tc) = vm.space.heap.get(t).map(|x| x.class) else { continue };
        if !skel.is_some_and(|k| vm.space.classes.is_child_of(tc, k)) {
            continue;
        }
        if !matches!(read(vm, t, "SkeletalMesh"), Some(Value::Object(Some(_)))) {
            count(vm, "body templates: a skeletal template with no SkeletalMesh");
            continue;
        }
        match vm.defs.handle_path(t).or_else(|| ow_vm::path_name::path_name(vm, t).ok()) {
            Some(p) => out.push(p),
            None => count(vm, "body templates: a template with no path"),
        }
    }
    out
}

/// The trigger cylinder of a spawned interactive object (module notes of [`crate::population`]): the body composition
/// made the definition's `TouchCylinder` attachment (identifier `CylinderComponent`) but the port writes that
/// identifier's field only for a pawn (its `PostInitBodyComposition`); the object's own hook is native and not read.
/// Stand-in, UNVERIFIED: with the object's `CylinderComponent` unset, the first made `CylinderComponent` of its
/// `Components` is written there, then sized as `InitializeFromDefinition`'s own script sizes it (read from the
/// disassembly), which skipped the step while the field was unset: the cylinder's radius and height, replaced by the
/// definition's `TriggerRadius` and `TriggerHeight` when either is above 0; the radius by the globals definition's
/// `PlayerInteractionDistance` when `bUsePlayerInteractionDistanceForTriggerRadius`; by `VehicleTriggerRadius` when
/// `bUsableFromVehicle` and that is larger; then the script's `SetCylinderSize(radius, height)`.
fn settle_trigger(vm: &mut Vm, o: ObjRef) {
    if matches!(read(vm, o, "CylinderComponent"), Some(Value::Object(Some(_)))) {
        return;
    }
    let Ok(cyl_class) = vm.find_class("Engine.CylinderComponent") else { return };
    let made = match read(vm, o, "Components") {
        Some(Value::Array(items)) => items.iter().find_map(|v| match v {
            Value::Object(Some(c)) if vm.space.heap.get(*c).is_ok_and(|x| vm.space.classes.is_child_of(x.class, cyl_class)) => Some(*c),
            _ => None,
        }),
        _ => None,
    };
    let Some(cyl) = made else {
        count(vm, "trigger: no made CylinderComponent");
        return;
    };
    if !write(vm, o, "CylinderComponent", Value::Object(Some(cyl))) {
        count(vm, "trigger: the object declares no CylinderComponent field");
        return;
    }
    count(vm, "stand-in: trigger cylinder written to the object's CylinderComponent");
    let Some(def) = object(vm, o, "InteractiveObjectDefinition") else { return };
    let mut r = number(vm, cyl, "CollisionRadius").unwrap_or(0.0);
    let mut h = number(vm, cyl, "CollisionHeight").unwrap_or(0.0);
    let (tr, th) = (number(vm, def, "TriggerRadius").unwrap_or(0.0), number(vm, def, "TriggerHeight").unwrap_or(0.0));
    if tr > 0.0 || th > 0.0 {
        (r, h) = (tr, th);
    }
    if flag(vm, def, "bUsePlayerInteractionDistanceForTriggerRadius").unwrap_or(false)
        && let Some(d) = globals_definition(vm)
        && let Some(pid) = number(vm, d, "PlayerInteractionDistance")
    {
        r = pid;
    }
    if flag(vm, def, "bUsableFromVehicle").unwrap_or(false) && let Some(v) = number(vm, def, "VehicleTriggerRadius") && v > r {
        r = v;
    }
    #[allow(clippy::cast_possible_truncation)]
    let args = vec![Value::Float(r as f32), Value::Float(h as f32)];
    match vm.find_function("Engine.CylinderComponent.SetCylinderSize") {
        Ok(f) => {
            if vm.call(f, Some(cyl), args).is_err() {
                count(vm, "trigger: SetCylinderSize stopped");
            }
        }
        Err(_) => count(vm, "trigger: no SetCylinderSize"),
    }
}

fn globals_definition(vm: &mut Vm) -> Option<ObjRef> {
    let f = vm.find_function("WillowGame.WillowGlobals.GetWillowGlobals").ok()?;
    let Value::Object(Some(globals)) = vm.call(f, None, Vec::new()).ok()?.ret else { return None };
    let g = vm.find_function("WillowGame.WillowGlobals.GetGlobalsDefinition").ok()?;
    let Value::Object(Some(def)) = vm.call(g, Some(globals), Vec::new()).ok()?.ret else { return None };
    Some(def)
}
