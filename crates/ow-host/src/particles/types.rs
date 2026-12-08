//! Owner: lane V4-PSYSTYPES (BL2_MMO fork, visual parity plan). Particle emitters with type data beyond sprites:
//! mesh emitters, beams, and trails / ribbons, compiled from LOD 0's `TypeDataModule` and the type-specific modules
//! ([`compile`], [`compile_module`]), simulated by lane V4-PSYSSIM's simulator through marked hooks (each emitter's
//! own particles are its meshes, beams or trail points), and drawn by [`build_emitter`] into the particle pass's
//! vertex stream (`render::build`).
//!
//! AI-assisted (Claude Code). Written from the particle model of lane V4-PSYSREAD (`ow_assets::particles`), the
//! project's static mesh reader (`ow_assets::mesh::read_mesh`) and UE3's public particle behaviour as this lane
//! understands it; no listing, decompiler output or third-party code was used. **Every rule here is UNVERIFIED
//! against the running game** ("the host drew this"; no bl-sdk live read and no REA were available, neither being
//! installed here). Decision: `docs/decisions/2026-12/*-particle-mesh-beam-and-trail-emitters*`.
//!
//! **Mesh emitters** (`TypeDataMesh`; `TypeDataMeshPhysX` simulated as it, no physics, counted). Each particle draws
//! the type data's `Mesh` (LOD 0, read with the static mesh reader through the map scene's package store) scaled by the
//! particle's 3D size times the component's scale, at the particle's location, in its colour. Orientation (UE3's as
//! understood): `bCameraFacing` points X at the camera with Z as near the `CameraFacingOption`'s up as it can be (an
//! `EPAL_ROTATE_*` `AxisLockOption` turns it only about that component axis); `PSA_Velocity` points the mesh's X
//! along the velocity; `PSA_TypeSpecific` applies the type data's
//! `MeshAlignment` (X toward the camera, rolled by the particle's rotation; the locked-axis mode turns only about the
//! `AxisLockOption` axis); an `AxisLockOption` (or an `OrientationAxisLock` module) otherwise points X along that
//! component axis; else the `MeshRotation` / `MeshRotationRate` modules' Euler angles (turns: X roll, Y pitch, Z
//! yaw; `MeshRotationRateOverLife` adds `RotRate` over life to the spawn rate, or scales it with `bScaleRotRate`;
//! `MeshRotationRateMultiplyLife` scales it), or with none of them the particle's sprite rotation as roll. In local space the component's rotation applies
//! too. Materials: with `bOverrideMaterial` the emitter's `Material`; else a `MeshMaterial` module's list by section;
//! else each section's own material. Each material's look is picked by the sprites' rules (`render::LookSet`) under a
//! key of its own ([`TYPED_KEY`]) and drawn **unlit** with the particle colour, as sprites are (the scene's lit
//! mesh pipeline builds its instance buffer once at upload, so per-frame particle instances do not go through it:
//! a documented gap). Opaque and masked looks write depth. `CastShadows` and `DoCollisions` are read and counted,
//! not acted on (no particle shadows or collision in the host).
//!
//! **Beams** (`TypeDataBeam2`). Each particle is a beam from its source to its target. Source: the emitter's
//! location (`PEB2STM_Default`), or the `BeamSource` module's `Source` value (`PEB2STM_UserSet`; in the component's
//! space unless `bSourceAbsolute`). Target: `PEB2M_Distance` runs `Distance` along the component's X;
//! `PEB2M_Target` takes the `BeamTarget` module's `Target` the same way. Actor, emitter and particle sources or
//! targets (instance parameters, other emitters) are not resolved: the default is used and the beam counted.
//! The path is a Hermite curve with the source and target tangents (`SourceTangent` x `SourceStrength`, in the
//! component's space) sampled at `InterpolationPoints` + 1 steps when that is > 0, else a line. `BeamNoise` (with
//! `bLowFreq_Enabled`) instead takes `Frequency` interior points of that path (a random count from
//! `Frequency_LowRange` when set) and displaces each by `NoiseRange` x `NoiseRangeScale`, re-chosen every
//! `NoiseLockTime` seconds (every frame when 0, never when negative), `NoiseTessellation` points between them
//! (straight, or Catmull-Rom with `bSmooth`). `NoiseScale`, `NoiseSpeed`, `NoiseTension`, noise tangents and lock
//! radii are read and not applied (`NoiseScale` as a multiplier would throw Sanctuary's points thousands of uu). `Speed` > 0 grows the beam at that rate. Width: the particle's size X times
//! the taper (`TaperFactor` x `TaperScale` along the beam, `PEBTM_Full`). `Sheets` camera-facing strips turned about
//! the beam by 180 / Sheets degrees; the texture tiles `TextureTile` times along it (by length over
//! `TextureTileDistance` when that is set). `MaxBeamCount` caps the beams drawn. `BeamMethod` `PEB2M_Branch`
//! (another beam's points) is drawn as `PEB2M_Distance`, counted.
//!
//! **Trails and ribbons** (`TypeDataTrail2`, `TypeDataRibbon`). A strip through the trail's points, oldest first,
//! camera-facing (ribbon `RenderAxis` `Trails_WorldUp` turns its width along world Z), width the point's size X, its
//! colour per point, V across, U along (by distance over `TilingDistance` when set, else 0..1 over the trail, times
//! `TextureTile`). The points: with a `TrailSource` module whose `SourceMethod` is `PET2SRCM_Particle`, the
//! particles of the emitter `SourceName` of the same system are the sources (up to `MaxTrailCount`): each step every
//! source particle that moved lays a point (spawned by this emitter's spawn modules at the source particle's place;
//! the emitter's own rate and bursts are not used), one trail per source particle. Otherwise this emitter's own
//! particles in spawn order are one trail. `MaxParticleInTrailCount` caps a trail's points (the oldest dropped).
//! Tessellation and tangents are not applied: straight segments. Taper: `TrailTaper`'s factor along the trail.
//!
//! **Not simulated** (counted with the reason): `TypeDataAnimTrail` (laid by an animation notify on a skeletal
//! mesh; no placed emitter has one), a mesh emitter whose mesh did not read. `TypeDataPhysX` (PhysX fluid sprites) is
//! simulated as its base, a sprite emitter, without physics.

pub mod census;

use std::collections::BTreeMap;
use std::sync::Arc;

use ow_assets::particles::{LodDef, ModuleDef};

use super::render::{FrameDraw, LookSet, Vertex};
use super::sim::{CompileCensus, Dist, EmitterInstance, EmitterProgram, Facing, Module, Particle, Placement, Rng, Skip, SystemInstance};

/// The key prefix of a look drawn by a typed emitter (mesh section, beam, trail): such looks never take the
/// sprites' round falloff stand-in (it is per quad) and sample with a repeating address mode.
pub const TYPED_KEY: &str = "typed|";

/// The most mesh triangles one frame draws (a host limit, not the game's; the rest are counted).
pub const MAX_MESH_TRIANGLES: usize = 400_000;

/// Points one trail may hold when the template gives no cap (a host limit, not the game's).
pub const DEFAULT_TRAIL_POINTS: usize = 100;

/// `MeshAlignment` with `PSA_TypeSpecific`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MeshAlignment {
    #[default]
    FaceCameraWithRoll,
    FaceCameraWithSpin,
    FaceCameraWithLockedAxis,
}

/// How a mesh particle is oriented (module documentation).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum MeshOrient {
    /// The particle's Euler rotation (or sprite rotation as roll).
    #[default]
    Rotation,
    Velocity,
    Camera(MeshAlignment),
    /// X along a component axis (0 X, 1 Y, 2 Z), negated when set.
    Axis { axis: usize, negative: bool },
    /// `bCameraFacing`: X toward the camera with Z as near `up` as it can be (`CameraFacingOption`); with an
    /// `EPAL_ROTATE_*` `AxisLockOption`, turned only about that component axis.
    CameraFacing { up: [f32; 3], rotate_about: Option<usize> },
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct MeshType {
    /// The reader's path of `Mesh` (a key of `LookSet::meshes`).
    pub mesh: String,
    pub cast_shadows: bool,
    pub do_collisions: bool,
    pub override_material: bool,
    pub orient: MeshOrient,
    /// The lock axis for `FaceCameraWithLockedAxis`.
    pub lock: Option<(usize, bool)>,
    /// A `MeshMaterial` module's materials (reader paths), by section.
    pub materials: Vec<String>,
    /// A `MeshRotation` or `MeshRotationRate` module is present.
    pub has_rotation: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BeamMethod {
    #[default]
    Distance,
    Target,
    /// Drawn as `Distance` (counted).
    Branch,
}

/// One end of a beam: `PEB2STM_*`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct BeamEnd {
    pub method: String,
    pub point: Option<Dist>,
    pub absolute: bool,
    pub tangent: Option<Dist>,
    pub strength: Option<Dist>,
}

impl BeamEnd {
    /// Whether this end can be placed here: the default or a user-set value.
    pub fn resolved(&self) -> bool {
        matches!(self.method.as_str(), "" | "PEB2STM_Default" | "PEB2STM_UserSet")
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct BeamNoise {
    pub frequency: u32,
    pub frequency_low: u32,
    pub range: Option<Dist>,
    pub lock_time: f32,
    pub tessellation: u32,
    pub smooth: bool,
    /// `NoiseRangeScale`, once a beam.
    pub range_scale: Option<Dist>,
    /// `NoiseScale` (with `bApplyNoiseScale`): read, not applied (module documentation).
    pub scale: Option<Dist>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct BeamType {
    pub method: BeamMethod,
    pub texture_tile: f32,
    pub texture_tile_distance: f32,
    pub sheets: u32,
    pub max_beams: Option<u32>,
    pub speed: f32,
    pub interpolation_points: u32,
    pub distance: Option<Dist>,
    pub taper_full: bool,
    pub taper_factor: Option<Dist>,
    pub taper_scale: Option<Dist>,
    pub source: Option<BeamEnd>,
    pub target: Option<BeamEnd>,
    pub noise: Option<BeamNoise>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct TrailType {
    pub ribbon: bool,
    pub max_trails: u32,
    pub max_points: usize,
    pub sheets: u32,
    pub texture_tile: f32,
    pub tiling_distance: f32,
    /// `Trails_WorldUp`.
    pub world_up: bool,
    /// `PET2SRCM_Particle`: the source emitter's name.
    pub source_emitter: Option<String>,
    /// A source method other than default and particle (actor): drawn from the own particles, counted.
    pub source_unresolved: Option<String>,
    pub taper: Option<Dist>,
}

/// What an emitter draws.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum Kind {
    #[default]
    Sprite,
    Mesh(MeshType),
    Beam(BeamType),
    Trail(TrailType),
}

/// An emitter program's type data (`EmitterProgram::types`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TypeData {
    pub kind: Kind,
    /// The type-data class (`TypeDataMesh`), `None` for a plain sprite emitter.
    pub class: Option<String>,
    /// A PhysX variant simulated as its base, without physics.
    pub physx: bool,
}

impl TypeData {
    pub fn typed(&self) -> bool {
        !matches!(self.kind, Kind::Sprite)
    }
}

/// A particle's type-specific state (`Particle::typed`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ParticleTyped {
    /// Mesh rotation, radians (X roll, Y pitch, Z yaw), and its rate per second.
    pub rotation: [f32; 3],
    pub rotation_rate: [f32; 3],
    /// The rate at spawn (the over-life modules start from it).
    pub rotation_rate_base: [f32; 3],
    /// A beam's own random stream seed (its source, target and noise).
    pub seed: u32,
    /// The particle's spawn number in its emitter.
    pub id: u32,
    /// The trail it belongs to (0: the emitter's own; a source particle's id + 1).
    pub trail: u32,
}

/// An emitter instance's type-specific state (`EmitterInstance::typed`).
#[derive(Debug, Clone, Default)]
pub struct InstanceTyped {
    pub next_id: u32,
    /// Per source particle id: where it laid its last point.
    pub last_point: BTreeMap<u32, [f32; 3]>,
    /// Lane V2-VIEWMODEL hook: a beam's source and target set by the game side ([`set_beam_ends`]), world uu.
    pub beam_ends: BeamEnds,
}

/// Lane V2-VIEWMODEL hook: a beam emitter instance's ends set from outside the template, as UE3's
/// `ParticleSystemComponent.SetBeamSourcePoint` / `SetBeamTargetPoint` set them for a script (public UE3 API; how BL2's
/// native firing code drives a tracer is not read, UNVERIFIED). World positions, uu. `None` keeps the template's end.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct BeamEnds {
    pub source: Option<[f32; 3]>,
    pub target: Option<[f32; 3]>,
}

/// Lane V2-VIEWMODEL hook: sets `ends` on every beam emitter of system `s` (its sprite, mesh and trail emitters are
/// left alone). Returns how many beam emitters took them. A set source replaces the template's source; a set target
/// replaces the target whatever the `BeamMethod` (a distance or branch beam is drawn to it too: the host's reading of
/// a game-set target, UNVERIFIED).
pub fn set_beam_ends(s: &mut SystemInstance, ends: BeamEnds) -> usize {
    let mut n = 0;
    for e in &mut s.emitters {
        if matches!(e.program.types.kind, Kind::Beam(_)) {
            e.typed.beam_ends = ends;
            n += 1;
        }
    }
    n
}

/// A mesh's LOD 0 as the particle pass draws it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ParticleMesh {
    pub positions: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    /// (material path from the mesh, triangle indices).
    pub sections: Vec<(String, Vec<u32>)>,
}

impl ParticleMesh {
    pub fn from_asset(m: &ow_assets::mesh::MeshAsset) -> Option<ParticleMesh> {
        let lod = m.lods.first()?;
        let n = lod.vertices.len() as u32;
        let mut sections = Vec::new();
        for s in &lod.sections {
            let start = s.first_index as usize;
            let end = start + s.face_count as usize * 3;
            let idx = lod.indices.get(start..end)?;
            if idx.iter().any(|&i| i >= n) {
                return None;
            }
            sections.push((s.material_path.clone(), idx.to_vec()));
        }
        Some(ParticleMesh {
            positions: lod.vertices.iter().map(|v| v.position).collect(),
            uvs: lod.vertices.iter().map(|v| v.uvs.first().copied().unwrap_or([0.0; 2])).collect(),
            sections,
        })
    }

    pub fn triangles(&self) -> usize {
        self.sections.iter().map(|(_, i)| i.len() / 3).sum()
    }
}

fn text<'a>(m: &'a ModuleDef, n: &str) -> &'a str {
    m.fields.text(n).unwrap_or("")
}

fn flag(m: &ModuleDef, n: &str, default: bool) -> bool {
    m.fields.bool(n).unwrap_or(default)
}

fn dist(m: &ModuleDef, n: &str) -> Option<Dist> {
    let d = m.distribution(n)?;
    (d.source() != ow_assets::particles::distribution::Source::Nothing).then(|| Dist(d.clone()))
}

fn lock_axis(s: &str) -> Option<(usize, bool)> {
    Some(match s {
        "EPAL_X" => (0, false),
        "EPAL_Y" => (1, false),
        "EPAL_Z" => (2, false),
        "EPAL_NEGATIVE_X" => (0, true),
        "EPAL_NEGATIVE_Y" => (1, true),
        "EPAL_NEGATIVE_Z" => (2, true),
        _ => return None,
    })
}

/// Lane V4-PSYSTYPES hook target of `EmitterProgram::compile`: LOD 0's type data compiled, or why the emitter is not
/// simulated. Counts the class as implemented in `census`.
pub fn compile(lod: &LodDef, census: &mut CompileCensus) -> Result<TypeData, Skip> {
    let Some(t) = &lod.type_data else { return Ok(TypeData::default()) };
    let class = t.short_class().to_string();
    let screen = lod.required.as_ref().map_or("", |r| text(r, "ScreenAlignment"));
    let kind = match class.as_str() {
        "TypeDataMesh" | "TypeDataMeshPhysX" => {
            let Some(mesh) = t.fields.object("Mesh") else {
                return Err(Skip::TypeData(format!("{class}: no Mesh")));
            };
            let lock = lock_axis(text(t, "AxisLockOption"));
            let alignment = match text(t, "MeshAlignment") {
                "PSMA_MeshFaceCameraWithSpin" => MeshAlignment::FaceCameraWithSpin,
                "PSMA_MeshFaceCameraWithLockedAxis" => MeshAlignment::FaceCameraWithLockedAxis,
                _ => MeshAlignment::FaceCameraWithRoll,
            };
            let rotate_about = match text(t, "AxisLockOption") {
                "EPAL_ROTATE_X" => Some(0),
                "EPAL_ROTATE_Y" => Some(1),
                "EPAL_ROTATE_Z" => Some(2),
                _ => None,
            };
            let up = match text(t, "CameraFacingOption") {
                "XAxisFacing_NegativeZUp" | "LateralFacing_NegativeZUp" => [0.0, 0.0, -1.0],
                "XAxisFacing_NegativeYUp" => [0.0, -1.0, 0.0],
                _ => [0.0, 0.0, 1.0],
            };
            let orient = match screen {
                _ if flag(t, "bCameraFacing", false) => MeshOrient::CameraFacing { up, rotate_about },
                "PSA_Velocity" => MeshOrient::Velocity,
                "PSA_TypeSpecific" => MeshOrient::Camera(alignment),
                _ => match lock {
                    Some((axis, negative)) => MeshOrient::Axis { axis, negative },
                    None => MeshOrient::Rotation,
                },
            };
            Kind::Mesh(MeshType {
                mesh: mesh.path.clone(),
                cast_shadows: flag(t, "CastShadows", false),
                do_collisions: flag(t, "DoCollisions", false),
                override_material: flag(t, "bOverrideMaterial", false),
                orient,
                lock,
                materials: Vec::new(),
                has_rotation: false,
            })
        }
        "TypeDataBeam2" => {
            let method = match text(t, "BeamMethod") {
                "PEB2M_Target" => BeamMethod::Target,
                "PEB2M_Branch" => BeamMethod::Branch,
                _ => BeamMethod::Distance,
            };
            let max = t.fields.i32("MaxBeamCount").unwrap_or(0);
            Kind::Beam(BeamType {
                method,
                texture_tile: t.fields.i32("TextureTile").unwrap_or(1).max(1) as f32,
                texture_tile_distance: t.fields.f32("TextureTileDistance").unwrap_or(0.0),
                sheets: t.fields.i32("Sheets").unwrap_or(1).max(1) as u32,
                max_beams: (max > 0).then_some(max as u32),
                speed: t.fields.f32("Speed").unwrap_or(0.0),
                interpolation_points: t.fields.i32("InterpolationPoints").unwrap_or(0).max(0) as u32,
                distance: dist(t, "Distance"),
                taper_full: text(t, "TaperMethod") == "PEBTM_Full",
                taper_factor: dist(t, "TaperFactor"),
                taper_scale: dist(t, "TaperScale"),
                source: None,
                target: None,
                noise: None,
            })
        }
        "TypeDataTrail2" | "TypeDataRibbon" => {
            let ribbon = class == "TypeDataRibbon";
            let max_points = t.fields.i32("MaxParticleInTrailCount").unwrap_or(0);
            Kind::Trail(TrailType {
                ribbon,
                max_trails: t.fields.i32("MaxTrailCount").unwrap_or(1).max(1) as u32,
                max_points: if max_points > 0 { max_points as usize } else { DEFAULT_TRAIL_POINTS },
                sheets: t.fields.i32(if ribbon { "SheetsPerTrail" } else { "Sheets" }).unwrap_or(1).max(1) as u32,
                texture_tile: t.fields.i32("TextureTile").unwrap_or(1).max(1) as f32,
                tiling_distance: t.fields.f32("TilingDistance").unwrap_or(0.0),
                world_up: text(t, "RenderAxis") == "Trails_WorldUp",
                source_emitter: None,
                source_unresolved: None,
                taper: None,
            })
        }
        // PhysX fluid sprites: the sprite emitter without physics.
        "TypeDataPhysX" => Kind::Sprite,
        "TypeDataAnimTrail" => return Err(Skip::TypeData(format!("{class}: laid by an animation notify, no animated owner"))),
        _ => return Err(Skip::TypeData(class)),
    };
    let physx = class.contains("PhysX");
    let label = if physx { format!("{class} (as its base, no physics)") } else { class.clone() };
    *census.implemented.entry(label).or_default() += 1;
    Ok(TypeData { kind, class: Some(class), physx })
}

/// A typed module that runs per particle.
#[derive(Debug, Clone, PartialEq)]
pub enum TypedModule {
    MeshRotation(Dist),
    MeshRotationRate(Dist),
    /// `MeshRotationRateOverLife`: `RotRate` over the particle's life, added to the spawn rate (scaling it with
    /// `bScaleRotRate`).
    RateOverLife { by: Dist, scale: bool },
    /// `MeshRotationRateMultiplyLife`: the spawn rate times `LifeMultiplier` over life.
    RateMultiplyLife(Dist),
}

/// Lane V4-PSYSTYPES hook target of `compile_module` for a class the sprite simulator does not know: `Some(Some)`
/// runs per particle, `Some(None)` is read into the program, `None` is skipped (counted by the caller).
pub fn compile_module(m: &ModuleDef, p: &mut EmitterProgram) -> Option<Option<Module>> {
    let kind = &mut p.types.kind;
    match (m.short_class(), kind) {
        ("MeshRotation", Kind::Mesh(mesh)) => {
            mesh.has_rotation = true;
            Some(dist(m, "StartRotation").map(|d| Module::Typed(TypedModule::MeshRotation(d))))
        }
        ("MeshRotationRate", Kind::Mesh(mesh)) => {
            mesh.has_rotation = true;
            Some(dist(m, "StartRotationRate").map(|d| Module::Typed(TypedModule::MeshRotationRate(d))))
        }
        ("MeshRotationRateOverLife", Kind::Mesh(mesh)) => {
            mesh.has_rotation = true;
            Some(dist(m, "RotRate").map(|by| Module::Typed(TypedModule::RateOverLife { by, scale: flag(m, "bScaleRotRate", false) })))
        }
        ("MeshRotationRateMultiplyLife", Kind::Mesh(mesh)) => {
            mesh.has_rotation = true;
            Some(dist(m, "LifeMultiplier").map(|d| Module::Typed(TypedModule::RateMultiplyLife(d))))
        }
        ("MeshMaterial", Kind::Mesh(mesh)) => {
            mesh.materials = m.fields.objects("MeshMaterials").into_iter().map(|o| o.path.clone()).collect();
            Some(None)
        }
        ("BeamSource", Kind::Beam(beam)) => {
            beam.source = Some(BeamEnd {
                method: text(m, "SourceMethod").to_string(),
                point: dist(m, "Source"),
                absolute: flag(m, "bSourceAbsolute", false),
                tangent: dist(m, "SourceTangent"),
                strength: dist(m, "SourceStrength"),
            });
            Some(None)
        }
        ("BeamTarget", Kind::Beam(beam)) => {
            beam.target = Some(BeamEnd {
                method: text(m, "TargetMethod").to_string(),
                point: dist(m, "Target"),
                absolute: flag(m, "bTargetAbsolute", false),
                tangent: dist(m, "TargetTangent"),
                strength: dist(m, "TargetStrength"),
            });
            Some(None)
        }
        ("BeamNoise", Kind::Beam(beam)) => {
            if flag(m, "bLowFreq_Enabled", false) {
                let f = m.fields.i32("Frequency").unwrap_or(0).max(0) as u32;
                beam.noise = Some(BeamNoise {
                    frequency: f,
                    frequency_low: m.fields.i32("Frequency_LowRange").unwrap_or(0).max(0) as u32,
                    range: dist(m, "NoiseRange"),
                    lock_time: m.fields.f32("NoiseLockTime").unwrap_or(0.0),
                    tessellation: m.fields.i32("NoiseTessellation").unwrap_or(1).max(1) as u32,
                    smooth: flag(m, "bSmooth", false),
                    range_scale: dist(m, "NoiseRangeScale"),
                    scale: dist(m, "NoiseScale"),
                });
            }
            Some(None)
        }
        ("TrailSource", Kind::Trail(trail)) => {
            match text(m, "SourceMethod") {
                "PET2SRCM_Particle" => {
                    trail.source_emitter = m.fields.text("SourceName").filter(|n| *n != "None").map(str::to_string);
                }
                "" | "PET2SRCM_Default" => {}
                other => trail.source_unresolved = Some(other.to_string()),
            }
            Some(None)
        }
        ("TrailTaper", Kind::Trail(trail)) => {
            trail.taper = dist(m, "TaperFactor");
            Some(None)
        }
        // Read as one point per step for each moving source particle (module documentation).
        ("TrailSpawn", Kind::Trail(_)) => Some(None),
        _ => None,
    }
}

/// Lane V4-PSYSTYPES hook target at the end of `EmitterProgram::compile`: a trail fed by another emitter's particles
/// spawns its points from them, not by its own rate or bursts.
pub fn finish(p: &mut EmitterProgram) {
    // An `OrientationAxisLock` module (read into the sprite facing) locks a mesh's X as `AxisLockOption` does.
    if let (Kind::Mesh(m), Facing::Axis { axis, negative }) = (&mut p.types.kind, p.facing)
        && m.orient == MeshOrient::Rotation
    {
        m.orient = MeshOrient::Axis { axis, negative };
        m.lock.get_or_insert((axis, negative));
    }
    if let Kind::Trail(t) = &p.types.kind
        && t.source_emitter.is_some()
    {
        p.rate = None;
        p.bursts.clear();
    }
}

/// Lane V4-PSYSTYPES hook target in the simulator's `spawn` for a typed module.
pub fn spawn_module(m: &TypedModule, q: &mut Particle, et: f32, rng: &mut Rng) {
    match m {
        TypedModule::MeshRotation(d) => {
            let r = d.eval(et, rng);
            for k in 0..3 {
                q.typed.rotation[k] += r[k] * std::f32::consts::TAU;
            }
        }
        TypedModule::MeshRotationRate(d) => {
            let r = d.eval(et, rng);
            for k in 0..3 {
                q.typed.rotation_rate[k] += r[k] * std::f32::consts::TAU;
                q.typed.rotation_rate_base[k] += r[k] * std::f32::consts::TAU;
            }
        }
        TypedModule::RateOverLife { .. } | TypedModule::RateMultiplyLife(_) => update_module(m, q, 0.0),
    }
}

/// Lane V4-PSYSTYPES hook target in the simulator's `update`: the over-life rate modules set the rate from the
/// spawn rate; the mesh turns by it once a step in [`after_system_step`].
pub fn update_module(m: &TypedModule, q: &mut Particle, _dt: f32) {
    let t = q.relative_time.clamp(0.0, 1.0);
    match m {
        TypedModule::MeshRotationRate(_) => {}
        TypedModule::RateOverLife { by, scale } => {
            let v = by.fixed(t);
            for k in 0..3 {
                let base = q.typed.rotation_rate_base[k];
                q.typed.rotation_rate[k] = if *scale { base * v[k] } else { base + v[k] * std::f32::consts::TAU };
            }
        }
        TypedModule::RateMultiplyLife(by) => {
            let v = by.fixed(t);
            for k in 0..3 {
                q.typed.rotation_rate[k] = q.typed.rotation_rate_base[k] * v[k];
            }
        }
        TypedModule::MeshRotation(_) => {}
    }
}

/// Lane V4-PSYSTYPES hook target after the simulator spawns a particle: its id, and a beam's seed (drawn only for
/// typed emitters, so sprite emitters' random streams are as before).
pub fn on_spawn(p: &EmitterProgram, q: &mut Particle, state: &mut InstanceTyped, rng: &mut Rng) {
    q.typed.id = state.next_id;
    state.next_id = state.next_id.wrapping_add(1);
    if p.types.typed() {
        q.typed.seed = (rng.next() * u32::MAX as f32) as u32;
    }
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn scale(a: [f32; 3], s: f32) -> [f32; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn norm(a: [f32; 3]) -> Option<[f32; 3]> {
    let l = dot(a, a).sqrt();
    (l > 1e-6).then(|| scale(a, 1.0 / l))
}
fn length(a: [f32; 3]) -> f32 {
    dot(a, a).sqrt()
}

/// A world point into the component's space (the inverse of `Placement::point` for a rotation and axis scale).
fn to_local(at: &Placement, w: [f32; 3]) -> [f32; 3] {
    let v = at.unrotate(sub(w, at.origin()));
    let s = at.scale();
    [0, 1, 2].map(|i| if s[i] != 0.0 { v[i] / s[i] } else { v[i] })
}

/// Lane V4-PSYSTYPES hook target after a system's emitters stepped `dt` seconds: mesh particles turn; trails fed by another emitter's particles lay
/// their points, and every trail is capped at its point count.
pub fn after_system_step(s: &mut SystemInstance, dt: f32, et_of: impl Fn(&EmitterInstance) -> f32) {
    let at = s.at;
    for k in 0..s.emitters.len() {
        let program = Arc::clone(&s.emitters[k].program);
        // Mesh rotation by its rate, for the part of the step each particle lived.
        if let Kind::Mesh(m) = &program.types.kind
            && m.has_rotation
        {
            for q in &mut s.emitters[k].particles {
                let lived = q.age.min(dt);
                for a in 0..3 {
                    q.typed.rotation[a] += q.typed.rotation_rate[a] * lived;
                }
            }
        }
        let Kind::Trail(trail) = &program.types.kind else { continue };
        if let Some(name) = &trail.source_emitter
            && !s.emitters[k].completed
        {
            let Some(src) = s.emitters.iter().position(|e| &e.program.name == name) else { continue };
            let src_local = s.emitters[src].program.local_space;
            let sources: Vec<(u32, [f32; 3])> = s.emitters[src]
                .particles
                .iter()
                .take(trail.max_trails as usize)
                .map(|q| (q.typed.id, if src_local { at.point(q.location) } else { q.location }))
                .collect();
            let et = et_of(&s.emitters[k]);
            let e = &mut s.emitters[k];
            for (id, world) in sources {
                let moved = e.typed.last_point.get(&id).is_none_or(|last| length(sub(world, *last)) > 1.0);
                if !moved || e.particles.len() >= super::sim::MAX_PARTICLES {
                    continue;
                }
                e.typed.last_point.insert(id, world);
                let mut q = super::sim::spawn(&program, et, 0.0, &at, &mut e.rng);
                q.location = if program.local_space { to_local(&at, world) } else { world };
                q.velocity = [0.0; 3];
                q.base_velocity = [0.0; 3];
                on_spawn(&program, &mut q, &mut e.typed, &mut e.rng);
                q.typed.trail = id.wrapping_add(1);
                e.particles.push(q);
                e.counts.spawned += 1;
            }
            let alive: std::collections::BTreeSet<u32> = s.emitters[src].particles.iter().map(|q| q.typed.id).collect();
            s.emitters[k].typed.last_point.retain(|id, _| alive.contains(id));
        }
        // Cap each trail's points, the oldest dropped.
        let e = &mut s.emitters[k];
        let mut per: BTreeMap<u32, usize> = BTreeMap::new();
        for q in &e.particles {
            *per.entry(q.typed.trail).or_default() += 1;
        }
        if per.values().any(|n| *n > trail.max_points) {
            let mut excess: BTreeMap<u32, usize> = per.iter().map(|(t, n)| (*t, n.saturating_sub(trail.max_points))).collect();
            // Particles are in spawn order: the first of each trail are its oldest.
            e.particles.retain(|q| match excess.get_mut(&q.typed.trail) {
                Some(n) if *n > 0 => {
                    *n -= 1;
                    false
                }
                _ => true,
            });
        }
    }
}

/// What typed emitters drew in a frame.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TypeCounts {
    pub mesh_particles: usize,
    pub mesh_instances: usize,
    pub mesh_triangles: usize,
    /// Mesh particles past [`MAX_MESH_TRIANGLES`].
    pub mesh_over_cap: usize,
    /// Mesh particles whose mesh did not read.
    pub mesh_missing: usize,
    pub beams: usize,
    pub beam_segments: usize,
    /// Beams with an actor, emitter or particle end not resolved (drawn to the default).
    pub beam_unresolved: usize,
    pub beams_branch_as_distance: usize,
    pub beams_over_max: usize,
    pub trails: usize,
    pub trail_points: usize,
    pub trail_segments: usize,
    /// Typed particles with no drawable look.
    pub no_look: usize,
}

impl TypeCounts {
    pub fn line(&self) -> String {
        format!(
            "type data (lane V4-PSYSTYPES): {} mesh particles drawn as {} instances ({} triangles), {} over the triangle \
             cap, {} with no mesh read; {} beams ({} segments, {} with an end not resolved, {} branch beams drawn as \
             distance, {} over MaxBeamCount); {} trails ({} points, {} segments); {} typed particles with no drawable look",
            self.mesh_particles,
            self.mesh_instances,
            self.mesh_triangles,
            self.mesh_over_cap,
            self.mesh_missing,
            self.beams,
            self.beam_segments,
            self.beam_unresolved,
            self.beams_branch_as_distance,
            self.beams_over_max,
            self.trails,
            self.trail_points,
            self.trail_segments,
            self.no_look
        )
    }
}

/// The world axes (X, Y, Z of the mesh) of an Euler rotation in radians (roll about X, then pitch about Y, then yaw
/// about Z; UE3's order as understood).
pub fn euler_axes(r: [f32; 3]) -> [[f32; 3]; 3] {
    let rot = |v: [f32; 3]| {
        let (sr, cr) = r[0].sin_cos();
        let v = [v[0], v[1] * cr - v[2] * sr, v[1] * sr + v[2] * cr];
        let (sp, cp) = r[1].sin_cos();
        let v = [v[0] * cp - v[2] * sp, v[1], v[0] * sp + v[2] * cp];
        let (sy, cy) = r[2].sin_cos();
        [v[0] * cy - v[1] * sy, v[0] * sy + v[1] * cy, v[2]]
    };
    [rot([1.0, 0.0, 0.0]), rot([0.0, 1.0, 0.0]), rot([0.0, 0.0, 1.0])]
}

/// Axes with X along `x` and Z as close to `up` as it can be, then rolled by `roll` radians about X.
fn axes_along(x: [f32; 3], up: [f32; 3], roll: f32) -> [[f32; 3]; 3] {
    let up = if dot(x, up).abs() > 0.999 { [0.0, 1.0, 0.0] } else { up };
    let y = norm(cross(up, x)).unwrap_or([0.0, 1.0, 0.0]);
    let z = cross(x, y);
    let (s, c) = roll.sin_cos();
    [x, add(scale(y, c), scale(z, s)), sub(scale(z, c), scale(y, s))]
}

fn component_axis(at: &Placement, axis: usize, negative: bool) -> [f32; 3] {
    let mut v = [0.0; 3];
    v[axis] = if negative { -1.0 } else { 1.0 };
    norm(at.rotate(v)).unwrap_or(v)
}

/// A mesh particle's world axes (module documentation).
pub fn mesh_axes(m: &MeshType, local: bool, q: &Particle, at: &Placement, centre: [f32; 3], eye: [f32; 3]) -> [[f32; 3]; 3] {
    let rotate_component = |a: [[f32; 3]; 3]| if local { a.map(|v| norm(at.rotate(v)).unwrap_or(v)) } else { a };
    match m.orient {
        MeshOrient::Velocity => {
            let v = if local { at.direction(q.velocity) } else { q.velocity };
            match norm(v) {
                Some(x) => axes_along(x, [0.0, 0.0, 1.0], 0.0),
                None => rotate_component(euler_axes(q.typed.rotation)),
            }
        }
        MeshOrient::Camera(a) => {
            let to_eye = norm(sub(eye, centre)).unwrap_or([1.0, 0.0, 0.0]);
            match (a, m.lock) {
                (MeshAlignment::FaceCameraWithLockedAxis, Some((axis, negative))) => {
                    let z = component_axis(at, axis, negative);
                    let flat = sub(to_eye, scale(z, dot(to_eye, z)));
                    axes_along(norm(flat).unwrap_or(to_eye), z, 0.0)
                }
                _ => axes_along(to_eye, [0.0, 0.0, 1.0], q.rotation),
            }
        }
        MeshOrient::CameraFacing { up, rotate_about } => {
            let to_eye = norm(sub(eye, centre)).unwrap_or([1.0, 0.0, 0.0]);
            match rotate_about {
                Some(axis) => {
                    let z = component_axis(at, axis, false);
                    let flat = sub(to_eye, scale(z, dot(to_eye, z)));
                    axes_along(norm(flat).unwrap_or(to_eye), z, 0.0)
                }
                None => axes_along(to_eye, up, 0.0),
            }
        }
        MeshOrient::Axis { axis, negative } => axes_along(component_axis(at, axis, negative), [0.0, 0.0, 1.0], q.rotation),
        MeshOrient::Rotation => {
            let r = if m.has_rotation { q.typed.rotation } else { [q.rotation, 0.0, 0.0] };
            rotate_component(euler_axes(r))
        }
    }
}

/// The look key of a typed draw of material `path`.
pub fn typed_key(path: &str) -> String {
    format!("{TYPED_KEY}{path}")
}

/// Every material a typed emitter of `programs` may draw, as reader paths (meshes' sections from `meshes`).
pub fn materials_of<'a>(programs: impl IntoIterator<Item = &'a EmitterProgram>, meshes: &BTreeMap<String, Arc<ParticleMesh>>) -> Vec<String> {
    let mut out = Vec::new();
    for p in programs {
        match &p.types.kind {
            Kind::Sprite => {}
            Kind::Mesh(m) => {
                let sections = meshes.get(&m.mesh).map_or(0, |mesh| mesh.sections.len());
                for s in 0..sections {
                    if let Some(path) = section_material(p, m, meshes, s) {
                        out.push(path);
                    }
                }
            }
            Kind::Beam(_) | Kind::Trail(_) => out.extend(p.material.clone()),
        }
    }
    out.sort();
    out.dedup();
    out
}

fn section_material(p: &EmitterProgram, m: &MeshType, meshes: &BTreeMap<String, Arc<ParticleMesh>>, s: usize) -> Option<String> {
    if m.override_material {
        return p.material.clone();
    }
    if let Some(mm) = m.materials.get(s).filter(|x| !x.is_empty()) {
        return Some(mm.clone());
    }
    meshes.get(&m.mesh).and_then(|mesh| mesh.sections.get(s)).map(|(path, _)| path.clone()).filter(|p| p != "None")
}

/// One strip: its points (world), per point width and colour, and the U at each point.
struct Strip {
    points: Vec<[f32; 3]>,
    widths: Vec<f32>,
    colours: Vec<[f32; 4]>,
    us: Vec<f32>,
}

/// Writes a strip as quads (`sheets` copies turned about it; `world_up` sets the width along world Z) into `out`.
fn strip_quads(s: &Strip, eye: [f32; 3], sheets: u32, world_up: bool, out: &mut FrameDraw) -> usize {
    let n = s.points.len();
    if n < 2 {
        return 0;
    }
    let mut quads = 0;
    // Per point: the tangent and the width direction of the first sheet.
    let mut tangents = Vec::with_capacity(n);
    for i in 0..n {
        let a = s.points[i.saturating_sub(1)];
        let b = s.points[(i + 1).min(n - 1)];
        tangents.push(norm(sub(b, a)).unwrap_or([1.0, 0.0, 0.0]));
    }
    for sheet in 0..sheets.max(1) {
        let angle = std::f32::consts::PI * sheet as f32 / sheets.max(1) as f32;
        let sides: Vec<[f32; 3]> = (0..n)
            .map(|i| {
                let t = tangents[i];
                let base = if world_up {
                    let z = [0.0, 0.0, 1.0];
                    norm(sub(z, scale(t, dot(z, t)))).unwrap_or([0.0, 1.0, 0.0])
                } else {
                    norm(cross(t, sub(eye, s.points[i]))).unwrap_or([0.0, 0.0, 1.0])
                };
                let other = cross(t, base);
                let (sn, cs) = angle.sin_cos();
                add(scale(base, cs), scale(other, sn))
            })
            .collect();
        for i in 0..n - 1 {
            let corner = |k: usize, side: f32| {
                let pos = add(s.points[k], scale(sides[k], side * 0.5 * s.widths[k]));
                Vertex { position: pos, uv: [s.us[k], if side > 0.0 { 0.0 } else { 1.0 }], uv_next: [s.us[k], if side > 0.0 { 0.0 } else { 1.0 }], colour: s.colours[k], blend: 0.0 }
            };
            out.vertices.extend([corner(i, 1.0), corner(i + 1, 1.0), corner(i + 1, -1.0), corner(i, -1.0)]);
            quads += 1;
        }
    }
    quads
}

/// Catmull-Rom through `p` with `steps` points between each pair (the last point kept).
fn smooth(p: &[[f32; 3]], steps: u32) -> Vec<[f32; 3]> {
    if p.len() < 3 || steps <= 1 {
        return p.to_vec();
    }
    let mut out = Vec::new();
    for i in 0..p.len() - 1 {
        let p0 = p[i.saturating_sub(1)];
        let (p1, p2) = (p[i], p[i + 1]);
        let p3 = p[(i + 2).min(p.len() - 1)];
        for s in 0..steps {
            let t = s as f32 / steps as f32;
            let (t2, t3) = (t * t, t * t * t);
            out.push([0, 1, 2].map(|k| {
                0.5 * (2.0 * p1[k] + (p2[k] - p0[k]) * t + (2.0 * p0[k] - 5.0 * p1[k] + 4.0 * p2[k] - p3[k]) * t2
                    + (3.0 * p1[k] - p0[k] + 3.0 * p2[k] - p3[k]) * t3)
            }));
        }
    }
    out.push(*p.last().unwrap_or(&[0.0; 3]));
    out
}

fn end_point(end: Option<&BeamEnd>, default: [f32; 3], at: &Placement, rng: &mut Rng, counts_unresolved: &mut bool) -> [f32; 3] {
    match end {
        Some(e) if e.method == "PEB2STM_UserSet" => match &e.point {
            Some(d) => {
                let v = d.eval(0.0, rng);
                if e.absolute { v } else { at.point(v) }
            }
            None => default,
        },
        Some(e) if !e.resolved() => {
            *counts_unresolved = true;
            default
        }
        _ => default,
    }
}

/// A beam particle's points (world), before tapering (module documentation).
fn beam_points(b: &BeamType, q: &Particle, at: &Placement, ends: &BeamEnds, counts: &mut TypeCounts) -> Vec<[f32; 3]> {
    let mut rng = Rng::new(q.typed.seed);
    let mut unresolved = false;
    let origin = at.origin();
    let x = component_axis(at, 0, false);
    let source = end_point(b.source.as_ref(), origin, at, &mut rng, &mut unresolved);
    // Lane V2-VIEWMODEL hook: a source set from outside wins (the template's draw is still taken, so the stream of
    // random values is the same either way).
    let source = ends.source.unwrap_or(source);
    let distance = b.distance.as_ref().map_or(0.0, |d| d.eval1(0.0, &mut rng));
    let along = add(source, scale(x, distance));
    let target = match (ends.target, b.method) {
        // Lane V2-VIEWMODEL hook: a target set from outside wins, whatever the method.
        (Some(t), _) => t,
        (None, method) => match method {
        BeamMethod::Target => match &b.target {
            Some(t) if t.method == "PEB2STM_UserSet" || (t.resolved() && t.point.is_some()) => match &t.point {
                Some(d) => {
                    let v = d.eval(0.0, &mut rng);
                    if t.absolute { v } else { at.point(v) }
                }
                None => along,
            },
            Some(t) if !t.resolved() => {
                unresolved = true;
                along
            }
            _ => along,
        },
        BeamMethod::Branch => {
            counts.beams_branch_as_distance += 1;
            along
        }
        BeamMethod::Distance => along,
        },
    };
    if unresolved {
        counts.beam_unresolved += 1;
    }
    let mut target = target;
    if b.speed > 0.0 {
        let full = length(sub(target, source));
        if full > 0.0 {
            let f = (q.age * b.speed / full).min(1.0);
            target = add(source, scale(sub(target, source), f));
        }
    }
    let dir = sub(target, source);
    let len = length(dir);
    if len <= 1e-3 {
        return Vec::new();
    }
    // The path without noise: a Hermite curve with the end tangents when `InterpolationPoints` > 0, else a line.
    let curve = if b.interpolation_points > 0 {
        let tan = |e: Option<&BeamEnd>, rng: &mut Rng| -> [f32; 3] {
            let t = e.and_then(|e| e.tangent.as_ref()).map_or([1.0, 0.0, 0.0], |d| d.eval(0.0, rng));
            let s = e.and_then(|e| e.strength.as_ref()).map_or(1.0, |d| d.eval1(0.0, rng));
            scale(at.rotate(t), s)
        };
        Some((tan(b.source.as_ref(), &mut rng), tan(b.target.as_ref(), &mut rng)))
    } else {
        None
    };
    let path = |t: f32| -> [f32; 3] {
        match curve {
            Some((t0, t1)) => {
                let (t2, t3) = (t * t, t * t * t);
                let h00 = 2.0 * t3 - 3.0 * t2 + 1.0;
                let h10 = t3 - 2.0 * t2 + t;
                let h01 = -2.0 * t3 + 3.0 * t2;
                let h11 = t3 - t2;
                [0, 1, 2].map(|k| h00 * source[k] + h10 * t0[k] + h01 * target[k] + h11 * t1[k])
            }
            None => add(source, scale(dir, t)),
        }
    };
    if let Some(n) = &b.noise
        && n.frequency > 0
    {
        let epoch = if n.lock_time < 0.0 {
            0
        } else if n.lock_time > 0.0 {
            (q.age / n.lock_time).floor() as u32
        } else {
            (q.age * 1000.0) as u32
        };
        let mut nrng = Rng::new(q.typed.seed ^ epoch.wrapping_mul(0x2C1B_3C6D));
        let freq = if n.frequency_low > 0 && n.frequency_low < n.frequency {
            n.frequency_low + ((n.frequency - n.frequency_low) as f32 * nrng.next()).round() as u32
        } else {
            n.frequency
        };
        let range_scale = n.range_scale.as_ref().map_or(1.0, |d| d.eval1(0.0, &mut nrng));
        let mut pts = vec![source];
        for i in 1..=freq {
            let t = i as f32 / (freq + 1) as f32;
            let r = n.range.as_ref().map_or([0.0; 3], |d| d.eval(t, &mut nrng));
            pts.push(add(path(t), at.rotate(scale(r, range_scale))));
        }
        pts.push(target);
        if n.smooth {
            return smooth(&pts, n.tessellation.max(2));
        }
        if n.tessellation > 1 {
            let mut out = Vec::new();
            for w in pts.windows(2) {
                for s in 0..n.tessellation {
                    let t = s as f32 / n.tessellation as f32;
                    out.push(add(w[0], scale(sub(w[1], w[0]), t)));
                }
            }
            out.push(target);
            return out;
        }
        return pts;
    }
    let steps = b.interpolation_points.max(0) + 1;
    (0..=steps).map(|i| path(i as f32 / steps as f32)).collect()
}

/// Lane V4-PSYSTYPES hook target of `render::build`: draws typed emitter `e` of system `s` into `out` (vertices
/// and ranges, quads; a mesh triangle is a quad whose last corner repeats its third). Returns false for a sprite
/// emitter (the caller draws it).
pub fn build_emitter(e: &EmitterInstance, s: &SystemInstance, looks: &LookSet, eye: [f32; 3], out: &mut FrameDraw) -> bool {
    let p = &e.program;
    let at = s.at;
    let local = p.local_space;
    let to_world = |l: [f32; 3]| if local { at.point(l) } else { l };
    let comp_scale = at.scale();
    match &p.types.kind {
        Kind::Sprite => return false,
        Kind::Mesh(m) => {
            let Some(mesh) = looks.meshes.get(&m.mesh) else {
                out.types.mesh_missing += e.particles.len();
                return true;
            };
            let mut drew_any = false;
            for (si, (_, indices)) in mesh.sections.iter().enumerate() {
                let Some(material) = section_material(p, m, &looks.meshes, si) else { continue };
                let key = typed_key(&material);
                if looks.drawable(Some(key.as_str())).is_none() {
                    continue;
                }
                drew_any = true;
                let first = out.quads();
                let mut placed: Vec<[f32; 3]> = Vec::with_capacity(mesh.positions.len());
                for q in &e.particles {
                    if out.types.mesh_triangles + indices.len() / 3 > MAX_MESH_TRIANGLES {
                        out.types.mesh_over_cap += 1;
                        continue;
                    }
                    let centre = to_world(q.location);
                    let axes = mesh_axes(m, local, q, &at, centre, eye);
                    let size = [0, 1, 2].map(|k| q.size[k] * comp_scale[k]);
                    let place = |v: [f32; 3]| {
                        let mut w = centre;
                        for k in 0..3 {
                            w = add(w, scale(axes[k], v[k] * size[k]));
                        }
                        w
                    };
                    // BL2_MMO fork: each mesh vertex placed once per particle, not once per triangle corner.
                    placed.clear();
                    placed.extend(mesh.positions.iter().map(|&v| place(v)));
                    for tri in indices.chunks_exact(3) {
                        let corner = |i: u32| Vertex {
                            position: placed[i as usize],
                            uv: mesh.uvs[i as usize],
                            uv_next: mesh.uvs[i as usize],
                            colour: q.colour,
                            blend: 0.0,
                        };
                        let (a, b, c) = (corner(tri[0]), corner(tri[1]), corner(tri[2]));
                        out.vertices.extend([a, b, c, c]);
                    }
                    out.types.mesh_triangles += indices.len() / 3;
                    out.types.mesh_instances += 1;
                }
                out.push_range(&key, first);
            }
            if drew_any {
                out.types.mesh_particles += e.particles.len();
            } else {
                out.types.no_look += e.particles.len();
            }
        }
        Kind::Beam(b) => {
            let Some(key) = p.material.as_deref().map(typed_key).filter(|k| looks.drawable(Some(k.as_str())).is_some()) else {
                out.types.no_look += e.particles.len();
                return true;
            };
            let first = out.quads();
            let max = b.max_beams.map_or(usize::MAX, |m| m as usize);
            out.types.beams_over_max += e.particles.len().saturating_sub(max);
            for q in e.particles.iter().take(max) {
                let points = beam_points(b, q, &at, &e.typed.beam_ends, &mut out.types); // Lane V2-VIEWMODEL hook: set ends
                if points.len() < 2 {
                    continue;
                }
                let n = points.len();
                let total: f32 = points.windows(2).map(|w| length(sub(w[1], w[0]))).sum();
                let tiles = if b.texture_tile_distance > 0.0 { total / b.texture_tile_distance } else { b.texture_tile };
                let mut acc = 0.0;
                let mut us = vec![0.0];
                for w in points.windows(2) {
                    acc += length(sub(w[1], w[0]));
                    us.push(if total > 0.0 { acc / total * tiles } else { 0.0 });
                }
                let width = q.size[0] * comp_scale[0];
                let widths = (0..n)
                    .map(|i| {
                        let t = i as f32 / (n - 1) as f32;
                        if b.taper_full {
                            let f = b.taper_factor.as_ref().map_or(1.0, |d| d.fixed(t)[0]);
                            let s = b.taper_scale.as_ref().map_or(1.0, |d| d.fixed(t)[0]);
                            width * f * s
                        } else {
                            width
                        }
                    })
                    .collect();
                let strip = Strip { points, widths, colours: vec![q.colour; n], us };
                let quads = strip_quads(&strip, eye, b.sheets, false, out);
                out.types.beams += 1;
                out.types.beam_segments += quads;
            }
            out.push_range(&key, first);
        }
        Kind::Trail(t) => {
            let Some(key) = p.material.as_deref().map(typed_key).filter(|k| looks.drawable(Some(k.as_str())).is_some()) else {
                out.types.no_look += e.particles.len();
                return true;
            };
            let first = out.quads();
            let mut trails: BTreeMap<u32, Vec<&Particle>> = BTreeMap::new();
            for q in &e.particles {
                trails.entry(q.typed.trail).or_default().push(q);
            }
            for (_, mut pts) in trails {
                // Oldest first.
                pts.sort_by(|a, b| b.age.total_cmp(&a.age).then(a.typed.id.cmp(&b.typed.id)));
                let points: Vec<[f32; 3]> = pts.iter().map(|q| to_world(q.location)).collect();
                let n = points.len();
                out.types.trail_points += n;
                if n < 2 {
                    continue;
                }
                let total: f32 = points.windows(2).map(|w| length(sub(w[1], w[0]))).sum();
                let mut acc = 0.0;
                let mut us = vec![0.0];
                for w in points.windows(2) {
                    acc += length(sub(w[1], w[0]));
                    us.push(if t.tiling_distance > 0.0 {
                        acc / t.tiling_distance
                    } else if total > 0.0 {
                        acc / total * t.texture_tile
                    } else {
                        0.0
                    });
                }
                let widths = pts
                    .iter()
                    .enumerate()
                    .map(|(i, q)| {
                        let f = t.taper.as_ref().map_or(1.0, |d| d.fixed(i as f32 / (n - 1) as f32)[0]);
                        q.size[0] * comp_scale[0] * f
                    })
                    .collect();
                let strip = Strip { points, widths, colours: pts.iter().map(|q| q.colour).collect(), us };
                out.types.trail_segments += strip_quads(&strip, eye, t.sheets, t.world_up, out);
                out.types.trails += 1;
            }
            out.push_range(&key, first);
        }
    }
    true
}

/// Lane V4-PSYSTYPES hook target at the end of `PlacedParticles::read`: reads the typed emitters' meshes (LOD 0,
/// with the static mesh reader) and their materials' looks (under [`TYPED_KEY`] keys, by the sprites' rules) through
/// a package store, object space and scene of their own, all dropped before it returns. It runs before the map's
/// scene loads, so the prop packages a mesh or its material lives in do not add to the scene's peak memory.
pub fn prepare(cooked: &std::path::Path, map: &str, out: &mut super::PlacedParticles) {
    use ow_defs::DefStore;
    let mut defs = match DefStore::open(cooked.to_path_buf(), ow_defs::identity::IdentityPolicy::FirstInScanOrder, ow_core::ParityMode::Off) {
        Ok(d) => d,
        Err(e) => {
            out.meshes_refused.push(format!("typed looks: the store did not open: {e}"));
            return;
        }
    };
    let mut space = ow_object::heap::ObjectSpace::new();
    for (path, (source, reference)) in std::mem::take(&mut out.mesh_sources) {
        let store = defs.code_mut().1;
        let read = store
            .load_path(&source)
            .map_err(|e| e.to_string())
            .and_then(|id| store.resolve(id, reference).map_err(|e| e.to_string()))
            .and_then(|hit| hit.ok_or_else(|| "resolves nowhere".to_string()))
            .and_then(|(id, index)| {
                let pkg = store.get(id);
                let class = ow_assets::particles::tags::class_name(pkg, index);
                if class != "StaticMesh" {
                    return Err(format!("a {class}, not a StaticMesh"));
                }
                let asset = ow_assets::mesh::read_mesh(pkg, index, 4, &ow_package::props::NoArrayTypes).map_err(|e| e.to_string())?;
                ParticleMesh::from_asset(&asset).ok_or_else(|| "no LOD 0 or a section out of range".to_string())
            });
        match read {
            Ok(mesh) => {
                out.meshes.insert(path, Arc::new(mesh));
            }
            Err(e) => out.meshes_refused.push(format!("mesh {path}: {e}")),
        }
    }
    let programs: Vec<EmitterProgram> = out
        .templates
        .values()
        .flat_map(|d| d.emitters.iter().filter_map(|e| EmitterProgram::compile(e, &mut CompileCensus::default()).ok()))
        .collect();
    let mut own = crate::scene::Scene::empty(map, crate::scene::SceneAssets::new(cooked.to_path_buf()));
    let mut list = Vec::new();
    for m in materials_of(programs.iter(), &out.meshes) {
        let read = ow_core::ObjectPath::parse(&m)
            .ok()
            .and_then(|p| defs.find(&mut space, &p).ok().flatten())
            .and_then(|o| own.add_material(&mut defs, &mut space, o).ok());
        list.push((typed_key(&m), read));
    }
    let library = crate::material::MaterialLibrary::read(&mut defs, &mut space, &own);
    let defs_ref: &DefStore = &defs;
    out.looks.choose(&list, &own, &library, &mut |p| crate::material::decode_texture(defs_ref, &own, &library, p));
    // Typed draws never take the sprites' per-quad falloff stand-in; a look that drew only by it (no texture at all)
    // is not drawn on a mesh or strip, where it would fill the whole surface with flat colour.
    for (k, l) in out.looks.looks.iter_mut() {
        if k.starts_with(TYPED_KEY) {
            if l.falloff && l.texture.is_none() && l.opacity.is_none() {
                l.outcome = Err("no texture: the sprites' falloff stand-in does not apply to typed draws".into());
            }
            l.falloff = false;
        }
    }
    out.typed_materials = list.iter().filter(|(_, r)| r.is_none()).count();
    out.looks.meshes = out.meshes.clone();
}

/// Lane V4-PSYSTYPES: the census of the simulated world, one line each: type-data emitters by class over the
/// spawned systems, simulated (and PhysX simulated as their base) and skipped with why.
pub fn world_lines(world: &super::sim::ParticleWorld) -> Vec<String> {
    let mut simulated: BTreeMap<String, usize> = BTreeMap::new();
    let mut skipped: BTreeMap<String, usize> = BTreeMap::new();
    for s in &world.systems {
        for e in &s.emitters {
            if let Some(c) = &e.program.types.class {
                let label = if e.program.types.physx { format!("{c} (as its base, no physics)") } else { c.clone() };
                *simulated.entry(label).or_default() += 1;
            }
        }
        if let Some(c) = world.compiled.get(&s.template) {
            for (_, why) in &c.skipped {
                if let Skip::TypeData(w) = why {
                    *skipped.entry(w.clone()).or_default() += 1;
                }
            }
        }
    }
    vec![format!(
        "particle types spawned: type-data emitters simulated by class {simulated:?}; skipped by reason {skipped:?}"
    )]
}

#[cfg(test)]
mod tests;
