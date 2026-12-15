//! Lane R5-MELEE-GRENADE (BL2_MMO fork, AI-assisted, Claude Code). The play mode's melee, and the shared weapon
//! action that melee and the grenade throw (`crate::grenade`) both run, read from the installed packages and the
//! script. Decision: [`RECORD`].
//!
//! **Tools.** bl-sdk live reads and REA are not installed on this machine: nothing here was read from the running
//! game or decoded with REA, and nothing stands in for them. The rules are read from the installed script with
//! `research/script_disasm.py` (listings under ignored `local/analysis/r5-melee-grenade/` and
//! `local/analysis/r4-loadout/`, none reproduced), the native melee rule from the own-words note
//! `docs/verification/NATIVE_AI_MELEE.md`, the numbers from the installed packages (`ow-package --def-dump`).
//! **Every rule is UNVERIFIED in the running game.**
//!
//! **The shared weapon action** ([`SharedAction`]; `WillowPlayerController.PerformSharedWeaponActions`,
//! `WeaponActionComplete`, `WillowWeapon.WeaponBusy`):
//! - It starts only when `CanPerformWeaponAction` holds: no shared action is running (`bPerformingSharedWeaponAction`)
//!   and the weapon's `CanPerformAction` is true, which `WeaponPuttingDown` answers false (so neither melee nor a
//!   throw starts during a put-down; R4-LOADOUT's reading). Equipping does not refuse.
//! - Starting: a duration of 0 or less becomes 1 s; the held weapon stops reloading (`StopReloading`: a reload
//!   stopped before its refill leaves the magazine as it was, `crate::ammo`) and goes to `WeaponBusy` (leaving the
//!   firing state); then the flag is set and one timer of the duration runs to the completion function.
//! - While it runs: the trigger does not reach the gun (`StartFire` needs `CanPerformWeaponAction`; `WeaponBusy` has
//!   left the firing state), R is refused (`PerformReload` needs it too), a weapon switch is refused
//!   (`NextWeapon`, `PrevWeapon` and `EquipWeaponFromSlot` test the flag), another melee or throw is refused.
//! - The end (`MeleeAttackComplete` / `GrenadeThrowComplete`, then `WeaponActionComplete`): the flag clears, the
//!   weapon's `WeaponBusy.FinishedWeaponAction` returns it to the state it left (`WeaponFiring` becomes `Active`; a
//!   stopped reload had already set `Active`; `WeaponEquipping` is entered again, so an equip interrupted by the
//!   action starts again from its full time, UNVERIFIED that its timer restarts in `BeginState`), then `CheckReload`
//!   starts a reload when the magazine is empty and rounds are spare (`PerformReload(True)`).
//! - A trigger held from before the action and still held fires again when it ends (the weapon's pending fire is
//!   cleared only by a release; `Active.BeginState` begins it, public UE3, UNVERIFIED for BL2). A press during the
//!   action is refused (`StartFire`), so it does not fire until it is pressed again.
//!
//! **Melee** ([`MeleeSpec`], [`read_melee`]; `Behavior_Melee` -> `MeleeAttack`):
//! - The key: the binding action `Melee` (`GD_Input.Actions.InputAction_Melee`'s `ActionName`; its `OnBegin` is
//!   `PlayerBehavior_Melee`, which calls `Behavior_Melee`), V when the bindings were not read.
//! - `Behavior_Melee`: an action skill that overrides the standard melee would take it (play has no action skill in
//!   this lane: counted as not run); else `MeleeAttack` with the default `BWA_Melee`. `MeleeSelfChance` (the
//!   controller's class default) is read: 0 on the installed game, so the self-melee branch never runs.
//! - The action codes are read by name from the enum `BodyWeaponHoldDefinition.EBodyWeaponAction` (`BWA_Melee`,
//!   `BWA_ThrowGrenade`), not assumed.
//! - Timing: the shared action lasts the first-person move's length (`GetFirstPersonBodyWeaponSMD(BWA_Melee)`'s
//!   animation, `GetAnimLength(Arms)`): the move's `AnimName` found in the arms' AnimSets as the view model searches
//!   them (the hands component's sets, then the hold's `AnimSetList`, the last added first), its `SequenceLength` over
//!   its `RateScale` times the move's `PlayRate` (public UE3's play length; the Gearbox native is not read:
//!   UNVERIFIED). The hit lands at the third-person move's `SMNotifies` entry that runs a `Behavior_MeleeAttack`
//!   (`GetBodyWeaponSMD(BWA_Melee)`, played on the pawn at its `PlayRate`): its `Time` after the start, if the action
//!   is still running (UNVERIFIED that the notify time is in seconds at rate 1).
//! - Which hold: the weapon type's `BodyWeaponHoldName` in the body class's holds, else its default hold, then its
//!   `WeaponActionParentClass`; within an action the first animation entry with no `Expression` (the gated entries,
//!   the bladed melee behind `UseWeaponMelee`, are not evaluated: the play weapons have no blade, UNVERIFIED).
//! - The hit: the definition the notify's `Behavior_MeleeAttack` names. The player's sets `bUseTargetCone` (not
//!   `bUseDamageRadius`), so the note's cone trace runs (`ow_combat::melee_cone`, low confidence in the note): from the
//!   eye and the view's rotation (the trace source of `WillowPawn.GetMeleeTraceSourceLocationAndRotation` is native,
//!   not read: UNVERIFIED), shifted by `HitStartOffset`, the pawn within `TraceDistance` whose direction is closest
//!   to the forward line inside `ConeAngle`, with a clear line through the collision. A direct hit of the forward
//!   trace on a pawn is not tested: the play collision holds no pawn shapes (the cone covers a pawn straight ahead).
//!   The allegiance flags are read; pawns have no allegiance in play, so a definition that affects enemies, friends
//!   and neutrals alike hits any pawn and another is reported as not applied.
//! - The damage: the definition's `Damage` (`AttributeInitializationData`) evaluated by `ow-attr` with a
//!   `WillowPlayerReplicationInfo` made from its class defaults as the context, its `ExpLevel` the player's level (the
//!   formula's `PlayerExperienceLevel` reads that property; the rest of the player's state, skills and gear, is not
//!   there, so their buffs are not in it: UNVERIFIED); the momentum the note's knockback rule. The hit goes through the play mode's combat path
//!   as the gun's shots do: the victim, the number and the momentum are logged, and what the number does to the
//!   pawn is the world pawn's own `TakeDamage` (lane R6-DAMAGE, `crate::world::damage`). The definition's
//!   `OnHitEnemy` behaviours (sound, view shake) and the camera animation are named, not run.
//! - The arms play the first-person move on its node; the weapon type lists no weapon-mesh melee animation (it has
//!   equip, fire, idle, put-down and reload lists only), so the gun keeps its idle (reported).

use std::path::Path;
use std::rc::Rc;

use ow_attr::AttributeSystem;
use ow_attr::api::EvalCx;
use ow_core::ParityMode;
use ow_core::units::Rotator;
use ow_defs::DefStore;
use ow_defs::identity::IdentityPolicy;
use ow_object::heap::ObjectSpace;
use ow_object::ids::ObjRef;
use ow_object::value::Value;
use ow_vm::api::Vm;

use crate::movement::collide::{CollisionWorld, Shape};
use crate::movement::geom::V3;
use crate::scene::{read, struct_field};

/// The decision this module answers to.
pub const RECORD: &str = "docs/decisions/2026-12/2026-12-09-02-melee-and-grenade-throwing-in-play-read-from-the-script-and.md";

/// The class whose `ExpLevel` the player-level attributes read (module documentation, "The damage").
pub const PLAYER_INFO_CLASS: &str = "WillowGame.WillowPlayerReplicationInfo";

/// A timer counts as due within this much of zero, seconds (the margin `crate::ammo` uses). Not a game value.
const READY: f64 = 1e-9;

/// `PerformSharedWeaponActions`' duration when it is given 0 or less, seconds (script constant).
pub const DEFAULT_ACTION_SECONDS: f64 = 1.0;

/// The binding action names of the two inputs (the input actions' `ActionName`s, read with `ow-package --def-dump`).
pub const MELEE_ACTION: &str = "Melee";
pub const GRENADE_ACTION: &str = "Grenade";

/// The enum the hold tables' `Action` byte is typed by, and the two names this lane reads from it.
pub const ACTION_ENUM: (&str, &str) = ("WillowGame", "BodyWeaponHoldDefinition.EBodyWeaponAction");
pub const BWA_MELEE: &str = "BWA_Melee";
pub const BWA_THROW: &str = "BWA_ThrowGrenade";

/// A play-script segment asks for a melee on its first tick when its name's first word is `melee` (a host
/// convention for scripted runs, as `reload` is for R).
pub fn segment_asks_melee(name: &str) -> bool {
    name.split_whitespace().next() == Some("melee")
}

// ------------------------------------------------------------------------------------------------- shared action

/// Which shared weapon action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionKind {
    Melee,
    Grenade,
}

impl ActionKind {
    pub fn label(self) -> &'static str {
        match self {
            ActionKind::Melee => "melee",
            ActionKind::Grenade => "grenade throw",
        }
    }
}

/// A point inside the action where something happens: the melee hit, the grenade's release.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Notify {
    MeleeHit,
    GrenadeRelease,
}

/// What the action found the weapon doing when it started (`StoredPreviousStateName` and the switch phase).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Interrupted {
    pub reload: bool,
    pub firing: bool,
    pub equip: bool,
}

/// What happened, for the run's log.
#[derive(Debug, Clone, PartialEq)]
pub enum ActionEvent {
    Started { kind: ActionKind, seconds: f64, interrupted: Interrupted },
    Refused { kind: ActionKind, why: String },
    Notified { kind: ActionKind, what: Notify, at: f64 },
    /// The notify's time was past the action's end, so it never ran.
    NotifyMissed { kind: ActionKind, what: Notify, at: f64 },
    Completed(ActionKind),
    /// R or a switch asked for while the action ran, refused.
    OtherRefused(&'static str),
}

/// The counts the report prints.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ActionCounts {
    pub melees: u64,
    pub throws: u64,
    pub refused: u64,
    pub reloads_stopped: u64,
    pub equips_interrupted: u64,
    pub completed: u64,
    pub others_refused: u64,
    pub melee_hits: u64,
    pub melee_misses: u64,
    pub releases: u64,
}

#[derive(Debug, Clone, PartialEq)]
struct Running {
    kind: ActionKind,
    elapsed: f64,
    duration: f64,
    notifies: Vec<(f64, Notify, bool)>,
    interrupted: Interrupted,
}

/// The shared weapon action between steps (module documentation).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SharedAction {
    running: Option<Running>,
    /// The trigger was pressed during the action and has stayed held since.
    trigger_masked: bool,
    trigger_before: bool,
    pub counts: ActionCounts,
    events: Vec<(u64, ActionEvent)>,
    /// The last melee's and throw's lengths, seconds (the arms' moves are timed by them).
    pub last_seconds: Option<f64>,
}

/// What the start of an action is told about the weapon.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WeaponNow {
    /// `WeaponPuttingDown`: `CanPerformAction` is false.
    pub putting_down: bool,
    pub equipping: bool,
    pub reloading: bool,
    pub firing: bool,
}

impl SharedAction {
    pub fn new() -> SharedAction {
        SharedAction::default()
    }

    /// `bPerformingSharedWeaponAction`.
    pub fn busy(&self) -> bool {
        self.running.is_some()
    }

    pub fn running_kind(&self) -> Option<ActionKind> {
        self.running.as_ref().map(|r| r.kind)
    }

    pub fn take_events(&mut self) -> Vec<(u64, ActionEvent)> {
        std::mem::take(&mut self.events)
    }

    fn event(&mut self, step: u64, e: ActionEvent) {
        self.events.push((step, e));
    }

    /// Records a refusal of `kind` (the caller's reason, e.g. no grenade to spend).
    pub fn refuse(&mut self, kind: ActionKind, why: impl Into<String>, step: u64) {
        self.counts.refused += 1;
        self.event(step, ActionEvent::Refused { kind, why: why.into() });
    }

    /// R or a switch while the action runs (module documentation): refused and counted.
    pub fn refuse_other(&mut self, what: &'static str, step: u64) {
        self.counts.others_refused += 1;
        self.event(step, ActionEvent::OtherRefused(what));
    }

    /// `CanPerformWeaponAction`: why the action may not start now, if it may not.
    pub fn may_start(&self, weapon: &WeaponNow) -> Result<(), &'static str> {
        if self.busy() {
            return Err("a shared weapon action is running (CanPerformWeaponAction)");
        }
        if weapon.putting_down {
            return Err("the weapon is putting down (CanPerformAction is false)");
        }
        Ok(())
    }

    /// Starts `kind` for `seconds` (0 or less: [`DEFAULT_ACTION_SECONDS`]) with `notifies` (time, what), the trigger
    /// held now or not. The caller has checked [`Self::may_start`] and stops the weapon's reload and firing.
    pub fn start(&mut self, kind: ActionKind, seconds: f64, notifies: &[(f64, Notify)], weapon: &WeaponNow, trigger: bool, step: u64) {
        let duration = if seconds > 0.0 && seconds.is_finite() { seconds } else { DEFAULT_ACTION_SECONDS };
        let interrupted = Interrupted { reload: weapon.reloading, firing: weapon.firing, equip: weapon.equipping };
        match kind {
            ActionKind::Melee => self.counts.melees += 1,
            ActionKind::Grenade => self.counts.throws += 1,
        }
        if weapon.reloading {
            self.counts.reloads_stopped += 1;
        }
        if weapon.equipping {
            self.counts.equips_interrupted += 1;
        }
        self.trigger_before = trigger;
        self.trigger_masked = false;
        self.last_seconds = Some(duration);
        self.running = Some(Running {
            kind,
            elapsed: 0.0,
            duration,
            notifies: notifies.iter().map(|(t, w)| (*t, *w, false)).collect(),
            interrupted,
        });
        self.event(step, ActionEvent::Started { kind, seconds: duration, interrupted });
    }

    /// One step of `dt` with the trigger held or not: the notifies that fall due (in time order) and, when the timer
    /// runs out, the completion with what the action had interrupted. Notifies due on the completion's step run first.
    pub fn step(&mut self, trigger: bool, dt: f64, step: u64) -> (Vec<Notify>, Option<(ActionKind, Interrupted)>) {
        let pressed = trigger && !self.trigger_before;
        self.trigger_before = trigger;
        let Some(mut r) = self.running.take() else {
            if !trigger {
                self.trigger_masked = false;
            }
            return (Vec::new(), None);
        };
        if pressed {
            self.trigger_masked = true;
        }
        if !trigger {
            self.trigger_masked = false;
        }
        r.elapsed += dt;
        let mut due: Vec<(f64, Notify)> = Vec::new();
        for n in r.notifies.iter_mut().filter(|n| !n.2) {
            if n.0 <= r.elapsed + READY && n.0 <= r.duration + READY {
                n.2 = true;
                due.push((n.0, n.1));
            }
        }
        due.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        for (at, what) in &due {
            self.event(step, ActionEvent::Notified { kind: r.kind, what: *what, at: *at });
        }
        let out: Vec<Notify> = due.into_iter().map(|(_, w)| w).collect();
        if r.elapsed + READY >= r.duration {
            for n in r.notifies.iter().filter(|n| !n.2) {
                self.events.push((step, ActionEvent::NotifyMissed { kind: r.kind, what: n.1, at: n.0 }));
            }
            self.counts.completed += 1;
            self.event(step, ActionEvent::Completed(r.kind));
            return (out, Some((r.kind, r.interrupted)));
        }
        self.running = Some(r);
        (out, None)
    }

    /// The trigger the weapon may see: none while the action runs; after it, a trigger pressed during it stays
    /// masked until let go (module documentation).
    pub fn gate(&self, trigger: bool) -> bool {
        trigger && !self.busy() && !self.trigger_masked
    }

    /// One event's log text.
    pub fn event_text(e: &ActionEvent) -> String {
        let f = |x: f64| ow_core::fmt::fmt_f(x, 4);
        match e {
            ActionEvent::Started { kind, seconds, interrupted } => {
                let mut what = Vec::new();
                if interrupted.reload {
                    what.push("stopped a reload (StopReloading)");
                }
                if interrupted.firing {
                    what.push("left the firing state");
                }
                if interrupted.equip {
                    what.push("interrupted the equip");
                }
                format!(
                    "{} started (PerformSharedWeaponActions, WeaponBusy), {} s{}",
                    kind.label(),
                    f(*seconds),
                    if what.is_empty() { String::new() } else { format!("; {}", what.join(", ")) }
                )
            }
            ActionEvent::Refused { kind, why } => format!("{} refused: {why}", kind.label()),
            ActionEvent::Notified { kind, what, at } => format!("{} notify {what:?} at {} s", kind.label(), f(*at)),
            ActionEvent::NotifyMissed { kind, what, at } => {
                format!("{} notify {what:?} at {} s is past the action's end: not run", kind.label(), f(*at))
            }
            ActionEvent::Completed(kind) => format!("{} complete (WeaponActionComplete, FinishedWeaponAction)", kind.label()),
            ActionEvent::OtherRefused(what) => format!("{what} refused: a shared weapon action is running"),
        }
    }

    pub fn summary(&self) -> String {
        let c = &self.counts;
        format!(
            "shared weapon actions: melees {}, throws {}, refused {}, completed {}; reloads stopped {}, equips \
             interrupted {}; R or switches refused during one {}; melee hits {}, misses {}; grenades released {}",
            c.melees, c.throws, c.refused, c.completed, c.reloads_stopped, c.equips_interrupted, c.others_refused, c.melee_hits,
            c.melee_misses, c.releases
        )
    }
}

// ------------------------------------------------------------------------------------------------- reading

/// A VM over the install's store at a level, for the reads of this lane and of `crate::grenade` (the world set up as
/// `crate::loadout::build` sets up its own: the core natives, the world's globals).
pub struct ReadWorld {
    pub world: ow_world::world::World,
    pub sys: Rc<AttributeSystem>,
    pub level: i32,
}

impl ReadWorld {
    pub fn open(cooked: &Path, level: i32) -> Result<ReadWorld, String> {
        // BL2_MMO fork (decision 2026-12-15-13): with the DLC folders, as the world's store (a DLC class's body).
        let defs = DefStore::new(ow_assets::movement::sanctuary::installed_store(cooked)?, IdentityPolicy::FirstInScanOrder, ParityMode::Off);
        let sys = Rc::new(AttributeSystem::standard().map_err(|e| e.to_string())?);
        let mut vm = Vm::new(ObjectSpace::new(), defs, Rc::clone(&sys), ParityMode::Off);
        ow_vm::natives_core::register(&mut vm).map_err(|e| e.to_string())?;
        let balance = crate::weapon::snapshot(level).map_err(|e| e.to_string())?;
        let mut world =
            ow_world::world::World::new(vm, ow_world::world::BalanceState::new(balance), &[]).map_err(|e| e.to_string())?;
        crate::loadout::set_up_globals(&mut world).map_err(|e| format!("the world's globals: {e}"))?;
        Ok(ReadWorld { world, sys, level })
    }

    pub fn vm(&mut self) -> &mut Vm {
        &mut self.world.vm
    }

    /// The object at `path`, loaded.
    pub fn find(&mut self, path: &str) -> Result<ObjRef, String> {
        crate::loadout::find(&mut self.world.vm, path)
    }

    /// `o` loaded (an object referenced and not read yet).
    pub fn loaded(&mut self, o: ObjRef) -> ObjRef {
        let vm = &mut self.world.vm;
        let _ = vm.defs.ensure_loaded(&mut vm.space, o);
        o
    }

    pub fn path(&self, o: ObjRef) -> String {
        crate::loadout::full_path(&self.world.vm, o)
    }

    pub fn value(&self, o: ObjRef, name: &str) -> Option<Value> {
        read(&self.world.vm.space, o, name).ok().flatten().cloned()
    }

    pub fn object(&mut self, o: ObjRef, name: &str) -> Option<ObjRef> {
        match self.value(o, name)? {
            Value::Object(Some(r)) => Some(self.loaded(r)),
            _ => None,
        }
    }

    pub fn field(&self, v: &Value, name: &str) -> Option<Value> {
        struct_field(&self.world.vm.space, v, name).cloned()
    }

    pub fn number(v: Option<Value>) -> Option<f64> {
        match v? {
            Value::Float(f) => Some(f64::from(f)),
            Value::Int(i) => Some(f64::from(i)),
            Value::Byte(b) => Some(f64::from(b)),
            _ => None,
        }
    }

    pub fn f64_of(&self, o: ObjRef, name: &str) -> Option<f64> {
        Self::number(self.value(o, name))
    }

    pub fn flag(&self, o: ObjRef, name: &str) -> bool {
        matches!(self.value(o, name), Some(Value::Bool(true)))
    }

    pub fn name_text(&self, v: &Value) -> Option<String> {
        match v {
            Value::Name(n) => Some(self.world.vm.space.names.text(*n).into_owned()).filter(|t| t != "None"),
            _ => None,
        }
    }

    pub fn name(&self, o: ObjRef, name: &str) -> Option<String> {
        self.name_text(&self.value(o, name)?)
    }

    pub fn array(&self, o: ObjRef, name: &str) -> Vec<Value> {
        match self.value(o, name) {
            Some(Value::Array(a)) => a.to_vec(),
            _ => Vec::new(),
        }
    }

    /// The class of `o` as its path.
    pub fn class_path(&self, o: ObjRef) -> String {
        let space = &self.world.vm.space;
        space
            .heap
            .get(o)
            .ok()
            .and_then(|h| space.classes.get_layout(h.class).map(|l| l.path().as_str().to_string()))
            .unwrap_or_default()
    }

    /// A class value's path (a `DamageSource` field), or `None`.
    pub fn class_value(&self, v: Option<Value>) -> Option<String> {
        match v? {
            Value::Class(Some(c)) => self.world.vm.space.classes.get_layout(c).map(|l| l.path().as_str().to_string()),
            _ => None,
        }
    }

    /// An `AttributeInitializationData` value evaluated by `ow-attr` with no context, at this world's level.
    pub fn init_value(&mut self, data: &Value) -> Result<f64, String> {
        let vm = &mut self.world.vm;
        let d = ow_attr::eval::init_data(&vm.space, data).map_err(|e| e.to_string())?;
        let v = self.sys.evaluate_init(&d, None, None, &mut EvalCx::new(vm)).map_err(|e| e.to_string())?;
        Ok(f64::from(v))
    }

    /// An `AttributeInitializationData` value evaluated by `ow-attr` with `source` as its context source.
    pub fn init_value_with(&mut self, data: &Value, source: Option<ObjRef>) -> Result<f64, String> {
        let vm = &mut self.world.vm;
        let d = ow_attr::eval::init_data(&vm.space, data).map_err(|e| e.to_string())?;
        let v = self.sys.evaluate_init(&d, source, None, &mut EvalCx::new(vm)).map_err(|e| e.to_string())?;
        Ok(f64::from(v))
    }

    /// An instance of `class` from its class defaults with its `ExpLevel` set to `level`: the context the level
    /// attributes read (`ProjectileLevel` and `PlayerExperienceLevel` are `ObjectPropertyAttributeValueResolver`s of
    /// `ExpLevel` on a balanced actor and on the player's replication info, read from the packages).
    pub fn level_context(&mut self, class: &str, level: i32) -> Result<ObjRef, String> {
        let vm = &mut self.world.vm;
        let c = vm.find_class(class).map_err(|e| e.to_string())?;
        let o = ow_vm::interp::instantiate_from_defaults(vm, c).map_err(|e| e.to_string())?;
        let p = vm.space.prop(c, "ExpLevel").ok_or_else(|| format!("{class} declares no ExpLevel"))?;
        vm.space.write(o, ow_object::ids::PropAddr::scalar(p), Value::Int(level)).map_err(|e| e.to_string())?;
        Ok(o)
    }

    /// The value names of `(package, path)`'s enum.
    pub fn enum_names(&mut self, e: (&str, &str)) -> Result<Vec<String>, String> {
        enum_names(&mut self.world.vm.defs, e)
    }
}

/// The value names of the Enum export `e.1` of package `e.0`, loaded through `defs`: the layout `ow_behavior::provider::
/// enum_names` reads (`[NetIndex][None][Next][count][FName * count]`, the C++ `enumNames`; a count outside 0..=1024 is
/// refused), here over a store with no VM so the view model can read the action codes too.
pub fn enum_names(defs: &mut DefStore, e: (&str, &str)) -> Result<Vec<String>, String> {
    const COUNT_OFFSET: usize = 16;
    let name = ow_core::PackageName::parse(e.0).map_err(|x| format!("{}: {x}", e.0))?;
    let (_, store) = defs.code_mut();
    let id = store.load(&name).map_err(|x| x.to_string())?;
    let pkg = store.get(id);
    let index = match pkg.find_export(e.1).map_err(|x| x.to_string())? {
        Some(i) if i > 0 => i,
        _ => return Err(format!("enum not found: {}.{}", e.0, e.1)),
    };
    let entry = pkg.object(index).map_err(|x| x.to_string())?;
    let start = usize::try_from(entry.offset).map_err(|_| format!("invalid enum export {}", e.1))?;
    let size = usize::try_from(entry.size).map_err(|_| format!("invalid enum export {}", e.1))?;
    let end = start.checked_add(size).ok_or_else(|| format!("invalid enum export {}", e.1))?;
    let mut r = pkg.reader().with_limit(end);
    r.set_pos(start + COUNT_OFFSET);
    let count = r.i32().map_err(|x| x.to_string())?;
    if !(0..=1024).contains(&count) {
        return Err(format!("invalid enum count in {}", e.1));
    }
    (0..count).map(|_| ow_package::tables::read_name(&mut r, &pkg.names).map_err(|x| x.to_string())).collect()
}

/// The two action codes (`BWA_Melee`, `BWA_ThrowGrenade`) read by name from [`ACTION_ENUM`].
pub fn action_codes(defs: &mut DefStore) -> Result<(u8, u8), String> {
    let names = enum_names(defs, ACTION_ENUM)?;
    let at = |n: &str| {
        names.iter().position(|x| x == n).and_then(|i| u8::try_from(i).ok()).ok_or_else(|| format!("{} has no value {n}", ACTION_ENUM.1))
    };
    Ok((at(BWA_MELEE)?, at(BWA_THROW)?))
}

/// One special move as a hold table names it.
#[derive(Debug, Clone, PartialEq)]
pub struct MoveRead {
    pub path: String,
    pub anim: String,
    pub node: String,
    pub play_rate: f64,
    pub blend_in: f64,
    pub blend_out: f64,
    pub object: ObjRef,
}

/// The holds the body class (or its `WeaponActionParentClass` chain) lists in `holds_field`, with its default in
/// `default_field`: the special move of action `code` in the hold named `hold_name`, else in the default hold; the
/// first animation entry with no `Expression` (module documentation). Also returns the hold's `AnimSetList`.
pub fn hold_move(
    r: &mut ReadWorld,
    body: ObjRef,
    holds_field: &str,
    default_field: &str,
    hold_name: Option<&str>,
    code: u8,
) -> (Option<MoveRead>, Vec<String>) {
    let mut class = Some(body);
    for _ in 0..4 {
        let Some(c) = class else { break };
        let holds: Vec<ObjRef> = r
            .array(c, holds_field)
            .iter()
            .filter_map(|v| if let Value::Object(Some(o)) = v { Some(*o) } else { None })
            .collect();
        let default = r.object(c, default_field);
        if holds.is_empty() && default.is_none() {
            class = r.object(c, "WeaponActionParentClass");
            continue;
        }
        let mut sets = Vec::new();
        let mut found = None;
        for h in holds {
            let h = r.loaded(h);
            if hold_name.is_some() && r.name(h, "HoldName").as_deref() == hold_name {
                sets = r
                    .array(h, "AnimSetList")
                    .iter()
                    .filter_map(|v| if let Value::Object(Some(o)) = v { Some(r.path(*o)) } else { None })
                    .collect();
                found = action_move(r, h, code);
                break;
            }
        }
        if found.is_none()
            && let Some(d) = default
        {
            found = action_move(r, d, code);
        }
        if found.is_some() {
            return (found, sets);
        }
        class = r.object(c, "WeaponActionParentClass");
    }
    (None, Vec::new())
}

/// The first ungated special move of action `code` in hold `hold`'s `WeaponActions`.
fn action_move(r: &mut ReadWorld, hold: ObjRef, code: u8) -> Option<MoveRead> {
    for posture in r.array(hold, "WeaponActions") {
        let Some(Value::Array(actions)) = r.field(&posture, "Actions") else { continue };
        for a in actions.iter() {
            let is_it = matches!(r.field(a, "Action"), Some(Value::Byte(b)) if b == code);
            let gated = !matches!(r.field(a, "Expression"), None | Some(Value::Object(None)));
            if !is_it || gated {
                continue;
            }
            let Some(Value::Array(anims)) = r.field(a, "Animations") else { continue };
            for e in anims.iter() {
                if !matches!(r.field(e, "Expression"), None | Some(Value::Object(None))) {
                    continue;
                }
                let Some(Value::Object(Some(m))) = r.field(e, "SpecialMove") else { continue };
                let m = r.loaded(m);
                return Some(MoveRead {
                    path: r.path(m),
                    anim: r.name(m, "AnimName").unwrap_or_default(),
                    node: r.name(m, "AnimNodeName").unwrap_or_default(),
                    play_rate: r.f64_of(m, "PlayRate").unwrap_or(1.0),
                    blend_in: r.f64_of(m, "BlendInTime").unwrap_or(0.0),
                    blend_out: r.f64_of(m, "BlendOutTime").unwrap_or(0.0),
                    object: m,
                });
            }
        }
    }
    None
}

/// A special move's `SMNotifies` entry whose behaviours include one of class `behaviour_class` (its last path part):
/// the entry's `Time` and that behaviour.
pub fn notify_with(r: &mut ReadWorld, m: ObjRef, behaviour_class: &str) -> Option<(f64, ObjRef)> {
    for n in r.array(m, "SMNotifies") {
        let time = ReadWorld::number(r.field(&n, "Time"))?;
        let Some(Value::Array(bs)) = r.field(&n, "Behaviors") else { continue };
        for b in bs.iter() {
            let Value::Object(Some(b)) = b else { continue };
            let b = r.loaded(*b);
            if r.class_path(b).rsplit('.').next() == Some(behaviour_class) {
                return Some((time, b));
            }
        }
    }
    None
}

/// The play length of the arms clip `anim` (module documentation, "Timing"): searched in `sets`, the last first; its
/// `SequenceLength / (RateScale x play_rate)`, with the set it was found in.
pub fn clip_seconds(r: &mut ReadWorld, sets: &[String], anim: &str, play_rate: f64) -> Option<(f64, String)> {
    for set in sets.iter().rev() {
        let Ok(s) = r.find(set) else { continue };
        for q in r.array(s, "Sequences") {
            let Value::Object(Some(q)) = q else { continue };
            let q = r.loaded(q);
            if r.name(q, "SequenceName").is_some_and(|n| n.eq_ignore_ascii_case(anim)) {
                let len = r.f64_of(q, "SequenceLength")?;
                let rate = r.f64_of(q, "RateScale").unwrap_or(1.0) * play_rate;
                return (rate > 0.0).then(|| (len / rate, set.clone()));
            }
        }
    }
    None
}

/// The arms' AnimSets for a hold: the hands component's (`crate::anim::tree::report::HANDS_SETS` without its last,
/// the pistol stand-in), then the hold's `AnimSetList` (or the stand-in when it names none), as the view model adds
/// them (`crate::weapon::view::ViewModel::load`).
pub fn arms_sets(hold_sets: &[String]) -> Vec<String> {
    let base = crate::anim::tree::report::HANDS_SETS;
    let mut sets: Vec<String> = base[..base.len() - 1].iter().map(|s| s.to_string()).collect();
    if hold_sets.is_empty() {
        sets.push(base[base.len() - 1].to_string());
    } else {
        sets.extend(hold_sets.iter().cloned());
    }
    sets
}

/// The action code named `name` in [`ACTION_ENUM`].
pub fn action_code(r: &mut ReadWorld, name: &str) -> Result<u8, String> {
    let names = r.enum_names(ACTION_ENUM)?;
    names
        .iter()
        .position(|n| n == name)
        .and_then(|i| u8::try_from(i).ok())
        .ok_or_else(|| format!("{} has no value {name}", ACTION_ENUM.1))
}

/// The melee as read ([`read_melee`]).
#[derive(Debug, Clone, PartialEq)]
pub struct MeleeSpec {
    /// The shared action's length (the first-person move's play length), seconds.
    pub seconds: f64,
    /// When the hit lands after the start (the third-person move's notify), seconds.
    pub hit_at: f64,
    /// The first-person move the arms play.
    pub arms_move: Option<MoveRead>,
    pub definition: String,
    pub use_cone: bool,
    pub use_radius: bool,
    pub trace_distance: f64,
    pub cone_angle: f64,
    pub hit_start_offset: V3,
    pub knockback: f64,
    /// `Damage` evaluated, or why not.
    pub damage: Result<f64, String>,
    /// `bAffectEnemy`, `bAffectFriendly`, `bAffectNeutral`.
    pub affects: [bool; 3],
    pub damage_type: Option<String>,
    pub damage_source: Option<String>,
}

impl MeleeSpec {
    pub fn text(&self) -> String {
        let f = |x: f64| ow_core::fmt::fmt_f(x, 4);
        format!(
            "melee: {} (cone {}, radius {}), TraceDistance {}, ConeAngle {}, HitStartOffset ({}, {}, {}), Knockback {}, \
             damage {}, type {}, source {}, affects enemy/friendly/neutral {:?}; action {} s, hit at {} s; arms move {}",
            self.definition,
            self.use_cone,
            self.use_radius,
            f(self.trace_distance),
            f(self.cone_angle),
            f(self.hit_start_offset[0]),
            f(self.hit_start_offset[1]),
            f(self.hit_start_offset[2]),
            f(self.knockback),
            self.damage.as_ref().map_or_else(|e| format!("not evaluated ({e})"), |d| ow_core::fmt::fmt_f(*d, 4)),
            self.damage_type.as_deref().unwrap_or("none"),
            self.damage_source.as_deref().unwrap_or("none"),
            self.affects,
            f(self.seconds),
            f(self.hit_at),
            self.arms_move.as_ref().map_or_else(|| "none".to_string(), |m| format!("{} ({} on {})", m.path, m.anim, m.node)),
        )
    }
}

/// Reads the melee for the held weapon of type `weapon_type` (or none) at the player's `level` (module
/// documentation): the action code, the holds' moves, the hit's time, the melee definition and its damage.
pub fn read_melee(r: &mut ReadWorld, weapon_type: Option<&str>) -> Result<MeleeSpec, String> {
    let code = action_code(r, BWA_MELEE)?;
    let body_class = {
        let vm = r.vm();
        crate::player_class::body_class(&mut vm.defs, &mut vm.space)
    };
    let body = r.find(&body_class)?; // BL2_MMO fork: the chosen class's (decision 2026-12-15-13)
    let hold_name = match weapon_type {
        Some(t) => {
            let t = r.find(t)?;
            r.name(t, "BodyWeaponHoldName")
        }
        None => None,
    };
    let (third, _) = hold_move(r, body, "WeaponHoldDefs", "DefaultWeaponHoldDef", hold_name.as_deref(), code);
    let third = third.ok_or("no third-person hold names a melee move (GetBodyWeaponSMD(BWA_Melee) is None)")?;
    let (hit_at, behaviour) = notify_with(r, third.object, "Behavior_MeleeAttack")
        .ok_or_else(|| format!("{}: no SMNotifies entry runs a Behavior_MeleeAttack", third.path))?;
    let hit_at = hit_at / third.play_rate.max(1e-6);
    let def = r.object(behaviour, "MeleeDefinition").ok_or("the Behavior_MeleeAttack names no MeleeDefinition")?;
    let (first, sets) = hold_move(r, body, "FirstPersonWeaponHoldDefs", "DefaultFirstPersonWeaponHoldDef", hold_name.as_deref(), code);
    let seconds = match &first {
        Some(m) => clip_seconds(r, &arms_sets(&sets), &m.anim, m.play_rate).map(|(s, _)| s),
        None => None,
    };
    let offset = r.value(def, "HitStartOffset");
    let hit_start_offset = ["X", "Y", "Z"].map(|k| offset.as_ref().and_then(|o| ReadWorld::number(r.field(o, k))).unwrap_or(0.0));
    // The damage's context: the player's replication info at the player's level (`PlayerExperienceLevel`).
    let source = r.level_context(PLAYER_INFO_CLASS, r.level);
    let damage = match (r.value(def, "Damage"), source) {
        (Some(d), Ok(s)) => r.init_value_with(&d, Some(s)),
        (Some(_), Err(e)) => Err(format!("no context for the player's level: {e}")),
        (None, _) => Err("no Damage".into()),
    };
    let knockback = match r.value(def, "Knockback") {
        Some(k) => r.init_value(&k).unwrap_or(0.0),
        None => 0.0,
    };
    let damage_type = r.object(def, "DamageTypeDefinition").map(|o| r.path(o));
    Ok(MeleeSpec {
        // Without a first-person move the script runs the action with no length: `PerformSharedWeaponActions`' 1 s.
        seconds: seconds.unwrap_or(0.0),
        hit_at,
        arms_move: first,
        definition: r.path(def),
        use_cone: r.flag(def, "bUseTargetCone"),
        use_radius: r.flag(def, "bUseDamageRadius"),
        trace_distance: r.f64_of(def, "TraceDistance").unwrap_or(0.0),
        cone_angle: r.f64_of(def, "ConeAngle").unwrap_or(0.0),
        hit_start_offset,
        knockback,
        damage,
        affects: [r.flag(def, "bAffectEnemy"), r.flag(def, "bAffectFriendly"), r.flag(def, "bAffectNeutral")],
        damage_type,
        damage_source: r.class_value(r.value(def, "DamageSource")),
    })
}

/// `WillowPlayerController.MeleeSelfChance`'s class default.
pub fn read_melee_self_chance(r: &mut ReadWorld) -> Option<f64> {
    let vm = r.vm();
    let o = vm.defs.class_default(&mut vm.space, "WillowGame.WillowPlayerController").ok()?;
    r.f64_of(o, "MeleeSelfChance")
}

// ------------------------------------------------------------------------------------------------- the hit

/// A shape of no size: the line test is a ray.
const RAY: Shape = Shape::Cylinder { radius: 0.0, half_height: 0.0 };

/// One melee hit, as the play log shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct MeleeHit {
    pub step: u64,
    pub origin: V3,
    /// The pawn hit (path and location), or none.
    pub target: Option<(String, V3)>,
    pub momentum: V3,
    pub damage: Result<f64, String>,
    /// Candidates looked at, and rejected by distance, cone and line.
    pub candidates: usize,
    pub rejected: [usize; 3],
}

impl MeleeHit {
    pub fn text(&self) -> String {
        let f = |x: f64| ow_core::fmt::fmt_f(x, 1);
        let d = self.damage.as_ref().map_or_else(|e| format!("not evaluated ({e})"), |d| ow_core::fmt::fmt_f(*d, 4));
        match &self.target {
            Some((p, at)) => format!(
                // Lane R6-DAMAGE: the hit goes to the world pawn's TakeDamage (the `play damage` lines).
                "melee hit {p} at ({}, {}, {}): damage {d}, momentum ({}, {}, {}); sent to the world; of {} pawns \
                 (rejected: far {}, outside the cone {}, blocked {})",
                f(at[0]), f(at[1]), f(at[2]), f(self.momentum[0]), f(self.momentum[1]), f(self.momentum[2]),
                self.candidates, self.rejected[0], self.rejected[1], self.rejected[2]
            ),
            None => format!(
                "melee swing hit nothing: of {} pawns (rejected: far {}, outside the cone {}, blocked {})",
                self.candidates, self.rejected[0], self.rejected[1], self.rejected[2]
            ),
        }
    }
}

/// The melee hit of `spec` from the eye `eye` along `view` against `pawns` in `world` (module documentation, "The
/// hit"). The player's own pawn (class `WillowPlayerPawn`) is never a candidate.
pub fn melee_hit(spec: &MeleeSpec, eye: V3, view: Rotator, pawns: &[crate::world::PawnActor], world: &CollisionWorld, step: u64) -> MeleeHit {
    use ow_combat::melee_cone::{Candidate, Rejected, cone_target, knockback_momentum, melee_origin};
    let axes = crate::frame::rotator_axes(view);
    let origin = melee_origin(eye, axes, spec.hit_start_offset);
    let affects_all = spec.affects.iter().all(|a| *a);
    let candidates: Vec<Candidate> = pawns
        .iter()
        .enumerate()
        .filter(|(_, p)| !p.class.ends_with("WillowPlayerPawn") && affects_all)
        .map(|(i, p)| Candidate { index: i, location: p.location.map(f64::from) })
        .collect();
    let clear = |i: usize| {
        let to = pawns[i].location.map(f64::from);
        let t = world.trace(&RAY, origin, to);
        t.brush.is_none() || t.fraction >= 1.0 - 1e-6
    };
    let (chosen, rejected) = if spec.use_cone {
        cone_target(origin, axes[0], &candidates, spec.trace_distance, spec.cone_angle, clear)
    } else {
        (None, Vec::new())
    };
    let mut counts = [0usize; 3];
    for (_, why) in &rejected {
        counts[match why {
            Rejected::TooFar => 0,
            Rejected::OutsideCone => 1,
            Rejected::Blocked => 2,
        }] += 1;
    }
    let target = chosen.map(|i| (pawns[i].path.clone(), pawns[i].location.map(f64::from)));
    let momentum = target.as_ref().map_or([0.0; 3], |(_, at)| knockback_momentum(eye, *at, spec.knockback));
    MeleeHit { step, origin, target, momentum, damage: spec.damage.clone(), candidates: candidates.len(), rejected: counts }
}

/// What play gets from this lane's reads: the melee and the grenade, each or why not, and the report lines.
#[derive(Default)]
pub struct ActionsRead {
    pub melee: Option<MeleeSpec>,
    pub grenade: Option<crate::grenade::GrenadeSpec>,
    pub pool: Option<crate::loadout::SharedPool>,
    pub lines: Vec<String>,
}

/// Reads the melee for `weapon_type` and the grenade (`grenade_file`, else the stock mod) against the install at
/// `cooked`, at the player's level (the save's `ExpLevel` when a save is read, else 1).
pub fn read_actions(cooked: &Path, weapon_type: Option<&str>, grenade_file: Option<&Path>) -> ActionsRead {
    let mut out = ActionsRead::default();
    let save = crate::loadout::choose_save_file().and_then(|f| crate::loadout::read_save(&f).ok());
    let save_level = crate::loadout::choose_save_file().and_then(|f| crate::grenade::save_level(&f));
    let level = save_level.unwrap_or(1);
    out.lines.push(format!(
        "actions (R5-MELEE-GRENADE): player level {level} ({})",
        if save_level.is_some() { "the save's ExpLevel" } else { "no save read: 1" }
    ));
    let mut r = match ReadWorld::open(cooked, level) {
        Ok(r) => r,
        Err(e) => {
            out.lines.push(format!("actions: the read world did not open: {e}; no melee or grenade"));
            return out;
        }
    };
    match read_melee_self_chance(&mut r) {
        Some(c) if c > 0.0 => out.lines.push(format!("actions: MeleeSelfChance {c}: the self-melee branch is not modelled")),
        Some(c) => out.lines.push(format!("actions: MeleeSelfChance {c} (the self-melee branch never runs)")),
        None => out.lines.push("actions: MeleeSelfChance not read".into()),
    }
    match read_melee(&mut r, weapon_type) {
        Ok(m) => {
            out.lines.push(format!("actions {}", m.text()));
            out.melee = Some(m);
        }
        Err(e) => out.lines.push(format!("actions: melee not read: {e}; V does nothing")),
    }
    let (grenade, pool, lines) = crate::grenade::read_grenade(&mut r, grenade_file, save.as_ref());
    out.lines.extend(lines);
    out.grenade = grenade;
    out.pool = pool;
    out
}


thread_local! {
    /// What `main` read for a headless run, taken by `crate::play`'s headless loop (keeps the runners' signatures).
    static PENDING: std::cell::RefCell<Option<ActionsRead>> = const { std::cell::RefCell::new(None) };
}

/// Lane R5-MELEE-GRENADE: sets the actions the next headless play run takes ([`take_pending`]).
pub fn set_pending(read: ActionsRead) {
    PENDING.with(|p| *p.borrow_mut() = Some(read));
}

/// The actions [`set_pending`] left, once.
pub fn take_pending() -> Option<ActionsRead> {
    PENDING.with(|p| p.borrow_mut().take())
}

// ------------------------------------------------------------------------------------------------- in play

/// What one play step tells the actions.
pub struct StepInputs<'a> {
    pub melee_pressed: bool,
    pub grenade_pressed: bool,
    pub trigger: bool,
    pub eye: V3,
    pub view: Rotator,
    pub pawns: &'a [crate::world::PawnActor],
    pub world: &'a CollisionWorld,
    pub dt: f64,
    pub step: u64,
}

/// The play mode's melee and grenade between steps: the shared action, the specs, the grenades in flight, the log.
pub struct PlayActions {
    pub shared: SharedAction,
    pub melee: Option<MeleeSpec>,
    pub grenades: Option<crate::grenade::Grenades>,
    pub pool: Option<crate::loadout::SharedPool>,
    pub hits: Vec<MeleeHit>,
    /// Log lines since the last [`Self::take_log`].
    log: Vec<String>,
    /// Explosions since the last [`Self::take_explosions`], for the combat effects.
    explosions: Vec<crate::particles::combat::CombatEvent>,
    pub out_of_grenades: u64,
    /// Lane R6-DAMAGE hook: hits on world pawns since the last [`Self::take_pawn_hits`].
    pawn_hits: Vec<crate::world::damage::PawnHit>,
}

impl PlayActions {
    pub fn new(read: ActionsRead) -> PlayActions {
        PlayActions {
            shared: SharedAction::new(),
            melee: read.melee,
            grenades: read.grenade.map(crate::grenade::Grenades::new),
            pool: read.pool,
            hits: Vec::new(),
            log: Vec::new(),
            explosions: Vec::new(),
            out_of_grenades: 0,
            pawn_hits: Vec::new(), // Lane R6-DAMAGE
        }
    }

    pub fn busy(&self) -> bool {
        self.shared.busy()
    }

    /// The weapon's state as the action's start sees it.
    fn weapon_now(ammo: &Option<crate::ammo::Ammo>, loadout: &Option<crate::loadout::Loadout>) -> WeaponNow {
        WeaponNow {
            putting_down: loadout.as_ref().is_some_and(|l| l.putting_down()),
            equipping: loadout.as_ref().is_some_and(|l| l.equipping()),
            reloading: ammo.as_ref().is_some_and(|a| a.reloading()),
            firing: ammo.as_ref().is_some_and(|a| a.firing()),
        }
    }

    /// The grenade the pool can pay for: `CanAffordGrenadeCost`.
    fn can_afford(&self) -> Result<(), &'static str> {
        let Some(g) = &self.grenades else { return Err("no grenade was read") };
        match &self.pool {
            Some(p) if f64::from(p.borrow().count()) >= g.spec.cost => Ok(()),
            Some(_) => Err("out of grenades (CanAffordGrenadeCost; ClientNotifyOutOfGrenades)"),
            None => Err("no pool for the grenade resource (ClientNotifyOutOfGrenades)"),
        }
    }

    /// One play step (module documentation): the presses, the running action and its notifies, its end, the
    /// grenades in flight. Returns the trigger the weapon may see.
    pub fn step(&mut self, i: &StepInputs<'_>, ammo: &mut Option<crate::ammo::Ammo>, loadout: &mut Option<crate::loadout::Loadout>) -> bool {
        let step = i.step;
        for (pressed, kind) in [(i.melee_pressed, ActionKind::Melee), (i.grenade_pressed, ActionKind::Grenade)] {
            if !pressed {
                continue;
            }
            let weapon = Self::weapon_now(ammo, loadout);
            let ready = self.shared.may_start(&weapon).map_err(str::to_string).and_then(|()| match kind {
                ActionKind::Melee => self.melee.as_ref().map(|m| (m.seconds, vec![(m.hit_at, Notify::MeleeHit)])).ok_or_else(|| "the melee was not read".to_string()),
                ActionKind::Grenade => {
                    self.can_afford().map_err(|e| {
                        self.out_of_grenades += 1;
                        e.to_string()
                    })?;
                    let g = &self.grenades.as_ref().expect("checked by can_afford").spec;
                    Ok((g.seconds, vec![(g.release_at, Notify::GrenadeRelease)]))
                }
            });
            match ready {
                Ok((seconds, notifies)) => {
                    if let Some(a) = ammo.as_mut() {
                        a.begin_busy(step);
                    }
                    self.shared.start(kind, seconds, &notifies, &weapon, i.trigger, step);
                }
                Err(why) => self.shared.refuse(kind, why, step),
            }
        }
        let (notifies, done) = self.shared.step(i.trigger, i.dt, step);
        for n in notifies {
            match n {
                Notify::MeleeHit => {
                    if let Some(spec) = &self.melee {
                        let hit = melee_hit(spec, i.eye, i.view, i.pawns, i.world, step);
                        if let (Some((path, at)), Ok(damage)) = (&hit.target, &hit.damage) {
                            // Lane R6-DAMAGE hook: the melee hit goes to the world pawn.
                            self.pawn_hits.push(crate::world::damage::PawnHit {
                                kind: crate::world::damage::HitKind::Melee,
                                step,
                                path: path.clone(),
                                damage: Some(*damage),
                                damage_type: spec.damage_type.clone(),
                                source: spec.damage_source.clone(),
                                weapon: None,
                                location: Some(*at),
                                momentum: hit.momentum,
                                bone: None,
                                shape: "melee cone".into(),
                            });
                        }
                        if hit.target.is_some() {
                            self.shared.counts.melee_hits += 1;
                        } else {
                            self.shared.counts.melee_misses += 1;
                        }
                        self.log.push(format!("melee step {step}: {}", hit.text()));
                        self.hits.push(hit);
                    }
                }
                Notify::GrenadeRelease => {
                    if let Some(g) = self.grenades.as_mut() {
                        if g.spec.consume
                            && let Some(p) = &self.pool
                        {
                            p.borrow_mut().impulse(-g.spec.cost);
                        }
                        g.release(i.eye, i.view, step);
                        self.shared.counts.releases += 1;
                    }
                }
            }
        }
        if let Some((_, interrupted)) = done {
            if interrupted.equip
                && let Some(l) = loadout.as_mut()
            {
                l.restart_equip(step);
            }
            // CheckReload: during a restarted equip a reload goes through the loadout (it ends the equip).
            if loadout.as_ref().is_some_and(|l| l.equipping()) {
                if ammo.as_ref().is_some_and(|a| a.magazine() <= 0)
                    && let Some(l) = loadout.as_mut()
                {
                    l.reload_while_switching(ammo, step);
                }
            } else if let Some(a) = ammo.as_mut()
                && a.check_reload(step)
            {
                self.log.push(format!("actions step {step}: CheckReload started a reload of the empty magazine"));
            }
        }
        if let Some(g) = self.grenades.as_mut() {
            let player = i.eye;
            g.step(i.world, i.pawns, player, i.dt, step);
            for (at, e) in g.take_events() {
                // Lane R6-DAMAGE hook: each victim of the explosion is a hit on that world pawn.
                if let crate::grenade::GrenadeEvent::Exploded { at: p, victims, .. } = &e {
                    for v in victims {
                        let Ok(damage) = v.damage else { continue };
                        self.pawn_hits.push(crate::world::damage::PawnHit {
                            kind: crate::world::damage::HitKind::Grenade,
                            step: at,
                            path: v.path.clone(),
                            damage: Some(damage),
                            damage_type: g.spec.explosion.damage_type.clone(),
                            source: g.spec.explosion.damage_source.clone(),
                            weapon: None,
                            location: Some(*p),
                            momentum: v.momentum,
                            bone: None,
                            shape: "explosion radius".into(),
                        });
                    }
                }
                if let crate::grenade::GrenadeEvent::Exploded { at: p, normal, .. } = &e {
                    self.explosions.push(crate::particles::combat::CombatEvent::Explosion {
                        at: p.map(|c| c as f32),
                        normal: normal.map(|c| c as f32),
                        element: g.spec.explosion.element,
                        radius: g.spec.explosion.radius as f32,
                        surface: crate::particles::combat::Surface::Unknown,
                    });
                }
                self.log.push(format!("grenade step {at}: {}", crate::grenade::event_text(&e)));
            }
        }
        for (at, e) in self.shared.take_events() {
            self.log.push(format!("actions step {at}: {}", SharedAction::event_text(&e)));
        }
        self.shared.gate(i.trigger)
    }

    pub fn take_log(&mut self) -> Vec<String> {
        std::mem::take(&mut self.log)
    }

    /// Lane R6-DAMAGE hook: the hits on world pawns since the last call.
    pub fn take_pawn_hits(&mut self) -> Vec<crate::world::damage::PawnHit> {
        std::mem::take(&mut self.pawn_hits)
    }

    pub fn take_explosions(&mut self) -> Vec<crate::particles::combat::CombatEvent> {
        std::mem::take(&mut self.explosions)
    }

    /// The summary line, with the grenade pool and the grenades thrown and exploded.
    pub fn summary(&self) -> String {
        let pool = self.pool.as_ref().map_or_else(|| "no grenade pool".to_string(), |p| p.borrow().text());
        let (thrown, exploded, flying) = self.grenades.as_ref().map_or((0, 0, 0), |g| (g.thrown, g.exploded, g.live.len()));
        format!(
            "{}; grenades thrown {thrown}, exploded {exploded}, in flight {flying}, refused for no grenade {}; {pool}",
            self.shared.summary(),
            self.out_of_grenades
        )
    }
}

#[cfg(test)]
#[path = "melee/tests.rs"]
mod tests;
