//! Owner: lane R11-SKELPROPS (BL2_MMO fork, visual parity plan). The skeletal meshes a map's levels place as props:
//! every placed actor whose class derives from `Engine.SkeletalMeshActor` (`SkeletalMeshActorMAT`, Willow's
//! subclasses), drawn through the pawn layer ([`crate::anim::pawns`]) and given collision from its component's
//! `PhysicsAsset` bodies. Before this lane the fork drew none of them, so Sanctuary's plaza shaft was empty.
//!
//! AI-assisted (Claude Code). Decision: `docs/decisions/2026-12/2026-12-10-06-placed-skeletalmeshactors-drawn-through-the-pawn-layer-with.md`.
//!
//! **Which actors.** As [`crate::anim::pawns::placed`] selects pawns: every export of each scene level whose path in
//! its file is `TheWorld.PersistentLevel.<name>` and whose class derives from [`SKELETAL_MESH_ACTOR`], in level then
//! export order. Its mesh component is the actor's `SkeletalMeshComponent` property (class defaults through the
//! store).
//!
//! **Transform.** The actor's `Location`, `Rotation`, `DrawScale` and `DrawScale3D`, then the component's
//! `Translation`, `Rotation`, `Scale` and `Scale3D`, by `crate::frame::component_to_world`: the composition checked
//! against the running engine for static mesh components. That a skeletal component composes the same way is
//! UNVERIFIED.
//!
//! **Look and pose.** The pawn layer's: LOD 0 from the package, the mesh's materials overridden by the component's
//! `Materials`, the AnimTree with the component's `AnimSets` where both read, else the bind pose with the reason.
//! A `SkeletalMeshActorMAT`'s Matinee animation drives its tree's slot nodes in the game; the Matinee track is not
//! read here, so such an actor shows its tree's default (counted, UNVERIFIED as what the game shows at rest).
//!
//! **Hidden.** An actor with `bHidden` true, or whose component has `HiddenGame` true, is not drawn (counted); UE3
//! keeps a hidden actor's collision, so its bodies are still placed (public UE3 behaviour, UNVERIFIED for BL2).
//!
//! **Collision.** Where the component's `CollideActors` and `BlockActors` are both true (class defaults through the
//! store, the rule `ow_assets::movement::level` applies to static mesh components; the actor's own flags are counted,
//! not applied, as there), each body of the component's `PhysicsAsset` (its `BodySetup` array of `RB_BodySetup`) is
//! read with `ow_assets::collision::read_body_setup`, and each hull is placed by the bind-pose model matrix of the
//! bone the body names (`BoneName`) and then the mesh's world transform. The hulls being in bone space, in uu, is
//! public UE3 behaviour, UNVERIFIED for BL2; posed bones do not move the hulls (the bind pose is used). Each hull
//! becomes a [`Brush`] that blocks every trace, added to the level's collision world ([`with_brushes`]).

use ow_assets::movement::collide::{BLOCKS_ALL, Brush, CollisionWorld};
use ow_core::units::Rotator;
use ow_core::{DetMap, ObjectPath, OrderedMap};
use ow_defs::DefStore;
use ow_object::heap::{ObjectSpace, Origin};
use ow_object::ids::ObjRef;
use ow_object::value::Value;

use crate::anim::pawns::{self, Pawn};
use crate::frame::{Affine, Placement};
use crate::scene::{self, Scene};

/// The actor class whose subclasses this module places.
pub const SKELETAL_MESH_ACTOR: &str = "Engine.SkeletalMeshActor";
/// The component class the census looks for on other actors.
pub const SKELETAL_MESH_COMPONENT: &str = "Engine.SkeletalMeshComponent";

const LEVEL_PREFIX: &str = "TheWorld.PersistentLevel.";

/// One placed skeletal mesh actor, as the packages place it.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedProp {
    /// `<level file>.<path in the file>`.
    pub path: String,
    pub class: String,
    pub actor: ObjRef,
    /// The actor's `SkeletalMeshComponent`.
    pub component: ObjRef,
    /// The actor's placement (draw scale included).
    pub placement: Placement,
    /// `bHidden` on the actor, or `HiddenGame` on its component.
    pub hidden: bool,
}

/// What the census and the load counted.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Census {
    /// Placed skeletal mesh actors, by class.
    pub placed: OrderedMap<String, usize>,
    /// Actors drawn, and those not drawn by reason.
    pub drawn: usize,
    pub skipped: DetMap<String, usize>,
    /// Drawn actors posed by their AnimTree, and in the bind pose.
    pub animated: usize,
    pub bind_pose: usize,
    /// Meshes and materials used by the drawn actors (distinct paths, with counts).
    pub meshes: OrderedMap<String, usize>,
    pub materials: OrderedMap<String, usize>,
    pub anim_sets: OrderedMap<String, usize>,
    pub trees: OrderedMap<String, usize>,
    /// Skeletal mesh components on other placed actors, by owner class, split by who draws them.
    pub on_pawns: OrderedMap<String, usize>,
    pub on_others: OrderedMap<String, usize>,
    /// Collision: actors whose component blocks, actors that do not, bodies read and refused, hulls and brushes.
    pub blocking: usize,
    pub not_blocking: usize,
    pub actor_flags_off: usize,
    pub without_physics_asset: usize,
    pub bodies: usize,
    pub bodies_refused: DetMap<String, usize>,
    pub brushes: usize,
    pub brushes_refused: DetMap<String, usize>,
    /// The box around every placed brush, uu (world space).
    pub brush_box: Option<([f64; 3], [f64; 3])>,
}

fn bump<K: Ord + Clone>(map: &mut DetMap<K, usize>, key: K) {
    *map.entry(key).or_insert(0) += 1;
}

fn count(map: &mut OrderedMap<String, usize>, key: &str) {
    let n = map.get(key).copied().unwrap_or(0);
    map.insert(key.to_string(), n + 1);
}

fn short(path: &str) -> &str {
    path.rsplit('.').next().unwrap_or(path)
}

/// The class path of export `index` of `pkg` (an import's path, or `<package>.<path>` for an export).
fn class_of(pkg: &ow_package::package::Package, class: i32) -> Option<String> {
    match class {
        c if c < 0 => pkg.path_of(c).ok(),
        c if c > 0 => Some(format!("{}.{}", pkg.name, pkg.path_of(c).ok()?)),
        _ => None,
    }
}

/// Property `name` of `o` as an object, loaded; `Ok(None)` for a null reference or no such property.
fn object(defs: &mut DefStore, space: &mut ObjectSpace, o: ObjRef, name: &str) -> Result<Option<ObjRef>, String> {
    match scene::read(space, o, name)? {
        Some(Value::Object(Some(r))) => {
            let r = *r;
            defs.ensure_loaded(space, r).map_err(|e| format!("{name}: {e}"))?;
            Ok(Some(r))
        }
        Some(Value::Object(None)) | None => Ok(None),
        Some(v) => Err(format!("{name} is a {}, not an object", v.kind_name())),
    }
}

fn flag(space: &ObjectSpace, o: ObjRef, name: &str) -> Option<bool> {
    scene::read_bool(space, o, name).ok()
}

/// Whether class `class` derives from `parent` (cached in `memo`).
fn derives(
    defs: &mut DefStore,
    space: &mut ObjectSpace,
    memo: &mut DetMap<String, bool>,
    class: &str,
    parent: ow_object::ids::ClassId,
) -> bool {
    if let Some(&b) = memo.get(class) {
        return b;
    }
    let b = defs.class_id(space, class).is_ok_and(|c| space.classes.is_child_of(c, parent));
    memo.insert(class.to_string(), b);
    b
}

/// The placed skeletal mesh actors of `scene`'s levels (module notes), those that could not be read (path and
/// reason), and the census of skeletal mesh components on other placed actors (into `census`).
pub fn find(defs: &mut DefStore, space: &mut ObjectSpace, scene: &Scene, census: &mut Census) -> (Vec<PlacedProp>, Vec<String>) {
    let mut out = Vec::new();
    let mut refused = Vec::new();
    let Ok(actor_class) = defs.class_id(space, SKELETAL_MESH_ACTOR) else {
        refused.push(format!("{SKELETAL_MESH_ACTOR} has no layout"));
        return (out, refused);
    };
    let component_class = defs.class_id(space, SKELETAL_MESH_COMPONENT).ok();
    let pawn_class = defs.class_id(space, crate::world::PAWN_CLASS).ok();
    let mut is_actor: DetMap<String, bool> = DetMap::new();
    let mut is_component: DetMap<String, bool> = DetMap::new();
    let mut is_pawn: DetMap<String, bool> = DetMap::new();
    for level in &scene.levels {
        // (path, class, is a direct actor of the level) for every export under the level; the owner's class for
        // components.
        let (actors, components): (Vec<(String, String)>, Vec<(String, String)>) = {
            let pkg = defs.packages().get(level.package);
            let mut actors = Vec::new();
            let mut components = Vec::new();
            let mut classes: DetMap<String, String> = DetMap::new();
            for i in 1..=i32::try_from(pkg.exports.len()).unwrap_or(0) {
                let Ok(path) = pkg.path_of(i) else { continue };
                let Some(rest) = path.strip_prefix(LEVEL_PREFIX) else { continue };
                let Ok(entry) = pkg.object(i) else { continue };
                let Some(class) = class_of(pkg, entry.class) else { continue };
                match rest.split_once('.') {
                    None => {
                        classes.insert(rest.to_string(), class.clone());
                        actors.push((format!("{}.{path}", pkg.name), class));
                    }
                    Some((owner, sub)) if !sub.contains('.') => components.push((owner.to_string(), class)),
                    Some(_) => {}
                }
            }
            let components = components
                .into_iter()
                .filter_map(|(owner, class)| classes.get(&owner).map(|oc| (oc.clone(), class)))
                .collect();
            (actors, components)
        };
        // The census of skeletal mesh components on actors this module does not place.
        if let Some(cc) = component_class {
            for (owner_class, class) in components {
                if !derives(defs, space, &mut is_component, &class, cc)
                    || derives(defs, space, &mut is_actor, &owner_class, actor_class)
                {
                    continue;
                }
                let pawn = pawn_class.is_some_and(|p| derives(defs, space, &mut is_pawn, &owner_class, p));
                count(if pawn { &mut census.on_pawns } else { &mut census.on_others }, short(&owner_class));
            }
        }
        for (path, class) in actors {
            if !derives(defs, space, &mut is_actor, &class, actor_class) {
                continue;
            }
            count(&mut census.placed, short(&class));
            let read = (|| -> Result<PlacedProp, String> {
                let object_path = ObjectPath::parse(&path).map_err(|_| "not an object path".to_string())?;
                let actor = defs.find(space, &object_path).map_err(|e| e.to_string())?.ok_or("the store does not hold it")?;
                defs.ensure_loaded(space, actor).map_err(|e| e.to_string())?;
                let location = scene::read_vector(space, actor, "Location")?;
                let rotation: Rotator = scene::read_rotator(space, actor, "Rotation")?;
                let draw_scale = scene::read_float(space, actor, "DrawScale")?;
                let draw_scale3d = scene::read_vector(space, actor, "DrawScale3D")?;
                let component = object(defs, space, actor, "SkeletalMeshComponent")?.ok_or("its SkeletalMeshComponent is None")?;
                let hidden = flag(space, actor, "bHidden").unwrap_or(false) || flag(space, component, "HiddenGame").unwrap_or(false);
                Ok(PlacedProp {
                    path: path.clone(),
                    class: class.clone(),
                    actor,
                    component,
                    placement: Placement::new(location, rotation, draw_scale, draw_scale3d),
                    hidden,
                })
            })();
            match read {
                Ok(p) => out.push(p),
                Err(e) => refused.push(format!("{path}: {e}")),
            }
        }
    }
    (out, refused)
}

/// Loads each drawable prop as a pawn-layer entry (module notes); the rest are counted in `census.skipped` and
/// returned as lines (path and reason).
pub fn load(
    defs: &mut DefStore,
    space: &mut ObjectSpace,
    scene: &mut Scene,
    props: &[PlacedProp],
    census: &mut Census,
) -> (Vec<Pawn>, Vec<String>) {
    let mut loaded = Vec::new();
    let mut not_drawn = Vec::new();
    for p in props {
        // BL2_MMO fork (decision 2026-12-13-02): a hidden prop is loaded too, and drawn once the world shows it (a
        // Matinee's visibility track); it is counted apart.
        let label = format!("{} ({})", p.path, short(&p.class));
        let result = pawns::read_component(defs, space, &label, p.actor, p.component)
            .and_then(|def| pawns::load_component(defs, space, scene, &p.path, def, p.placement));
        match result {
            Ok(mut pawn) if p.hidden => {
                pawn.hidden = true;
                bump(&mut census.skipped, "hidden (bHidden or HiddenGame; loaded, drawn once shown)".to_string());
                loaded.push(pawn);
            }
            Ok(pawn) => {
                census.drawn += 1;
                if pawn.tree.is_some() {
                    census.animated += 1;
                } else {
                    census.bind_pose += 1;
                }
                count(&mut census.meshes, &pawn.def.mesh);
                for m in pawn.materials.iter().flatten() {
                    count(&mut census.materials, m);
                }
                for s in &pawn.def.anim_sets {
                    count(&mut census.anim_sets, s);
                }
                if !pawn.def.tree.is_empty() {
                    count(&mut census.trees, &pawn.def.tree);
                }
                loaded.push(pawn);
            }
            Err(e) => {
                // The reason without the actor's own path, so equal causes count together.
                let reason = e.split(": ").next().unwrap_or(&e).to_string();
                bump(&mut census.skipped, reason);
                not_drawn.push(format!("{}: {e}", p.path));
            }
        }
    }
    (loaded, not_drawn)
}

/// One body of a physics asset: the bone it names and its hulls in that bone's space.
struct Body {
    bone: String,
    hulls: Vec<ow_assets::collision::ConvexHull>,
}

/// The bodies of physics asset `asset` (module notes); refused bodies are counted.
fn bodies(defs: &mut DefStore, space: &mut ObjectSpace, asset: ObjRef, census: &mut Census) -> Vec<Body> {
    let setups: Vec<ObjRef> = match scene::read(space, asset, "BodySetup") {
        Ok(Some(Value::Array(items))) => items.iter().filter_map(|v| if let Value::Object(r) = v { *r } else { None }).collect(),
        _ => {
            bump(&mut census.bodies_refused, "the physics asset has no BodySetup array".into());
            return Vec::new();
        }
    };
    let mut out = Vec::new();
    for setup in setups {
        if let Err(e) = defs.ensure_loaded(space, setup) {
            bump(&mut census.bodies_refused, format!("not loaded: {e}"));
            continue;
        }
        let bone = match scene::read(space, setup, "BoneName") {
            Ok(Some(Value::Name(n))) => space.names.text(*n).into_owned(),
            _ => {
                bump(&mut census.bodies_refused, "no BoneName".into());
                continue;
            }
        };
        let (package, index) = match space.heap.get(setup).map(|h| h.origin) {
            Ok(Origin::Export { package, index } | Origin::Resource { package, index }) if index > 0 => (package, index),
            _ => {
                bump(&mut census.bodies_refused, "not a package export".into());
                continue;
            }
        };
        match ow_assets::collision::read_body_setup(defs.packages().get(package), index) {
            Ok(b) => {
                census.bodies += 1;
                out.push(Body { bone, hulls: b.hulls });
            }
            Err(e) => bump(&mut census.bodies_refused, e.to_string()),
        }
    }
    out
}

/// Places a hull's `vertices` (bone space) by `bone_model` (the bone's bind matrix, mesh space) and then `mesh`
/// (mesh to world).
pub fn place_hull(vertices: &[[f64; 3]], bone_model: &Affine, mesh: &Affine) -> Vec<[f64; 3]> {
    let m = bone_model.then(mesh);
    vertices.iter().map(|v| m.point(*v)).collect()
}

/// The collision brushes of `props` (module notes), the meshes' skeletons taken from `loaded` where the prop was
/// drawn (matched by world path) and read from the package otherwise.
pub fn collision(
    defs: &mut DefStore,
    space: &mut ObjectSpace,
    props: &[PlacedProp],
    loaded: &[Pawn],
    census: &mut Census,
) -> Vec<Brush> {
    let mut out = Vec::new();
    for p in props {
        let collide = flag(space, p.component, "CollideActors").unwrap_or(false);
        let block = flag(space, p.component, "BlockActors").unwrap_or(false);
        if !(collide && block) {
            census.not_blocking += 1;
            continue;
        }
        census.blocking += 1;
        if !(flag(space, p.actor, "bCollideActors").unwrap_or(true) && flag(space, p.actor, "bBlockActors").unwrap_or(true)) {
            census.actor_flags_off += 1;
        }
        let asset = match object(defs, space, p.component, "PhysicsAsset") {
            Ok(Some(a)) => a,
            Ok(None) => {
                census.without_physics_asset += 1;
                continue;
            }
            Err(e) => {
                bump(&mut census.bodies_refused, e);
                continue;
            }
        };
        // The skeleton and the mesh's world transform: the drawn pawn's, else read here.
        let drawn = loaded.iter().find(|w| w.world_path.as_deref() == Some(p.path.as_str()));
        let (names, bind, mesh_at) = match drawn {
            Some(w) => (w.skeleton.names.clone(), w.skeleton.bind_model.clone(), w.placement()),
            None => {
                let built = pawns::read_component(defs, space, &p.path, p.actor, p.component).and_then(|def| {
                    let m = def.mesh_ref.ok_or("no mesh")?;
                    let r = pawns::mesh::read_package_mesh(defs, space, m, &[])?;
                    let sk = crate::anim::Skeleton::new(&r.mesh).map_err(|e| e.to_string())?;
                    Ok((sk, crate::frame::component_to_world(&def.component_placement, &p.placement)))
                });
                match built {
                    Ok((sk, at)) => (sk.names, sk.bind_model, at),
                    Err(e) => {
                        bump(&mut census.brushes_refused, format!("the mesh did not read: {e}"));
                        continue;
                    }
                }
            }
        };
        let Some(mesh_at) = mesh_at else {
            bump(&mut census.brushes_refused, "a placement that does not place".into());
            continue;
        };
        for body in bodies(defs, space, asset, census) {
            let Some(bone) = names.iter().position(|n| n.eq_ignore_ascii_case(&body.bone)) else {
                bump(&mut census.brushes_refused, "the body's bone is not in the skeleton".into());
                continue;
            };
            for hull in &body.hulls {
                let points = place_hull(&hull.vertices, &bind[bone], &mesh_at);
                match Brush::from_hull(&points, &hull.triangles, u32::MAX) {
                    Ok(b) => {
                        census.brushes += 1;
                        let (lo, hi) = census.brush_box.get_or_insert((b.lo, b.hi));
                        for k in 0..3 {
                            lo[k] = lo[k].min(b.lo[k]);
                            hi[k] = hi[k].max(b.hi[k]);
                        }
                        out.push(b);
                    }
                    Err(e) => bump(&mut census.brushes_refused, e.to_string()),
                }
            }
        }
    }
    out
}

/// `world` with `extra` added after its own brushes; each brush keeps its masks, and the added ones block every
/// trace. The world's disabled sources are carried over.
pub fn with_brushes(world: &CollisionWorld, extra: Vec<Brush>) -> CollisionWorld {
    if extra.is_empty() {
        return world.clone();
    }
    let own = world.brushes().len();
    let mut masks: Vec<u8> = (0..own).map(|i| world.mask(i)).collect();
    masks.extend(std::iter::repeat_n(BLOCKS_ALL, extra.len()));
    let mut brushes = world.brushes().to_vec();
    brushes.extend(extra);
    let disabled: Vec<u32> = brushes.iter().map(|b| b.source).filter(|s| !world.is_source_enabled(*s)).collect();
    let mut out = CollisionWorld::with_masks(brushes, &masks);
    for s in disabled {
        out.set_source_enabled(s, false);
    }
    out
}

impl Census {
    /// The census as printable lines, prefix `skeletal props`.
    pub fn lines(&self) -> Vec<String> {
        let list = |m: &OrderedMap<String, usize>| {
            if m.is_empty() {
                "none".to_string()
            } else {
                m.iter().map(|(k, n)| format!("{k} x{n}")).collect::<Vec<_>>().join(", ")
            }
        };
        let det = |m: &DetMap<String, usize>| {
            if m.is_empty() {
                "none".to_string()
            } else {
                m.iter().map(|(k, n)| format!("{k} x{n}")).collect::<Vec<_>>().join("; ")
            }
        };
        let placed: usize = self.placed.values().sum();
        vec![
            format!("skeletal props: {placed} placed ({}); {} drawn ({} by their AnimTree, {} in the bind pose); skipped: {}",
                list(&self.placed), self.drawn, self.animated, self.bind_pose, det(&self.skipped)),
            format!("skeletal props meshes: {}", list(&self.meshes)),
            format!("skeletal props materials: {}", list(&self.materials)),
            format!("skeletal props anim sets: {}; trees: {}", list(&self.anim_sets), list(&self.trees)),
            format!("skeletal props components on other actors: on pawns (the pawn layer draws them) {}; on other actors (not drawn) {}",
                list(&self.on_pawns), list(&self.on_others)),
            format!("skeletal props collision: {} blocking, {} not blocking ({} blocking with the actor's own flags off, counted only), {} without a physics asset; bodies {} read, refused: {}; brushes {} placed, refused: {}",
                self.blocking, self.not_blocking, self.actor_flags_off, self.without_physics_asset, self.bodies,
                det(&self.bodies_refused), self.brushes, det(&self.brushes_refused)),
            match self.brush_box {
                Some((lo, hi)) => format!("skeletal props collision box: [{:.0}, {:.0}, {:.0}] to [{:.0}, {:.0}, {:.0}]",
                    lo[0], lo[1], lo[2], hi[0], hi[1], hi[2]),
                None => "skeletal props collision box: none".to_string(),
            },
        ]
    }
}

/// Everything at once, for a loaded scene: the drawn props, their collision brushes and the census lines (the
/// skipped ones' reasons included).
pub fn read_all(defs: &mut DefStore, space: &mut ObjectSpace, scene: &mut Scene) -> (Vec<Pawn>, Vec<Brush>, Vec<String>) {
    let mut census = Census::default();
    let (props, refused) = find(defs, space, scene, &mut census);
    if !refused.is_empty() {
        *census.skipped.entry("transform or component not read".to_string()).or_insert(0) += refused.len();
    }
    let (loaded, not_drawn) = load(defs, space, scene, &props, &mut census);
    let brushes = collision(defs, space, &props, &loaded, &mut census);
    let mut lines = census.lines();
    lines.extend(refused.iter().map(|r| format!("skeletal prop not read {r}")));
    lines.extend(not_drawn.iter().map(|r| format!("skeletal prop not drawn {r}")));
    (loaded, brushes, lines)
}

// ---------------------------------------------------------------------------------------------------- the census command

/// `ow-host --game DIR --skelprops-census MAP [MAP]...`.
#[derive(Debug, Clone, PartialEq)]
pub struct CensusArgs {
    pub game: std::path::PathBuf,
    pub maps: Vec<String>,
}

/// Parses `--skelprops-census`'s arguments.
pub fn parse_args(args: &[std::ffi::OsString]) -> Result<CensusArgs, String> {
    let (mut game, mut maps, mut on) = (None, Vec::new(), false);
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let text = arg.to_str().ok_or_else(|| format!("unknown argument {}", arg.to_string_lossy()))?;
        match text {
            "--game" => {
                let v = it.next().and_then(|v| v.to_str()).ok_or("--game needs a folder")?;
                if game.replace(std::path::PathBuf::from(v)).is_some() {
                    return Err("--game given twice".into());
                }
            }
            "--skelprops-census" => on = true,
            flag if flag.starts_with("--") => return Err(format!("--skelprops-census takes --game and maps, not {flag}")),
            map if on => maps.push(map.to_string()),
            other => return Err(format!("unknown argument {other}")),
        }
    }
    if maps.is_empty() {
        return Err("--skelprops-census needs at least one map name".into());
    }
    Ok(CensusArgs { game: game.ok_or("--game is required")?, maps })
}

/// Prints each map's census.
pub fn run(args: &CensusArgs) -> std::process::ExitCode {
    let mut code = std::process::ExitCode::SUCCESS;
    for map in &args.maps {
        match run_map(args, map) {
            Ok(lines) => lines.iter().for_each(|l| println!("{map}: {l}")),
            Err(e) => {
                eprintln!("ow-host --skelprops-census: {map}: {e}");
                code = std::process::ExitCode::from(1);
            }
        }
    }
    code
}

fn run_map(args: &CensusArgs, map: &str) -> Result<Vec<String>, String> {
    use ow_core::{PackageName, ParityMode};
    use ow_defs::identity::IdentityPolicy;
    let install = crate::find_install(&args.game).map_err(|e| e.to_string())?;
    let (map, map_file) = crate::movement::sanctuary::resolve_map(&install.cooked, map).map_err(|e| e.to_string())?;
    let name = PackageName::parse(&map).map_err(|_| format!("{map:?} is not a package name"))?;
    let mut defs = DefStore::open(install.cooked.clone(), IdentityPolicy::FirstInScanOrder, ParityMode::Off)
        .map_err(|e| e.to_string())?;
    let mut space = ObjectSpace::new();
    let assets = scene::SceneAssets::new(install.cooked.clone());
    let mut scene = Scene::load_at(&mut defs, &mut space, &assets, &name, map_file.as_deref())
        .map_err(|e| format!("loading {map}: {e}"))?;
    let (loaded, brushes, mut lines) = read_all(&mut defs, &mut space, &mut scene);
    for (i, b) in brushes.iter().enumerate().take(32) {
        lines.push(format!(
            "skeletal props brush {i}: [{:.0}, {:.0}, {:.0}] to [{:.0}, {:.0}, {:.0}], {} planes",
            b.lo[0], b.lo[1], b.lo[2], b.hi[0], b.hi[1], b.hi[2], b.planes.len()
        ));
    }
    for p in &loaded {
        lines.push(format!(
            "skeletal prop drawn {}: mesh {} ({} bones, {} vertices, {} sections), at [{:.0}, {:.0}, {:.0}] scale {}; {}",
            p.world_path.as_deref().unwrap_or(""),
            p.def.mesh,
            p.skeleton.bone_count(),
            p.mesh.vertices.len(),
            p.mesh.sections.len(),
            p.actor.location[0],
            p.actor.location[1],
            p.actor.location[2],
            p.actor.scale,
            p.posed_by
        ));
    }
    Ok(lines)
}

#[cfg(test)]
mod tests;
