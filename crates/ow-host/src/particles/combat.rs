//! Owner: lane V4-COMBATFX (BL2_MMO fork, visual parity plan). Combat effects: the particle systems and decals BL2's
//! definitions name for a shot (muzzle flash, tracer), a bullet's impact on a surface, a shield hit, a status effect
//! and an explosion, read from the packages ([`CombatDefs::read`]), turned into spawns by a pure mapping
//! ([`CombatDefs::plan`]) and spawned into the scene's [`ParticleWorld`] and [`Decals`] ([`CombatFx::handle`]).
//!
//! AI-assisted (Claude Code). Decision: `docs/decisions/2026-12/*-combat-effects-from-the-definitions*`. **All of it is
//! UNVERIFIED against the running game** ("the host drew this"): no bl-sdk live read and no REA were available here
//! (neither is installed). The fields named below were read with `ow-package --def-dump` on the installed packages.
//!
//! **What names what** (each step a field read from the packages; the order and the matching are this lane's reading
//! of the field names and of the verification records, not of native code):
//! - **Muzzle flash**: `WeaponTypeDefinition.MuzzleFlashPSTemplates`, an `EffectCollectionDefinition` whose
//!   `ParticleEffects` are `{Expression, ParticleEffect}`. The expressions are not evaluated: an entry is taken for a
//!   weapon of element E when its evaluator's `Expression.AttributeOperand1` names E (`WeaponDamage_Is_<E>`; `Amp` is
//!   slag), else the entry with no expression (WEAPON_VISUALS.md section 18). Placed at the eye plus the type's
//!   `PlayerViewOffset` (forward, right, up), facing the shot, unless a drawn view model gives its muzzle socket's
//!   point ([`CombatFx::muzzle`], lane V2-VIEWMODEL: `crate::weapon::view`); then flash and tracer start there,
//!   facing the shot's end, and the tracer's beams run from there to the shot's end (`types::set_beam_ends`).
//! - **Tracer**: the firing mode's `PartSysTemplate` (FiringModeDefinition; WEAPON_PROJECTILES.md section 11), the
//!   firing mode being the barrel part's `CustomFiringModeDefinition`, else the elemental part's, else the type's
//!   `DefaultFiringModeDefinition` (the rule of `ow_combat::hit::shot::firing_mode`). Spawned at the muzzle along the
//!   shot. Its emitters are beam/trail types on the test weapon: they draw once lane V4-PSYSTYPES lands them.
//! - **Impact**: the type's `WeaponImpact`, replaced by the elemental part's when that is set (the rule of
//!   `ow_combat::hit::shot::initialize_fire_mode`). The surface's `PhysicalMaterial.PhysicalMaterialProperty`
//!   (`WillowPhysicalMaterialProperty`) lists `ImpactResponses` `{ImpactType, ResponseEffect}`: the first entry whose
//!   `ImpactType` is the impact definition, else one of its `Parent` chain, is taken; with none, the physical
//!   material's `Parent`'s list is tried; then the impact definition's `FallbackEffect`. A response effect names a
//!   `ParticleTemplate` and `DecalMaterials` with `DecalWidth`/`DecalHeight` scaled by a value in
//!   `DecalMinScale`..`DecalMaxScale`, `DecalDepth` and `DecalRandomRotation`. The first decal material is used.
//!   **The surface of a world hit** is the physical material of the hit placement's first section material
//!   (component override, else the mesh's), through the material `Parent` chain (`PhysMaterial`); a terrain, BSP or
//!   volume hit has no surface and takes the fallback. Which section a ray hit is not known to the collision.
//! - **Shield hit**: the shield definition's `ShieldPhysicalMaterial`, looked up as a surface with the impact
//!   definition (its responses name `Bullet_Generic`, the parent of the test weapon's impact).
//! - **Shield break**: no field naming a particle system or decal was found (the body class names `LostShieldAnim`,
//!   an animation; globals name sounds). Unresolved, counted.
//! - **Status effect**: `StatusEffectDefinition` (the elemental damage types' `StatusEffect`) → `OnApplication`
//!   `Behavior_ActivateSkill.SkillToActivate` → the skill's `BehaviorProviderDefinition` → its sequences' behaviours
//!   of class `Behavior_CoordinatedEffect` with `Status` 1 (enable) → `CoordinatedEffectDefinition` and its
//!   `NextEffect` chain → `ParticleEffects`. On the installed data those lists are empty: the effects set material
//!   parameters (counted, not drawn: the skin shader has no hook for them) and play sounds. Unresolved, counted.
//! - **Explosion**: the firing mode's `ExplosionOverrideDefinition` (an `ExplosionCollectionDefinition`, entries
//!   `{Expression, Explosion}` matched by element as the muzzle flashes are) for an element, and its `OnAnyImpact`
//!   `Behavior_Explode.Definition` otherwise; the `ExplosionDefinition`'s `ExplosionScale` bands `{MinRadius,
//!   MaxRadius, MinParticleScale, MaxParticleScale, ExplosionPSTemplate, ImpactEffect}`: the band whose radius range
//!   holds the radius, else the nearest; its `ImpactEffect` is looked up on the surface as an impact definition (its
//!   decal).
//!
//! **Spawning**: one-shot systems are spawned at the event's transform; a slot whose system has finished (every
//! emitter finished or with no live particles) is reused, so play does not grow the world without bound. Decals go
//! through [`Decals::spawn`] with lifetime 0 (until the pool replaces them; the game's decal life is not read).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

use ow_assets::particles::{ParticleSystemDef, Resolver, read_system};
use ow_assets::placement::Affine;
use ow_defs::DefStore;
use ow_object::heap::{ObjectSpace, Origin};
use ow_object::ids::ObjRef;
use ow_object::value::Value;

use crate::decals::{DecalFrame, DecalSize, Decals, SpawnOutcome};
use crate::particles::sim::ParticleWorld;
use crate::scene::{Scene, read, struct_field};

/// The longest chain of `Parent` / `NextEffect` links followed.
const MAX_CHAIN: usize = 32;

/// A damage element, as the attribute and package names spell it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Element {
    Normal,
    Fire,
    Shock,
    Corrosive,
    Slag,
    Explosive,
}

impl Element {
    /// The element a name spells (`WeaponDamage_Is_Incendiary`, `GD_Shock.DamageType...`, `fire`), if any. `Amp` is
    /// slag (WEAPON_VISUALS.md section 18).
    pub fn from_name(name: &str) -> Option<Element> {
        let n = name.to_ascii_lowercase();
        [
            ("corrosive", Element::Corrosive),
            ("incendiary", Element::Fire),
            ("fire", Element::Fire),
            ("shock", Element::Shock),
            ("slag", Element::Slag),
            ("_is_amp", Element::Slag),
            ("gd_amp", Element::Slag),
            ("explosive", Element::Explosive),
            ("normal", Element::Normal),
        ]
        .iter()
        .find(|(k, _)| n.contains(k))
        .map(|(_, e)| *e)
    }

    pub fn label(self) -> &'static str {
        match self {
            Element::Normal => "normal",
            Element::Fire => "fire",
            Element::Shock => "shock",
            Element::Corrosive => "corrosive",
            Element::Slag => "slag",
            Element::Explosive => "explosive",
        }
    }
}

/// What hit surface a world hit names.
#[derive(Debug, Clone, PartialEq)]
pub enum Surface {
    /// A placement of the scene, by its ordinal in `Scene::placements` (the collision brush's `source`).
    Placement(u32),
    /// A physical material path.
    Material(String),
    /// Terrain, BSP, a volume, or not known.
    Unknown,
}

/// A combat event the play loop (or a capture) reports. Positions in uu, world space.
#[derive(Debug, Clone, PartialEq)]
pub enum CombatEvent {
    /// The weapon fired from `origin` (the eye) along `direction` (unit); the shot ends at `end`.
    Fire { origin: [f32; 3], direction: [f32; 3], end: [f32; 3] },
    /// A bullet hit the world at `point` with surface `normal`.
    Hit { point: [f32; 3], normal: [f32; 3], surface: Surface },
    /// A bullet hit a pawn's shield.
    ShieldHit { point: [f32; 3], normal: [f32; 3] },
    /// A pawn's shield broke.
    ShieldBroken { at: [f32; 3] },
    /// A status effect began on the pawn `pawn` (a label) at `at`.
    StatusApplied { pawn: String, element: Element, at: [f32; 3] },
    /// A status effect ended on `pawn`.
    StatusRemoved { pawn: String, element: Element },
    /// An explosion of `element` and damage `radius` at `at` against a surface of `normal`.
    Explosion { at: [f32; 3], normal: [f32; 3], element: Element, radius: f32, surface: Surface },
    /// A chosen particle system at `at`, facing `normal` (captures only).
    System { path: String, at: [f32; 3], normal: [f32; 3] },
}

impl CombatEvent {
    pub fn kind(&self) -> &'static str {
        match self {
            CombatEvent::Fire { .. } => "fire",
            CombatEvent::Hit { .. } => "hit",
            CombatEvent::ShieldHit { .. } => "shield hit",
            CombatEvent::ShieldBroken { .. } => "shield break",
            CombatEvent::StatusApplied { .. } => "status applied",
            CombatEvent::StatusRemoved { .. } => "status removed",
            CombatEvent::Explosion { .. } => "explosion",
            CombatEvent::System { .. } => "system",
        }
    }
}

/// One `ResponseEffect`, as read.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Response {
    pub particle: Option<String>,
    pub decals: Vec<String>,
    pub width: f32,
    pub height: f32,
    pub min_scale: f32,
    pub max_scale: f32,
    pub depth: f32,
    pub random_rotation: bool,
}

/// One surface's `ImpactResponses`, and its parent physical material.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SurfaceResponses {
    pub responses: Vec<(String, Response)>,
    pub parent: Option<String>,
}

/// An impact definition: its parent chain (itself first) and its `FallbackEffect`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ImpactDef {
    pub chain: Vec<String>,
    pub fallback: Option<Response>,
}

/// One `ExplosionScale` band.
#[derive(Debug, Clone, PartialEq)]
pub struct Band {
    pub min_radius: f32,
    pub max_radius: f32,
    pub min_scale: f32,
    pub max_scale: f32,
    pub template: Option<String>,
    pub impact: Option<String>,
}

/// What a status effect's chain gave.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StatusRead {
    pub definition: String,
    pub coordinated: Vec<String>,
    pub particles: Vec<String>,
    /// Material scalar and vector parameters the coordinated effects set (not drawn).
    pub material_parameters: usize,
    /// Lane V1-CHARMAT hook: those parameters decoded (name and value; [`entry_parameter`]), and each entry's fields
    /// as read (`field=value`, for the census).
    pub parameters: Vec<(String, crate::anim::materials::StatusValue)>,
    pub parameter_fields: Vec<String>,
}

/// Everything read from the packages for one weapon, shield and map. Built by [`CombatDefs::read`] or by hand in
/// tests.
#[derive(Debug, Clone, Default)]
pub struct CombatDefs {
    pub weapon: Option<String>,
    pub element: Option<Element>,
    /// The muzzle flash entries in order: the element the expression names (`None`: no expression) and the system.
    pub muzzle: Vec<(Option<Element>, Option<String>, String)>,
    pub muzzle_socket: Option<String>,
    /// The type's `PlayerViewOffset` (forward, right, up), uu.
    pub view_offset: [f32; 3],
    pub firing_mode: Option<String>,
    pub tracer: Option<String>,
    pub impact: Option<ImpactDef>,
    /// Impact definitions other than the weapon's (explosion impacts), by path.
    pub impacts: BTreeMap<String, ImpactDef>,
    pub surfaces: BTreeMap<String, SurfaceResponses>,
    /// Physical material by placement ordinal (`None`: no surface read).
    pub placement_surfaces: Vec<Option<String>>,
    pub shield_surface: Option<String>,
    /// Explosions: the element an entry names (`None`: the `Behavior_Explode` default), definition, bands.
    pub explosions: Vec<(Option<Element>, String, Vec<Band>)>,
    pub status: BTreeMap<Element, StatusRead>,
    /// What did not read, with why.
    pub notes: Vec<String>,
}

/// One thing to spawn.
#[derive(Debug, Clone, PartialEq)]
pub enum Spawn {
    Particle { what: &'static str, template: String, affine: Affine },
    Decal { what: &'static str, material: String, frame: DecalFrame, size: DecalSize },
}

/// What an event maps to: the spawns, and what did not resolve, with why.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Plan {
    pub spawns: Vec<Spawn>,
    pub unresolved: Vec<(&'static str, String)>,
}

// ------------------------------------------------------------------------------------------------------- geometry

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn scale(a: [f32; 3], s: f32) -> [f32; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn norm(a: [f32; 3]) -> Option<[f32; 3]> {
    let l = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt();
    (l > 1e-6 && l.is_finite()).then(|| scale(a, 1.0 / l))
}

/// A transform at `at` whose X axis is `forward` (unit), scaled by `s`; Z is as near world up as `forward` allows.
pub fn facing(at: [f32; 3], forward: [f32; 3], s: f32) -> Option<Affine> {
    let x = norm(forward)?;
    let helper = if x[2].abs() < 0.95 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] };
    let y = norm(cross(helper, x))?;
    let z = cross(x, y);
    let row = |v: [f32; 3]| v.map(|c| f64::from(c * s));
    let a = Affine { rows: [row(x), row(y), row(z)], translation: at.map(f64::from) };
    a.is_finite().then_some(a)
}

/// A small deterministic stream (decal scale and roll), seeded per [`CombatFx`].
#[derive(Debug, Clone)]
pub struct Stream(u32);

impl Stream {
    pub fn new(seed: u32) -> Stream {
        Stream(seed | 1)
    }
    /// The next value in 0..1.
    pub fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / (1u32 << 24) as f32
    }
}

// --------------------------------------------------------------------------------------------------- the mapping

impl CombatDefs {
    /// The element the weapon fires (normal when not read).
    pub fn weapon_element(&self) -> Element {
        self.element.unwrap_or(Element::Normal)
    }

    /// The muzzle flash for `element`: the first entry naming it, else the first with no expression.
    pub fn muzzle_for(&self, element: Element) -> Option<&str> {
        self.muzzle
            .iter()
            .find(|(e, _, _)| *e == Some(element))
            .or_else(|| self.muzzle.iter().find(|(e, attr, _)| e.is_none() && attr.is_none()))
            .map(|(_, _, t)| t.as_str())
    }

    /// The physical material of `surface`.
    pub fn surface_material<'a>(&'a self, surface: &'a Surface) -> Option<&'a str> {
        match surface {
            Surface::Placement(i) => self.placement_surfaces.get(*i as usize).and_then(|s| s.as_deref()),
            Surface::Material(m) => Some(m.as_str()),
            Surface::Unknown => None,
        }
    }

    /// The response of `impact` on the physical material `surface` (module documentation), with where it came from.
    pub fn response<'a>(&'a self, impact: &'a ImpactDef, surface: Option<&str>) -> (Option<&'a Response>, String) {
        let mut cursor = surface.map(str::to_string);
        let mut depth = 0;
        while let Some(s) = cursor.take() {
            if depth == MAX_CHAIN {
                break;
            }
            depth += 1;
            let Some(read) = self.surfaces.get(&s) else { break };
            for wanted in &impact.chain {
                if let Some((_, r)) = read.responses.iter().find(|(t, _)| t.eq_ignore_ascii_case(wanted)) {
                    return (Some(r), format!("{s} for {wanted}"));
                }
            }
            cursor = read.parent.clone();
        }
        let why = match surface {
            None => "no surface: the impact's fallback".to_string(),
            Some(s) if !self.surfaces.contains_key(s) => format!("surface {s} not read: the impact's fallback"),
            Some(s) => format!("surface {s} names no response for the impact: its fallback"),
        };
        (impact.fallback.as_ref(), why)
    }

    /// The explosion band for `element` and `radius`: the entry naming the element, else the default; then the
    /// band holding the radius, else the nearest.
    pub fn band_for(&self, element: Element, radius: f32) -> Option<(&str, &Band)> {
        let (_, def, bands) = self
            .explosions
            .iter()
            .find(|(e, _, _)| *e == Some(element))
            .or_else(|| self.explosions.iter().find(|(e, _, _)| e.is_none()))?;
        let distance = |b: &Band| {
            if radius < b.min_radius {
                b.min_radius - radius
            } else if radius > b.max_radius {
                radius - b.max_radius
            } else {
                0.0
            }
        };
        bands
            .iter()
            .min_by(|a, b| distance(a).partial_cmp(&distance(b)).unwrap_or(std::cmp::Ordering::Equal))
            .map(|b| (def.as_str(), b))
    }

    fn response_spawns(
        &self,
        plan: &mut Plan,
        what: (&'static str, &'static str),
        response: Option<&Response>,
        point: [f32; 3],
        normal: [f32; 3],
        rng: &mut Stream,
    ) {
        let Some(r) = response else {
            plan.unresolved.push((what.0, "no response and no fallback".into()));
            return;
        };
        match &r.particle {
            Some(t) => match facing(point, normal, 1.0) {
                Some(affine) => plan.spawns.push(Spawn::Particle { what: what.0, template: t.clone(), affine }),
                None => plan.unresolved.push((what.0, "the normal does not make a frame".into())),
            },
            None => plan.unresolved.push((what.0, "the response names no ParticleTemplate".into())),
        }
        match r.decals.first() {
            Some(m) => {
                let s = r.min_scale + (r.max_scale - r.min_scale).max(0.0) * rng.next();
                let roll = if r.random_rotation { 360.0 * rng.next() } else { 0.0 };
                let depth = r.depth.max(1.0);
                match DecalFrame::facing(point, normal, roll) {
                    Some(frame) => plan.spawns.push(Spawn::Decal {
                        what: what.1,
                        material: m.clone(),
                        frame,
                        size: DecalSize { width: r.width * s, height: r.height * s, near: -0.5 * depth, far: 0.5 * depth },
                    }),
                    None => plan.unresolved.push((what.1, "the normal does not make a frame".into())),
                }
            }
            None => plan.unresolved.push((what.1, "the response names no DecalMaterials".into())),
        }
    }

    /// The spawns `event` maps to. `rng` draws decal scales and rolls.
    pub fn plan(&self, event: &CombatEvent, rng: &mut Stream) -> Plan {
        self.plan_at(event, rng, None)
    }

    /// Lane V2-VIEWMODEL hook: [`CombatDefs::plan`] with the drawn weapon's muzzle point (`crate::weapon::view`): a
    /// shot's flash and tracer start there, facing the shot's end, instead of at the eye plus `PlayerViewOffset`.
    pub fn plan_at(&self, event: &CombatEvent, rng: &mut Stream, muzzle_at: Option<[f32; 3]>) -> Plan {
        let mut plan = Plan::default();
        match event {
            CombatEvent::Fire { origin, direction, end } => {
                let Some(d) = norm(*direction) else {
                    plan.unresolved.push(("muzzle", "a zero direction".into()));
                    return plan;
                };
                let frame = facing(*origin, d, 1.0);
                let muzzle = match (&frame, muzzle_at) {
                    (_, Some(m)) => m, // Lane V2-VIEWMODEL hook
                    (Some(f), None) => add(*origin, f.rows.map(|r| r.map(|c| c as f32)).iter().zip(self.view_offset).fold([0.0; 3], |acc, (axis, o)| add(acc, scale(*axis, o)))),
                    (None, None) => *origin,
                };
                // Lane V2-VIEWMODEL hook: from a drawn muzzle the effects face the shot's end (the eye's direction would
                // miss it from off the eye).
                let d = if muzzle_at.is_some() { norm(sub(*end, muzzle)).unwrap_or(d) } else { d };
                match (self.muzzle_for(self.weapon_element()), facing(muzzle, d, 1.0)) {
                    (Some(t), Some(affine)) => plan.spawns.push(Spawn::Particle { what: "muzzle", template: t.into(), affine }),
                    (None, _) => plan.unresolved.push(("muzzle", self.missing("MuzzleFlashPSTemplates"))),
                    (_, None) => plan.unresolved.push(("muzzle", "the direction does not make a frame".into())),
                }
                let length = {
                    let v = sub(*end, muzzle);
                    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
                };
                match (&self.tracer, facing(muzzle, d, 1.0)) {
                    (Some(t), Some(affine)) if length > 1.0 => {
                        plan.spawns.push(Spawn::Particle { what: "tracer", template: t.clone(), affine })
                    }
                    (Some(_), _) => plan.unresolved.push(("tracer", "the shot is shorter than 1 uu".into())),
                    (None, _) => plan.unresolved.push(("tracer", self.missing("the firing mode's PartSysTemplate"))),
                }
            }
            CombatEvent::Hit { point, normal, surface } => match &self.impact {
                Some(impact) => {
                    let (r, _) = self.response(impact, self.surface_material(surface));
                    self.response_spawns(&mut plan, ("impact", "impact decal"), r, *point, *normal, rng);
                }
                None => {
                    plan.unresolved.push(("impact", self.missing("WeaponImpact")));
                    plan.unresolved.push(("impact decal", self.missing("WeaponImpact")));
                }
            },
            CombatEvent::ShieldHit { point, normal } => match (&self.impact, &self.shield_surface) {
                (Some(impact), Some(s)) => {
                    let (r, _) = self.response(impact, Some(s));
                    self.response_spawns(&mut plan, ("shield hit", "shield hit decal"), r, *point, *normal, rng);
                    // A shield takes no bullet hole: the response's empty decal list is not a gap.
                    plan.unresolved.retain(|(w, _)| *w != "shield hit decal");
                }
                (None, _) => plan.unresolved.push(("shield hit", self.missing("WeaponImpact"))),
                (_, None) => plan.unresolved.push(("shield hit", "no ShieldPhysicalMaterial read".into())),
            },
            CombatEvent::ShieldBroken { .. } => plan
                .unresolved
                .push(("shield break", "no field naming a shield-break particle system or decal was found".into())),
            CombatEvent::StatusApplied { element, at, .. } => match self.status.get(element) {
                Some(s) if !s.particles.is_empty() => {
                    for t in &s.particles {
                        if let Some(affine) = facing(*at, [0.0, 0.0, 1.0], 1.0) {
                            plan.spawns.push(Spawn::Particle { what: "status", template: t.clone(), affine });
                        }
                    }
                }
                Some(s) => plan.unresolved.push((
                    "status",
                    format!(
                        "{}: its {} coordinated effects name no particle system ({} material parameters, not drawn)",
                        s.definition,
                        s.coordinated.len(),
                        s.material_parameters
                    ),
                )),
                None => plan.unresolved.push(("status", format!("no status effect read for {}", element.label()))),
            },
            CombatEvent::StatusRemoved { .. } => {}
            CombatEvent::Explosion { at, normal, element, radius, surface } => match self.band_for(*element, *radius) {
                Some((_, band)) => {
                    let t = if band.max_radius > band.min_radius {
                        ((radius - band.min_radius) / (band.max_radius - band.min_radius)).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    let s = band.min_scale + (band.max_scale - band.min_scale) * t;
                    match (&band.template, facing(*at, *normal, s.max(0.01))) {
                        (Some(tp), Some(affine)) => {
                            plan.spawns.push(Spawn::Particle { what: "explosion", template: tp.clone(), affine })
                        }
                        (None, _) => plan.unresolved.push(("explosion", "the band names no ExplosionPSTemplate".into())),
                        (_, None) => plan.unresolved.push(("explosion", "the normal does not make a frame".into())),
                    }
                    match band.impact.as_ref().and_then(|i| self.impacts.get(i)) {
                        Some(impact) => {
                            let (r, _) = self.response(impact, self.surface_material(surface));
                            // The band's own system is the explosion; its impact adds the decal (and any particle).
                            self.response_spawns(&mut plan, ("explosion impact", "explosion decal"), r, *at, *normal, rng);
                        }
                        None => plan.unresolved.push(("explosion decal", "the band's ImpactEffect was not read".into())),
                    }
                }
                None => plan.unresolved.push(("explosion", format!("no explosion read for {}", element.label()))),
            },
            CombatEvent::System { path, at, normal } => match facing(*at, *normal, 1.0) {
                Some(affine) => plan.spawns.push(Spawn::Particle { what: "system", template: path.clone(), affine }),
                None => plan.unresolved.push(("system", "the normal does not make a frame".into())),
            },
        }
        plan
    }

    fn missing(&self, what: &str) -> String {
        match &self.weapon {
            Some(w) => format!("{w}: {what} not read"),
            None => format!("no weapon definition: {what}"),
        }
    }

    /// Every particle system path the table can spawn.
    pub fn templates(&self) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        out.extend(self.muzzle.iter().map(|(_, _, t)| t.clone()));
        out.extend(self.tracer.clone());
        let add_response = |r: &Response, out: &mut BTreeSet<String>| out.extend(r.particle.clone());
        for s in self.surfaces.values() {
            for (_, r) in &s.responses {
                add_response(r, &mut out);
            }
        }
        for i in self.impact.iter().chain(self.impacts.values()) {
            if let Some(r) = &i.fallback {
                add_response(r, &mut out);
            }
        }
        for (_, _, bands) in &self.explosions {
            out.extend(bands.iter().filter_map(|b| b.template.clone()));
        }
        for s in self.status.values() {
            out.extend(s.particles.iter().cloned());
        }
        out
    }

    /// Every decal material the table can spawn, restricted to the responses of the impact definitions read.
    pub fn decal_materials(&self) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        let chains: Vec<&ImpactDef> = self.impact.iter().chain(self.impacts.values()).collect();
        for s in self.surfaces.values() {
            for (t, r) in &s.responses {
                if chains.iter().any(|c| c.chain.iter().any(|p| p.eq_ignore_ascii_case(t))) {
                    out.extend(r.decals.first().cloned());
                }
            }
        }
        for c in chains {
            if let Some(r) = &c.fallback {
                out.extend(r.decals.first().cloned());
            }
        }
        out
    }

    /// The census of what was read, one line each.
    pub fn census(&self) -> Vec<String> {
        let mut lines = Vec::new();
        lines.push(format!(
            "combat fx read: weapon {} (element {}), muzzle socket {}, {} muzzle flash entries, tracer {}, firing mode {}",
            self.weapon.as_deref().unwrap_or("none"),
            self.weapon_element().label(),
            self.muzzle_socket.as_deref().unwrap_or("not read"),
            self.muzzle.len(),
            self.tracer.as_deref().unwrap_or("none"),
            self.firing_mode.as_deref().unwrap_or("none"),
        ));
        let with_surface = self.placement_surfaces.iter().filter(|s| s.is_some()).count();
        let matched = |s: &SurfaceResponses| {
            self.impact.as_ref().is_some_and(|i| s.responses.iter().any(|(t, _)| i.chain.iter().any(|c| c.eq_ignore_ascii_case(t))))
        };
        lines.push(format!(
            "combat fx read: impact {} (chain {}), fallback particle {}; {} physical materials read, {} with a response \
             for the weapon's impact; {} of {} placements with a surface",
            self.impact.as_ref().and_then(|i| i.chain.first()).map_or("none", |s| s.as_str()),
            self.impact.as_ref().map_or(0, |i| i.chain.len()),
            self.impact.as_ref().and_then(|i| i.fallback.as_ref()).and_then(|r| r.particle.as_deref()).unwrap_or("none"),
            self.surfaces.len(),
            self.surfaces.values().filter(|s| matched(s)).count(),
            with_surface,
            self.placement_surfaces.len()
        ));
        lines.push(format!(
            "combat fx read: shield surface {}; {} explosion definitions ({} bands); {} status effects, {} coordinated \
             effects, {} status particle systems, {} material parameters (not drawn); {} particle systems and {} decal \
             materials can spawn",
            self.shield_surface.as_deref().unwrap_or("none"),
            self.explosions.len(),
            self.explosions.iter().map(|(_, _, b)| b.len()).sum::<usize>(),
            self.status.len(),
            self.status.values().map(|s| s.coordinated.len()).sum::<usize>(),
            self.status.values().map(|s| s.particles.len()).sum::<usize>(),
            self.status.values().map(|s| s.material_parameters).sum::<usize>(),
            self.templates().len(),
            self.decal_materials().len()
        ));
        for n in self.notes.iter().take(12) {
            lines.push(format!("combat fx not read: {n}"));
        }
        lines
    }
}

// ----------------------------------------------------------------------------------------------- reading the data

/// What the reader starts from.
#[derive(Debug, Clone, Default)]
pub struct Sources {
    /// The `WeaponTypeDefinition` path.
    pub weapon: Option<String>,
    /// The weapon's parts: (slot, part path), as a weapon file names them.
    pub parts: Vec<(String, String)>,
    /// A `ShieldDefinition` path.
    pub shield: Option<String>,
}

struct Reader<'a> {
    defs: &'a mut DefStore,
    space: &'a mut ObjectSpace,
    notes: Vec<String>,
}

impl Reader<'_> {
    fn find(&mut self, path: &str) -> Option<ObjRef> {
        let p = ow_core::ObjectPath::parse(path).ok()?;
        match self.defs.find(self.space, &p) {
            Ok(Some(o)) => Some(o),
            Ok(None) => {
                self.notes.push(format!("{path}: not found"));
                None
            }
            Err(e) => {
                self.notes.push(format!("{path}: {e}"));
                None
            }
        }
    }

    fn path(&self, o: ObjRef) -> Option<String> {
        if let Some(p) = self.defs.handle_path(o) {
            return Some(p);
        }
        match self.space.heap.get(o).ok()?.origin {
            Origin::Export { package, index } | Origin::Resource { package, index } => {
                ow_defs::identity::full_path(self.defs.packages().get(package), index).ok()
            }
            _ => None,
        }
    }

    fn loaded(&mut self, o: ObjRef) -> Option<ObjRef> {
        match self.defs.ensure_loaded(self.space, o) {
            Ok(()) => Some(o),
            Err(e) => {
                let p = self.path(o).unwrap_or_default();
                self.notes.push(format!("{p}: {e}"));
                None
            }
        }
    }

    fn value(&self, o: ObjRef, name: &str) -> Option<Value> {
        read(self.space, o, name).ok().flatten().cloned()
    }

    fn object(&mut self, o: ObjRef, name: &str) -> Option<ObjRef> {
        match self.value(o, name)? {
            Value::Object(Some(r)) => Some(r),
            _ => None,
        }
    }

    fn object_path(&mut self, o: ObjRef, name: &str) -> Option<String> {
        let r = self.object(o, name)?;
        self.path(r)
    }

    fn array(&self, o: ObjRef, name: &str) -> Vec<Value> {
        match self.value(o, name) {
            Some(Value::Array(a)) => a.to_vec(),
            _ => Vec::new(),
        }
    }

    fn field(&self, v: &Value, name: &str) -> Option<Value> {
        struct_field(self.space, v, name).cloned()
    }

    fn field_object(&self, v: &Value, name: &str) -> Option<ObjRef> {
        match self.field(v, name)? {
            Value::Object(Some(r)) => Some(r),
            _ => None,
        }
    }

    fn field_f32(&self, v: &Value, name: &str) -> f32 {
        match self.field(v, name) {
            Some(Value::Float(f)) => f,
            Some(Value::Int(i)) => i as f32,
            _ => 0.0,
        }
    }

    fn field_bool(&self, v: &Value, name: &str) -> bool {
        matches!(self.field(v, name), Some(Value::Bool(true)))
    }

    fn class_short(&self, o: ObjRef) -> String {
        self.space
            .heap
            .get(o)
            .ok()
            .and_then(|h| self.space.classes.get_layout(h.class))
            .map(|l| l.path().as_str().rsplit('.').next().unwrap_or_default().to_string())
            .unwrap_or_default()
    }

    fn response(&mut self, v: &Value) -> Response {
        let particle = self.field_object(v, "ParticleTemplate").and_then(|o| self.path(o));
        let decals = match self.field(v, "DecalMaterials") {
            Some(Value::Array(a)) => a
                .iter()
                .filter_map(|d| match d {
                    Value::Object(Some(o)) => self.path(*o),
                    _ => None,
                })
                .collect(),
            _ => Vec::new(),
        };
        Response {
            particle,
            decals,
            width: self.field_f32(v, "DecalWidth"),
            height: self.field_f32(v, "DecalHeight"),
            min_scale: self.field_f32(v, "DecalMinScale"),
            max_scale: self.field_f32(v, "DecalMaxScale"),
            depth: self.field_f32(v, "DecalDepth"),
            random_rotation: self.field_bool(v, "DecalRandomRotation"),
        }
    }

    fn impact(&mut self, path: &str) -> Option<ImpactDef> {
        let mut o = self.find(path)?;
        let mut out = ImpactDef::default();
        for depth in 0..MAX_CHAIN {
            let o2 = self.loaded(o)?;
            out.chain.push(self.path(o2)?);
            if depth == 0 {
                out.fallback = self.value(o2, "FallbackEffect").map(|v| self.response(&v));
            }
            match self.object(o2, "Parent") {
                Some(p) => o = p,
                None => break,
            }
        }
        Some(out)
    }

    fn surface(&mut self, physmat: ObjRef) -> Option<SurfaceResponses> {
        let m = self.loaded(physmat)?;
        let parent = self.object_path(m, "Parent");
        let Some(prop) = self.object(m, "PhysicalMaterialProperty").and_then(|p| self.loaded(p)) else {
            return Some(SurfaceResponses { responses: Vec::new(), parent });
        };
        let mut responses = Vec::new();
        for entry in self.array(prop, "ImpactResponses") {
            let Some(t) = self.field_object(&entry, "ImpactType").and_then(|o| self.path(o)) else { continue };
            let Some(effect) = self.field(&entry, "ResponseEffect") else { continue };
            responses.push((t, self.response(&effect)));
        }
        Some(SurfaceResponses { responses, parent })
    }

    /// The physical material of a material, through its `Parent` chain.
    fn material_physmat(&mut self, material: ObjRef) -> Option<ObjRef> {
        let mut m = material;
        for _ in 0..MAX_CHAIN {
            let m2 = self.loaded(m)?;
            if let Some(p) = self.object(m2, "PhysMaterial") {
                return Some(p);
            }
            m = self.object(m2, "Parent")?;
        }
        None
    }

    /// `{Expression, <field>}` entries of a collection: (element named, attribute name, path).
    fn collection(&mut self, o: ObjRef, list: &str, field: &str) -> Vec<(Option<Element>, Option<String>, String)> {
        let mut out = Vec::new();
        for entry in self.array(o, list) {
            let Some(target) = self.field_object(&entry, field).and_then(|t| self.path(t)) else { continue };
            let attribute = self.field_object(&entry, "Expression").and_then(|e| self.loaded(e)).and_then(|e| {
                let expr = self.value(e, "Expression")?;
                let a = self.field_object(&expr, "AttributeOperand1")?;
                self.path(a)
            });
            let element = attribute.as_deref().and_then(Element::from_name);
            out.push((element, attribute, target));
        }
        out
    }

    fn bands(&mut self, explosion: ObjRef) -> Vec<Band> {
        let Some(e) = self.loaded(explosion) else { return Vec::new() };
        let mut out = Vec::new();
        for b in self.array(e, "ExplosionScale") {
            let template = self.field_object(&b, "ExplosionPSTemplate").and_then(|o| self.path(o));
            let impact = self.field_object(&b, "ImpactEffect").and_then(|o| self.path(o));
            out.push(Band {
                min_radius: self.field_f32(&b, "MinRadius"),
                max_radius: self.field_f32(&b, "MaxRadius"),
                min_scale: self.field_f32(&b, "MinParticleScale"),
                max_scale: self.field_f32(&b, "MaxParticleScale"),
                template,
                impact,
            });
        }
        out
    }

    fn status(&mut self, path: &str) -> Option<StatusRead> {
        let s = self.find(path).and_then(|o| self.loaded(o))?;
        let mut out = StatusRead { definition: path.to_string(), ..StatusRead::default() };
        let mut effects = Vec::new();
        for b in self.array(s, "OnApplication") {
            let Value::Object(Some(b)) = b else { continue };
            let Some(b) = self.loaded(b) else { continue };
            if self.class_short(b) != "Behavior_ActivateSkill" {
                continue;
            }
            let Some(skill) = self.object(b, "SkillToActivate").and_then(|k| self.loaded(k)) else { continue };
            let Some(bpd) = self.object(skill, "BehaviorProviderDefinition").and_then(|k| self.loaded(k)) else {
                continue;
            };
            for seq in self.array(bpd, "BehaviorSequences") {
                let Some(Value::Array(data)) = self.field(&seq, "BehaviorData2") else { continue };
                for d in data.iter() {
                    let Some(beh) = self.field_object(d, "Behavior").and_then(|x| self.loaded(x)) else { continue };
                    if self.class_short(beh) != "Behavior_CoordinatedEffect" {
                        continue;
                    }
                    if !matches!(self.value(beh, "Status"), Some(Value::Byte(1))) {
                        continue;
                    }
                    effects.extend(self.object(beh, "Effect"));
                }
            }
        }
        for e in effects {
            let mut cursor = Some(e);
            for _ in 0..MAX_CHAIN {
                let Some(c) = cursor.take().and_then(|c| self.loaded(c)) else { break };
                if let Some(p) = self.path(c) {
                    out.coordinated.push(p);
                }
                for pe in self.array(c, "ParticleEffects") {
                    // The entry's layout is not read on the installed data (every list is empty there): any object
                    // field of it that names a particle system is taken.
                    if let Some(sv) = pe.as_struct() {
                        for f in &sv.fields {
                            if let Value::Object(Some(o)) = f
                                && let Some(p) = self.path(*o)
                            {
                                out.particles.push(p);
                            }
                        }
                    }
                }
                out.material_parameters +=
                    self.array(c, "MaterialScalarParameters").len() + self.array(c, "MaterialVectorParameters").len();
                // Lane V1-CHARMAT hook: the entries decoded for the skin shader's status override.
                for list in ["MaterialScalarParameters", "MaterialVectorParameters"] {
                    for entry in self.array(c, list) {
                        let (fields, decoded) = entry_parameter(self.space, &entry);
                        out.parameter_fields.push(format!("{list}: {fields}"));
                        out.parameters.extend(decoded);
                    }
                }
                cursor = self.object(c, "NextEffect");
            }
        }
        Some(out)
    }
}

/// Lane V1-CHARMAT hook: a coordinated effect's material parameter entry, read field by field: its fields as text, and
/// the parameter it sets when the entry has a name field (its first `Name` value), with its value (its first float, or
/// its first struct with `R`, `G`, `B` floats as a colour; else a value over time, not decoded). The entry's struct layout is the packages' (read with the
/// repo's readers); which field is the parameter is taken from the field kinds, UNVERIFIED.
pub fn entry_parameter(space: &ObjectSpace, entry: &Value) -> (String, Option<(String, crate::anim::materials::StatusValue)>) {
    use crate::anim::materials::StatusValue;
    let Some(sv) = entry.as_struct() else { return (format!("not a struct ({})", entry.kind_name()), None) };
    let Some(layout) = space.classes.struct_layout(sv.ty) else { return ("no struct layout".into(), None) };
    let mut text = Vec::new();
    let (mut name, mut value): (Option<String>, Option<StatusValue>) = (None, None);
    for (at, decl) in layout.fields() {
        let field = space.names.text(decl.name).into_owned();
        let Some(v) = sv.fields.get(at as usize) else { continue };
        let shown = match v {
            Value::Name(n) => {
                let t = space.names.text(*n).into_owned();
                if name.is_none() && t != "None" {
                    name = Some(t.clone());
                }
                t
            }
            Value::Float(f) => {
                if value.is_none() {
                    value = Some(StatusValue::Scalar(*f));
                }
                format!("{f}")
            }
            Value::Struct(_) => {
                let c = |k: &str| match struct_field(space, v, k) {
                    Some(Value::Float(f)) => Some(*f),
                    _ => None,
                };
                match (c("R"), c("G"), c("B")) {
                    (Some(r), Some(g), Some(b)) => {
                        let a = c("A").unwrap_or(1.0);
                        if !matches!(value, Some(StatusValue::Vector(_))) {
                            value = Some(StatusValue::Vector([r, g, b, a]));
                        }
                        format!("({r}, {g}, {b}, {a})")
                    }
                    _ => struct_text(space, v, 0),
                }
            }
            Value::Object(Some(_)) => "an object".into(),
            other => other.kind_name().to_string(),
        };
        text.push(format!("{field}={shown}"));
    }
    // A named entry whose value is a struct with no colour (a distribution over time) is kept as such.
    (text.join(" "), name.map(|n| (n, value.unwrap_or(StatusValue::OverTime))))
}

/// Lane V1-CHARMAT hook: a struct value as `{field=value ...}` (nested structs to depth 3, arrays as their length and
/// first four elements), for the census.
fn struct_text(space: &ObjectSpace, v: &Value, depth: usize) -> String {
    let one = |x: &Value| -> String {
        match x {
            Value::Float(f) => format!("{f}"),
            Value::Int(i) => i.to_string(),
            Value::Byte(b) => b.to_string(),
            Value::Bool(b) => b.to_string(),
            Value::Name(n) => space.names.text(*n).into_owned(),
            Value::Struct(_) if depth < 3 => struct_text(space, x, depth + 1),
            other => other.kind_name().to_string(),
        }
    };
    let Some(sv) = v.as_struct() else { return one(v) };
    let Some(layout) = space.classes.struct_layout(sv.ty) else { return "a struct".into() };
    let mut parts = Vec::new();
    for (at, decl) in layout.fields() {
        let Some(f) = sv.fields.get(at as usize) else { continue };
        let shown = match f {
            Value::Array(items) => {
                let firsts: Vec<String> = items.iter().take(4).map(&one).collect();
                format!("[{} items: {}]", items.len(), firsts.join(", "))
            }
            other => one(other),
        };
        parts.push(format!("{}={shown}", space.names.text(decl.name)));
    }
    format!("{{{}}}", parts.join(" "))
}

impl CombatDefs {
    /// Lane V1-CHARMAT hook: the skin shader's status look for a status effect of `element`
    /// (`crate::anim::materials::status_from_parameters`) and the parameter names it did not map; `None` when no
    /// status effect of that element was read.
    pub fn status_look(&self, element: Element) -> Option<(crate::anim::materials::StatusLook, Vec<String>)> {
        self.status.get(&element).map(|s| crate::anim::materials::status_from_parameters(&s.parameters))
    }

    /// Reads the table for `sources` through `defs` and `space`, with the surface of each placement whose material
    /// `placement_materials` names ([`placement_materials`]; module documentation). Loads definitions; reads no
    /// particle system.
    pub fn read(defs: &mut DefStore, space: &mut ObjectSpace, placement_materials: &[Option<String>], sources: &Sources) -> CombatDefs {
        let mut r = Reader { defs, space, notes: Vec::new() };
        let mut out = CombatDefs { weapon: sources.weapon.clone(), ..CombatDefs::default() };
        let part = |slot: &str| sources.parts.iter().find(|(s, _)| s.to_ascii_lowercase().contains(slot)).map(|(_, p)| p.clone());
        let weapon = sources.weapon.as_deref().and_then(|w| r.find(w)).and_then(|o| r.loaded(o));
        let elemental = part("elemental").and_then(|p| r.find(&p)).and_then(|o| r.loaded(o));
        let barrel = part("barrel").and_then(|p| r.find(&p)).and_then(|o| r.loaded(o));
        let mut impact_path = None;
        if let Some(w) = weapon {
            if let Some(c) = r.object(w, "MuzzleFlashPSTemplates").and_then(|c| r.loaded(c)) {
                out.muzzle = r.collection(c, "ParticleEffects", "ParticleEffect");
            }
            out.muzzle_socket = match r.value(w, "MuzzleFlashSocket") {
                Some(Value::Name(n)) => Some(r.space.names.text(n).into_owned()),
                _ => None,
            };
            if let Some(v) = r.value(w, "PlayerViewOffset") {
                out.view_offset = [r.field_f32(&v, "X"), r.field_f32(&v, "Y"), r.field_f32(&v, "Z")];
            }
            let damage = elemental
                .and_then(|e| r.object_path(e, "CustomDamageTypeDefinition"))
                .or_else(|| r.object_path(w, "DefaultDamageTypeDefinition"));
            out.element = damage.as_deref().and_then(Element::from_name);
            let mode = barrel
                .and_then(|b| r.object(b, "CustomFiringModeDefinition"))
                .or_else(|| elemental.and_then(|e| r.object(e, "CustomFiringModeDefinition")))
                .or_else(|| r.object(w, "DefaultFiringModeDefinition"));
            if let Some(m) = mode.and_then(|m| r.loaded(m)) {
                out.firing_mode = r.path(m);
                out.tracer = r.object_path(m, "PartSysTemplate");
                if let Some(c) = r.object(m, "ExplosionOverrideDefinition").and_then(|c| r.loaded(c)) {
                    for (e, _, def) in r.collection(c, "Explosions", "Explosion") {
                        let bands = r.find(&def).map(|o| r.bands(o)).unwrap_or_default();
                        out.explosions.push((e, def, bands));
                    }
                }
                for b in r.array(m, "OnAnyImpact") {
                    let Value::Object(Some(b)) = b else { continue };
                    let Some(b) = r.loaded(b) else { continue };
                    if r.class_short(b) != "Behavior_Explode" {
                        continue;
                    }
                    if let Some(d) = r.object(b, "Definition") {
                        let path = r.path(d).unwrap_or_default();
                        let bands = r.bands(d);
                        out.explosions.push((None, path, bands));
                    }
                }
            }
            impact_path = elemental.and_then(|e| r.object_path(e, "WeaponImpact")).or_else(|| r.object_path(w, "WeaponImpact"));
        }
        out.impact = impact_path.as_deref().and_then(|p| r.impact(p));
        let band_impacts: BTreeSet<String> =
            out.explosions.iter().flat_map(|(_, _, b)| b.iter().filter_map(|b| b.impact.clone())).collect();
        for i in band_impacts {
            if let Some(d) = r.impact(&i) {
                out.impacts.insert(i, d);
            }
        }
        // The status effects: the explosions' damage types' StatusEffect (one per element).
        let mut status_paths: BTreeMap<Element, String> = BTreeMap::new();
        for (e, def, _) in &out.explosions {
            let Some(e) = *e else { continue };
            let Some(d) = r.find(def).and_then(|o| r.loaded(o)) else { continue };
            if let Some(s) = r.object(d, "DamageTypeDef").and_then(|t| r.loaded(t)).and_then(|t| r.object_path(t, "StatusEffect")) {
                status_paths.entry(e).or_insert(s);
            }
        }
        for (e, p) in status_paths {
            if let Some(s) = r.status(&p) {
                out.status.insert(e, s);
            }
        }
        // Surfaces: every placement's first section material's physical material.
        let mut by_material: BTreeMap<String, Option<String>> = BTreeMap::new();
        let mut physmats: BTreeMap<String, ObjRef> = BTreeMap::new();
        for material in placement_materials {
            let surface = material.clone().and_then(|m| {
                if let Some(hit) = by_material.get(&m) {
                    return hit.clone();
                }
                let got = ow_core::ObjectPath::parse(&m)
                    .ok()
                    .and_then(|path| r.defs.find(r.space, &path).ok().flatten())
                    .and_then(|o| r.material_physmat(o))
                    .and_then(|pm| {
                        let path = r.path(pm)?;
                        physmats.entry(path.clone()).or_insert(pm);
                        Some(path)
                    });
                by_material.insert(m, got.clone());
                got
            });
            out.placement_surfaces.push(surface);
        }
        if let Some(s) = sources.shield.as_deref().and_then(|s| r.find(s)).and_then(|o| r.loaded(o))
            && let Some(pm) = r.object(s, "ShieldPhysicalMaterial")
            && let Some(path) = r.path(pm)
        {
            physmats.entry(path.clone()).or_insert(pm);
            out.shield_surface = Some(path);
        }
        // Each physical material and its parents.
        let mut queue: Vec<(String, ObjRef)> = physmats.into_iter().collect();
        while let Some((path, pm)) = queue.pop() {
            if out.surfaces.contains_key(&path) || out.surfaces.len() > 256 {
                continue;
            }
            let Some(read) = r.surface(pm) else { continue };
            if let Some(parent) = read.parent.clone()
                && !out.surfaces.contains_key(&parent)
                && let Some(o) = r.find(&parent)
            {
                queue.push((parent, o));
            }
            out.surfaces.insert(path, read);
        }
        out.notes = r.notes;
        out
    }
}

/// Each placement's first section material (the component's override, else the mesh's), by placement ordinal.
pub fn placement_materials(scene: &Scene) -> Vec<Option<String>> {
    scene
        .placements
        .values()
        .map(|p| {
            p.materials
                .first()
                .cloned()
                .flatten()
                .or_else(|| scene.meshes.get(p.mesh.as_str()).and_then(|m| m.section_materials.first().cloned().flatten()))
        })
        .collect()
}

/// Reads `paths` as particle systems through a package store of their own over `cooked`, dropped before it returns:
/// the systems by path, and the paths that did not read with why.
pub fn read_templates(cooked: &Path, paths: &BTreeSet<String>) -> (BTreeMap<String, Arc<ParticleSystemDef>>, Vec<String>) {
    let mut out = BTreeMap::new();
    let mut refused = Vec::new();
    // BL2_MMO fork (load speed, decision 2026-12-11-12): the systems already read in this process (a level travel
    // reads most of the same combat and screen systems again) are answered from a memo keyed by install and path.
    // A system is a pure reading of the install's files, which do not change while the host runs.
    let mut wanted = BTreeSet::new();
    if let Ok(memo) = TEMPLATE_MEMO.lock() {
        for path in paths {
            match memo.get(&(cooked.to_path_buf(), path.clone())) {
                Some(def) => {
                    out.insert(path.clone(), Arc::clone(def));
                }
                None => {
                    wanted.insert(path.clone());
                }
            }
        }
    } else {
        wanted = paths.clone();
    }
    let paths = &wanted;
    if paths.is_empty() {
        return (out, refused);
    }
    let mut store = match ow_package::PackageStore::open(cooked.to_path_buf()) {
        Ok(s) => s,
        Err(e) => {
            refused.push(format!("the package store did not open: {e}"));
            return (out, refused);
        }
    };
    for path in paths {
        let mut hit = None;
        for file in store.global_candidates(path) {
            let Ok(id) = store.load_path(&file) else { continue };
            if let Ok(Some(index)) = store.get(id).find_export(path) {
                hit = Some((id, index));
                break;
            }
        }
        let Some((id, index)) = hit else {
            refused.push(format!("{path}: found in no package"));
            continue;
        };
        let mut r = Resolver::new(&mut store);
        match read_system(&mut r, id, index) {
            Ok(def) => {
                let def = Arc::new(def);
                if let Ok(mut memo) = TEMPLATE_MEMO.lock() {
                    memo.insert((cooked.to_path_buf(), path.clone()), Arc::clone(&def));
                }
                out.insert(path.clone(), def);
            }
            Err(e) => refused.push(format!("{path}: {e}")),
        }
    }
    (out, refused)
}

/// [`read_templates`]' memo: the systems read in this process, by install and path (refusals are not kept).
static TEMPLATE_MEMO: std::sync::LazyLock<std::sync::Mutex<BTreeMap<(std::path::PathBuf, String), Arc<ParticleSystemDef>>>> =
    std::sync::LazyLock::new(|| std::sync::Mutex::new(BTreeMap::new()));

// -------------------------------------------------------------------------------------------------- the runtime

/// Spawns and census counters.
#[derive(Debug, Clone, Default)]
pub struct Census {
    /// Events by kind.
    pub events: BTreeMap<&'static str, usize>,
    /// Particle systems spawned, by what.
    pub spawned: BTreeMap<&'static str, usize>,
    /// Decals spawned, by what.
    pub decals: BTreeMap<&'static str, usize>,
    /// Not spawned, by (what, why).
    pub unresolved: BTreeMap<(&'static str, String), usize>,
    /// Slots reused.
    pub reused: usize,
    /// Lane V2-VIEWMODEL hook: tracer beam emitters given the shot's source and end (`types::set_beam_ends`), tracers
    /// spawned with no beam emitter, and shots whose flash and tracer started at the drawn muzzle.
    pub beams_set: usize,
    pub tracers_without_beam: usize,
    pub from_drawn_muzzle: usize,
}

/// The combat effects of a scene: the table, the systems it can spawn, and what it did.
#[derive(Debug, Default)]
pub struct CombatFx {
    pub defs: CombatDefs,
    pub templates: BTreeMap<String, Arc<ParticleSystemDef>>,
    /// Systems that did not read, with why.
    pub refused: Vec<String>,
    pub census: Census,
    /// World indices of the systems this module spawned, with their status pawn and element if any.
    slots: Vec<(usize, Option<(String, Element)>)>,
    rng: Option<Stream>,
    /// Lane V2-VIEWMODEL hook: the drawn weapon's muzzle point for the next shots (`crate::weapon::view`), set each
    /// frame; `None`: the eye plus `PlayerViewOffset`.
    pub muzzle: Option<[f32; 3]>,
}

impl CombatFx {
    pub fn new(defs: CombatDefs, templates: BTreeMap<String, Arc<ParticleSystemDef>>, refused: Vec<String>) -> CombatFx {
        CombatFx { defs, templates, refused, ..CombatFx::default() }
    }

    fn finished(world: &ParticleWorld, index: usize) -> bool {
        world.systems.get(index).is_some_and(|s| s.emitters.iter().all(|e| e.finished() && e.particles.is_empty()))
    }

    /// Spawns `def` and returns the world index it ended in (lane V2-VIEWMODEL hook: the index, for the beam ends).
    fn spawn_system(&mut self, world: &mut ParticleWorld, def: &ParticleSystemDef, affine: Affine, label: &str, status: Option<(String, Element)>) -> usize {
        let index = world.spawn(def, affine, label);
        // Reuse a finished slot of ours: the new system moves into it and the world shrinks back.
        if let Some(pos) = self.slots.iter().position(|(i, _)| *i < index && Self::finished(world, *i))
            && index + 1 == world.systems.len()
        {
            let slot = self.slots[pos].0;
            if let Some(new) = world.systems.pop() {
                world.systems[slot] = new;
                self.slots[pos] = (slot, status);
                self.census.reused += 1;
                return slot;
            }
        }
        self.slots.push((index, status));
        index
    }

    /// Spawns what `event` maps to into `world` and `decals` (when given), counting each outcome.
    pub fn handle(&mut self, event: &CombatEvent, world: &mut ParticleWorld, mut decals: Option<&mut Decals>) {
        *self.census.events.entry(event.kind()).or_default() += 1;
        if let CombatEvent::StatusRemoved { pawn, element } = event {
            for (i, s) in &self.slots {
                if s.as_ref().is_some_and(|(p, e)| p == pawn && e == element) {
                    world.deactivate(*i);
                }
            }
            return;
        }
        let mut rng = self.rng.take().unwrap_or_else(|| Stream::new(0xC0BA_7F11));
        let plan = self.defs.plan_at(event, &mut rng, self.muzzle); // Lane V2-VIEWMODEL hook: the drawn muzzle
        if matches!(event, CombatEvent::Fire { .. }) && self.muzzle.is_some() {
            self.census.from_drawn_muzzle += 1;
        }
        self.rng = Some(rng);
        for (what, why) in plan.unresolved {
            *self.census.unresolved.entry((what, why)).or_default() += 1;
        }
        let status = match event {
            CombatEvent::StatusApplied { pawn, element, .. } => Some((pawn.clone(), *element)),
            _ => None,
        };
        for s in plan.spawns {
            match s {
                Spawn::Particle { what, template, affine } => match self.templates.get(&template).cloned() {
                    Some(def) => {
                        let index = self.spawn_system(world, &def, affine, &format!("combat {what}: {template}"), status.clone());
                        *self.census.spawned.entry(what).or_default() += 1;
                        // Lane V2-VIEWMODEL hook: the tracer's beams run from its spawn point to the shot's end.
                        if let (true, CombatEvent::Fire { end, .. }) = (what == "tracer", event)
                            && let Some(system) = world.systems.get_mut(index)
                        {
                            let ends = crate::particles::types::BeamEnds {
                                source: Some(affine.translation.map(|c| c as f32)),
                                target: Some(*end),
                            };
                            match crate::particles::types::set_beam_ends(system, ends) {
                                0 => self.census.tracers_without_beam += 1,
                                n => self.census.beams_set += n,
                            }
                        }
                    }
                    None => {
                        let why = self.refused.iter().find(|r| r.starts_with(&template)).cloned();
                        let why = why.unwrap_or_else(|| format!("{template}: not read"));
                        *self.census.unresolved.entry((what, why)).or_default() += 1;
                    }
                },
                Spawn::Decal { what, material, frame, size } => match decals.as_deref_mut() {
                    Some(d) => match d.spawn(&material, frame, size, 0.0) {
                        SpawnOutcome::Spawned { .. } => *self.census.decals.entry(what).or_default() += 1,
                        SpawnOutcome::NoLook => {
                            *self.census.unresolved.entry((what, format!("{material}: no drawable look"))).or_default() += 1
                        }
                        SpawnOutcome::BadShape => {
                            *self.census.unresolved.entry((what, "the decal's shape was refused".into())).or_default() += 1
                        }
                        // Lane R2-OPTIONS hook: the bullet decals option is Off.
                        SpawnOutcome::Off => {
                            *self.census.unresolved.entry((what, "bullet decals are off in the options".into())).or_default() += 1
                        }
                    },
                    None => *self.census.unresolved.entry((what, "no decal layer".into())).or_default() += 1,
                },
            }
        }
    }

    /// Forgets every slot (a capture view truncates the world after drawing).
    pub fn forget(&mut self) {
        self.slots.clear();
    }

    /// The census of what was read, spawned and left unresolved, one line each.
    pub fn census_lines(&self) -> Vec<String> {
        let mut lines = self.defs.census();
        // Lane V1-CHARMAT hook: each status effect's material parameters and the skin shader's look of them.
        for (e, st) in &self.defs.status {
            for f in &st.parameter_fields {
                lines.push(format!("charmat status {} parameter entry {f}", e.label()));
            }
            let (look, unmapped) = crate::anim::materials::status_from_parameters(&st.parameters);
            lines.push(format!(
                "charmat status {}: {} parameters decoded; look tint {:?} glow {:?}; not mapped [{}]",
                e.label(),
                st.parameters.len(),
                look.tint,
                look.glow,
                unmapped.join(", ")
            ));
        }
        lines.push(format!(
            "combat fx systems: {} of {} read, {} refused",
            self.templates.len(),
            self.defs.templates().len(),
            self.refused.len()
        ));
        for r in self.refused.iter().take(8) {
            lines.push(format!("combat fx system refused: {r}"));
        }
        // Which emitters the simulator runs: mesh, beam and trail type data are lane V4-PSYSTYPES' (skipped here).
        let (mut simulated, mut skipped) = (0usize, BTreeMap::<String, usize>::new());
        let mut no_emitter = Vec::new();
        for (path, def) in &self.templates {
            let c = crate::particles::sim::CompiledSystem::compile(def);
            simulated += c.programs.len();
            for (_, why) in &c.skipped {
                *skipped.entry(why.label()).or_default() += 1;
            }
            if c.programs.is_empty() {
                no_emitter.push(path.as_str());
            }
        }
        lines.push(format!(
            "combat fx emitters: {simulated} simulated, skipped by reason {skipped:?}; systems with nothing simulated: {}",
            if no_emitter.is_empty() { "none".to_string() } else { no_emitter.join(", ") }
        ));
        let c = &self.census;
        lines.push(format!(
            "combat fx events {:?}; systems spawned {:?}; decals spawned {:?}; slots reused {}",
            c.events, c.spawned, c.decals, c.reused
        ));
        // Lane V2-VIEWMODEL hook.
        lines.push(format!(
            "combat fx tracer beams set {} (tracers with no beam emitter {}); shots from the drawn muzzle {}",
            c.beams_set, c.tracers_without_beam, c.from_drawn_muzzle
        ));
        for ((what, why), n) in &c.unresolved {
            lines.push(format!("combat fx unresolved {what} x{n}: {why}"));
        }
        lines
    }
}

/// Picks the emitter material looks of `templates` into `looks` ([`crate::particles::render::LookSet::choose`]),
/// through a scene and library of their own as [`crate::particles::PlacedParticles::choose_looks`] does. Call while
/// the map's store is alive.
pub fn choose_looks(
    templates: &BTreeMap<String, Arc<ParticleSystemDef>>,
    looks: &mut crate::particles::render::LookSet,
    defs: &mut DefStore,
    space: &mut ObjectSpace,
    scene: &Scene,
) -> usize {
    let mut materials = BTreeSet::new();
    for def in templates.values() {
        for e in &def.emitters {
            let Ok(program) = crate::particles::sim::EmitterProgram::compile(e, &mut Default::default()) else { continue };
            if let Some(m) = &program.material {
                looks.grids.entry(m.clone()).or_insert((program.sub_images[0], program.sub_images[1]));
            }
            if let Some(m) = e.lods.first().and_then(|l| l.required.as_ref()).and_then(|m| m.fields.object("Material")) {
                materials.insert(m.path.clone());
            }
        }
    }
    let mut own = Scene::empty(&scene.map, scene.assets.clone());
    let mut list = Vec::new();
    for m in materials {
        let read = ow_core::ObjectPath::parse(&m)
            .ok()
            .and_then(|p| defs.find(space, &p).ok().flatten())
            .and_then(|o| own.add_material(defs, space, o).ok());
        list.push((m, read));
    }
    let library = crate::material::MaterialLibrary::read(defs, space, &own);
    let defs: &DefStore = defs;
    looks.choose(&list, &own, &library, &mut |p| crate::material::decode_texture(defs, &own, &library, p));
    list.len()
}

/// Reads every decal material of `defs` into `scene` (call before the scene's material library is read, so the
/// library holds them), returning the scene paths read.
pub fn read_decal_materials(defs_table: &CombatDefs, defs: &mut DefStore, space: &mut ObjectSpace, scene: &mut Scene) -> Vec<String> {
    let mut out = Vec::new();
    for m in defs_table.decal_materials() {
        let read = ow_core::ObjectPath::parse(&m)
            .ok()
            .and_then(|p| defs.find(space, &p).ok().flatten())
            .and_then(|o| scene.add_material(defs, space, o).ok());
        out.extend(read);
    }
    out
}

/// Parses a capture switch `OW_CAPTURE_FX`: comma-separated items `fire`, `hit`, `shield-hit`, `shield-break`,
/// `status:<element>`, `explosion:<element>[:<radius>]`, or a particle system path (anything with a `.`), then
/// optionally `@<view>`. Returns the items and the view.
pub fn parse_capture_spec(spec: &str) -> Result<(Vec<String>, Option<String>), String> {
    let (items, view) = match spec.split_once('@') {
        Some((i, v)) => (i, Some(v.trim().to_string()).filter(|v| !v.is_empty())),
        None => (spec, None),
    };
    let items: Vec<String> = items.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
    if items.is_empty() {
        return Err("OW_CAPTURE_FX names no effect".into());
    }
    for i in &items {
        let head = i.split(':').next().unwrap_or_default();
        let known = ["fire", "hit", "shield-hit", "shield-break", "status", "explosion"].contains(&head);
        if !known && !i.contains('.') {
            return Err(format!("OW_CAPTURE_FX: {i:?} is not fire, hit, shield-hit, shield-break, status:E, explosion:E or a system path"));
        }
        if (head == "status" || head == "explosion") && i.split(':').nth(1).and_then(Element::from_name).is_none() {
            return Err(format!("OW_CAPTURE_FX: {i:?} names no element"));
        }
    }
    Ok((items, view))
}

/// The events of capture items at a traced hit: the eye, the view direction, the hit point, its normal and surface.
/// `shooter` moves the shot's origin off the eye by (right, up, forward) uu, aimed at the hit, so a capture sees the
/// muzzle flash and tracer from the side (`OW_CAPTURE_FX_SHOOTER`; captures only).
#[allow(clippy::too_many_arguments)]
pub fn capture_events(
    items: &[String],
    eye: [f32; 3],
    forward: [f32; 3],
    point: [f32; 3],
    normal: [f32; 3],
    surface: Surface,
    shooter: [f32; 3],
) -> Vec<CombatEvent> {
    let mut out = Vec::new();
    let frame = facing(eye, forward, 1.0).map(|a| a.rows.map(|r| r.map(|c| c as f32)));
    let origin = frame.map_or(eye, |r| add(eye, add(add(scale(r[1], shooter[0]), scale(r[2], shooter[1])), scale(r[0], shooter[2]))));
    let aim = norm(sub(point, origin)).unwrap_or(forward);
    for i in items {
        let mut parts = i.split(':');
        let head = parts.next().unwrap_or_default();
        let element = parts.next().and_then(Element::from_name).unwrap_or(Element::Normal);
        let raised = add(point, scale(normal, 40.0));
        out.push(match head {
            "fire" => CombatEvent::Fire { origin, direction: aim, end: point },
            "hit" => CombatEvent::Hit { point, normal, surface: surface.clone() },
            "shield-hit" => CombatEvent::ShieldHit { point: raised, normal: scale(forward, -1.0) },
            "shield-break" => CombatEvent::ShieldBroken { at: raised },
            "status" => CombatEvent::StatusApplied { pawn: "capture".into(), element, at: raised },
            "explosion" => {
                let radius = parts.next().and_then(|r| r.parse().ok()).unwrap_or(150.0);
                CombatEvent::Explosion { at: point, normal, element, radius, surface: surface.clone() }
            }
            _ => CombatEvent::System { path: i.clone(), at: point, normal },
        });
    }
    out
}

/// The events of one shot of the play mode's weapon (`crate::weapon::Shot`): the firing, and the world hit when the
/// ray hit something. The play mode has no pawns to hit (`crate::weapon`), so no shield, status or explosion event
/// comes from it yet.
pub fn shot_events(shot: &crate::weapon::Shot) -> Vec<CombatEvent> {
    let f = |v: [f64; 3]| v.map(|c| c as f32);
    let end = shot.hit.map_or_else(
        || f([0, 1, 2].map(|i| shot.origin[i] + shot.direction[i] * shot.range)),
        |h| f(h.point),
    );
    let mut out = vec![CombatEvent::Fire { origin: f(shot.origin), direction: f(shot.direction), end }];
    if let Some(h) = shot.hit {
        let surface = if h.source == u32::MAX { Surface::Unknown } else { Surface::Placement(h.source) };
        out.push(CombatEvent::Hit { point: f(h.point), normal: f(h.normal), surface });
    }
    out
}

#[cfg(test)]
#[path = "combat_tests.rs"]
mod tests;
