//! Owner: lane V4-PSYSSIM (BL2_MMO fork, visual parity plan). Particles in the host: the map's placed `Emitter`
//! actors read and their systems spawned at load ([`PlacedParticles`]), simulated on the CPU ([`sim`]) and drawn as
//! sprites after the scene's blended meshes ([`render`]), for captures and play.
//!
//! AI-assisted (Claude Code). Decision: `docs/decisions/2026-12/*-particle-simulation-and-sprites*`. The
//! templates are read by lane V4-PSYSREAD's reader (`ow_assets::particles`) through a package store of this module's
//! own, dropped once the templates are read. **All of it is UNVERIFIED against the running game** ("the host drew
//! this"; no bl-sdk live read and no REA were available, neither being installed here).
//!
//! **What is spawned** ([`PlacedParticles::read`], [`PlacedParticles::spawn`]): every `ParticleSystemComponent`
//! under a level's `TheWorld.PersistentLevel` (the levels of the map, breadth first, as the reader's census walks
//! them), with its effective `Template`. Its world transform is the component's `Translation`, `Rotation`, `Scale`
//! and `Scale3D` under its owner actor's `Location`, `Rotation`, `DrawScale` and `DrawScale3D`
//! (`ow_assets::placement::component_to_world`, the static meshes' rule). A component is not spawned when its
//! `bAutoActivate` is false (UE3's class default true is assumed when absent, UNVERIFIED), when its `HiddenGame` or
//! its owner's `bHidden` is set (after the load pass's Toggle Hidden actions, lane V2-MOVERS), or when its level is
//! hidden at start (lane V2-STREAMING); each is counted. Lane V4-MAPFX: the start state is no longer `bAutoActivate`
//! alone but [`placed::Activation::classify`] (the load pass's `SeqAct_Toggle` actions over it), and the census counts
//! every component by its activation source.
//!
//! **Clocks**: a capture view starts every system from its spawn state, warms up [`WARMUP_SECONDS`] in steps of
//! `capture::FRAME_SECONDS`, then steps one `FRAME_SECONDS` per frame, with the seeded random stream, so captures stay
//! deterministic. Play warms up the same way at load, then steps by each frame's interval (at most
//! [`PLAY_MAX_STEP`]).
//!
//! **Materials** ([`PlacedParticles::choose_looks`]): each simulated emitter's LOD 0 `Material`, read into a scene of
//! its own with a material library over it (the map's library and census stay as they were), its look picked by
//! [`render`]'s rules.
//!
//! **Entry points for the lanes after this one**: [`sim::ParticleWorld::spawn`] (a template and a world transform),
//! [`ParticleLayer::world`] for the live systems, and [`render::LookSet::choose`] for the looks of new materials.
//! Mesh, beam and trail type data are compiled, simulated and drawn by lane V4-PSYSTYPES ([`types`]).

pub mod combat; // Lane V4-COMBATFX: combat effects from the definitions
pub mod placed; // Lane V4-MAPFX: what turns the placed emitters on and off
pub mod render;
pub mod sim;
pub mod types; // Lane V4-PSYSTYPES: mesh, beam and trail emitters

#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

use ow_assets::particles::{ParticleSystemDef, Resolver, Value, census, read_system, tags::class_name};
use ow_assets::placement::{Affine, Placement, component_to_world};
use ow_core::units::Rotator;
use ow_defs::DefStore;
use ow_object::heap::ObjectSpace;

use crate::scene::Scene;
use render::{FrameCounts, LookSet, ParticleGpu};
use sim::{CompileCensus, ParticleWorld};

/// Seconds a capture view simulates before its first frame: longer than the longest LOD 0 lifetime of Sanctuary's
/// spawned emitters (5 s), so looping smoke and steam reach their steady state, and long enough that the one-shot
/// emitters (finite `EmitterLoops`) that fire at load have finished, as they have for a player who arrives later.
pub const WARMUP_SECONDS: f64 = 8.0;

/// The longest step play gives the simulation, seconds: a longer frame (a stall, a breakpoint) is simulated as this
/// much (a host limit, not the game's).
pub const PLAY_MAX_STEP: f32 = 0.1;

/// The seed of every placed system's random stream.
pub const SEED: u32 = 0x5EED_0B12;

/// One placed component, read.
#[derive(Debug, Clone)]
pub struct PlacedSystem {
    /// The owner actor's path in its level's file.
    pub actor: String,
    /// The level's package name.
    pub level: String,
    pub template: String,
    pub affine: Affine,
    pub auto_activate: bool,
    /// `HiddenGame` on the component.
    pub hidden_game: bool,
    /// `bHidden` on the owner, as serialized.
    pub owner_hidden: bool,
}

/// The placed particle components of a map and their templates.
#[derive(Default)]
pub struct PlacedParticles {
    pub levels: Vec<String>,
    pub placed: Vec<PlacedSystem>,
    /// Components not read, with why.
    pub refused: Vec<String>,
    pub templates: BTreeMap<String, Arc<ParticleSystemDef>>,
    /// Emitter materials: the reader's path to the scene's material path (`None`: not read into the scene).
    pub materials: BTreeMap<String, Option<String>>,
    pub looks: LookSet,
    /// Lane V4-PSYSTYPES hook: mesh emitters' meshes, read by `types::prepare` (by the reader's path), and the meshes
    /// that did not read, with why.
    pub meshes: BTreeMap<String, Arc<types::ParticleMesh>>,
    pub meshes_refused: Vec<String>,
    /// Each mesh reference: the file of the package that names it, and the reference there.
    pub mesh_sources: BTreeMap<String, (std::path::PathBuf, i32)>,
    /// Typed materials not found in the store.
    pub typed_materials: usize,
}

fn vector(v: Option<&Value>) -> Option<[f32; 3]> {
    v?.as_vector()
}

fn rotator(v: Option<&Value>) -> Option<Rotator> {
    let f = v?.as_fields()?;
    Some(Rotator::new(f.i32("Pitch").unwrap_or(0), f.i32("Yaw").unwrap_or(0), f.i32("Roll").unwrap_or(0)))
}

impl PlacedParticles {
    /// Reads `map`'s placed particle components and their templates through a store of `cooked` of its own, dropped
    /// before it returns. Call before the scene's store is opened, so the two stores' memory does not add up.
    pub fn read(cooked: &Path, map: &str) -> PlacedParticles {
        let mut out = PlacedParticles::default();
        let mut store = match ow_package::PackageStore::open(cooked.to_path_buf()) {
            Ok(s) => s,
            Err(e) => {
                out.refused.push(format!("the package store did not open: {e}"));
                return out;
            }
        };
        let mut r = Resolver::new(&mut store);
        let (levels, missing) = census::levels(&mut r, map);
        for (name, why) in missing {
            out.refused.push(format!("level {name} not loaded: {why}"));
        }
        let mut wanted: BTreeMap<(ow_package::PackageId, i32), String> = BTreeMap::new();
        let mut pending: Vec<(PlacedSystem, (ow_package::PackageId, i32))> = Vec::new();
        for (level, id) in &levels {
            out.levels.push(level.clone());
            let pkg = r.store.shared(*id);
            for index in 1..=pkg.exports.len() as i32 {
                if !class_name(&pkg, index).ends_with("ParticleSystemComponent") {
                    continue;
                }
                let path = pkg.path_of(index).unwrap_or_default();
                if !path.starts_with("TheWorld.PersistentLevel.") {
                    continue;
                }
                let outer = pkg.object(index).map(|o| o.outer).unwrap_or(0);
                let comp = match r.effective(*id, index) {
                    Ok(f) => f,
                    Err(e) => {
                        out.refused.push(format!("{level}: {path}: {e}"));
                        continue;
                    }
                };
                let actor = if outer > 0 { r.effective(*id, outer).ok() } else { None };
                let Some(Value::Object(Some(t))) = comp.get("Template").cloned() else {
                    out.refused.push(format!("{level}: {path}: no template"));
                    continue;
                };
                let Some(hit) = r.resolve(&t) else {
                    out.refused.push(format!("{level}: {path}: template {} resolves nowhere", t.path));
                    continue;
                };
                let component_pose = Placement::new(
                    vector(comp.get("Translation")).unwrap_or([0.0; 3]),
                    rotator(comp.get("Rotation")).unwrap_or_default(),
                    comp.f32("Scale").unwrap_or(1.0),
                    vector(comp.get("Scale3D")).unwrap_or([1.0; 3]),
                );
                let actor_pose = actor.as_ref().map_or_else(Placement::default, |a| {
                    Placement::new(
                        vector(a.get("Location")).unwrap_or([0.0; 3]),
                        rotator(a.get("Rotation")).unwrap_or_default(),
                        a.f32("DrawScale").unwrap_or(1.0),
                        vector(a.get("DrawScale3D")).unwrap_or([1.0; 3]),
                    )
                });
                let Some(affine) = component_to_world(&component_pose, &actor_pose) else {
                    out.refused.push(format!("{level}: {path}: transform refused (not finite)"));
                    continue;
                };
                let actor_path = if outer > 0 { pkg.path_of(outer).unwrap_or_default() } else { path.clone() };
                let placed = PlacedSystem {
                    actor: actor_path,
                    level: level.clone(),
                    template: String::new(),
                    affine,
                    auto_activate: comp.bool("bAutoActivate").unwrap_or(true),
                    hidden_game: comp.bool("HiddenGame").unwrap_or(false),
                    owner_hidden: actor.as_ref().and_then(|a| a.bool("bHidden")).unwrap_or(false),
                };
                pending.push((placed, hit));
                wanted.entry(hit).or_default();
            }
        }
        for (key, slot) in wanted.iter_mut() {
            match read_system(&mut r, key.0, key.1) {
                Ok(def) => {
                    *slot = def.path.clone();
                    out.templates.entry(def.path.clone()).or_insert_with(|| Arc::new(def));
                }
                Err(e) => out.refused.push(format!("template {}: {e}", r.store.shared(key.0).path_of(key.1).unwrap_or_default())),
            }
        }
        for (mut placed, hit) in pending {
            match wanted.get(&hit).filter(|p| !p.is_empty()) {
                Some(t) => {
                    placed.template = t.clone();
                    out.placed.push(placed);
                }
                None => out.refused.push(format!("{}: its template did not read", placed.actor)),
            }
        }
        // Lane V4-PSYSTYPES hook: the meshes of the templates' mesh emitters (LOD 0), with the static mesh reader.
        let mut mesh_refs = BTreeMap::new();
        for def in out.templates.values() {
            for e in &def.emitters {
                let Some(td) = e.lods.first().and_then(|l| l.type_data.as_ref()) else { continue };
                if td.short_class().starts_with("TypeDataMesh")
                    && let Some(m) = td.fields.object("Mesh")
                {
                    mesh_refs.entry(m.path.clone()).or_insert_with(|| m.clone());
                }
            }
        }
        // Only where they are named: read later through the scene's store (`choose_looks`), so this store does not
        // load the meshes' packages.
        for (path, m) in mesh_refs {
            let source = r.store.shared(m.package).source.clone();
            out.mesh_sources.insert(path, (source, m.index));
        }
        drop(r);
        drop(store);
        // Lane V4-PSYSTYPES hook: the typed emitters' meshes and looks, in a store of their own dropped before the
        // map's scene opens (`types::prepare`).
        types::prepare(cooked, map, &mut out);
        out
    }

    /// Picks every simulated emitter's material look ([`render::LookSet::choose`]): the materials are read into a
    /// scene of their own (`Scene::add_material`, through the map scene's `defs` and `space`) with a material library
    /// over it, so the map's library, plan and census are not changed by them; both are dropped after. Call after the
    /// map's scene is loaded, while its store is alive.
    pub fn choose_looks(&mut self, defs: &mut DefStore, space: &mut ObjectSpace, scene: &Scene) {
        // Only the emitters that can draw: those of a template some placed component names, that compile. Lane
        // V4-MAPFX hook: every placed component's, not only the auto-activated ones' (Kismet turns the others on at
        // load or in play, `placed`).
        let mut materials = BTreeSet::new();
        let active: BTreeSet<&str> = self.placed.iter().map(|p| p.template.as_str()).collect();
        for def in self.templates.values().filter(|d| active.contains(d.path.as_str())) {
            for e in &def.emitters {
                let Ok(program) = sim::EmitterProgram::compile(e, &mut CompileCensus::default()) else {
                    continue;
                };
                // Lane V4-PSYSTYPES hook: typed emitters' looks were read by `types::prepare`.
                if program.types.typed() {
                    continue;
                }
                // Lane V4-MAPFX hook: the SubUV grid an emitter draws its material with (`placed::pick_unnamed`).
                if let Some(m) = &program.material {
                    self.looks.grids.entry(m.clone()).or_insert((program.sub_images[0], program.sub_images[1]));
                }
                if let Some(m) = e.lods.first().and_then(|l| l.required.as_ref()).and_then(|m| m.fields.object("Material")) {
                    materials.insert(m.path.clone());
                }
            }
        }
        let mut own = Scene::empty(&scene.map, scene.assets.clone());
        for m in materials {
            let read = ow_core::ObjectPath::parse(&m)
                .ok()
                .and_then(|p| defs.find(space, &p).ok().flatten())
                .and_then(|o| own.add_material(defs, space, o).ok());
            self.materials.insert(m, read);
        }
        let library = crate::material::MaterialLibrary::read(defs, space, &own);
        let list: Vec<(String, Option<String>)> = self.materials.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        let defs: &DefStore = defs;
        self.looks.choose(&list, &own, &library, &mut |p| crate::material::decode_texture(defs, &own, &library, p));
        // `OW_PARTICLE_TEXTURES=DIR`: each decoded look texture's first mip as a PNG, for inspection (game-derived:
        // keep DIR under an ignored folder such as `local/`).
        if let Some(dir) = std::env::var_os("OW_PARTICLE_TEXTURES") {
            for t in &self.looks.decoded {
                if let Some(m) = t.mips.iter().find(|m| m.width > 0)
                    && let Ok(png) = ow_assets::png::encode(m.width, m.height, &m.rgba)
                {
                    let _ = std::fs::write(Path::new(&dir).join(format!("{}.png", t.path)), png);
                }
            }
        }
    }

    /// Spawns every placed system that starts active and shown (module documentation) into a layer, with the census.
    pub fn spawn(self, start: Option<&crate::draw::movers::StartVisibility>, scene: &Scene) -> ParticleLayer {
        let mut world = ParticleWorld::new(SEED);
        let mut outcomes: BTreeMap<&'static str, usize> = BTreeMap::new();
        let mut spawned_templates = BTreeSet::new();
        // Lane V4-MAPFX hook: the start state and its source (`placed`), and the emitters play can turn on and off.
        let none = placed::Activation::default();
        let activation = start.map_or(&none, |s| &s.particle_activation);
        let mut sources: BTreeMap<(String, &'static str), usize> = BTreeMap::new();
        let mut play = placed::PlayActivation::default();
        let details = std::env::var_os("OW_PARTICLE_DETAILS").is_some();
        let mut detail_lines = Vec::new();
        for p in &self.placed {
            let level = scene.levels.iter().position(|l| l.name.eq_ignore_ascii_case(&p.level)).map(|i| i as u32);
            let level_hidden = level.zip(start).is_some_and(|(l, s)| s.hidden_levels.contains_key(&l));
            let toggles = level.zip(start).and_then(|(l, s)| s.toggled.get(&(l, p.actor.clone())));
            let owner_hidden = crate::draw::movers::apply_toggles(p.owner_hidden, toggles.map_or(&[][..], |t| t.as_slice()));
            let (active, source) = activation.classify(level, &p.actor, p.auto_activate);
            let state = if active { "on at start" } else { "off at start" };
            *sources.entry((source.label(), state)).or_default() += 1;
            if details {
                let actions = level.and_then(|l| activation.at_load.get(&(l, p.actor.clone())));
                detail_lines.push(format!(
                    "particles placed {} {} ({}): bAutoActivate {}, {state}, {}, load actions {:?}",
                    p.level,
                    p.actor,
                    p.template,
                    p.auto_activate,
                    source.label(),
                    actions
                ));
            }
            if let Some(def) = self.templates.get(&p.template) {
                let level_name = scene.levels.get(level.unwrap_or(u32::MAX) as usize).map_or(p.level.as_str(), |l| l.name.as_str());
                play.add(
                    format!("{level_name}.{}", p.actor),
                    placed::PlayEntry { template: Arc::clone(def), affine: p.affine, label: p.actor.clone(), system: None, active: false },
                );
            }
            let why = if !active {
                Some(if p.auto_activate { "turned off at load" } else { "not activated at start" })
            } else if p.hidden_game {
                Some("component HiddenGame")
            } else if owner_hidden {
                Some("owner hidden at start")
            } else if level_hidden {
                Some("level hidden at start")
            } else {
                None
            };
            if let Some(why) = why {
                *outcomes.entry(why).or_default() += 1;
                continue;
            }
            let Some(def) = self.templates.get(&p.template) else { continue };
            let index = world.spawn(def, p.affine, &p.actor);
            let level_name = scene.levels.get(level.unwrap_or(u32::MAX) as usize).map_or(p.level.as_str(), |l| l.name.as_str());
            if let Some(e) = play.entries.get_mut(&format!("{level_name}.{}", p.actor)).and_then(|v| v.last_mut()) {
                e.system = Some(index);
                e.active = true;
            }
            spawned_templates.insert(p.template.clone());
            *outcomes.entry("spawned").or_default() += 1;
        }
        let mut lines = Vec::new();
        lines.push(format!(
            "particles read: {} levels, {} placed components, {} not read, {} distinct templates; by outcome {:?}",
            self.levels.len(),
            self.placed.len(),
            self.refused.len(),
            self.templates.len(),
            outcomes
        ));
        // Lane V4-MAPFX hook: placed components by activation source and start state.
        for ((source, state), n) in &sources {
            lines.push(format!("particles activation: {n} {state}: {source}"));
        }
        for r in self.refused.iter().take(10) {
            lines.push(format!("particles refused: {r}"));
        }
        // Emitters simulated and skipped, over the spawned instances; module classes over the distinct templates.
        let mut skipped: BTreeMap<String, usize> = BTreeMap::new();
        for s in &world.systems {
            if let Some(c) = world.compiled.get(&s.template) {
                for (_, why) in &c.skipped {
                    *skipped.entry(why.label()).or_default() += 1;
                }
            }
        }
        let mut modules = CompileCensus::default();
        let mut longest = 0.0f32;
        for t in &spawned_templates {
            if let Some(c) = world.compiled.get(t) {
                modules.add(&c.census);
                for p in &c.programs {
                    for m in &p.modules {
                        if let sim::Module::Lifetime(d) = m {
                            longest = longest.max(d.fixed(0.0)[0].max(d.0.eval(0.0, [1.0; 3]).map_or(0.0, |v| v[0])));
                        }
                    }
                }
            }
        }
        lines.push(format!(
            "particles spawned: {} systems ({} distinct templates), {} emitters simulated, emitters skipped by reason {:?}",
            world.systems.len(),
            spawned_templates.len(),
            world.emitters(),
            skipped
        ));
        let fmt = |m: &BTreeMap<String, usize>| {
            let mut v: Vec<(&String, &usize)> = m.iter().collect();
            v.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
            v.iter().map(|(k, n)| format!("{k} {n}")).collect::<Vec<_>>().join(", ")
        };
        lines.push(format!(
            "particles module classes implemented (LOD 0 of the spawned templates' simulated emitters): {}",
            fmt(&modules.implemented)
        ));
        lines.push(format!("particles module classes skipped: {}", fmt(&modules.skipped)));
        // Lane V4-PSYSTYPES hook: the type-data census over the placed and the spawned templates, and the meshes.
        let mut placed_counts: BTreeMap<&str, usize> = BTreeMap::new();
        for p in &self.placed {
            *placed_counts.entry(p.template.as_str()).or_default() += 1;
        }
        let mut spawned_counts: BTreeMap<&str, usize> = BTreeMap::new();
        for s in &world.systems {
            *spawned_counts.entry(s.template.as_str()).or_default() += 1;
        }
        let with = |counts: &BTreeMap<&str, usize>| -> Vec<(&ParticleSystemDef, usize)> {
            counts.iter().filter_map(|(t, n)| self.templates.get(*t).map(|d| (d.as_ref(), *n))).collect()
        };
        lines.extend(types::census::lines("placed", with(&placed_counts)));
        lines.extend(types::census::lines("spawned", with(&spawned_counts)));
        lines.extend(types::world_lines(&world));
        lines.push(format!(
            "particle types meshes: {} read ({} triangles at LOD 0 in all), {} refused; {} typed materials not found",
            self.meshes.len(),
            self.meshes.values().map(|m| m.triangles()).sum::<usize>(),
            self.meshes_refused.len(),
            self.typed_materials
        ));
        for r in self.meshes_refused.iter().take(10) {
            lines.push(format!("particle types refused: {r}"));
        }
        lines.push(format!(
            "particles modules: {} disabled; required-module burst lists superseded by the spawn module's {}, used {}; \
             implemented properties with no value: {:?}; longest LOD 0 lifetime {longest} s, warm-up {WARMUP_SECONDS} s",
            modules.disabled, modules.required_bursts_superseded, modules.required_bursts_used, modules.empty_distributions
        ));
        lines.push(format!(
            "particles looks: {} materials, {} not read into the scene, {} textures decoded, {} failed; {:?}",
            self.materials.len(),
            self.materials.values().filter(|v| v.is_none()).count(),
            self.looks.decoded.len(),
            self.looks.textures_failed,
            self.looks.census()
        ));
        if std::env::var_os("OW_PARTICLE_DETAILS").is_some() {
            for (m, l) in &self.looks.looks {
                let name = |i: Option<usize>| i.and_then(|i| self.looks.decoded.get(i)).map(|t| t.path.clone());
                lines.push(format!(
                    "particles look {m}: {:?} {:?} colour {:?} texture {:?} opacity {:?} alpha {:?}",
                    l.mode,
                    l.outcome,
                    l.colour,
                    name(l.texture),
                    name(l.opacity),
                    l.alpha
                ));
            }
            lines.append(&mut detail_lines);
            for s in &world.systems {
                lines.push(format!("particles system {} at {:?}: {}", s.template, s.at.origin(), s.label));
            }
        }
        ParticleLayer { world, looks: self.looks, gpu: None, last: FrameCounts::default(), census: lines, play }
    }
}

/// The live particles of a scene and their GPU side, owned by the scene renderer (`SceneRenderer::particles`).
pub struct ParticleLayer {
    pub world: ParticleWorld,
    pub looks: LookSet,
    gpu: Option<ParticleGpu>,
    /// What the last frame drew.
    pub last: FrameCounts,
    /// The load census, one line each.
    pub census: Vec<String>,
    /// Lane V4-MAPFX hook: the placed emitters play turns on and off (`placed`).
    pub play: placed::PlayActivation,
}

impl ParticleLayer {
    /// Lane V4-MAPFX hook: follows the world's emitter flags (`placed::PlayActivation::hear`).
    pub fn hear_world(&mut self, flags: &[(String, bool)]) {
        self.play.hear(flags, &mut self.world);
    }

    /// Uploads the looks' textures and builds the pipelines.
    pub fn attach(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        self.gpu = Some(ParticleGpu::new(device, queue, &mut self.looks));
    }

    /// Builds and draws this frame's sprites (`SceneRenderer::encode_with` calls it after the blended meshes).
    #[allow(clippy::too_many_arguments)]
    pub fn encode(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        depth: &wgpu::TextureView,
        view_proj: &crate::frame::Mat4,
        eye: [f32; 3],
    ) {
        let Some(gpu) = &mut self.gpu else { return };
        let (vertices, ranges, counts) = {
            let _p = crate::profile::scope("particles draw: build vertices"); // BL2_MMO fork: profiler
            render::build(&self.world, &self.looks, view_proj, eye)
        };
        self.last = counts;
        let _p = crate::profile::scope("particles draw: upload and encode"); // BL2_MMO fork: profiler
        gpu.encode(device, queue, encoder, target, depth, view_proj, &vertices, &ranges);
    }

    /// One line of what the last frame drew.
    pub fn frame_line(&self) -> String {
        let c = &self.last;
        let finished = self.world.systems.iter().flat_map(|s| &s.emitters).filter(|e| e.finished()).count();
        format!(
            "{} particles alive, {} drawn; {} systems drawn, {} beyond their MaxDrawDistance; {} particles of emitters \
             with no drawable look, {} over MaxDrawCount; {} emitters finished (finite loops); placed emitters turned \
             on {} and off {} by the world (lane V4-MAPFX); {}",
            c.particles_alive,
            c.particles_drawn,
            c.systems_drawn,
            c.systems_culled,
            c.particles_no_look,
            c.particles_over_max_draw,
            finished,
            self.play.turned_on,
            self.play.turned_off,
            c.types.line() // Lane V4-PSYSTYPES hook
        )
    }
}
