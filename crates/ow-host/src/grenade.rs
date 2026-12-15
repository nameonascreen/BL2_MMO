//! Lane R5-MELEE-GRENADE (BL2_MMO fork, AI-assisted, Claude Code). The play mode's grenade: the equipped grenade
//! mod's projectile, thrown as the script throws it, flown and detonated as its definition and its behaviour graph
//! say. The throw runs as a shared weapon action (`crate::melee`, "The shared weapon action"). Decision:
//! [`crate::melee::RECORD`].
//!
//! **Tools.** bl-sdk live reads and REA are not installed on this machine: nothing here was read from the running
//! game or decoded with REA, and nothing stands in for them. Script from `research/script_disasm.py` (listings
//! under ignored `local/`, none reproduced), the projectile's natives from the own-words note
//! `docs/verification/NATIVE_WEAPON_FIRING.md` section 2.1, the live frag throws of the retired host from
//! `docs/verification/WEAPON_PROJECTILES.md` sections 12 and 14, numbers from the installed packages. **Every rule
//! is UNVERIFIED in the running game** unless it says which live record it agrees with.
//!
//! **Which grenade** ([`read_grenade`]): the save's equipped grenade mod is not read (the save's items are packed
//! serials the fork does not decode, `crate::loadout`). So `--grenade FILE` (the weapon files' format: `definition`
//! a `GrenadeModDefinition`, `level`; `part` lines are read and named, their slot effects not applied), else the
//! stock mod [`DEFAULT_GRENADE_MOD`] at the player's level (a stand-in, labelled in the report). The projectile is
//! the mod's `DefaultProjectileDefinition` (what the native `GetCurrentProjectileDefinition` returns is not read).
//!
//! **The throw** (`WillowPlayerController.ThrowGrenade`, `CanThrowGrenade`, `CanAffordGrenadeCost`):
//! - The key: the binding action `Grenade` (`GD_Input.Actions.InputAction_ThrowGrenade`'s `ActionName`; its `OnBegin`
//!   is `PlayerBehavior_ThrowGrenade`, which calls `Behavior_ThrowGrenade`), G when the bindings were not read.
//! - It needs `CanPerformWeaponAction` (`crate::melee`) and `CanThrowGrenade`: the pool for the projectile's
//!   `Resource` holds at least its `ResourceCost` (evaluated), and the pawn is not injured (no down state in play;
//!   `CanThrowGrenadesWhileInDownState` is read as 0 on the controller). With no grenade to spend the script sends
//!   `ClientNotifyOutOfGrenades` (counted; the HUD's notice is not shown). No skill listens for the throw override
//!   (`IsSkillListeningForThrowGrenadeOverrideEvent` 0), so the normal throw runs. There is no cooldown beyond the
//!   shared action itself.
//! - Timing: the action lasts the first-person `BWA_ThrowGrenade` move's play length (`PlayFirstPersonWeaponSMD`'s
//!   answer is native: the clip's length, UNVERIFIED), the action code read by name. The grenade leaves at the
//!   third-person move's `SMNotifies` entry whose `Behavior_RunBehaviorCollection` runs a
//!   `PlayerBehavior_SpawnCurrentProjectile` (its `Time` at the move's `PlayRate`), which spends the cost from the
//!   pool when its `bConsumeResource` is set.
//! - Where it starts: the behaviour's `bSpawnFromLeftHand` is read, but the hand's place is native and the play mode
//!   poses no third-person body, so the start is the retired host's live reading of a throw: [`SPAWN_OFFSET`] from the
//!   eye along the view (WEAPON_PROJECTILES.md section 12, read with another grenade mod: UNVERIFIED for this one).
//! - The launch (`Init`, `SetVelocityAndAcceleration`, NATIVE_WEAPON_FIRING 2.1): the view's forward times
//!   `SpeedFormula` (evaluated; `SpeedMultiplier` 1, no weapon), then `UpwardVelocityBonus` added to Z in the world
//!   frame (inferred from the live launch speeds, section 14). Gravity: the definition's `GravityScaling` times
//!   [`PROJECTILE_GRAVITY`], the base the live throws and thrown guns fell at (section 3 and 14: -800 at scale 0.8);
//!   the world's `DefaultGravityZ` class default reads -500 and does not explain it, so the live base is used. No
//!   homing, no wave motion (the frag's are zero). `MaxLifespan` ends a projectile that has not exploded.
//! - What it does is its definition's behaviour graph (`BehaviorProviderDefinition`, decoded by `ow_behavior`), run
//!   for the events play raises: `OnSpawn`, `OnHitTheWorld` (a contact with the collision), the timers'
//!   `TIMEREVENT_Timer<n>Elapsed`, `OnComeToRest` and `OnExplode`. Behaviours run: `ProjectileBehavior_Bounce`
//!   (`ElasticityScaleFormula`, [`ow_combat::melee_cone::bounce`]), `Behavior_Gate` (`GateCount`: its first output
//!   for that many activations; UNVERIFIED reading), `Behavior_ModifyTimer` (`TimerId` and `Operation` read by enum
//!   name; `BTIMER_<n>` pairs with `TIMEREVENT_Timer<n>Elapsed` by its number, the retired host's reading across the
//!   packages, UNVERIFIED), `ProjectileBehavior_Detonate` (raises `OnExplode`, then the projectile ends) and
//!   `Behavior_Explode` (below). Any other class is counted and named, not run. A contact the graph answers with no
//!   bounce stops the grenade where it hit (UNVERIFIED). A contact slower than `AtRestSpeedThreshold` on a floor
//!   (normal Z at least the pawn's walkable 0.7, a host limit) rests it and raises `OnComeToRest`. Pawns have no
//!   collision in play, so `OnHitDamagableObject` is never raised (named).
//! - The explosion (`Behavior_Explode`): `DamageRadiusFormula` evaluated (0 becomes 256, `ow_combat::firing`), full
//!   damage inside the radius when `bDisableRadiusDamageFalloff`, else the damage type's falloff bands (the class
//!   defaults when it holds none). Its `DamageFormula` reads the projectile's `ProjectileDamage`, whose base the
//!   native `InitializeFromDefinition` takes from the definition's `Damage` (evaluated at the grenade's level: the
//!   formula the live session confirmed at level 1, 63.28, section 14); the mod's `ProjectileBaseValues`
//!   (`WillowGrenadeMod.Init`) then set the bases that need no item attribute (a constant), while those that read the
//!   mod's own attributes (its `GrenadeDamage`) are not applied: the item's attributes are not evaluated here (named).
//!   The pawns within the radius of the explosion (centre distance, as the live session measured) are its victims,
//!   with the momentum `MomentumFormula`'s value times the radius scale along the line from the explosion
//!   (WEAPON_PROJECTILES.md section 3); what the damage does to them is their own `TakeDamage` on the world (lane
//!   R6-DAMAGE, `crate::world::damage`), as for the gun. The explosion's particles go to the combat effects as a `CombatEvent::Explosion` of the definition's
//!   element (`crate::particles::combat`), drawn where the table holds that element's explosion.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use ow_core::units::Rotator;
use ow_object::ids::ObjRef;
use ow_object::value::Value;

use crate::melee::{ReadWorld, action_code, arms_sets, clip_seconds, hold_move, notify_with};
use crate::movement::collide::{CollisionWorld, Shape};
use crate::movement::geom::V3;

/// The stock grenade mod, the stand-in when no grenade file is given (module documentation).
pub const DEFAULT_GRENADE_MOD: &str = "GD_GrenadeMods.A_Item.GrenadeMod_Standard";

/// The projectile context's class when the definition names no `ProjectileClass` (the damage formula reads its level
/// from it).
pub const PROJECTILE_CLASS: &str = "WillowGame.WillowProjectile";

/// The projectile's gravity at `GravityScaling` 1, uu/s² (module documentation; live, not a field).
pub const PROJECTILE_GRAVITY: f64 = -1000.0;

/// The host test input that sets the grenade pool's value (not a game value).
pub const GRENADE_COUNT_ENV: &str = "OW_GRENADE_COUNT";

/// Where the throw starts from the eye: forward, right, up, uu (the retired host's live reading, module
/// documentation: 80 ahead and 20 to the left).
pub const SPAWN_OFFSET: V3 = [80.0, -20.0, 0.0];

/// A floor for the rest test: the pawn's `WalkableFloorZ` (a host limit, module documentation).
pub const REST_FLOOR_Z: f64 = 0.7;

/// The most graph steps one event may run (a host guard against a looping graph).
const MAX_GRAPH_STEPS: usize = 64;

/// A play-script segment asks for a throw on its first tick when its name's first word is `grenade` (a host
/// convention, as `reload` is for R).
pub fn segment_asks_grenade(name: &str) -> bool {
    name.split_whitespace().next() == Some("grenade")
}

/// The save's `ExpLevel` (`ow_save::model::EXP_LEVEL`).
pub fn save_level(path: &Path) -> Option<i32> {
    let bytes = std::fs::read(path).ok()?;
    let message = ow_save::sav::read(&bytes).ok()?;
    let m = ow_save::proto::Message::parse(&message).ok()?;
    m.varint(ow_save::model::EXP_LEVEL).map(|v| v as i64 as i32).filter(|l| (1..=80).contains(l))
}

/// A grenade file (module documentation).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GrenadeFile {
    pub definition: String,
    pub level: Option<i32>,
    pub parts: Vec<(String, String)>,
}

/// Reads a grenade file: `definition`, `level`, `part <slot> <path>`, `balance`, `manufacturer` (the last two read
/// and not used); `#` comments and empty lines skipped; `definition` required.
pub fn parse_grenade_file(text: &str) -> Result<GrenadeFile, String> {
    let mut out = GrenadeFile::default();
    for (n, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut w = line.split_whitespace();
        let bad = |what: &str| format!("grenade line {}: {what}: {line:?}", n + 1);
        match w.next().unwrap_or_default() {
            "definition" => out.definition = w.next().ok_or_else(|| bad("no value"))?.to_string(),
            "level" => out.level = Some(w.next().and_then(|v| v.parse().ok()).filter(|l| (1..=80).contains(l)).ok_or_else(|| bad("a level 1 to 80"))?),
            "part" => {
                let (s, p) = (w.next().ok_or_else(|| bad("no slot"))?, w.next().ok_or_else(|| bad("no part"))?);
                out.parts.push((s.to_string(), p.to_string()));
            }
            "balance" | "manufacturer" => {}
            _ => return Err(bad("unknown key")),
        }
    }
    if out.definition.is_empty() {
        return Err("the grenade file names no definition".into());
    }
    Ok(out)
}

static FILE: std::sync::Mutex<Option<std::path::PathBuf>> = std::sync::Mutex::new(None);

/// `--grenade FILE` for this run (set by `main` before the play run reads it with [`file`]).
pub fn set_file(f: Option<std::path::PathBuf>) {
    *FILE.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = f;
}

/// The `--grenade` file of this run, when one was given.
pub fn file() -> Option<std::path::PathBuf> {
    FILE.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
}

// ------------------------------------------------------------------------------------------------- the graph

/// One behaviour of the projectile's graph, as this lane runs it.
#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    Bounce { elasticity: f64 },
    Gate { count: i32 },
    /// `Behavior_ModifyTimer`: timer `timer` (1-based, `BTIMER_<n>`), `start` (`BETF_Start`) or stop, `delay` s.
    Timer { timer: u8, start: bool, delay: f64 },
    Detonate,
    Explode,
    /// A class this lane does not run (counted, named).
    Other(String),
}

/// The graph: per event name, its links (behaviour index, link id, delay); per behaviour, its step and links.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Graph {
    pub events: Vec<(String, Vec<(usize, i32, f64)>)>,
    pub steps: Vec<(Step, Vec<(usize, i32, f64)>)>,
}

impl Graph {
    fn event(&self, name: &str) -> Option<&[(usize, i32, f64)]> {
        self.events.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, l)| l.as_slice())
    }

    /// The timer event of timer `n` (`TIMEREVENT_Timer<n>Elapsed`), read by the number in the event's name.
    pub fn timer_event(n: u8) -> String {
        format!("TIMEREVENT_Timer{n}Elapsed")
    }
}

/// What running an event did.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Ran {
    /// The elasticity of the bounce the event ran, if any.
    pub bounce: Option<f64>,
    pub timers: Vec<(u8, Option<f64>)>,
    pub detonate: bool,
    pub explode: bool,
    pub skipped: Vec<String>,
}

/// The graph's state on one projectile: each gate's activations.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GraphState {
    gates: Vec<(usize, i32)>,
}

impl GraphState {
    /// Runs event `name` on `g` (links with delays run at once: the frag's are 0; a delay is reported as skipped).
    pub fn run(&mut self, g: &Graph, name: &str) -> Ran {
        let mut ran = Ran::default();
        let Some(links) = g.event(name) else { return ran };
        let mut queue: Vec<(usize, f64)> = links.iter().map(|(b, _, d)| (*b, *d)).collect();
        let mut steps = 0;
        while let Some((b, delay)) = queue.pop() {
            steps += 1;
            if steps > MAX_GRAPH_STEPS {
                ran.skipped.push("the graph ran too many steps".into());
                break;
            }
            if delay > 0.0 {
                ran.skipped.push(format!("a link delay of {delay} s"));
            }
            let Some((step, out)) = g.steps.get(b) else { continue };
            let follow: Vec<(usize, f64)> = match step {
                Step::Gate { count } => {
                    let n = match self.gates.iter_mut().find(|(i, _)| *i == b) {
                        Some(e) => {
                            e.1 += 1;
                            e.1
                        }
                        None => {
                            self.gates.push((b, 1));
                            1
                        }
                    };
                    let open = n <= *count;
                    out.iter().filter(|(_, id, _)| if open { *id == 0 || *id == -1 } else { *id == 1 }).map(|(b, _, d)| (*b, *d)).collect()
                }
                other => {
                    match other {
                        Step::Bounce { elasticity } => ran.bounce = Some(*elasticity),
                        Step::Timer { timer, start, delay } => ran.timers.push((*timer, start.then_some(*delay))),
                        Step::Detonate => ran.detonate = true,
                        Step::Explode => ran.explode = true,
                        Step::Other(c) => ran.skipped.push(c.clone()),
                        Step::Gate { .. } => {}
                    }
                    out.iter().map(|(b, _, d)| (*b, *d)).collect()
                }
            };
            // Depth first in link order.
            for f in follow.into_iter().rev() {
                queue.push(f);
            }
        }
        ran
    }
}

// ------------------------------------------------------------------------------------------------- what is read

/// The explosion, as read.
#[derive(Debug, Clone, PartialEq)]
pub struct ExplosionSpec {
    pub radius: f64,
    pub full_damage: bool,
    pub falloff: ow_combat::firing::Falloff,
    /// The explosion's damage (the projectile's `ProjectileDamage`), or why not.
    pub damage: Result<f64, String>,
    pub momentum: f64,
    pub definition: Option<String>,
    pub element: crate::particles::combat::Element,
    /// Lane R6-DAMAGE hook: the explosion definition's `DamageTypeDef` and `DamageSource` class (paths), when read.
    pub damage_type: Option<String>,
    pub damage_source: Option<String>,
}

/// The grenade as read ([`read_grenade`]).
#[derive(Debug, Clone, PartialEq)]
pub struct GrenadeSpec {
    pub mod_definition: String,
    pub projectile: String,
    pub level: i32,
    /// The throw's action length and the release time in it, seconds.
    pub seconds: f64,
    pub release_at: f64,
    pub consume: bool,
    pub arms_move: Option<crate::melee::MoveRead>,
    pub speed: f64,
    pub upward_bonus: f64,
    pub gravity_scaling: f64,
    pub at_rest_speed: f64,
    pub lifespan: f64,
    pub resource: Option<String>,
    pub cost: f64,
    pub graph: Graph,
    pub explosion: ExplosionSpec,
    /// What was read but not applied, for the report.
    pub not_applied: Vec<String>,
}

impl GrenadeSpec {
    pub fn text(&self) -> String {
        let f = |x: f64| ow_core::fmt::fmt_f(x, 4);
        let e = &self.explosion;
        format!(
            "grenade: {} level {} -> {}; action {} s, release at {} s (consume {}); speed {}, upward {}, gravity scale {} \
             ({} uu/s2), at rest below {}, lifespan {} s; cost {} of {}; explosion radius {}, full damage {}, damage {}, \
             momentum {}, element {} ({}); graph {} events, {} behaviours; not applied: {}",
            self.mod_definition,
            self.level,
            self.projectile,
            f(self.seconds),
            f(self.release_at),
            self.consume,
            f(self.speed),
            f(self.upward_bonus),
            f(self.gravity_scaling),
            f(PROJECTILE_GRAVITY * self.gravity_scaling),
            f(self.at_rest_speed),
            f(self.lifespan),
            f(self.cost),
            self.resource.as_deref().unwrap_or("no resource"),
            f(e.radius),
            e.full_damage,
            e.damage.as_ref().map_or_else(|x| format!("not evaluated ({x})"), |d| f(*d)),
            f(e.momentum),
            e.element.label(),
            e.definition.as_deref().unwrap_or("no definition"),
            self.graph.events.len(),
            self.graph.steps.len(),
            if self.not_applied.is_empty() { "nothing".to_string() } else { self.not_applied.join("; ") },
        )
    }
}

/// The 1-based number at the end of an enum name (`BTIMER_2` -> 2).
fn trailing_number(s: &str) -> Option<u8> {
    let digits: String = s.chars().rev().take_while(|c| c.is_ascii_digit()).collect::<Vec<_>>().into_iter().rev().collect();
    digits.parse().ok()
}

/// The names of the first of `candidates` (package, path) that reads.
fn enum_any(r: &mut ReadWorld, path: &str) -> Option<Vec<String>> {
    ["Engine", "GearboxFramework", "WillowGame"].iter().find_map(|p| r.enum_names((p, path)).ok())
}

/// The projectile's behaviour graph (module documentation), decoded by `ow_behavior`.
fn read_graph(r: &mut ReadWorld, provider: ObjRef, notes: &mut Vec<String>) -> Result<Graph, String> {
    let data = ow_behavior::provider::decode(r.vm(), provider).map_err(|e| e.to_string())?;
    let timer_ids = enum_any(r, "ITimerBehavior.EBehaviorTimerID").unwrap_or_default();
    let operations = enum_any(r, "Behavior_ModifyTimer.BehaviorTimerFunction").unwrap_or_default();
    let mut g = Graph::default();
    for s in data.sequences.iter().filter(|s| s.enabled_on_spawn) {
        let base = g.steps.len();
        let links = |start: usize, len: usize| -> Vec<(usize, i32, f64)> {
            s.links.get(start..start + len).unwrap_or_default().iter().map(|l| (base + l.behavior, l.id, l.delay)).collect()
        };
        for b in &s.behaviors {
            let o = b.object;
            let class = b.class.rsplit('.').next().unwrap_or_default().to_string();
            let step = match class.as_str() {
                "ProjectileBehavior_Bounce" => {
                    let e = r.value(o, "ElasticityScaleFormula").map(|v| r.init_value(&v)).transpose()?;
                    Step::Bounce { elasticity: e.unwrap_or(1.0) }
                }
                "Behavior_Gate" => Step::Gate { count: r.f64_of(o, "GateCount").unwrap_or(1.0) as i32 },
                "Behavior_ModifyTimer" => {
                    let id = match r.value(o, "TimerId") {
                        Some(Value::Byte(b)) => usize::from(b),
                        _ => 0,
                    };
                    let op = match r.value(o, "Operation") {
                        Some(Value::Byte(b)) => usize::from(b),
                        _ => 0,
                    };
                    let timer = timer_ids.get(id).and_then(|n| trailing_number(n));
                    let op_name = operations.get(op).cloned().unwrap_or_else(|| format!("?{op}"));
                    let delay = r.value(o, "NewTimerDelay").map(|v| r.init_value(&v)).transpose()?.unwrap_or(0.0);
                    match (timer, op_name.as_str()) {
                        (Some(t), "BETF_Start") => Step::Timer { timer: t, start: true, delay },
                        (Some(t), "BETF_Stop") | (Some(t), "BETF_Pause") => Step::Timer { timer: t, start: false, delay },
                        _ => Step::Other(format!("Behavior_ModifyTimer {op_name} on timer {id}")),
                    }
                }
                "ProjectileBehavior_Detonate" => Step::Detonate,
                "Behavior_Explode" => Step::Explode,
                _ => Step::Other(class.clone()),
            };
            if let Step::Other(c) = &step {
                notes.push(format!("graph behaviour {c} not run"));
            }
            g.steps.push((step, links(b.start, b.length)));
        }
        for e in &s.events {
            if !e.enabled {
                continue;
            }
            g.events.push((e.name.clone(), links(e.start, e.length)));
        }
    }
    Ok(g)
}

/// The first `Behavior_Explode` of the provider, for the explosion's numbers.
fn explode_behaviour(r: &mut ReadWorld, provider: ObjRef) -> Option<ObjRef> {
    let data = ow_behavior::provider::decode(r.vm(), provider).ok()?;
    data.sequences.iter().flat_map(|s| s.behaviors.iter()).find(|b| b.class.ends_with(".Behavior_Explode")).map(|b| b.object)
}

/// Reads the grenade (module documentation) and its pool; returns the spec, the pool and the report lines.
pub fn read_grenade(
    r: &mut ReadWorld,
    file: Option<&Path>,
    save: Option<&crate::loadout::SaveLoadout>,
) -> (Option<GrenadeSpec>, Option<crate::loadout::SharedPool>, Vec<String>) {
    let mut lines = Vec::new();
    let chosen = match file {
        Some(f) => match std::fs::read_to_string(f).map_err(|e| e.to_string()).and_then(|t| parse_grenade_file(&t)) {
            Ok(g) => {
                lines.push(format!("actions: grenade from {} ({})", f.display(), g.definition));
                g
            }
            Err(e) => {
                lines.push(format!("actions: the grenade file {}: {e}; no grenade", f.display()));
                return (None, None, lines);
            }
        },
        None => {
            // BL2_MMO fork (decision 2026-12-14-12): the save's equipped grenade mod, from the run's gear (the save's
            // decoded items, `crate::inventory::gear::save_gear`): the equipped item whose definition names a
            // `DefaultProjectileDefinition` (a grenade mod's). Else the stock mod, as before.
            let equipped = crate::inventory::gear::published().into_iter().filter(|g| g.equipped).find(|g| {
                r.find(&g.definition).ok().is_some_and(|m| r.object(m, "DefaultProjectileDefinition").is_some())
            });
            match equipped {
                Some(g) => {
                    lines.push(format!("actions: grenade: the save's equipped mod {} (level {})", g.definition, g.level));
                    GrenadeFile { definition: g.definition, level: Some(g.level), parts: g.parts }
                }
                None => {
                    lines.push(format!(
                        "actions: grenade: no equipped grenade mod in the run's gear; the stock mod {DEFAULT_GRENADE_MOD} stands in at the \
                         player's level"
                    ));
                    GrenadeFile { definition: DEFAULT_GRENADE_MOD.to_string(), level: None, parts: Vec::new() }
                }
            }
        }
    };
    match read_spec(r, &chosen) {
        Ok(spec) => {
            lines.push(format!("actions {}", spec.text()));
            let pool = spec.resource.as_deref().and_then(|res| grenade_pool(r, res, save, &mut lines));
            (Some(spec), pool, lines)
        }
        Err(e) => {
            lines.push(format!("actions: grenade not read: {e}; G does nothing"));
            (None, None, lines)
        }
    }
}

/// The pool for the grenade resource `resource`: the save's `ResourceData` entry (definition, `UpgradeLevel`,
/// `Amount`), else the resource's default pool definition, through `crate::loadout`'s pool rules.
fn grenade_pool(
    r: &mut ReadWorld,
    resource: &str,
    save: Option<&crate::loadout::SaveLoadout>,
    lines: &mut Vec<String>,
) -> Option<crate::loadout::SharedPool> {
    let saved = save.and_then(|s| s.resources.iter().find(|x| x.resource.eq_ignore_ascii_case(resource)));
    let (def, level, amount, from) = match saved {
        Some(x) => (x.pool.clone(), x.upgrade_level, Some(f64::from(x.amount)), "the save's ResourceData"),
        None => match crate::loadout::default_pool_definition(r.vm(), resource) {
            Ok(d) => (d, 0, None, "the resource's DefaultResourcePoolDefinition (no save entry)"),
            Err(e) => {
                lines.push(format!("actions: the grenade pool: {e}; no grenade can be thrown"));
                return None;
            }
        },
    };
    let sys = Rc::clone(&r.sys);
    match crate::loadout::read_pool_definition(r.vm(), &sys, &def) {
        Ok(d) => {
            let mut pool = crate::loadout::AmmoPool::new(d, level);
            if let Some(a) = amount {
                pool.set_current(a);
            }
            lines.push(format!("actions grenade {} (from {from})", pool.text()));
            // A host test input, not the game's: `OW_GRENADE_COUNT=n` sets the pool's value (clamped to its range), so
            // a scripted run can throw with a save that holds none.
            if let Some(n) = std::env::var(GRENADE_COUNT_ENV).ok().and_then(|v| v.trim().parse::<f64>().ok()) {
                pool.set_current(n);
                lines.push(format!("actions grenade pool set by {GRENADE_COUNT_ENV} (a host test input): {}", pool.text()));
            }
            Some(Rc::new(RefCell::new(pool)))
        }
        Err(e) => {
            lines.push(format!("actions: the grenade pool {def} not read: {e}"));
            None
        }
    }
}

fn read_spec(r: &mut ReadWorld, file: &GrenadeFile) -> Result<GrenadeSpec, String> {
    let level = file.level.unwrap_or(r.level);
    let mut not_applied = Vec::new();
    if !file.parts.is_empty() {
        not_applied.push(format!("{} part lines (the mod's slot effects)", file.parts.len()));
    }
    let m = r.find(&file.definition)?;
    let p = r.object(m, "DefaultProjectileDefinition").ok_or("the grenade mod names no DefaultProjectileDefinition")?;
    // The throw's moves.
    let code = action_code(r, crate::melee::BWA_THROW)?;
    let body_class = {
        let vm = r.vm();
        crate::player_class::body_class(&mut vm.defs, &mut vm.space)
    };
    let body = r.find(&body_class)?; // BL2_MMO fork: the chosen class's (decision 2026-12-15-13)
    let (third, _) = hold_move(r, body, "WeaponHoldDefs", "DefaultWeaponHoldDef", None, code);
    let third = third.ok_or("no third-person hold names a throw move (GetBodyWeaponSMD(BWA_ThrowGrenade))")?;
    let (release, collection) = notify_with(r, third.object, "Behavior_RunBehaviorCollection")
        .ok_or_else(|| format!("{}: no SMNotifies entry runs a behaviour collection", third.path))?;
    let spawn = r.object(collection, "CollectionDefinition").and_then(|c| {
        r.array(c, "Behaviors").into_iter().find_map(|b| match b {
            Value::Object(Some(b)) if r.class_path(b).ends_with("PlayerBehavior_SpawnCurrentProjectile") => Some(b),
            _ => None,
        })
    });
    let spawn = spawn.ok_or("the throw's behaviour collection holds no PlayerBehavior_SpawnCurrentProjectile")?;
    let spawn = r.loaded(spawn);
    let consume = r.flag(spawn, "bConsumeResource");
    let (first, sets) = hold_move(r, body, "FirstPersonWeaponHoldDefs", "DefaultFirstPersonWeaponHoldDef", None, code);
    let seconds = first.as_ref().and_then(|f| clip_seconds(r, &arms_sets(&sets), &f.anim, f.play_rate)).map_or(0.0, |(s, _)| s);
    let eval = |r: &mut ReadWorld, o: ObjRef, name: &str| r.value(o, name).map(|v| r.init_value(&v)).transpose();
    let speed = eval(r, p, "SpeedFormula")?.unwrap_or(0.0);
    let cost = eval(r, p, "ResourceCost")?.unwrap_or(1.0);
    // The damage's context: a projectile at the grenade's level (`InitializeFromDefinition` sets `ExpLevel`, at least
    // 1; the formula's `ProjectileLevel` reads it).
    let class = r.class_value(r.value(p, "ProjectileClass")).unwrap_or_else(|| PROJECTILE_CLASS.to_string());
    let damage = match (r.value(p, "Damage"), r.level_context(&class, level.max(1))) {
        (Some(d), Ok(src)) => r.init_value_with(&d, Some(src)),
        (Some(_), Err(e)) => Err(format!("no projectile context: {e}")),
        (None, _) => Err("no Damage".into()),
    };
    let mut momentum = eval(r, p, "MomentumTransfer")?.unwrap_or(0.0);
    // The mod's ProjectileBaseValues: constants applied, attribute-based ones named (module documentation).
    for e in r.array(m, "ProjectileBaseValues") {
        let attr = match r.field(&e, "Attribute") {
            Some(Value::Object(Some(a))) => r.path(a),
            _ => continue,
        };
        let Some(base) = r.field(&e, "BaseValue") else { continue };
        let needs_item = !matches!(r.field(&base, "BaseValueAttribute"), None | Some(Value::Object(None)))
            || !matches!(r.field(&base, "InitializationDefinition"), None | Some(Value::Object(None)));
        let short = attr.rsplit('.').next().unwrap_or(&attr).to_string();
        if needs_item {
            not_applied.push(format!("the mod's {short} base (reads the mod's attributes)"));
        } else if short == "ProjectileMomentumTransfer" {
            momentum = r.init_value(&base)?;
        } else {
            not_applied.push(format!("the mod's {short} base (not used by the play grenade)"));
        }
    }
    let provider = r.object(p, "BehaviorProviderDefinition").ok_or("the projectile names no BehaviorProviderDefinition")?;
    let graph = read_graph(r, provider, &mut not_applied)?;
    let explode = explode_behaviour(r, provider);
    let explosion = match explode {
        Some(x) => {
            let radius = ow_combat::firing::explosion_radius(eval(r, x, "DamageRadiusFormula")?.unwrap_or(0.0));
            let definition = r.object(x, "Definition").map(|d| r.path(d));
            let element = definition
                .as_deref()
                .and_then(crate::particles::combat::Element::from_name)
                .unwrap_or(crate::particles::combat::Element::Normal);
            let mut falloff = ow_combat::firing::Falloff::default();
            if let Some(d) = r.object(x, "Definition")
                && let Some(t) = r.object(d, "DamageTypeDef")
            {
                if let Some(v) = r.f64_of(t, "MaxDamageRadius") {
                    falloff.max_damage_radius = v;
                }
                if let Some(v) = r.f64_of(t, "MinDamageRadius") {
                    falloff.min_damage_radius = v;
                }
                if let Some(v) = r.f64_of(t, "MinDamagePercent") {
                    falloff.min_damage_percent = v;
                }
            }
            // Lane R6-DAMAGE hook: what the hit on a victim carries.
            let def = r.object(x, "Definition");
            let damage_type = def.and_then(|d| r.object(d, "DamageTypeDef")).map(|t| r.path(t));
            let damage_source = def.and_then(|d| r.class_value(r.value(d, "DamageSource")));
            ExplosionSpec {
                radius,
                full_damage: r.flag(x, "bDisableRadiusDamageFalloff"),
                falloff,
                damage,
                momentum,
                definition,
                element,
                damage_type,
                damage_source,
            }
        }
        None => return Err("the projectile's graph holds no Behavior_Explode".into()),
    };
    Ok(GrenadeSpec {
        mod_definition: r.path(m),
        projectile: r.path(p),
        level,
        seconds,
        release_at: release / third.play_rate.max(1e-6),
        consume,
        arms_move: first,
        speed,
        upward_bonus: r.f64_of(p, "UpwardVelocityBonus").unwrap_or(0.0),
        gravity_scaling: r.f64_of(p, "GravityScaling").unwrap_or(1.0),
        at_rest_speed: r.f64_of(p, "AtRestSpeedThreshold").unwrap_or(20.0),
        lifespan: r.f64_of(p, "MaxLifespan").unwrap_or(0.0),
        resource: r.object(p, "Resource").map(|o| r.path(o)),
        cost,
        graph,
        explosion,
        not_applied,
    })
}

// ------------------------------------------------------------------------------------------------- flight

/// A shape of no size: the projectile's sweep is a ray.
const RAY: Shape = Shape::Cylinder { radius: 0.0, half_height: 0.0 };

/// What a grenade did, for the run's log and the drawer.
#[derive(Debug, Clone, PartialEq)]
pub enum GrenadeEvent {
    Released { id: u32, at: V3, velocity: V3 },
    Bounced { id: u32, at: V3, normal: V3, speed_after: f64 },
    /// A contact the graph answered with no bounce.
    Stopped { id: u32, at: V3 },
    Rested { id: u32, at: V3 },
    Timer { id: u32, timer: u8 },
    Exploded { id: u32, at: V3, normal: V3, victims: Vec<Victim>, player_inside: bool },
    /// `MaxLifespan` ran out before an explosion.
    Expired { id: u32, at: V3 },
}

/// One pawn an explosion reached.
#[derive(Debug, Clone, PartialEq)]
pub struct Victim {
    pub path: String,
    pub distance: f64,
    pub damage: Result<f64, String>,
    pub momentum: V3,
}

/// One grenade in flight.
#[derive(Debug, Clone, PartialEq)]
pub struct Grenade {
    pub id: u32,
    pub flight: ow_combat::firing::Flight,
    pub resting: bool,
    /// Each timer's time left (index = timer number - 1), seconds.
    timers: [Option<f64>; 3],
    state: GraphState,
    pub skipped: Vec<String>,
    last_normal: V3,
}

fn v3(a: ow_combat::firing::Vec3) -> V3 {
    [a.x, a.y, a.z]
}

fn vec3(a: V3) -> ow_combat::firing::Vec3 {
    ow_combat::firing::Vec3 { x: a[0], y: a[1], z: a[2] }
}

/// The grenades in flight and their spec.
#[derive(Debug, Clone, PartialEq)]
pub struct Grenades {
    pub spec: GrenadeSpec,
    pub live: Vec<Grenade>,
    next_id: u32,
    pub events: Vec<(u64, GrenadeEvent)>,
    pub thrown: u64,
    pub exploded: u64,
}

impl Grenades {
    pub fn new(spec: GrenadeSpec) -> Grenades {
        Grenades { spec, live: Vec::new(), next_id: 1, events: Vec::new(), thrown: 0, exploded: 0 }
    }

    /// The throw's release (module documentation): a grenade from the eye `eye` along `view`; its `OnSpawn` runs.
    pub fn release(&mut self, eye: V3, view: Rotator, step: u64) {
        let axes = crate::frame::rotator_axes(view);
        let at = ow_combat::melee_cone::melee_origin(eye, axes, SPAWN_OFFSET);
        let s = &self.spec;
        let velocity = [axes[0][0] * s.speed, axes[0][1] * s.speed, axes[0][2] * s.speed + s.upward_bonus];
        let id = self.next_id;
        self.next_id += 1;
        self.thrown += 1;
        let mut g = Grenade {
            id,
            flight: ow_combat::firing::Flight { position: vec3(at), velocity: vec3(velocity), age: 0.0 },
            resting: false,
            timers: [None; 3],
            state: GraphState::default(),
            skipped: Vec::new(),
            last_normal: [0.0, 0.0, 1.0],
        };
        self.events.push((step, GrenadeEvent::Released { id, at, velocity }));
        let ran = g.state.run(&self.spec.graph, "OnSpawn");
        apply_timers(&mut g, &ran);
        g.skipped.extend(ran.skipped);
        self.live.push(g);
    }

    /// One step of `dt` for every grenade: flight and contacts against `world`, timers, explosions against `pawns`
    /// (the player at `player` for the self-damage note).
    pub fn step(&mut self, world: &CollisionWorld, pawns: &[crate::world::PawnActor], player: V3, dt: f64, step: u64) {
        let spec = self.spec.clone();
        let motion = ow_combat::firing::Motion {
            acceleration: ow_combat::firing::Vec3::default(),
            gravity_z: PROJECTILE_GRAVITY * spec.gravity_scaling,
            air_friction: 0.0,
            max_speed: 0.0,
        };
        let mut keep = Vec::new();
        for mut g in std::mem::take(&mut self.live) {
            let mut detonate = false;
            if !g.resting {
                let before = v3(g.flight.position);
                ow_combat::firing::step(&mut g.flight, &motion, dt);
                let after = v3(g.flight.position);
                let hit = world.trace(&RAY, before, after);
                if hit.brush.is_some() && hit.fraction < 1.0 {
                    let n = hit.normal;
                    // Off the surface by a hair, so the next sweep does not start inside it (a host margin).
                    let at = [hit.end[0] + n[0] * 0.5, hit.end[1] + n[1] * 0.5, hit.end[2] + n[2] * 0.5];
                    g.flight.position = vec3(at);
                    g.last_normal = n;
                    let ran = g.state.run(&spec.graph, "OnHitTheWorld");
                    apply_timers(&mut g, &ran);
                    g.skipped.extend(ran.skipped.iter().cloned());
                    detonate |= ran.detonate;
                    match ran.bounce {
                        Some(e) => {
                            let v = ow_combat::melee_cone::bounce(v3(g.flight.velocity), n, e);
                            let speed = ow_combat::melee_cone::speed(v);
                            if speed < spec.at_rest_speed && n[2] >= REST_FLOOR_Z {
                                g.flight.velocity = vec3([0.0; 3]);
                                g.resting = true;
                                self.events.push((step, GrenadeEvent::Rested { id: g.id, at }));
                                let ran = g.state.run(&spec.graph, "OnComeToRest");
                                apply_timers(&mut g, &ran);
                                detonate |= ran.detonate;
                            } else {
                                g.flight.velocity = vec3(v);
                                self.events.push((step, GrenadeEvent::Bounced { id: g.id, at, normal: n, speed_after: speed }));
                            }
                        }
                        None => {
                            g.flight.velocity = vec3([0.0; 3]);
                            g.resting = true;
                            self.events.push((step, GrenadeEvent::Stopped { id: g.id, at }));
                        }
                    }
                }
            } else {
                g.flight.age += dt;
            }
            // The timers.
            for t in 0..3u8 {
                if let Some(left) = g.timers[usize::from(t)] {
                    let left = left - dt;
                    if left <= 1e-9 {
                        g.timers[usize::from(t)] = None;
                        self.events.push((step, GrenadeEvent::Timer { id: g.id, timer: t + 1 }));
                        let ran = g.state.run(&spec.graph, &Graph::timer_event(t + 1));
                        apply_timers(&mut g, &ran);
                        g.skipped.extend(ran.skipped.iter().cloned());
                        detonate |= ran.detonate;
                    } else {
                        g.timers[usize::from(t)] = Some(left);
                    }
                }
            }
            let at = v3(g.flight.position);
            if detonate {
                let ran = g.state.run(&spec.graph, "OnExplode");
                if ran.explode {
                    let (victims, player_inside) = explosion_victims(&spec.explosion, at, pawns, player);
                    self.events.push((step, GrenadeEvent::Exploded { id: g.id, at, normal: g.last_normal, victims, player_inside }));
                    self.exploded += 1;
                } else {
                    self.events.push((step, GrenadeEvent::Expired { id: g.id, at }));
                }
                continue;
            }
            if spec.lifespan > 0.0 && g.flight.age >= spec.lifespan {
                self.events.push((step, GrenadeEvent::Expired { id: g.id, at }));
                continue;
            }
            keep.push(g);
        }
        self.live = keep;
    }

    pub fn take_events(&mut self) -> Vec<(u64, GrenadeEvent)> {
        std::mem::take(&mut self.events)
    }
}

fn apply_timers(g: &mut Grenade, ran: &Ran) {
    for (t, delay) in &ran.timers {
        if let Some(slot) = g.timers.get_mut(usize::from(t.saturating_sub(1))) {
            *slot = *delay;
        }
    }
}

/// The pawns within `e`'s radius of `at` (centre distance), each with the damage scaled by
/// `ow_combat::firing::radius_damage_scale` and the momentum along the line from `at`; and whether the player at
/// `player` stood inside (the instigator's self damage is not applied in play: named).
pub fn explosion_victims(e: &ExplosionSpec, at: V3, pawns: &[crate::world::PawnActor], player: V3) -> (Vec<Victim>, bool) {
    let dist = |p: V3| {
        let d = [p[0] - at[0], p[1] - at[1], p[2] - at[2]];
        ow_core::num::sqrt_f64(d[0] * d[0] + d[1] * d[1] + d[2] * d[2])
    };
    let mut out = Vec::new();
    for p in pawns.iter().filter(|p| !p.class.ends_with("WillowPlayerPawn")) {
        let loc = p.location.map(f64::from);
        let d = dist(loc);
        if d > e.radius {
            continue;
        }
        let scale = ow_combat::firing::radius_damage_scale(d, e.radius, &e.falloff, e.full_damage);
        let dir = if d > 1e-9 { [(loc[0] - at[0]) / d, (loc[1] - at[1]) / d, (loc[2] - at[2]) / d] } else { [0.0; 3] };
        out.push(Victim {
            path: p.path.clone(),
            distance: d,
            damage: e.damage.as_ref().map(|x| x * scale).map_err(Clone::clone),
            momentum: dir.map(|c| c * e.momentum * scale),
        });
    }
    (out, dist(player) <= e.radius)
}

/// One event's log text.
pub fn event_text(e: &GrenadeEvent) -> String {
    let f = |x: f64| ow_core::fmt::fmt_f(x, 1);
    let p = |a: &V3| format!("({}, {}, {})", f(a[0]), f(a[1]), f(a[2]));
    match e {
        GrenadeEvent::Released { id, at, velocity } => format!("grenade {id} released at {} with velocity {}", p(at), p(velocity)),
        GrenadeEvent::Bounced { id, at, normal, speed_after } => {
            format!("grenade {id} bounced at {} off normal {} (speed after {})", p(at), p(normal), f(*speed_after))
        }
        GrenadeEvent::Stopped { id, at } => format!("grenade {id} stopped at {} (a contact with no bounce)", p(at)),
        GrenadeEvent::Rested { id, at } => format!("grenade {id} came to rest at {}", p(at)),
        GrenadeEvent::Timer { id, timer } => format!("grenade {id} timer {timer} elapsed"),
        GrenadeEvent::Exploded { id, at, victims, player_inside, .. } => {
            let mut s = format!("grenade {id} exploded at {}: {} pawns inside the radius", p(at), victims.len());
            for v in victims {
                let d = v.damage.as_ref().map_or_else(|e| format!("not evaluated ({e})"), |d| ow_core::fmt::fmt_f(*d, 4));
                s.push_str(&format!("; {} at {} uu: damage {d}, momentum {}", v.path, f(v.distance), p(&v.momentum)));
            }
            if !victims.is_empty() {
                s.push_str("; sent to the world"); // Lane R6-DAMAGE
            }
            if *player_inside {
                s.push_str("; the player stood inside (self damage not applied in play)");
            }
            s
        }
        GrenadeEvent::Expired { id, at } => format!("grenade {id} ended at {} without exploding (MaxLifespan)", p(at)),
    }
}

#[cfg(test)]
#[path = "grenade/tests.rs"]
mod tests;
