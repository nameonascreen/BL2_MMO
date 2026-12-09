//! Lane R3-AMMO (BL2_MMO fork, AI-assisted, Claude Code). The play mode's ammunition: the held weapon's magazine,
//! its reserve and its reload, read from the weapon and its type and run by the rules of `WillowWeapon`'s script.
//! Decision: [`RECORD`].
//!
//! **Tools.** bl-sdk live reads and REA are not installed on this machine: nothing here was read from the running
//! game or decoded with REA, and nothing stands in for them. The rules are read from the installed script with
//! `research/script_disasm.py` (listings under ignored `local/analysis/r3-ammo/`, none reproduced), the two natives
//! from `docs/verification/NATIVE_WEAPON_TRIGGER_AMMO.md` (sections 1, 2 and 7). **Every rule is UNVERIFIED in the
//! running game.**
//!
//! **What is read** ([`read_spec`], in the world [`crate::weapon::evaluate`] builds):
//! - from the weapon instance, through `ow-attr` like its damage: `ClipSize` (`D_Attributes.Weapon.WeaponClipSize`),
//!   `ShotCost` (`WeaponShotCost`) and `ReloadTime` (`WeaponReloadSpeed`, the attribute that resolves to it, so
//!   the weapon's own modifiers of the reload speed are in it; the player's skills are not, play has none);
//! - from the weapon type: `StartingAmmoCount`, `MaxStoredAmmo`, `ReloadCompletePercent`, `AmmoResource` (named in
//!   the report only, see the pool below) and `bUseOverheatBehavior`.
//!
//! **Where the rounds are.** The script's `ReloadCnt` is the magazine. The rounds themselves are `GetAmmoCount`
//! (native, the note's section 2): the player's ammo pool for the type's `AmmoResource` when the weapon has one,
//! else the weapon's own `StoredAmmo`. Play has no player resource pools (the pawn's `ResourcePoolManager` and the
//! `D_Resourcepools.AmmoPools` definitions are not ported into the play mode), so the weapon has no pool and the
//! script's own no-pool path is used: `InitializeInternal` runs `AddAmmo(StartingAmmoCount)`, which with no pool
//! clamps `StoredAmmo` to `0 ..= MaxStoredAmmo`; every spend goes through `AddAmmo` with the same clamp. The reserve
//! the HUD shows is `AmmoNotInClip = GetAmmoCount() - ReloadCnt` (HUD_PARITY.md: three shots lowered the magazine and
//! left the reserve unchanged). With a pool the cap would be the pool's maximum instead (open, named in the report).
//!
//! **The rules** ([`Ammo`]):
//! - Start (`GivenTo` for a readied weapon, then `InitializeAmmoAfterBringUp`): `ReloadCnt = min(ClipSize,
//!   GetAmmoCount())`, `AmmoNotInClip = GetAmmoCount() - ReloadCnt`. (`WeaponEquipping.WeaponEquipped`'s reload of an
//!   empty magazine cannot happen from that start: an empty magazine means no rounds.)
//! - A shot (`SharedFireAmmunition`): `ReloadCnt = max(min(ReloadCnt, min(ClipSize, GetAmmoCount())) - ShotCost, 0)`,
//!   then `ConsumeAmmo` = `AddAmmo(-ShotCost)` (no infinite ammo in play: no inventory manager), then
//!   `AmmoNotInClip`.
//! - The trigger reaches the gun ([`Ammo::step`]'s answer) only while the weapon is not reloading, the magazine holds
//!   a round (`Active.BeginFire`'s `ReloadCnt > 0`) and `HasAmmo` holds. A trigger held through a reload fires when
//!   the reload ends (`Weapon.Active.BeginState` begins any pending fire); one pressed and let go during it does not
//!   (`EndFire` clears the pending fire).
//! - A press with no rounds at all is a dry fire (`Active.BeginFire`, `PlayDryFireSound(True)`); a press with an empty
//!   magazine and rounds in reserve does nothing. Leaving the firing state with no rounds is the other dry fire
//!   (`WeaponFiring.EndState`, `PlayDryFireSound(False)`). Both are counted; play has no sound to play.
//! - The refire tick (`WeaponFiring.RefireCheckTimer`, one fire interval after each shot, timed exactly as
//!   `crate::weapon::Gun` times its refire): `AbortRefireShared` first: an empty magazine (`HasActiveAmmo` false) with
//!   rounds in reserve (`HasSpareAmmo`) starts a reload when `ShouldAutoReloadWhileFiring` (native; the note reads it
//!   as "not an overheat weapon") - this is the automatic reload, and it happens whether or not the trigger is still
//!   held. Else `ShouldRefire` (`HasAmmo` and the trigger still held; `AutomaticBurstCount` bursts are not modelled,
//!   as the gun does not model them) keeps firing, else `HandleFinishedFiring` returns to `Active`.
//! - R (`WillowPlayerController.PerformReload`): `CanPerformWeaponAction` (true in play: no weapon restriction, the
//!   weapon's `CanPerformAction` is true), then `BeginReload` for an empty magazine (`NeedToReload`) or
//!   `BeginManualReload`; both start only when `ReloadCnt < ClipSize`, `HasSpareAmmo` holds and the weapon is not an
//!   overheat weapon. Anything else refuses the press (counted). A press during a reload changes nothing: the state is
//!   already `WeaponReloading`, and UE3's `GotoState` to the current state does not restart it (public UE3 behaviour,
//!   UNVERIFIED for BL2).
//! - A reload (`WeaponReloading.BeginState`, `TimeWeaponReload`): it lasts `ReloadTime`; the magazine is refilled at
//!   `AmmoReloaded`, `ReloadTime x ReloadCompletePercent` clamped to `0 ..= ReloadTime` (0 or less: `ReloadTime`),
//!   to `min(ClipSize, GetAmmoCount())`, and `AmmoNotInClip` follows; `ReloadDone` at `ReloadTime` returns to
//!   `Active`. When both fall on one step the host refills first (the game's order of two timers due together is not
//!   read; only a `ReloadCompletePercent` of 1 or more meets it).
//! - Cancelling (`StopReloading`, [`Ammo::stop_reloading`]): both timers are stopped (the note reads `SetTimer` with
//!   rate 0 as a cancel, UNVERIFIED), so a reload stopped before `AmmoReloaded` leaves the magazine as it was. The game
//!   calls it from a melee or grenade action, the start of an action skill and a weapon put-down (lane R5-MELEE-GRENADE:
//!   play's melee and throw now call it through [`Ammo::begin_busy`], `crate::melee`).
//!
//! **Not modelled, each named in the report:** the player's ammo pool and its cap (above); overheat weapons
//! (`bUseOverheatBehavior`: [`read_spec`] answers `NotYet`, and the gun then fires without ammunition as before);
//! bursts; the extra shot of `ExtraShotChance`; Tediore's throw reload; ammo pickups.

use ow_attr::AttributeSystem;
use ow_attr::api::EvalCx;
use ow_core::{DetMap, NotYet};
use ow_object::ids::ObjRef;
use ow_object::value::Value;
use ow_vm::api::Vm;

/// The decision this module answers to.
pub const RECORD: &str = "docs/decisions/2026-12/2026-12-08-20-host-ammunition-magazine-reserve-and-reload-read-from-the.md";

/// The refire and reload timers count as due within this much of zero, seconds: the same numeric margin as
/// `crate::weapon::Gun`'s, so the two agree on the step a refire falls on. Not a game value.
const READY: f64 = 1e-9;

/// The weapon's ammunition numbers, as read ([`read_spec`]).
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq)]
pub struct AmmoSpec {
    /// `ClipSize` (the `WeaponClipSize` attribute).
    pub clip_size: i32,
    /// `ShotCost` (the `WeaponShotCost` attribute).
    pub shot_cost: i32,
    /// The type's `StartingAmmoCount`.
    pub starting_ammo: i32,
    /// The type's `MaxStoredAmmo`.
    pub max_stored_ammo: i32,
    /// `ReloadTime` (the `WeaponReloadSpeed` attribute), seconds.
    pub reload_time: f64,
    /// The type's `ReloadCompletePercent`.
    pub reload_complete_percent: f64,
    /// The type's `AmmoResource`, by path (report only: play has no pool for it).
    pub ammo_resource: Option<String>,
}

impl AmmoSpec {
    /// Invented or read values: no check beyond what [`Ammo`] needs (a reload time above 0).
    pub fn new(
        clip_size: i32,
        shot_cost: i32,
        starting_ammo: i32,
        max_stored_ammo: i32,
        reload_time: f64,
        reload_complete_percent: f64,
    ) -> AmmoSpec {
        AmmoSpec { clip_size, shot_cost, starting_ammo, max_stored_ammo, reload_time, reload_complete_percent, ammo_resource: None }
    }

    /// `TimeWeaponReload`'s `AmmoReloaded` delay: `ReloadTime x ReloadCompletePercent` clamped to `0 ..= ReloadTime`,
    /// and `ReloadTime` when that is 0 or less.
    pub fn refill_delay(&self) -> f64 {
        let t = self.reload_time.max(0.0);
        let d = (t * self.reload_complete_percent).clamp(0.0, t);
        if d > 0.0 { d } else { t }
    }

    /// The report's text.
    pub fn text(&self) -> String {
        let f = |x: f64| ow_core::fmt::fmt_f(x, 4);
        format!(
            // Lane R4-LOADOUT: with a loadout the rounds are in the player's pool for the resource (crate::loadout).
            "ammo: clip {}, shot cost {}, starting {}, max stored {} (the rounds: the player's pool for {} when the \
             loadout made one, else the weapon's own StoredAmmo), reload {} s, refill at {} of it ({} s)",
            self.clip_size,
            self.shot_cost,
            self.starting_ammo,
            self.max_stored_ammo,
            self.ammo_resource.as_deref().unwrap_or("no AmmoResource"),
            f(self.reload_time),
            f(self.reload_complete_percent),
            f(self.refill_delay()),
        )
    }
}

/// Reads the ammunition of `weapon` (the instance [`crate::weapon::evaluate`] instantiated, in its world) and its
/// type `weapon_type` (module documentation, "What is read").
pub fn read_spec(vm: &mut Vm, sys: &AttributeSystem, weapon: ObjRef, weapon_type: &str) -> Result<AmmoSpec, NotYet> {
    let bad = |what: String| NotYet::not_read(format!("the weapon's ammunition: {what}"), RECORD);
    let mut cx = EvalCx::new(vm);
    let stat = |cx: &mut EvalCx<'_>, name: &str| -> Result<f64, NotYet> {
        match ow_items::stats::instance_stat(weapon, name, sys, cx) {
            Ok(Some(v)) if v.is_finite() => Ok(v),
            Ok(_) => Err(bad(format!("{name} did not resolve"))),
            Err(e) => Err(bad(format!("{name}: {e}"))),
        }
    };
    let clip = stat(&mut cx, "WeaponClipSize")?;
    let cost = stat(&mut cx, "WeaponShotCost")?;
    let reload_time = stat(&mut cx, "WeaponReloadSpeed")?;
    let ty = ow_items::stats::find(&mut cx, &DetMap::new(), weapon_type).map_err(|e| bad(format!("the type: {e}")))?;
    let prop = |cx: &mut EvalCx<'_>, name: &str| -> Result<Value, NotYet> {
        match ow_attr::eval::property(cx, ty, name) {
            Ok(Some(v)) => Ok(v),
            Ok(None) => Err(bad(format!("the type declares no {name}"))),
            Err(e) => Err(bad(format!("the type's {name}: {e}"))),
        }
    };
    let int = |v: Value, name: &str| match v {
        Value::Int(i) => Ok(i),
        other => Err(bad(format!("the type's {name} holds a {}", other.kind_name()))),
    };
    let starting = int(prop(&mut cx, "StartingAmmoCount")?, "StartingAmmoCount")?;
    let max_stored = int(prop(&mut cx, "MaxStoredAmmo")?, "MaxStoredAmmo")?;
    let percent = match prop(&mut cx, "ReloadCompletePercent")? {
        Value::Float(f) if f.is_finite() => f64::from(f),
        other => return Err(bad(format!("ReloadCompletePercent holds {other:?}"))),
    };
    if matches!(prop(&mut cx, "bUseOverheatBehavior")?, Value::Bool(true)) {
        return Err(NotYet::not_ported("an overheat weapon's ammunition (bUseOverheatBehavior)", RECORD));
    }
    let resource = match prop(&mut cx, "AmmoResource")? {
        Value::Object(Some(o)) => Some(o),
        _ => None,
    };
    drop(cx);
    let ammo_resource = resource.map(|o| ow_vm::path_name::path_name(vm, o).unwrap_or_else(|_| format!("{o:?}")));
    if !(reload_time > 0.0) {
        return Err(bad(format!("ReloadTime is {reload_time}, not above 0")));
    }
    // ClipSize and ShotCost are integer attributes (their fold truncates); the value is whole already.
    let whole = |v: f64| v.clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i32;
    Ok(AmmoSpec {
        clip_size: whole(clip),
        shot_cost: whole(cost),
        starting_ammo: starting,
        max_stored_ammo: max_stored,
        reload_time,
        reload_complete_percent: percent,
        ammo_resource,
    })
}

/// How a reload was started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReloadKind {
    /// R (`PerformReload`).
    Manual,
    /// The refire tick on an empty magazine (`AbortRefireShared`).
    Automatic,
}

/// The weapon's script state, as far as ammunition needs it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WeaponState {
    Active,
    WeaponFiring,
    /// `elapsed` seconds into the reload; `refilled` once `AmmoReloaded` ran.
    WeaponReloading { elapsed: f64, refilled: bool, kind: ReloadKind },
}

/// What happened, for the run's log.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AmmoEvent {
    Shot,
    ReloadStarted(ReloadKind),
    Refilled,
    ReloadDone,
    /// `StopReloading`; whether the refill had run.
    ReloadStopped { refilled: bool },
    /// R that the game refuses, and why.
    ReloadRefused(&'static str),
    /// `PlayDryFireSound`; true for the press (`Active.BeginFire`), false for leaving the firing state empty.
    DryFire(bool),
}

/// One logged event: the step it happened on and the magazine and reserve right after it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AmmoLogEntry {
    pub step: u64,
    pub event: AmmoEvent,
    pub magazine: i32,
    pub reserve: i32,
}

/// The counts the report prints.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AmmoCounts {
    pub shots: u64,
    pub manual_reloads: u64,
    pub automatic_reloads: u64,
    pub refills: u64,
    pub reloads_done: u64,
    pub reloads_stopped: u64,
    pub reloads_refused: u64,
    pub dry_fires: u64,
}

impl AmmoCounts {
    /// Reloads that started, manual and automatic.
    pub fn reloads_started(&self) -> u64 {
        self.manual_reloads.saturating_add(self.automatic_reloads)
    }
}

/// The held weapon's ammunition between steps (module documentation, "The rules").
#[derive(Debug, Clone, PartialEq)]
pub struct Ammo {
    spec: AmmoSpec,
    /// `ReloadCnt`.
    magazine: i32,
    /// `StoredAmmo` (no pool: this is `GetAmmoCount()`).
    stored: i32,
    /// `AmmoNotInClip`.
    not_in_clip: i32,
    state: WeaponState,
    /// The refire time left, kept exactly as `crate::weapon::Gun` keeps its own (same steps, same trigger).
    cooldown: f64,
    trigger_before: bool,
    pub counts: AmmoCounts,
    /// Events since the last [`Ammo::take_events`].
    events: Vec<AmmoLogEntry>,
    /// Lane R4-LOADOUT hook: the player's ammo pool for the type's `AmmoResource`, shared by every weapon of that
    /// resource (`crate::loadout`); `None`: the no-pool path above. `LastReloadCnt` and `LastClipSize` (put-down and
    /// bring-up).
    pool: Option<crate::loadout::SharedPool>,
    last_reload_cnt: i32,
    last_clip_size: i32,
}

impl Ammo {
    /// The weapon as given to the player and readied (module documentation, "Start").
    pub fn new(spec: AmmoSpec) -> Ammo {
        let mut a = Ammo {
            spec,
            magazine: 0,
            stored: 0,
            not_in_clip: 0,
            state: WeaponState::Active,
            cooldown: 0.0,
            trigger_before: false,
            counts: AmmoCounts::default(),
            events: Vec::new(),
            pool: None,          // Lane R4-LOADOUT
            last_reload_cnt: 0,  // Lane R4-LOADOUT
            last_clip_size: 0,   // Lane R4-LOADOUT
        };
        a.add_ammo(a.spec.starting_ammo);
        a.ready_from_rounds();
        a
    }

    /// `GivenTo` for a readied weapon: the magazine from the rounds, and the put-down memory set from it.
    fn ready_from_rounds(&mut self) {
        self.magazine = self.spec.clip_size.min(self.ammo_count());
        self.not_in_clip = self.ammo_count() - self.magazine;
        self.last_reload_cnt = self.magazine; // Lane R4-LOADOUT
        self.last_clip_size = self.spec.clip_size; // Lane R4-LOADOUT
    }

    /// Lane R4-LOADOUT hook: the weapon given with the player's pool `pool` (`crate::loadout`, "Ammo pools"): its own
    /// `StoredAmmo` from `StartingAmmoCount` (capped by `MaxStoredAmmo`, the no-pool `AddAmmo`) when `add_starting`,
    /// else 0 (a save's weapon), added to the pool (`AssociateAmmoPool`), then readied (`GivenTo`).
    pub fn with_pool(spec: AmmoSpec, pool: crate::loadout::SharedPool, add_starting: bool) -> Ammo {
        let mut a = Ammo::new(AmmoSpec { starting_ammo: 0, ..spec.clone() });
        a.spec = spec;
        if add_starting {
            a.add_ammo(a.spec.starting_ammo);
        }
        let stored = std::mem::take(&mut a.stored);
        if stored > 0 {
            pool.borrow_mut().impulse(f64::from(stored));
        }
        a.pool = Some(pool);
        a.ready_from_rounds();
        a
    }

    /// Lane R4-LOADOUT hook: `TryPutDown` (`crate::loadout`, "Switching"): a reload stops, firing ends
    /// (`ForceEndFire`, with `WeaponFiring.EndState`'s dry fire), the magazine is remembered (`TryPutDownEx`) and the
    /// clip size with it (`WeaponPuttingDown.BeginState`).
    pub fn put_down(&mut self, step: u64) {
        self.stop_reloading(step);
        self.leave_firing(WeaponState::Active, step);
        self.cooldown = 0.0;
        self.trigger_before = false;
        self.last_reload_cnt = self.magazine;
        self.last_clip_size = self.spec.clip_size;
    }

    /// Lane R4-LOADOUT hook: `InitializeAmmoAfterBringUp`: a magazine that was full when put down is the clip size
    /// again, else the remembered count capped by the clip size; then capped by the rounds; `AmmoNotInClip` after it.
    pub fn bring_up(&mut self) {
        self.last_reload_cnt = if self.last_clip_size == self.last_reload_cnt {
            self.spec.clip_size
        } else {
            self.last_reload_cnt.min(self.spec.clip_size)
        };
        self.magazine = self.last_reload_cnt.min(self.ammo_count());
        self.not_in_clip = self.ammo_count() - self.magazine;
    }

    /// Lane R4-LOADOUT hook: `WeaponEquipped`: with an empty magazine and spare rounds a reload starts (`StartReload`,
    /// whose `BeginReload` tests what R's does).
    pub fn equipped(&mut self, step: u64) {
        self.state = WeaponState::Active;
        if !self.has_active_ammo() && self.has_spare_ammo() && self.may_reload() {
            self.start_reload(ReloadKind::Automatic, step);
        }
    }

    /// Lane R4-LOADOUT hook: the pool this weapon's rounds are in, when it has one.
    pub fn pool(&self) -> Option<&crate::loadout::SharedPool> {
        self.pool.as_ref()
    }

    pub fn spec(&self) -> &AmmoSpec {
        &self.spec
    }

    pub fn state(&self) -> WeaponState {
        self.state
    }

    pub fn magazine(&self) -> i32 {
        self.magazine
    }

    /// `AmmoNotInClip`: what the HUD shows after the slash.
    pub fn reserve(&self) -> i32 {
        self.not_in_clip
    }

    /// `GetAmmoCount()`: the pool's value as an integer (lane R4-LOADOUT), with no pool `StoredAmmo`.
    pub fn ammo_count(&self) -> i32 {
        match &self.pool {
            Some(p) => p.borrow().count(), // Lane R4-LOADOUT hook
            None => self.stored,
        }
    }

    /// The HUD's ammo input.
    pub fn hud(&self) -> crate::hud::Ammo {
        crate::hud::Ammo { magazine: self.magazine, magazine_size: self.spec.clip_size, reserve: self.not_in_clip }
    }

    pub fn reloading(&self) -> bool {
        matches!(self.state, WeaponState::WeaponReloading { .. })
    }

    /// The events since the last call.
    pub fn take_events(&mut self) -> Vec<AmmoLogEntry> {
        std::mem::take(&mut self.events)
    }

    /// `AddAmmo` with no pool and no overheat: `StoredAmmo` clamped to `0 ..= MaxStoredAmmo`.
    fn add_ammo(&mut self, amount: i32) {
        if let Some(p) = &self.pool {
            p.borrow_mut().impulse(f64::from(amount)); // Lane R4-LOADOUT hook: `AddCurrentValueImpulse`
            return;
        }
        let max = self.spec.max_stored_ammo.max(0);
        self.stored = self.stored.saturating_add(amount).clamp(0, max);
    }

    /// `HasAmmo` with no amount: rounds, or free shots.
    fn has_ammo(&self) -> bool {
        self.ammo_count() > 0 || self.spec.shot_cost <= 0
    }

    /// `HasActiveAmmo`: a round in the magazine, or free shots.
    fn has_active_ammo(&self) -> bool {
        self.magazine > 0 || self.spec.shot_cost <= 0
    }

    /// `HasSpareAmmo`: rounds outside the magazine, or a shot cost of exactly 0.
    fn has_spare_ammo(&self) -> bool {
        self.not_in_clip > 0 || self.spec.shot_cost == 0
    }

    /// `HasAnyAmmo`: rounds, or a shot cost of exactly 0.
    fn has_any_ammo(&self) -> bool {
        self.ammo_count() > 0 || self.spec.shot_cost == 0
    }

    fn event(&mut self, step: u64, e: AmmoEvent) {
        self.events.push(AmmoLogEntry { step, event: e, magazine: self.magazine, reserve: self.not_in_clip });
    }

    /// Leaves `WeaponFiring` for `next` (`WeaponFiring.EndState`: the dry fire with no rounds at all).
    fn leave_firing(&mut self, next: WeaponState, step: u64) {
        if self.state == WeaponState::WeaponFiring && !self.has_any_ammo() {
            self.counts.dry_fires += 1;
            self.event(step, AmmoEvent::DryFire(false));
        }
        self.state = next;
    }

    /// `BeginReload` / `BeginManualReload`'s test (no overheat: [`read_spec`] refuses those weapons).
    fn may_reload(&self) -> bool {
        self.magazine < self.spec.clip_size && self.has_spare_ammo()
    }

    fn start_reload(&mut self, kind: ReloadKind, step: u64) {
        match kind {
            ReloadKind::Manual => self.counts.manual_reloads += 1,
            ReloadKind::Automatic => self.counts.automatic_reloads += 1,
        }
        self.leave_firing(WeaponState::WeaponReloading { elapsed: 0.0, refilled: false, kind }, step);
        self.event(step, AmmoEvent::ReloadStarted(kind));
    }

    /// `AmmoReloaded`: the magazine from the rounds, `AmmoNotInClip` after it.
    fn refill(&mut self, step: u64) {
        let count = self.ammo_count();
        self.magazine = self.spec.clip_size.min(count);
        self.not_in_clip = count - self.magazine;
        self.counts.refills += 1;
        self.event(step, AmmoEvent::Refilled);
    }

    /// One simulation step of `dt` with the trigger held or not and R asked for or not. Returns the trigger the gun
    /// may see this step (module documentation, "The rules"). Call [`Ammo::on_shot`] when the gun fired.
    pub fn step(&mut self, trigger: bool, reload_asked: bool, dt: f64, step: u64) -> bool {
        let pressed = trigger && !self.trigger_before;
        self.trigger_before = trigger;
        if self.cooldown > 0.0 {
            self.cooldown -= dt;
        }
        // The reload's two timers.
        if let WeaponState::WeaponReloading { elapsed, refilled, kind } = self.state {
            let elapsed = elapsed + dt;
            let mut refilled = refilled;
            if !refilled && elapsed + READY >= self.spec.refill_delay() {
                self.refill(step);
                refilled = true;
            }
            self.state = WeaponState::WeaponReloading { elapsed, refilled, kind };
            if elapsed + READY >= self.spec.reload_time {
                self.state = WeaponState::Active;
                self.counts.reloads_done += 1;
                self.event(step, AmmoEvent::ReloadDone);
            }
        }
        // The refire tick.
        if self.state == WeaponState::WeaponFiring && self.cooldown <= READY {
            if !self.has_active_ammo() && self.has_spare_ammo() {
                self.start_reload(ReloadKind::Automatic, step);
            } else if !(self.has_ammo() && trigger) {
                self.leave_firing(WeaponState::Active, step);
            }
        }
        // R.
        if reload_asked {
            if self.reloading() {
                self.counts.reloads_refused += 1;
                self.event(step, AmmoEvent::ReloadRefused("already reloading"));
            } else if self.may_reload() {
                self.start_reload(ReloadKind::Manual, step);
            } else {
                self.counts.reloads_refused += 1;
                let why = if self.magazine >= self.spec.clip_size { "the magazine is full" } else { "no rounds in reserve" };
                self.event(step, AmmoEvent::ReloadRefused(why));
            }
        }
        // A press while ready with no rounds at all.
        if pressed && self.state == WeaponState::Active && !self.has_ammo() {
            self.counts.dry_fires += 1;
            self.event(step, AmmoEvent::DryFire(true));
        }
        let gate = trigger && !self.reloading() && self.magazine > 0 && self.has_ammo();
        if !gate && self.cooldown < 0.0 {
            self.cooldown = 0.0;
        }
        gate
    }

    /// The gun fired on this step (`SharedFireAmmunition`); `interval` is the refire time the gun added.
    pub fn on_shot(&mut self, interval: f64, step: u64) {
        let count = self.ammo_count();
        self.magazine = (self.magazine.min(self.spec.clip_size.min(count)) - self.spec.shot_cost).max(0);
        self.add_ammo(self.spec.shot_cost.saturating_neg());
        self.not_in_clip = self.ammo_count() - self.magazine;
        self.cooldown += interval;
        self.state = WeaponState::WeaponFiring;
        self.counts.shots += 1;
        self.event(step, AmmoEvent::Shot);
    }

    /// `StopReloading`: a reload in progress ends where it is (module documentation, "Cancelling").
    pub fn stop_reloading(&mut self, step: u64) {
        if let WeaponState::WeaponReloading { refilled, .. } = self.state {
            self.state = WeaponState::Active;
            self.counts.reloads_stopped += 1;
            self.event(step, AmmoEvent::ReloadStopped { refilled });
        }
    }

    /// Lane R5-MELEE-GRENADE hook: a shared weapon action starts (`crate::melee`): the reload stops
    /// (`StopReloading`) and the weapon leaves the firing state for `WeaponBusy` (`WeaponFiring.EndState`'s dry fire
    /// included); the refire time already counting goes on, as the gun's does.
    pub fn begin_busy(&mut self, step: u64) {
        self.stop_reloading(step);
        self.leave_firing(WeaponState::Active, step);
        self.trigger_before = false;
    }

    /// Lane R5-MELEE-GRENADE hook: `WeaponActionComplete`'s `CheckReload`: with an empty magazine (`NeedToReload`)
    /// `PerformReload(True)` starts a reload when `BeginReload`'s test passes. Returns whether one started.
    pub fn check_reload(&mut self, step: u64) -> bool {
        if self.state == WeaponState::Active && !self.has_active_ammo() && self.may_reload() {
            self.start_reload(ReloadKind::Automatic, step);
            return true;
        }
        false
    }

    /// Lane R5-MELEE-GRENADE hook: whether the weapon is in its firing state.
    pub fn firing(&self) -> bool {
        self.state == WeaponState::WeaponFiring
    }

    /// One event's log text.
    pub fn event_text(&self, e: &AmmoEvent) -> String {
        match e {
            AmmoEvent::Shot => "shot".to_string(),
            AmmoEvent::ReloadStarted(ReloadKind::Manual) => {
                format!("reload started (manual, R), {} s", ow_core::fmt::fmt_f(self.spec.reload_time, 4))
            }
            AmmoEvent::ReloadStarted(ReloadKind::Automatic) => {
                format!("reload started (automatic, empty magazine), {} s", ow_core::fmt::fmt_f(self.spec.reload_time, 4))
            }
            AmmoEvent::Refilled => "magazine refilled (AmmoReloaded)".to_string(),
            AmmoEvent::ReloadDone => "reload done (ReloadDone)".to_string(),
            AmmoEvent::ReloadStopped { refilled } => format!("reload stopped (refilled before: {refilled})"),
            AmmoEvent::ReloadRefused(why) => format!("R refused: {why}"),
            AmmoEvent::DryFire(true) => "dry fire (pressed with no rounds)".to_string(),
            AmmoEvent::DryFire(false) => "dry fire (stopped firing with no rounds)".to_string(),
        }
    }

    /// The summary line.
    pub fn summary(&self) -> String {
        let c = &self.counts;
        format!(
            "magazine {}/{}, reserve {}; shots {}, reloads started {} (manual {}, automatic {}), refills {}, done {}, \
             stopped {}, R refused {}, dry fires {}",
            self.magazine,
            self.spec.clip_size,
            self.not_in_clip,
            c.shots,
            c.reloads_started(),
            c.manual_reloads,
            c.automatic_reloads,
            c.refills,
            c.reloads_done,
            c.reloads_stopped,
            c.reloads_refused,
            c.dry_fires
        )
    }
}

/// Whether a play-script segment asks for a reload on its first tick: its name's first word is `reload` (a host
/// convention for scripted runs; the script format has no key column for R).
pub fn segment_asks_reload(name: &str) -> bool {
    name.split_whitespace().next() == Some("reload")
}

#[cfg(test)]
mod tests;
