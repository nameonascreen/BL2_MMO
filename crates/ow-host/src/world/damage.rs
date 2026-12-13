//! Lane R6-DAMAGE (BL2_MMO fork, AI-assisted, Claude Code). Play's hits on the world's pawns: the gun's shots, the
//! melee hit and the grenade's explosion reach the pawn's own script `TakeDamage` on the world VM, so health, shields,
//! hit regions, flinches, the AI's reaction and death are the game's script and the combat natives
//! (`ow_combat::hit`), not play's. Decision: [`RECORD`].
//!
//! **Tools.** bl-sdk live reads and REA are not installed on this machine: nothing here was read from the running
//! game or decoded with REA, and nothing stands in for them. The script was read with `research/script_disasm.py`
//! (listings under ignored `local/analysis/r6-damage/`, none reproduced); the natives the chain reaches are the ones
//! `ow_combat` already binds from the own-words notes (NATIVE_DAMAGE_DEATH.md, NATIVE_COMBAT_GROUNDWORK.md).
//! **Every rule is UNVERIFIED in the running game.**
//!
//! **How a hit lands** (the installed script, in order): `WillowAIPawn.TakeDamage` (a vehicle occupant that may not
//! be hurt returns) -> `WillowPawn.TakeDamage` (travel countdown, momentum, shield noted) -> `Pawn.TakeDamage`
//! (`PawnCheckTakeDamagePreconditions`, friendly fire through the game info, `ReduceDamage`, `AdjustDamage`: the
//! damage pipeline's level, source, element, hit region and critical, armour and surface stages, the shield first,
//! then `SetHealth`, `NotifyTakeHit` -> `OnTakeDamage`, `TookDamageFromEnemy`, then `HandleHealthDepleted` -> `Died`
//! at zero health or `HandleMomentum` and `PlayHit`) -> back in `WillowAIPawn.TakeDamage`: `StartCringe` (the
//! flinch), `CheckInjured`, `PlayHardFlinch` when the damage type's `bCauseHardFlinch` and `HardFlinchPercent` say
//! so, and the mind's `NotifyAttackedBy` (the AI turns on its attacker). This module only builds the call: the
//! victim, the instigator (the local player's controller), the damage, the damage type definition and source class
//! the hit's own definition names, the hit location, momentum and bone ([`ow_combat::hit::HitPlace`]).
//!
//! **What each hit carries:**
//! - the gun: the play weapon built again in the world VM from its weapon file (`ow_items::stats`, as
//!   `ow-package --combat-run weapon:` builds it), its fire mode 0 set up by the script's rule, then
//!   `ow_combat::hit::shot::plan_shot`: the pellet damage, `InstantHitDamageTypes[0]` (the source class), the damage
//!   type definition and the impact definition, the weapon as causer; one `TakeDamage` per pellet (the live record of
//!   PROJECTILE_FIRING_PATTERNS_LIVE.md R6). Play has no spread, so every pellet of a shot meets the same pawn
//!   (UNVERIFIED);
//! - the melee: the melee definition's evaluated `Damage`, its `DamageTypeDefinition` and `DamageSource` class, the
//!   knockback momentum;
//! - the grenade: each victim's scaled damage and momentum (`crate::grenade`), the explosion definition's
//!   `DamageTypeDef` and `DamageSource` class.
//!
//! **Which pawns a gun can hit** ([`PawnVitals`], [`HitShape`]): a zero-extent line test meets a pawn primitive whose
//! `BlockZeroExtent` is set (NATIVE_LINK7_LINE_CHECK.md section 4). The pawn's `CylinderComponent` with it set is
//! tested as its cylinder (`ow_combat::pawn_shape`). The skeletal mesh with it set selects its physics asset's
//! bodies, posed (the same note, outlined, not read further): that test is not ported, so such a pawn is tested
//! against its cylinder and every hit on it is labelled `cylinder stand-in for the physics asset`, with no bone (the
//! default hit region, no critical). A pawn with neither flag set is not hit by a line.

use std::collections::BTreeMap;
use std::sync::Mutex;

use ow_attr::api::EvalCx;
use ow_core::DetMap;
use ow_object::heap::Origin;
use ow_object::ids::{ObjRef, PropAddr};
use ow_object::value::Value;
use ow_vm::api::Vm;
use ow_vm::error::VmError;

/// The decision this module answers to.
pub const RECORD: &str = "docs/decisions/2026-12/2026-12-09-04-play-hits-reach-the-world-pawns-through-their-own-script.md";

/// Which play action a hit comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitKind {
    Gun,
    Melee,
    Grenade,
}

impl HitKind {
    pub fn label(self) -> &'static str {
        match self {
            HitKind::Gun => "gun",
            HitKind::Melee => "melee",
            HitKind::Grenade => "grenade",
        }
    }
}

/// One hit play sends to the world (plain data: it crosses to the world thread).
#[derive(Debug, Clone, PartialEq)]
pub struct PawnHit {
    pub kind: HitKind,
    pub step: u64,
    /// The victim's object path (`crate::world::PawnActor::path`).
    pub path: String,
    /// The damage, for melee and grenade (evaluated by play from their definitions); the gun's comes from the weapon
    /// built in the world.
    pub damage: Option<f64>,
    /// The damage type definition's path and the damage source class's path, for melee and grenade.
    pub damage_type: Option<String>,
    pub source: Option<String>,
    /// The gun's weapon label ([`register_weapon`]).
    pub weapon: Option<String>,
    pub location: Option<[f64; 3]>,
    pub momentum: [f64; 3],
    pub bone: Option<String>,
    /// How the pawn was found (for the log): `cylinder`, `cylinder stand-in for the physics asset`, `melee cone`,
    /// `explosion radius`.
    pub shape: String,
}

/// What a hit did on the world, as plain data.
#[derive(Debug, Clone, PartialEq)]
pub struct HitOutcome {
    pub hit: PawnHit,
    pub result: Result<Applied, String>,
}

/// What `TakeDamage` did to the pawn (one entry per pellet for the gun, summed).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Applied {
    pub pellets: u32,
    pub arriving: f64,
    pub applied: f64,
    pub shield_damage: f64,
    pub health_before: f64,
    pub health_after: f64,
    pub shield_before: Option<f64>,
    pub shield_after: Option<f64>,
    pub state_before: String,
    pub state_after: String,
    /// The reaction functions the chain entered, in first-call order ([`REACTIONS`]).
    pub reactions: Vec<String>,
    /// The mind's `Enemy` before and after (object paths), when the pawn has a controller.
    pub enemy_before: Option<String>,
    pub enemy_after: Option<String>,
    /// The pawn is still listed and not destroyed after the hit (the body is kept).
    pub kept: bool,
    pub damage_type: String,
    pub source: String,
    /// Where the chain stopped, when it did not finish (the error of the first pellet that stopped).
    pub stopped: Option<String>,
    /// Lane R7-ENEMY: the death special move the script chose, when the pawn is dying after the hit.
    pub death_move: Option<DeathMove>,
}

/// The script and native functions whose call the log reports as the pawn's reaction (matched by function name).
pub const REACTIONS: &[&str] = &[
    "PawnCheckTakeDamagePreconditions",
    "AdjustDamage",
    "SetHealth",
    "NotifyTakeHit",
    "TookDamageFromEnemy",
    "StartCringe",
    "CheckInjured",
    "PlayHardFlinch",
    "NotifyAttackedBy",
    "HandleMomentum",
    "PlayHit",
    "HandleHealthDepleted",
    "Died",
    "PlayDying",
    "PlayDeathAnim",
];

impl HitOutcome {
    pub fn text(&self) -> String {
        let h = &self.hit;
        let f = |x: f64| ow_core::fmt::fmt_f(x, 2);
        let head = format!("damage ({}) step {}: {} via {}", h.kind.label(), h.step, h.path, h.shape);
        match &self.result {
            Err(e) => format!("{head}: not applied: {e}"),
            Ok(a) => format!(
                "{head}: {} pellet(s), arriving {}, applied {} (shield {}); health {} -> {}{}; state {} -> {}; type {}, \
                 source {}; AI {} -> {}; body {}; reactions: {}",
                a.pellets,
                f(a.arriving),
                f(a.applied),
                f(a.shield_damage),
                f(a.health_before),
                f(a.health_after),
                match (a.shield_before, a.shield_after) {
                    (Some(b), Some(c)) => format!(", shield {} -> {}", f(b), f(c)),
                    _ => String::new(),
                },
                a.state_before,
                a.state_after,
                a.damage_type,
                a.source,
                a.enemy_before.as_deref().unwrap_or("none"),
                a.enemy_after.as_deref().unwrap_or("none"),
                if a.kept { "kept" } else { "gone" },
                if a.reactions.is_empty() { "none".to_string() } else { a.reactions.join(", ") },
            ) + &a.death_move.as_ref().map_or_else(String::new, |m| format!("; death move {} (clip {})", m.path, if m.clip.is_empty() { "not read" } else { &m.clip }))
                + &a.stopped.as_ref().map_or_else(String::new, |e| format!("; TakeDamage stopped after {} whole pellet(s): {e}", a.pellets)),
        }
    }
}

// ------------------------------------------------------------------------------------------------- play's side

/// The run's counts of hits on world pawns.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DamageCounts {
    /// Gun shots whose line met a pawn shape before the level, and the others.
    pub shots_on_pawns: u64,
    pub shots_missed: u64,
    /// Hits the world applied (TakeDamage ran, or stopped after changing health), not applied, and the pawns whose
    /// death began.
    pub applied: u64,
    pub refused: u64,
    pub deaths: u64,
}

impl DamageCounts {
    pub fn count(&mut self, o: &HitOutcome) {
        match &o.result {
            Ok(a) if a.stopped.is_some() && a.health_after == a.health_before => self.refused += 1,
            Ok(a) => {
                self.applied += 1;
                if a.state_after == "Dying" && a.state_before != "Dying" {
                    self.deaths += 1;
                }
            }
            Err(_) => self.refused += 1,
        }
    }

    pub fn text(&self) -> String {
        format!(
            "{} shots met a pawn, {} did not; hits applied {}, not applied {}; deaths begun {}",
            self.shots_on_pawns, self.shots_missed, self.applied, self.refused, self.deaths
        )
    }
}

/// Whether a pawn is the player's own (never a target of play's hits).
pub fn is_player_pawn(p: &crate::world::PawnActor) -> bool {
    p.class.ends_with("WillowPlayerPawn")
}

/// The gun's hit (module documentation, "Which pawns a gun can hit"): the nearest pawn shape the line from `origin`
/// along the unit `direction` meets within `length` (the level's hit distance, or the range), as a hit for the world.
pub fn gun_hit(
    step: u64,
    origin: [f64; 3],
    direction: [f64; 3],
    length: f64,
    pawns: &[crate::world::PawnActor],
    weapon: Option<String>,
) -> Option<PawnHit> {
    use ow_combat::pawn_shape::{Cylinder, nearest};
    let shapes: Vec<(usize, Cylinder)> = pawns
        .iter()
        .enumerate()
        .filter(|(_, p)| !is_player_pawn(p) && p.vitals.shape != HitShape::None)
        .filter_map(|(i, p)| {
            let (r, h) = p.vitals.cylinder?;
            Some((i, Cylinder { centre: p.location.map(f64::from), radius: f64::from(r), half_height: f64::from(h) }))
        })
        .collect();
    let (i, entry) = nearest(origin, direction, length, &shapes)?;
    let p = &pawns[i];
    Some(PawnHit {
        kind: HitKind::Gun,
        step,
        path: p.path.clone(),
        damage: None,
        damage_type: None,
        source: None,
        weapon,
        location: Some(entry.point),
        // The bullet's momentum (`InstantHitMomentum` times the direction) is not read: zero (UNVERIFIED).
        momentum: [0.0; 3],
        bone: None,
        shape: match p.vitals.shape {
            HitShape::Cylinder => "cylinder".into(),
            _ => "cylinder stand-in for the physics asset".into(),
        },
    })
}

// ------------------------------------------------------------------------------------------------- weapons

/// The play weapons by label (their definition path), so the world can build the held one again.
static WEAPONS: Mutex<BTreeMap<String, ow_items::data::WeaponSpec>> = Mutex::new(BTreeMap::new());

/// Lane R6-DAMAGE: remembers the weapon file `spec` under `label` (the loadout's slot label).
pub fn register_weapon(label: &str, spec: &ow_items::data::WeaponSpec) {
    if let Ok(mut m) = WEAPONS.lock() {
        m.insert(label.to_string(), spec.clone());
    }
}

fn weapon_spec(label: &str) -> Option<ow_items::data::WeaponSpec> {
    WEAPONS.lock().ok().and_then(|m| m.get(label).cloned())
}

/// The world thread's state: the weapons built in the world VM, by label (or why not).
#[derive(Default)]
pub struct DamageWorld {
    built: BTreeMap<String, Result<(ObjRef, Option<ObjRef>), String>>,
    /// Pawns outside the world's actor list that play may hit (the test enemy).
    pub extra: Vec<ObjRef>,
}

fn vm_text(e: VmError) -> String {
    e.to_string()
}

/// Builds the weapon `spec` in the world VM and sets up its fire mode 0 (as `--combat-run weapon:` does).
fn build_weapon(vm: &mut Vm, spec: &ow_items::data::WeaponSpec) -> Result<(ObjRef, Option<ObjRef>), String> {
    use ow_items::data::{WeaponSlot, weapon_definition_data};
    let data = weapon_definition_data(spec).map_err(|e| e.to_string())?;
    let sys = vm.attrs.clone();
    let weapon = {
        let mut cx = EvalCx::new(vm);
        ow_items::stats::instantiate_stats(&data, spec.level, &sys, &mut cx, &DetMap::new()).map_err(|e| e.to_string())?.object
    };
    let weapon_type = ow_combat::hit::stock_object(vm, data.definition.as_str()).map_err(vm_text)?;
    let mut part = |slot: WeaponSlot| -> Result<Option<ObjRef>, String> {
        match data.weapon_part(slot) {
            Ok(Some(p)) => ow_combat::hit::stock_object(vm, p.as_str()).map(Some).map_err(vm_text),
            Ok(None) => Ok(None),
            Err(e) => Err(e.to_string()),
        }
    };
    let elemental = part(WeaponSlot::Elemental)?;
    let barrel = part(WeaponSlot::Barrel)?;
    let parts = ow_combat::hit::shot::WeaponParts::new(weapon_type, elemental, barrel);
    ow_combat::hit::shot::initialize_fire_mode(vm, weapon, &parts).map_err(vm_text)?;
    let mode = ow_combat::hit::shot::firing_mode(vm, &parts).map_err(vm_text)?;
    Ok((weapon, mode))
}

// ------------------------------------------------------------------------------------------------- reads

fn read(vm: &Vm, o: ObjRef, n: &str) -> Option<Value> {
    let c = vm.space.heap.get(o).ok()?.class;
    let p = vm.space.prop(c, n)?;
    vm.space.read(o, PropAddr::scalar(p)).ok().cloned()
}

fn object(vm: &Vm, o: ObjRef, n: &str) -> Option<ObjRef> {
    match read(vm, o, n)? {
        Value::Object(x) => x,
        _ => None,
    }
}

fn number(vm: &Vm, o: ObjRef, n: &str) -> Option<f64> {
    match read(vm, o, n)? {
        Value::Float(x) => Some(f64::from(x)),
        Value::Int(x) => Some(f64::from(x)),
        _ => None,
    }
}

fn flag(vm: &Vm, o: ObjRef, n: &str) -> Option<bool> {
    match read(vm, o, n)? {
        Value::Bool(b) => Some(b),
        _ => None,
    }
}

/// Which shape a zero-extent line meets on a pawn (module documentation).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HitShape {
    /// The cylinder blocks zero-extent lines.
    Cylinder,
    /// Only the skeletal mesh does: its physics asset's bodies (not ported; tested as the cylinder, labelled).
    PhysicsAsset,
    /// Neither does, or the flags were not read.
    #[default]
    None,
}

/// A world pawn's collision and vitals as play sees them after a tick.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PawnVitals {
    /// The `CylinderComponent`'s `CollisionRadius` and `CollisionHeight` (half height), uu.
    pub cylinder: Option<(f32, f32)>,
    pub shape: HitShape,
    /// (current, maximum).
    pub health: Option<(f32, f32)>,
    pub shield: Option<(f32, f32)>,
    /// The pawn's script state, when it is in one (`Dying` after death).
    pub state: Option<String>,
    /// Lane R7-ENEMY: the death special move the script chose (`WillowPawn.CurrentDeathAnimation`, written by
    /// `PlayDeathAnim`), as the drawer plays it; `None` before death or where it is unset.
    pub death_move: Option<DeathMove>,
}

/// Lane R7-ENEMY: a death special move definition as the drawer plays it (`crate::anim::pawns::enemy`): its path and
/// the fields a target special move carries (`AnimName`, `AnimNodeName`, `PlayRate`, `BlendInTime`, `EndingCondition`'s
/// value name), read from the world VM after the tick. A field that does not read is left at its default.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DeathMove {
    pub path: String,
    pub clip: String,
    pub node: String,
    pub rate: f32,
    pub blend_in: f32,
    pub ending: Option<String>,
}

fn name_text(vm: &Vm, o: ObjRef, n: &str) -> Option<String> {
    match read(vm, o, n)? {
        Value::Name(x) => Some(vm.space.names.text(x).into_owned()),
        _ => None,
    }
}

fn enum_text(vm: &Vm, o: ObjRef, n: &str) -> Option<String> {
    let class = vm.space.heap.get(o).ok()?.class;
    let p = vm.space.prop(class, n)?;
    let Value::Byte(b) = vm.space.read(o, PropAddr::scalar(p)).ok()? else { return None };
    let ow_object::layout::PropKind::Byte { enum_: Some(e) } = &vm.space.classes.decl(p)?.kind else { return Some(b.to_string()) };
    let values = vm.space.classes.enum_layout(*e)?.values();
    Some(values.get(usize::from(*b)).map_or_else(|| b.to_string(), |x| vm.space.names.text(*x).into_owned()))
}

/// Lane R7-ENEMY: the value of field `name` of struct value `v` (by the struct's layout).
pub fn struct_field(space: &ow_object::heap::ObjectSpace, v: &Value, name: &str) -> Option<Value> {
    let s = v.as_struct()?;
    let id = space.names.find(name)?;
    let (index, _) = space.classes.struct_layout(s.ty)?.field(id)?;
    s.fields.get(usize::try_from(index).ok()?).cloned()
}

/// Lane R7-ENEMY: a `SpecialMoveRandom`'s stand-in pick: the first `RandomList` entry with a positive `Weight`, its
/// `SMD`. The game picks at random by weight in a native that is not read; the drawer cannot reproduce that draw, so
/// it takes the first eligible entry (a host choice, UNVERIFIED). `None` for a definition with no `RandomList`.
pub fn random_pick(space: &ow_object::heap::ObjectSpace, m: ObjRef) -> Option<ObjRef> {
    let class = space.heap.get(m).ok()?.class;
    let p = space.prop(class, "RandomList")?;
    let Value::Array(list) = space.read(m, PropAddr::scalar(p)).ok()? else { return None };
    list.iter().find_map(|e| {
        let weight = match struct_field(space, e, "Weight")? {
            Value::Float(w) => f64::from(w),
            Value::Int(w) => f64::from(w),
            _ => 0.0,
        };
        match struct_field(space, e, "SMD")? {
            Value::Object(Some(o)) if weight > 0.0 => Some(o),
            _ => None,
        }
    })
}

/// Lane R7-ENEMY: [`DeathMove`] of `pawn` (reads only; an unloaded definition gives its path alone). A
/// `SpecialMoveRandom` is read through [`random_pick`], its path reported as `<random> -> <picked>`.
pub fn death_move(vm: &Vm, pawn: ObjRef) -> Option<DeathMove> {
    let chosen = object(vm, pawn, "CurrentDeathAnimation")?;
    let named = |o: ObjRef| vm.defs.handle_path(o).unwrap_or_else(|| path_or_none(vm, Some(o)));
    let (m, path) = match random_pick(&vm.space, chosen) {
        Some(p) => (p, format!("{} -> {}", named(chosen), named(p))),
        None => (chosen, named(chosen)),
    };
    if vm.defs.is_unloaded(&vm.space, m) {
        return Some(DeathMove { path, rate: 1.0, ..DeathMove::default() });
    }
    #[allow(clippy::cast_possible_truncation)]
    Some(DeathMove {
        path,
        clip: name_text(vm, m, "AnimName").unwrap_or_default(),
        node: name_text(vm, m, "AnimNodeName").filter(|n| n != "None").unwrap_or_default(),
        rate: number(vm, m, "PlayRate").map_or(1.0, |r| r as f32),
        blend_in: number(vm, m, "BlendInTime").map_or(0.0, |r| r as f32),
        ending: enum_text(vm, m, "EndingCondition"),
    })
}

impl PawnVitals {
    /// The pawn's death has begun (`Pawn.Died` moves it to the `Dying` state) or its health reads 0.
    pub fn dead(&self) -> bool {
        self.state.as_deref() == Some("Dying") || self.health.is_some_and(|(c, m)| m > 0.0 && c <= 0.0)
    }
}

/// Reads [`PawnVitals`] of `pawn` (read only: no script runs).
pub fn pawn_vitals(vm: &Vm, pawn: ObjRef) -> PawnVitals {
    let cylinder_component = object(vm, pawn, "CylinderComponent");
    let cylinder = cylinder_component.and_then(|c| {
        let r = number(vm, c, "CollisionRadius")?;
        let h = number(vm, c, "CollisionHeight")?;
        #[allow(clippy::cast_possible_truncation)]
        Some((r as f32, h as f32))
    });
    let cylinder_blocks = cylinder_component.and_then(|c| flag(vm, c, "BlockZeroExtent")).unwrap_or(false);
    let mesh_blocks = object(vm, pawn, "Mesh").and_then(|m| flag(vm, m, "BlockZeroExtent")).unwrap_or(false);
    let shape = if cylinder_blocks {
        HitShape::Cylinder
    } else if mesh_blocks {
        HitShape::PhysicsAsset
    } else {
        HitShape::None
    };
    let state = vm.space.heap.get(pawn).ok().and_then(|o| o.state).map(|s| vm.space.names.text(s).into_owned());
    if std::env::var_os("OW_SHIELD_TRACE").is_some() {
        let r = vm.space.heap.get(pawn).ok().map(|o| o.class).and_then(|c| vm.space.prop(c, "ShieldArmor")).and_then(|p| vm.space.read(pawn, ow_object::ids::PropAddr::scalar(p)).ok().cloned());
        eprintln!("shield trace: {:?}; ShieldArmor {:?}", ow_combat::bcyl_tail::shield(vm, pawn), r);
    }
    PawnVitals {
        cylinder,
        shape,
        health: ow_combat::links5_13_14::victim_health_off(vm, pawn).ok(),
        shield: ow_combat::bcyl_tail::shield(vm, pawn).ok().filter(|(_, m)| *m > 0.0),
        death_move: if state.as_deref() == Some("Dying") { death_move(vm, pawn) } else { None }, // Lane R7-ENEMY
        state,
    }
}

/// The object path the play mode names a placed actor by (`crate::world::PawnActor::path`).
pub fn actor_path(vm: &Vm, o: ObjRef) -> Option<String> {
    match vm.space.heap.get(o).ok()?.origin {
        Origin::Export { package, index } | Origin::Resource { package, index } => {
            let pkg = vm.defs.packages().get(package);
            Some(format!("{}.{}", pkg.name, pkg.path_of(index).unwrap_or_default()))
        }
        // Lane R7-ENEMY: the test enemy by its fixed path ([`TEST_ENEMY_PATH`]), so the drawer can load it before it spawns.
        _ if TEST_ENEMY_OBJ.lock().ok().and_then(|g| *g) == Some(o) => Some(TEST_ENEMY_PATH.to_string()),
        // Lane R12-POPULATION: a population actor by its host label (`crate::population::label`).
        _ if crate::population::label(o).is_some() => crate::population::label(o),
        // Lane R7-ENEMY: an actor the world's `Spawn` made carries no name (it is made with an empty one), so its path
        // is empty; it is then named by its class and its heap slot (`<class>@<slot>`, a host label, unique while the
        // actor lives), so play can name it in a hit.
        _ => {
            let path = ow_vm::path_name::path_name(vm, o).ok().filter(|p| !p.is_empty() && !p.ends_with('.'));
            path.or_else(|| Some(format!("{}@{}", ow_attr::eval::class_path(&vm.space, o), o.index())))
        }
    }
}

fn find_pawn(vm: &Vm, path: &str, extra: &[ObjRef]) -> Option<ObjRef> {
    let actors = ow_world::actors::actors_of(vm).ok()?;
    let mut list = actors.try_borrow().ok()?.list().to_vec();
    list.extend_from_slice(extra);
    list.into_iter().find(|o| {
        !ow_world::actors::is_destroyed(&vm.space, *o).unwrap_or(true) && actor_path(vm, *o).as_deref() == Some(path)
    })
}

/// The local player's controller and pawn.
fn local_player(vm: &Vm) -> Option<(ObjRef, Option<ObjRef>)> {
    let pc = vm.service::<ow_world::actors::Actors>()?.try_borrow().ok()?.local_players().first().copied()?;
    Some((pc, object(vm, pc, "Pawn")))
}

fn class_path(vm: &Vm, c: Option<ow_object::ids::ClassId>) -> String {
    c.and_then(|c| vm.space.classes.get_layout(c).map(|l| l.path().to_string())).unwrap_or_else(|| "none".into())
}

fn path_or_none(vm: &Vm, o: Option<ObjRef>) -> String {
    o.and_then(|o| ow_vm::path_name::path_name(vm, o).ok()).unwrap_or_else(|| "none".into())
}

/// The AI's attention after a hit: its component's `LastAttacker` and `CurrentTarget` and the number of target records
/// (`WillowAIPawn.MyWillowMind` -> `AIComponent`), else the controller's `Enemy`.
fn enemy_of(vm: &Vm, pawn: ObjRef) -> Option<String> {
    let label = |o: Option<ObjRef>| o.map_or_else(|| "none".to_string(), |o| ow_attr::eval::class_path(&vm.space, o));
    if let Some(component) = object(vm, pawn, "MyWillowMind").and_then(|m| object(vm, m, "AIComponent")) {
        let targets = match read(vm, component, "Targets") {
            Some(Value::Array(a)) => a.len(),
            _ => 0,
        };
        return Some(format!(
            "last attacker {}, current target {}, {targets} target record(s)",
            label(object(vm, component, "LastAttacker")),
            label(object(vm, component, "CurrentTarget")),
        ));
    }
    let controller = object(vm, pawn, "Controller")?;
    Some(format!("Enemy {}", label(object(vm, controller, "Enemy"))))
}

// ------------------------------------------------------------------------------------------------- applying

impl DamageWorld {
    /// Applies `hits` in order on the world VM (module documentation); one outcome per hit.
    pub fn apply(&mut self, vm: &mut Vm, hits: Vec<PawnHit>) -> Vec<HitOutcome> {
        hits.into_iter()
            .map(|hit| {
                let result = self.apply_one(vm, &hit);
                HitOutcome { hit, result }
            })
            .collect()
    }

    fn apply_one(&mut self, vm: &mut Vm, hit: &PawnHit) -> Result<Applied, String> {
        let victim = find_pawn(vm, &hit.path, &self.extra).ok_or("the pawn is not in the world's actor list (destroyed?)")?;
        let (controller, player_pawn) = local_player(vm).ok_or("no local player controller (the instigator)")?;
        let place = ow_combat::hit::HitPlace::new(hit.location, hit.momentum, hit.bone.clone());
        // What to call TakeDamage with: (pellets, damage, damage type, source class, shot parts).
        let (pellets, damage, damage_type, source, parts) = match hit.kind {
            HitKind::Gun => {
                let label = hit.weapon.as_deref().ok_or("the shot names no weapon")?;
                if !self.built.contains_key(label) {
                    let built = match weapon_spec(label) {
                        Some(spec) => build_weapon(vm, &spec),
                        None => Err(format!("the weapon {label} was not registered")),
                    };
                    self.built.insert(label.to_string(), built);
                }
                let (weapon, mode) = self.built[label].clone().map_err(|e| format!("the weapon in the world: {e}"))?;
                // Lane R7-ENEMY: the weapon is the hit's causer, and the chain asks a causer for its instigator
                // (`Actor.GetInstigator`); a held weapon's `Instigator` is its holder's pawn (public UE3 inventory),
                // so the weapon built here is given the local player's pawn. A host setting, UNVERIFIED.
                set_instigator(vm, weapon, player_pawn);
                let batch = ow_combat::hit::shot::plan_shot(vm, weapon, mode, player_pawn)
                    .map_err(|e| format!("the shot: {e}"))?
                    .ok_or("the weapon has no firing mode (InstantFire fires no pellet)")?;
                let pellets = u32::try_from(batch.pellets.max(0)).unwrap_or(0);
                let s = batch.shot;
                (pellets, s.damage, s.damage_type, Some(s.source), s.parts)
            }
            HitKind::Melee | HitKind::Grenade => {
                let damage = hit.damage.ok_or("the hit's damage was not evaluated")?;
                let damage_type = match hit.damage_type.as_deref() {
                    Some(p) => Some(ow_combat::hit::stock_object(vm, p).map_err(vm_text)?),
                    None => None,
                };
                let source = match hit.source.as_deref() {
                    Some(p) => Some(vm.find_class(p).map_err(vm_text)?),
                    None => None,
                };
                (1, damage, damage_type, source, ow_combat::hit::ShotParts::default())
            }
        };
        let before = pawn_vitals(vm, victim);
        let mut out = Applied {
            pellets: 0,
            health_before: before.health.map_or(0.0, |(c, _)| f64::from(c)),
            shield_before: before.shield.map(|(c, _)| f64::from(c)),
            state_before: before.state.clone().unwrap_or_else(|| "none".into()),
            enemy_before: enemy_of(vm, victim),
            damage_type: path_or_none(vm, damage_type),
            source: class_path(vm, source),
            ..Applied::default()
        };
        let mut first_error = None;
        for _ in 0..pellets {
            match ow_combat::hit::hit_placed(vm, victim, Some(controller), damage, damage_type, source, parts, &place) {
                Ok(r) => {
                    out.pellets += 1;
                    out.arriving += r.arriving;
                    out.applied += r.applied;
                    out.shield_damage += r.shield_damage;
                    for f in &r.order {
                        let name = f.rsplit('.').next().unwrap_or(f);
                        if REACTIONS.contains(&name) && !out.reactions.iter().any(|x| x == name) {
                            out.reactions.push(name.to_string());
                        }
                    }
                }
                Err(e) => {
                    first_error = Some(e.to_string());
                    break;
                }
            }
        }
        // Lane R7-ENEMY: the drawer reads the death move's clip; a `SpecialMoveRandom`'s picked entry the store has not
        // loaded is loaded here (a host read for the drawing, after the chain; nothing of the chain reads it).
        if let Some(chosen) = object(vm, victim, "CurrentDeathAnimation")
            && let Some(picked) = random_pick(&vm.space, chosen)
            && vm.defs.is_unloaded(&vm.space, picked)
        {
            let _ = vm.defs.ensure_loaded(&mut vm.space, picked);
            let log = vm.defs.take_log();
            vm.log.extend(log);
        }
        let after = pawn_vitals(vm, victim);
        out.health_after = after.health.map_or(0.0, |(c, _)| f64::from(c));
        out.shield_after = after.shield.map(|(c, _)| f64::from(c));
        out.state_after = after.state.unwrap_or_else(|| "none".into());
        out.death_move = after.death_move; // Lane R7-ENEMY
        out.enemy_after = enemy_of(vm, victim);
        out.kept = !ow_world::actors::is_destroyed(&vm.space, victim).unwrap_or(true);
        // A chain that stopped partway (a NotYet past `SetHealth`) has written what it wrote: the outcome keeps the
        // health read after it and says where it stopped.
        out.stopped = first_error;
        Ok(out)
    }
}

// ------------------------------------------------------------------------------------------------- natives
/// Lane R7-ENEMY: writes `pawn` into `weapon`'s `Instigator` when the class declares it and it is still None.
fn set_instigator(vm: &mut Vm, weapon: ObjRef, pawn: Option<ObjRef>) {
    let Some(pawn) = pawn else { return };
    let Ok(class) = vm.space.heap.get(weapon).map(|o| o.class) else { return };
    let Some(p) = vm.space.prop(class, "Instigator") else { return };
    if matches!(vm.space.read(weapon, PropAddr::scalar(p)), Ok(Value::Object(None))) {
        let _ = vm.space.write(weapon, PropAddr::scalar(p), Value::Object(Some(pawn)));
    }
}

/// Lane R7-ENEMY: the native key of `Actor.GetInstigator` (the actor's side of `IDamageCauser.GetInstigator`).
pub const GET_INSTIGATOR: &str = "Engine.Actor.GetInstigator";
/// The log line [`register`] writes when it binds [`GET_INSTIGATOR`].
pub const INSTIGATOR_READING: &str = "harness input: Actor.GetInstigator (a native not read) answers the actor's own \
     Instigator field, as its name and the field suggest (UNVERIFIED)";


/// The native key of the knockback body getter the AI pawn's `HandleMomentum` calls.
pub const GET_KNOCKBACK_BODY: &str = "WillowGame.BodyClassDefinition.GetKnockbackBody";

/// The log line [`register`] writes.
pub const KNOCKBACK_READING: &str = "harness input: BodyClassDefinition.GetKnockbackBody (a native not read) answers the body, then its AnimationParentBody while bUseKnockbackParent is set, the rule `ow_combat::stance` has for bUseParentStances, by analogy (UNVERIFIED)";

/// The most `AnimationParentBody` steps [`knockback_body`] follows (a guard, not a game value).
const MAX_PARENT_STEPS: usize = 16;

/// Lane R6-DAMAGE: `BodyClassDefinition.GetKnockbackBody()`, which `WillowAIPawn.HandleMomentum` asks for the body whose
/// `MinKnockbackMomentum` and knockback move apply. Its native is not read; the body class carries one
/// `bUse<X>Parent` flag per feature (`bUseKnockbackParent` among them) and the stance's source has a recovered rule of
/// that shape (`ow_combat::stance`: the body, then `AnimationParentBody` while `bUseParentStances`), so the same
/// walk is taken for the knockback flag: a reading by analogy, UNVERIFIED. Reads only; an unread or cyclic chain
/// stops at the last body reached.
pub fn knockback_body(vm: &Vm, body: ObjRef) -> ObjRef {
    let mut source = body;
    let mut seen = vec![body];
    for _ in 0..MAX_PARENT_STEPS {
        if flag(vm, source, "bUseKnockbackParent") != Some(true) {
            break;
        }
        match object(vm, source, "AnimationParentBody") {
            Some(parent) if !seen.contains(&parent) && !vm.defs.is_unloaded(&vm.space, parent) => {
                seen.push(parent);
                source = parent;
            }
            _ => break,
        }
    }
    source
}

/// Lane R6-DAMAGE: binds [`knockback_body`] under [`GET_KNOCKBACK_BODY`] when the packages declare it native and no
/// pack bound it first (Off only), logging [`KNOCKBACK_READING`].
pub fn register(vm: &mut Vm) -> Result<(), VmError> {
    if vm.parity != ow_core::ParityMode::Off {
        return Ok(());
    }
    let bound_before = vm.find_function(GET_KNOCKBACK_BODY).ok().is_some_and(|id| vm.is_bound(id));
    ow_combat::hit::bind_fn(vm, GET_KNOCKBACK_BODY, |c| {
        let body = c.this.ok_or_else(|| VmError::Script {
            function: GET_KNOCKBACK_BODY.into(),
            message: "called without a body".into(),
        })?;
        Ok(Value::Object(Some(knockback_body(c.vm, body))))
    })?;
    let bound_now = vm.find_function(GET_KNOCKBACK_BODY).ok().is_some_and(|id| vm.is_bound(id));
    if bound_now && !bound_before {
        vm.log.push(KNOCKBACK_READING.to_string());
    }
    register_convert_damage_to_healing(vm)?; // Lane R7-ENEMY
    // Lane R7-ENEMY: `Actor.GetInstigator`, which the gun's chain reaches on its causer (the weapon). Keep-existing.
    if vm.find_function(GET_INSTIGATOR).ok().is_some_and(|id| !vm.is_bound(id)) {
        ow_combat::hit::bind_fn(vm, GET_INSTIGATOR, |c| {
            Ok(Value::Object(c.this.and_then(|a| object(c.vm, a, "Instigator"))))
        })?;
        vm.log.push(INSTIGATOR_READING.to_string());
    }
    // The AI's awareness and action natives the hit's script reaches (`WillowMind.NotifyAttackedBy`, the target
    // records, the holds), as `ow-package --combat-run`'s world binds them; keep-existing, Off only.
    use ow_vm::api::NativePack;
    ow_ai::awareness::vm::Pack.register(vm)?;
    ow_ai::awareness::actions::Pack.register(vm)?;
    Ok(())
}

/// Lane R7-ENEMY: the native key of the pipeline's damage-to-healing conversion, and its base declaration.
pub const CONVERT_DAMAGE_TO_HEALING: &str = "WillowGame.WillowDamagePipeline.ConvertDamageToHealing";
pub const CONVERT_DAMAGE_TO_HEALING_BASE: &str = "Engine.DamagePipeline.ConvertDamageToHealing";

/// The log line [`register_convert_damage_to_healing`] writes once.
pub const CONVERT_READING: &str = "harness input: WillowDamagePipeline.ConvertDamageToHealing (a native not read) \
     answers false (no conversion; the damage is passed by value and left unchanged) unless the pipeline's DamageTypeDef \
     is a healing damage type, which is refused NotRead; a healing skill of the instigator (Restoration) is not read \
     (UNVERIFIED)";

/// Lane R7-ENEMY: `DamagePipeline.ConvertDamageToHealing(IncomingDamage, DamagedPawn, DamageInstigator, DamageSource,
/// InHitInfo)`, a native bool not read here (no Ghidra on this machine; NATIVE_DAMAGE_DEATH.md lists it "not read").
/// What the installed script shows (`research/script_disasm.py`, listings under ignored `local/analysis/r7-enemy/`):
/// its only caller is `WillowCoopGameInfo.ConvertDamageToHealing`, reached from `Pawn.TakeDamage`'s friendly-fire branch
/// (friendly fire the pipeline may not inflict, or a healing damage type); after its duel, injured and vehicle checks
/// it returns this native's answer. `Pawn.TakeDamage` heals the victim by the pipeline's summary when the answer is
/// true, and otherwise applies no damage on that branch. A hit on an enemy (not friendly fire, not a healing type)
/// never reaches it. The model: `false` (no conversion, nothing written) where the pipeline's `DamageTypeDef` is not a
/// healing damage type (`ow_combat::link34::is_healing`), so the default with no healing source leaves damage as it
/// was; a healing type is `NotRead` (how much it heals is the native's). Off only, keep-existing. UNVERIFIED.
pub fn convert_damage_to_healing(vm: &Vm, pipeline: Option<ObjRef>) -> Result<bool, VmError> {
    let definition = pipeline.and_then(|p| object(vm, p, "DamageTypeDef"));
    if let Some(d) = definition
        && ow_combat::link34::is_healing(vm, d)?
    {
        return Err(ow_core::NotYet::not_read(
            "WillowDamagePipeline.ConvertDamageToHealing with a healing damage type (the amount converted)",
            "docs/verification/NATIVE_DAMAGE_DEATH.md",
        )
        .into());
    }
    Ok(false)
}

fn register_convert_damage_to_healing(vm: &mut Vm) -> Result<(), VmError> {
    let mut bound = false;
    for key in [CONVERT_DAMAGE_TO_HEALING, CONVERT_DAMAGE_TO_HEALING_BASE] {
        let Ok(id) = vm.find_function(key) else { continue };
        if vm.is_bound(id) {
            continue;
        }
        ow_combat::hit::bind_fn(vm, key, |c| Ok(Value::Bool(convert_damage_to_healing(c.vm, c.this)?)))?;
        bound = true;
    }
    if bound {
        vm.log.push(CONVERT_READING.to_string());
    }
    Ok(())
}

/// Lane R6-DAMAGE: the world thread's senses for the AI (`ow_ai::awareness::vm::Host`): the targetable registry and
/// `bCanTarget` as the combat slice's host reads them; line-of-sight exposure needs the level's collision, which is
/// play's (on the play thread), so it is `NotYet { LayerAbsent }`.
#[derive(Debug, Clone, Copy, Default)]
pub struct WorldAwarenessHost;

/// Play's level collision as it was when the world joined the play run (`crate::play::PlayWorld::with_world`), for the
/// AI's line of sight on the world thread. A snapshot: doors and streamed levels switched later are not followed.
static LEVEL_COLLISION: Mutex<Option<std::sync::Arc<crate::movement::collide::CollisionWorld>>> = Mutex::new(None);

/// Lane R6-DAMAGE: hands the world thread a snapshot of play's level collision ([`LEVEL_COLLISION`]).
pub fn set_level_collision(world: &crate::movement::collide::CollisionWorld) {
    if let Ok(mut slot) = LEVEL_COLLISION.lock() {
        *slot = Some(std::sync::Arc::new(world.clone()));
    }
}

/// R11-INVENTORY: the snapshot of play's level collision ([`LEVEL_COLLISION`]), for the dropped pickups' floor.
pub fn level_collision() -> Option<std::sync::Arc<crate::movement::collide::CollisionWorld>> {
    LEVEL_COLLISION.lock().ok().and_then(|s| s.clone())
}

fn eye_of(vm: &Vm, pawn: ObjRef) -> Option<[f64; 3]> {
    let l = ow_world::fork_pose::vector(&read(vm, pawn, "Location")?)?;
    let eye = number(vm, pawn, "BaseEyeHeight").unwrap_or(0.0);
    Some([l[0], l[1], l[2] + eye])
}

impl ow_ai::awareness::vm::Host for WorldAwarenessHost {
    /// `TargetExposureToMe` from one line through play's level collision, the viewer's eye (`Location` +
    /// `BaseEyeHeight`) to the target's (the same): clear 1.0 (Full), blocked 0.0 (None). The native's own sampling
    /// (it has a Half level) is not read: a reading, UNVERIFIED. Without the snapshot, `NotYet { LayerAbsent }`.
    fn exposure(&mut self, vm: &mut Vm, viewer: ObjRef, target: ObjRef) -> Result<f32, VmError> {
        let world = LEVEL_COLLISION.lock().ok().and_then(|s| s.clone());
        let (Some(world), Some(from), Some(to)) = (world, eye_of(vm, viewer), eye_of(vm, target)) else {
            return Err(ow_core::NotYet::layer_absent(
                "AI line-of-sight exposure",
                "play's level collision on the world thread (no snapshot, or an eye not read)",
                RECORD,
            )
            .into());
        };
        let ray = crate::movement::collide::Shape::Cylinder { radius: 0.0, half_height: 0.0 };
        let t = world.trace(&ray, from, to);
        Ok(if t.brush.is_none() || t.fraction >= 1.0 - 1e-6 { 1.0 } else { 0.0 })
    }

    fn targetables(&mut self, vm: &mut Vm) -> Result<Vec<ObjRef>, VmError> {
        ow_combat::reset_ai::targetables(vm)
    }

    fn can_be_targeted(&mut self, vm: &mut Vm, actor: ObjRef) -> Result<bool, VmError> {
        Ok(flag(vm, actor, "bCanTarget").unwrap_or(false))
    }
}

/// Lane R6-DAMAGE: installs [`WorldAwarenessHost`] with the globals definition `globals` (the bring-up's).
pub fn install_awareness(vm: &mut Vm, globals: ObjRef) -> Result<(), VmError> {
    if vm.parity != ow_core::ParityMode::Off {
        return Ok(());
    }
    ow_ai::awareness::vm::install(vm, std::rc::Rc::new(std::cell::RefCell::new(WorldAwarenessHost)), globals)?;
    // What the slice gate's combat world sets up for the hit and kill chain (`ow-package --slice-gate`'s set-up, each
    // a hub-ruled, logged, UNVERIFIED harness input that logs its own line): the combat music threat model's no-op and
    // its manager's inputs, the dialog globals a kill reads, the mind and player pawn interface tables, the
    // `IBalancedActor` tables kill XP reads, and the down telemetry's no-op. A step that refuses is logged, not fatal.
    let steps: [(&str, fn(&mut Vm) -> Result<(), VmError>); 7] = [
        ("combat music threat model no-op", ow_combat::combat_music::enable_threat_model_no_op),
        ("combat music manager inputs", |vm| ow_combat::combat_music::preload_manager_inputs(vm).map(|_| ())),
        ("dialog globals", |vm| ow_combat::links34_tail::preload_dialog_globals(vm).map(|_| ())),
        ("mind interface tables", |vm| ow_combat::links5_13_14::resolve_mind_tables(vm).map(|_| ())),
        ("player pawn interface tables", |vm| ow_combat::shield_stage::resolve_player_pawn_tables(vm).map(|_| ())),
        ("IBalancedActor tables", |vm| ow_combat::xp::resolve_balanced_actor_tables(vm).map(|_| ())),
        ("down telemetry no-op", ow_combat::links5_13_14::enable_down_telemetry_no_op),
    ];
    for (what, step) in steps {
        if let Err(e) = step(vm) {
            vm.log.push(format!("R6-DAMAGE set-up: {what} not set up: {e}"));
        }
    }
    Ok(())
}

// ------------------------------------------------------------------------------------------------- a test enemy

/// The host test input that spawns an enemy in front of the player: a kind of `ow_combat::run::KINDS` (`adult`,
/// `baby`, ...) or `<package>:<archetype path>`, optionally `@<level>` (default [`TEST_ENEMY_LEVEL`]).
pub const SPAWN_ENEMY_ENV: &str = "OW_SPAWN_ENEMY";
/// How far in front of the player's pawn the test enemy is placed, uu (a host choice, not a game value).
pub const TEST_ENEMY_DISTANCE: f64 = 250.0;
/// The test enemy's level when the input names none (a host choice).
pub const TEST_ENEMY_LEVEL: i32 = 5;

/// Lane R7-ENEMY: the object path the test enemy is named by in the world's pawns and play's hits (a host label).
pub const TEST_ENEMY_PATH: &str = "OW_SPAWN_ENEMY.TestEnemy";
/// Lane R7-ENEMY: the test enemy, once spawned through the world's `Spawn` (for [`actor_path`]).
static TEST_ENEMY_OBJ: Mutex<Option<ObjRef>> = Mutex::new(None);

/// The test enemy's state: not asked, asked and waiting for the player's pawn, done (with its lines).
#[derive(Debug, Default)]
pub struct TestEnemy {
    pub asked: Option<String>,
    pub done: bool,
    /// The enemy made, once made.
    pub pawn: Option<ObjRef>,
    /// Lane R7-ENEMY: how it was made.
    pub route: Option<EnemyRoute>,
}

impl TestEnemy {
    pub fn from_env() -> TestEnemy {
        TestEnemy { asked: std::env::var(SPAWN_ENEMY_ENV).ok().filter(|v| !v.is_empty()), done: false, pawn: None, route: None }
    }

    /// Lane R7-ENEMY: the enemy asked and not spawned yet, as a world pawn under [`TEST_ENEMY_PATH`] with its
    /// archetype, far below the map until the world places it (`None` when nothing is asked or it is spawned).
    pub fn placeholder(&self) -> Option<crate::world::PawnActor> {
        let asked = self.asked.as_deref().filter(|_| !self.done)?;
        let what = asked.rsplit_once('@').map_or(asked, |(w, _)| w);
        let archetype = match ow_combat::run::KINDS.iter().find(|k| k.0 == what) {
            Some(k) => k.2.to_string(),
            None => what.split_once(':')?.1.to_string(),
        };
        Some(crate::world::PawnActor {
            path: TEST_ENEMY_PATH.to_string(),
            class: "WillowGame.WillowAIPawn".to_string(),
            archetype: Some(archetype),
            location: [0.0, 0.0, -1.0e6],
            rotation: ow_core::units::Rotator::new(0, 0, 0),
            vitals: PawnVitals::default(),
            matinee_anim: None, hidden: false,
        })
    }

    /// Spawns the asked enemy once the local player's pawn exists; the report lines (empty while waiting).
    pub fn step(&mut self, vm: &mut Vm) -> Vec<String> {
        let Some(asked) = self.asked.clone().filter(|_| !self.done) else { return Vec::new() };
        let Some((_, Some(player))) = local_player(vm) else { return Vec::new() };
        self.done = true;
        match spawn_test_enemy(vm, &asked, player) {
            Ok((pawn, route, line)) => {
                self.pawn = Some(pawn);
                self.route = Some(route);
                vec![line]
            }
            Err(e) => vec![format!("test enemy ({SPAWN_ENEMY_ENV}={asked}) not spawned: {e}")],
        }
    }
}

/// How the test enemy was made ([`spawn_test_enemy`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnemyRoute {
    /// Lane R7-ENEMY: through the world's own `Spawn` with the archetype as template: in the world's actor list, its
    /// components instanced and its begin play run; the world ticks it.
    WorldSpawn,
    /// Lane R6-DAMAGE's model (`ow_combat::hit::spawn_enemy`, a copy outside the actor list), taken only when the
    /// world's spawn refused, with the refusal in the report line.
    CombatCopy,
}

/// Lane R7-ENEMY: the test enemy `asked` in front of `player`, made by the world's own `Spawn` (`ow_world::actors::spawn`)
/// with the archetype the store holds as its `ActorTemplate`, spawned by the `WorldInfo` at the spot with no collision
/// placement asked (as the slice gate's target dummy and the bridge's player pawn are): the spawn copies its components
/// (the instancing plan and the component attach), and play has begun, so its begin-play events run
/// (`PreBeginPlay`, `PostBeginPlay`, `SetInitialState`; `WillowPawn.InitializeRBPhysics` among them, with the
/// `BulletListenerComponent` row of decision 2026-12-09, UNVERIFIED). Then what the population spawn gives a pawn that
/// the world's `Spawn` does not, by the combat run's model (UNVERIFIED as a model of the population spawn, which is not
/// run): the archetype record, the pawn balance picked in Off (`ow_combat::spawn_balance`), and `adopt` (authority,
/// level and game stage, a mind with its AI component, the death preparation, the health pool).
///
/// Where the world's spawn refuses before the actor joins the list, the R6 model ([`EnemyRoute::CombatCopy`]) is taken
/// and the line names the refusal; a refusal after the actor joined is reported and no enemy is made (the half-made
/// actor stays in the list, as the world's spawn leaves every such actor). Answers the pawn, its route and the line.
fn spawn_test_enemy(vm: &mut Vm, asked: &str, player: ObjRef) -> Result<(ObjRef, EnemyRoute, String), String> {
    let (what, level) = match asked.rsplit_once('@') {
        Some((w, l)) => (w, l.parse::<i32>().map_err(|_| format!("bad level {l}"))?),
        None => (asked, TEST_ENEMY_LEVEL),
    };
    let (package, archetype) = match ow_combat::run::KINDS.iter().find(|k| k.0 == what) {
        Some(k) => (k.1.to_string(), k.2.to_string()),
        None => match what.split_once(':') {
            Some((p, a)) => (p.to_string(), a.to_string()),
            None => return Err(format!("{what} is neither a kind ({}) nor <package>:<archetype>", kinds())),
        },
    };
    let location = read(vm, player, "Location").ok_or("the player's pawn has no Location")?;
    let rotation = read(vm, player, "Rotation").ok_or("the player's pawn has no Rotation")?;
    let at = ow_world::fork_pose::vector(&location).ok_or("the player's Location is not a vector")?;
    let (_, yaw, _) = ow_world::fork_pose::rotation(&rotation).ok_or("the player's Rotation is not a rotator")?;
    // The combat state's world is the world's own WorldInfo (its game info and replication info are the map route's),
    // and deaths are on (`ow_combat::death::enable_deaths`: with both present it only turns the death preparation on),
    // so `adopt` prepares the enemy for death and preloads its body class chain.
    let world_info = ow_world::actors::actors_of(vm)
        .map_err(vm_text)?
        .try_borrow()
        .map_err(|_| "the actor list is borrowed".to_string())?
        .world_info()
        .ok_or("no WorldInfo")?;
    ow_combat::hit::with_state(vm, |s| {
        if s.world.is_none() {
            s.world = Some(world_info);
        }
    })
    .map_err(vm_text)?;
    ow_combat::death::enable_deaths(vm).map_err(|e| format!("enable_deaths: {e}"))?;
    let a = f64::from(yaw) * std::f64::consts::PI / 32768.0;
    let spot = [at[0] + TEST_ENEMY_DISTANCE * ow_core::num::cos_f64(a), at[1] + TEST_ENEMY_DISTANCE * ow_core::num::sin_f64(a), at[2]];
    // It stands where the player looks and faces the player.
    let facing = (0, yaw.wrapping_add(32768), 0);
    let player_half = object(vm, player, "CylinderComponent").and_then(|c| number(vm, c, "CollisionHeight"));
    let (pawn, route, note) = match spawn_by_world(vm, world_info, &package, &archetype, level, &location, &rotation, spot, facing, player_half) {
        Ok(pawn) => (pawn, EnemyRoute::WorldSpawn, String::new()),
        Err((false, why)) => {
            let enemy = ow_combat::hit::spawn_enemy(vm, &package, &archetype, level, level).map_err(|e| format!("spawn_enemy: {e}"))?;
            let pawn = enemy.pawn;
            let write = |vm: &mut Vm, name: &str, v: Value| -> Result<(), String> {
                let class = vm.space.heap.get(pawn).map_err(|e| e.to_string())?.class;
                let p = vm.space.prop(class, name).ok_or_else(|| format!("the pawn has no {name}"))?;
                vm.space.write(pawn, PropAddr::scalar(p), v).map_err(|e| e.to_string())
            };
            let own_location = read(vm, pawn, "Location").ok_or("the enemy has no Location")?;
            let own_rotation = read(vm, pawn, "Rotation").ok_or("the enemy has no Rotation")?;
            write(vm, "Location", ow_world::fork_pose::with_vector(&own_location, spot))?;
            write(vm, "Rotation", ow_world::fork_pose::with_rotation(&own_rotation, facing))?;
            (pawn, EnemyRoute::CombatCopy, format!("; the world's spawn refused before the actor was made ({why}), so R6's copy outside the actor list was made, not ticked"))
        }
        Err((true, why)) => return Err(format!("the world's spawn stopped after the actor joined the list: {why}")),
    };
    let v = pawn_vitals(vm, pawn);
    let spot = read(vm, pawn, "Location").and_then(|l| ow_world::fork_pose::vector(&l)).unwrap_or(spot);
    let line = format!(
        "test enemy ({SPAWN_ENEMY_ENV}={asked}): {archetype} from {package} made as {} at ({}, {}, {}) by {}{note}, level \
         {level}, its ExpLevel {}, mind {}, health {}, shield {}, hit shape {:?}, state {}",
        actor_path(vm, pawn).unwrap_or_default(),
        ow_core::fmt::fmt_f(spot[0], 1),
        ow_core::fmt::fmt_f(spot[1], 1),
        ow_core::fmt::fmt_f(spot[2], 1),
        match route {
            EnemyRoute::WorldSpawn => "the world's Spawn (in the actor list, components instanced, begin play run, ticked)",
            EnemyRoute::CombatCopy => "ow_combat::hit::spawn_enemy",
        },
        number(vm, pawn, "ExpLevel").map_or_else(|| "not read".into(), |l| ow_core::fmt::fmt_f(l, 0)),
        object(vm, pawn, "MyWillowMind").and_then(|m| actor_path(vm, m)).unwrap_or_else(|| "none".into()),
        v.health.map_or_else(|| "not read".into(), |(c, m)| format!("{c} of {m}")),
        v.shield.map_or_else(|| "none".into(), |(c, m)| format!("{c} of {m}")),
        v.shape,
        v.state.as_deref().unwrap_or("none"),
    );
    Ok((pawn, route, line))
}

/// Lane R7-ENEMY: the world's `Spawn` of the archetype, then the population spawn's model ([`spawn_test_enemy`]).
/// `Err((joined, why))`: `joined` when the refusal came after the actor joined the actor list.
#[allow(clippy::too_many_arguments)]
fn spawn_by_world(
    vm: &mut Vm,
    world_info: ObjRef,
    package: &str,
    archetype_path: &str,
    level: i32,
    location: &Value,
    rotation: &Value,
    spot: [f64; 3],
    facing: (i32, i32, i32),
    player_half: Option<f64>,
) -> Result<ObjRef, (bool, String)> {
    let before = |why: String| (false, why);
    let parsed = ow_core::ObjectPath::parse(archetype_path).map_err(|_| before(format!("{archetype_path} is not an object path")))?;
    let found = vm.defs.find(&mut vm.space, &parsed);
    vm.log.extend(vm.defs.take_log());
    let archetype = found
        .map_err(|e| before(format!("finding the archetype: {e}")))?
        .ok_or_else(|| before(format!("no package holds {archetype_path}")))?;
    let class = vm.space.heap.get(archetype).map_err(|e| before(e.to_string()))?.class;
    // Its feet on the player's floor: the cylinder's centre moved by the difference of the two half heights (the spot
    // search, which would find the floor, is not asked; a host choice).
    let mut spot = spot;
    if let (Some(p), Some(e)) = (player_half, object(vm, archetype, "CylinderComponent").and_then(|c| number(vm, c, "CollisionHeight"))) {
        spot[2] += e - p;
    }
    let req = ow_world::actors::SpawnRequest::new(Some(class))
        .with_template(Some(archetype))
        .with_location(ow_world::fork_pose::with_vector(location, spot))
        .with_rotation(ow_world::fork_pose::with_rotation(rotation, facing))
        .with_no_collision_fail(true);
    let pawn = match ow_world::actors::spawn_tracking_inserted(vm, world_info, &req) {
        Ok(ow_world::actors::SpawnTracked::Live(p)) => p,
        Ok(ow_world::actors::SpawnTracked::NotInserted) => return Err(before("the spawn made no actor".into())),
        Ok(ow_world::actors::SpawnTracked::DestroyedDuringBeginPlay(_)) => {
            return Err((true, "the actor was destroyed during its begin play".into()));
        }
        Err((inserted, e)) => return Err((inserted.is_some(), e.to_string())),
    };
    let joined = |why: String| (true, why);
    if let Ok(mut g) = TEST_ENEMY_OBJ.lock() {
        *g = Some(pawn); // named by TEST_ENEMY_PATH from here on
    }
    // The heap's archetype field (as the bridge's player pawn records it, decision 2026-11-26-14) and the combat run's
    // archetype record (the store's archetype object itself here, never written by the spawn: it copied from it).
    vm.space.heap.get_mut(pawn).map_err(|e| joined(e.to_string()))?.archetype = Some(archetype);
    ow_combat::hit::record_archetype(vm, pawn, archetype).map_err(|e| joined(e.to_string()))?;
    ow_combat::spawn_balance::pick(vm, pawn, package, archetype_path).map_err(|e| joined(format!("the pawn balance: {e}")))?;
    // Its begin play possessed it (`SpawnDefaultController` -> `WillowMind.Possess`); what the combat run's adopt adds
    // around a possessed pawn follows (`settle_possessed`; a pawn left without a mind is adopted).
    ow_combat::hit::settle_possessed(vm, pawn, level, level).map_err(|e| joined(format!("settle_possessed: {e}")))?;
    Ok(pawn)
}

impl DamageWorld {
    /// Adds the pawns of [`Self::extra`] that are not destroyed to `pawns`, as the world's read-back describes its own.
    pub fn append_extra_pawns(&self, vm: &Vm, pawns: &mut Vec<crate::world::PawnActor>) {
        for &o in &self.extra {
            let path = actor_path(vm, o).unwrap_or_default();
            if ow_world::actors::is_destroyed(&vm.space, o).unwrap_or(true) || pawns.iter().any(|p| p.path == path) {
                continue;
            }
            let (Some(l), Some(r)) = (read(vm, o, "Location"), read(vm, o, "Rotation")) else { continue };
            let (Some(l), Some((p, y, rl))) = (ow_world::fork_pose::vector(&l), ow_world::fork_pose::rotation(&r)) else {
                continue;
            };
            #[allow(clippy::cast_possible_truncation)]
            pawns.push(crate::world::PawnActor {
                path,
                class: ow_attr::eval::class_path(&vm.space, o),
                archetype: None,
                location: [l[0] as f32, l[1] as f32, l[2] as f32],
                rotation: ow_core::units::Rotator::new(p, y, rl),
                vitals: pawn_vitals(vm, o),
                matinee_anim: crate::world::kismet::matinee_anim(o), hidden: false,
            });
        }
    }
}

fn kinds() -> String {
    ow_combat::run::KINDS.iter().map(|k| k.0).collect::<Vec<_>>().join(", ")
}

#[cfg(test)]
#[path = "damage_tests.rs"]
mod tests;
