//! Owner: lane H-PAWNS (part 1). Third-person skinned pawns in the host: a pawn archetype's mesh, AnimSets and
//! AnimTree read through the definition store, the mesh and clips from UModel's ActorX exports under `local/` (as
//! H6 stage 1), posed by H7's AnimTree idle, skinned by H6-SKIN's GPU path, and drawn as world objects: lit by the
//! scene's `Lighting` and depth-tested inside the scene pass (`crate::render::SceneRenderer::encode_with`).
//!
//! AI-assisted (Claude Code). Decision: `docs/decisions/2026-11/2026-11-16-77-*`.
//!
//! **What is read** (all from the archetype, class defaults applied by the store): the pawn's `Mesh` component; from
//! it `SkeletalMesh`, `AnimSets`, `AnimTreeTemplate`, and its `Translation`, `Rotation`, `Scale` and `Scale3D`, which
//! place the mesh relative to the pawn ([`PawnDef`]).
//!
//! **Placement.** The caller gives the pawn's location and yaw (`--pawn`), or the loaded world gives a placed pawn's
//! `Location` and `Rotation` after each tick (lane H-WORLD, [`PawnLayer::place_world`]; the look is then read from the
//! placed actor's archetype, [`load_archetype`]: that the placed actor does not override its archetype's mesh
//! component is UNVERIFIED). The mesh's world transform is the component's, then the actor's (`crate::frame::component_to_world`, H3's composition, the
//! one confirmed against the running engine for static components). Applying it to a pawn's skeletal component is
//! UNVERIFIED.
//!
//! **Pose.** The tree with its default inputs plus physics set to walking (`select["physics"] = 1`), as H7's report
//! drives Maya's body tree; every `NotYet` node is passed to its first child and counted ([`PawnCensus`]). The clock
//! is H6-SKIN's: step-sized chunks of the host's frame-time clock (`super::arms::whole_steps`), shared by all pawns.
//!
//! **Look.** A flat colour per pawn (a host choice; H8 owns materials), the scene's sun and sky by the scene
//! shader's rule, no light map (UE3 lights dynamic actors with light environments, not read). Depth-tested and
//! depth-writing with the scene's opaque batches, before its blended ones.
//!
//! **Lane V2-PAWNS (BL2_MMO fork).** The mesh now comes from the package itself ([`mesh`]: LOD 0 through
//! `ow_assets::skeletal_lods`, fitted and UNVERIFIED), so no UModel export is needed to draw a pawn; the export roots
//! are only asked for the AnimSets' clips (there is no package `AnimSequence` reader yet). Without them, or when a
//! set's export is missing, or when the tree does not load, the pawn is drawn in its bind pose and the reason is
//! kept ([`Pawn::posed_by`]). Each section draws its material's diffuse ([`look`]): the mesh's material slots, each
//! overridden by the component's `Materials` entry, read into the scene ([`crate::scene::Scene::add_material`]) so the
//! static meshes' picking applies. Attachments: the archetype's other mesh components are listed
//! ([`PawnDef::attachments`]); a `SkeletalMeshComponent` among them is drawn as a second mesh on the pawn's
//! placement in its own bind pose (its `ParentAnimComponent` bone mapping, UE3's shared pose, is not ported).
//!
//! **Lane V2-ANIMSEQ (BL2_MMO fork).** The AnimSets' clips now come from the packages too
//! ([`super::package_clips`], over `ow_assets::anim_sequence`'s fitted and UNVERIFIED decoder); a set's `.psa` export
//! under the export roots still wins, so the paragraph above's export roots are an override, no longer a requirement.
//! [`Pawn::clip_census`] keeps what each pawn's library read, and [`PawnLayer::report`] sums it.

use std::path::PathBuf;
use std::time::Duration;

use ow_assets::skeletal::SkeletalMesh;
use ow_core::units::Rotator;
use ow_core::{DetMap, ObjectPath};
use ow_defs::DefStore;
use ow_object::heap::{ObjectSpace, Origin};
use ow_object::ids::{ObjRef, PropAddr};
use ow_object::value::Value;

use super::arms::whole_steps;
use super::gpu::{SkinnedMesh, bind_normals};
use super::pose::{Pose, Skeleton};
use super::skin::skin_matrices;
use super::tree::eval::DriverState;
use super::tree::{ClipLibrary, Driver, Inputs, Kind, TreeDef, Unsupported, load_tree};
use crate::frame::{Affine, Mat4, Placement, ToEngine};
use crate::render::Lighting;

/// A pawn this host knows how to draw: its archetype and the flat colour it is drawn in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PawnKind {
    pub name: &'static str,
    pub archetype: &'static str,
    /// Linear RGB (a host choice).
    pub color: [f32; 3],
}

/// The kind of a pawn the loaded world placed (lane H-WORLD): its look is its archetype's, its colour a host choice.
pub const WORLD_KIND: PawnKind = PawnKind { name: "world", archetype: "", color: [0.46, 0.44, 0.38] };

/// The pawns `--pawn` names: the stock adult bullymong (the archetype the Phaselock work read: its balance names it)
/// and Maya's third-person body.
pub const KINDS: [PawnKind; 2] = [
    PawnKind {
        name: "bullymong",
        archetype: "GD_PrimalBeastAdult.Character.Pawn_PrimalBeastAdult",
        color: [0.50, 0.38, 0.26],
    },
    PawnKind {
        name: "maya",
        archetype: "GD_Siren_Streaming.Pawn_Siren",
        color: [0.42, 0.40, 0.46],
    },
];

/// The kind called `name`.
pub fn kind(name: &str) -> Option<PawnKind> {
    KINDS
        .iter()
        .copied()
        .find(|k| k.name.eq_ignore_ascii_case(name))
}

pub mod enemy; // Lane R7-ENEMY: the test enemy
pub mod look;
pub mod mesh;
pub mod placed;

/// What a pawn archetype names for its look (module notes).
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq)]
pub struct PawnDef {
    pub archetype: String,
    pub component: String,
    pub mesh: String,
    pub anim_sets: Vec<String>,
    /// The tree's path; empty when the component names none (then [`PawnDef::tree_error`] says why).
    pub tree: String,
    pub tree_error: Option<String>,
    /// The component's placement relative to the pawn.
    pub component_placement: Placement,
    /// Lane V2-PAWNS: the mesh's store handle, and the component's `Materials` entries (`None` where unset).
    pub mesh_ref: Option<ObjRef>,
    pub material_overrides: Vec<Option<ObjRef>>,
    /// Lane V2-PAWNS: the archetype's other mesh components (its `Components` array, the pawn's `Mesh` left out).
    pub attachments: Vec<Attachment>,
    /// Lane V2-PAWNS: the class of every entry of the archetype's `Components` array (what was looked through).
    pub component_classes: Vec<String>,
    /// Lane V3-LIGHTENV hook: the archetype's light environment settings, or why it has none
    /// (`crate::lighting::environment::read_settings`).
    pub light_environment: Result<crate::lighting::environment::EnvSettings, String>,
}

/// Lane V2-PAWNS: one other mesh component of a pawn archetype.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq)]
pub struct Attachment {
    /// The component's class path.
    pub class: String,
    /// The component's path.
    pub component: String,
    /// Its `SkeletalMesh` or `StaticMesh` handle and path, when it names one.
    pub mesh: Option<(ObjRef, String)>,
    pub material_overrides: Vec<Option<ObjRef>>,
    pub placement: Placement,
}

fn bad(what: &str, why: impl std::fmt::Display) -> String {
    format!("{what}: {why}")
}

/// Property `name` of `o`, or `None` where the class declares none.
fn read(space: &ObjectSpace, o: ObjRef, name: &str) -> Option<Value> {
    let class = space.heap.get(o).ok()?.class;
    let p = space.prop(class, name)?;
    space.read(o, PropAddr::scalar(p)).ok().cloned()
}

fn field<'v>(space: &ObjectSpace, v: &'v Value, name: &str) -> Option<&'v Value> {
    let s = v.as_struct()?;
    let layout = space.classes.struct_layout(s.ty)?;
    let (entry, _) = layout.field(space.names.find(name)?)?;
    s.fields.get(usize::try_from(entry).ok()?)
}

/// The object path of a loaded or referenced object (its export's path in its file).
fn path_of(defs: &DefStore, space: &ObjectSpace, o: ObjRef) -> Option<String> {
    match space.heap.get(o).ok()?.origin {
        Origin::Export { package, index } | Origin::Resource { package, index } => {
            defs.packages().get(package).path_of(index).ok()
        }
        _ => None,
    }
}

fn object(
    defs: &mut DefStore,
    space: &mut ObjectSpace,
    o: ObjRef,
    name: &str,
) -> Result<ObjRef, String> {
    match read(space, o, name) {
        Some(Value::Object(Some(r))) => {
            defs.ensure_loaded(space, r).map_err(|e| bad(name, e))?;
            Ok(r)
        }
        Some(Value::Object(None)) => Err(format!("{name} is None")),
        other => Err(format!(
            "{name} is {:?}, not an object",
            other.map(|v| v.kind_name())
        )),
    }
}

fn vector(
    space: &ObjectSpace,
    o: ObjRef,
    name: &str,
    default: [f32; 3],
) -> Result<[f32; 3], String> {
    let Some(v) = read(space, o, name) else {
        return Ok(default);
    };
    let mut out = [0.0f32; 3];
    for (slot, axis) in out.iter_mut().zip(["X", "Y", "Z"]) {
        *slot = match field(space, &v, axis) {
            Some(Value::Float(f)) if f.is_finite() => *f,
            _ => return Err(format!("{name}.{axis} is not a finite float")),
        };
    }
    Ok(out)
}

/// The `Materials` entries of mesh component `component` (`None` where an entry is unset).
fn material_overrides(space: &ObjectSpace, component: ObjRef) -> Vec<Option<ObjRef>> {
    match read(space, component, "Materials") {
        Some(Value::Array(items)) => items
            .iter()
            .map(|v| match v {
                Value::Object(r) => *r,
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// A component's placement relative to its actor: `Translation`, `Rotation`, `Scale`, `Scale3D` (class defaults
/// where unset).
fn component_placement(space: &ObjectSpace, component: ObjRef) -> Result<Placement, String> {
    let rotation = match read(space, component, "Rotation") {
        Some(v) => {
            let axis = |n: &str| match field(space, &v, n) {
                Some(Value::Int(i)) => Ok(*i),
                _ => Err(format!("Rotation.{n} is not an int")),
            };
            Rotator::new(axis("Pitch")?, axis("Yaw")?, axis("Roll")?)
        }
        None => Rotator::default(),
    };
    let scale = match read(space, component, "Scale") {
        Some(Value::Float(f)) if f.is_finite() => f,
        None => 1.0,
        _ => return Err("Scale is not a finite float".into()),
    };
    Ok(Placement::new(
        vector(space, component, "Translation", [0.0; 3])?,
        rotation,
        scale,
        vector(space, component, "Scale3D", [1.0; 3])?,
    ))
}

/// The class path of object `o`.
fn class_path(space: &ObjectSpace, o: ObjRef) -> String {
    space
        .heap
        .get(o)
        .ok()
        .and_then(|h| space.classes.get_layout(h.class).map(|l| l.path().as_str().to_string()))
        .unwrap_or_default()
}

/// Lane V2-PAWNS: the archetype's other mesh components (module notes).
fn attachments(
    defs: &mut DefStore,
    space: &mut ObjectSpace,
    pawn: ObjRef,
    own: ObjRef,
    classes: &mut Vec<String>,
) -> Vec<Attachment> {
    let Some(Value::Array(items)) = read(space, pawn, "Components") else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in items.iter() {
        let Value::Object(Some(c)) = item else { continue };
        if defs.ensure_loaded(space, *c).is_err() {
            classes.push("(not loaded)".into());
            continue;
        }
        let class = class_path(space, *c);
        classes.push(class.clone());
        if *c == own {
            continue;
        }
        let mesh_prop = if read(space, *c, "SkeletalMesh").is_some() {
            "SkeletalMesh"
        } else if read(space, *c, "StaticMesh").is_some() {
            "StaticMesh"
        } else {
            continue;
        };
        let mesh = match read(space, *c, mesh_prop) {
            Some(Value::Object(Some(m))) => {
                let _ = defs.ensure_loaded(space, m);
                Some((m, path_of(defs, space, m).unwrap_or_default()))
            }
            _ => None,
        };
        out.push(Attachment {
            class,
            component: path_of(defs, space, *c).unwrap_or_default(),
            mesh,
            material_overrides: material_overrides(space, *c),
            placement: component_placement(space, *c).unwrap_or(Placement::new([0.0; 3], Rotator::default(), 1.0, [1.0; 3])),
        });
    }
    out
}

/// Reads `archetype`'s look through `defs` (module notes).
pub fn read_pawn(
    defs: &mut DefStore,
    space: &mut ObjectSpace,
    archetype: &str,
) -> Result<PawnDef, String> {
    let path =
        ObjectPath::parse(archetype).map_err(|_| format!("{archetype} is not an object path"))?;
    let pawn = defs
        .find(space, &path)
        .map_err(|e| bad(archetype, e))?
        .ok_or_else(|| format!("no package holds {archetype}"))?;
    let component = object(defs, space, pawn, "Mesh")?;
    let mesh = object(defs, space, component, "SkeletalMesh")?;
    // Lane V2-PAWNS: a tree that cannot be read leaves the pawn in its bind pose instead of undrawn.
    let (tree, tree_error) = match object(defs, space, component, "AnimTreeTemplate") {
        Ok(t) => (path_of(defs, space, t).unwrap_or_default(), None),
        Err(e) => (String::new(), Some(e)),
    };
    let mut anim_sets = Vec::new();
    if let Some(Value::Array(items)) = read(space, component, "AnimSets") {
        for item in items.iter() {
            if let Value::Object(Some(r)) = item {
                anim_sets.push(path_of(defs, space, *r).ok_or("an AnimSet has no export path")?);
            }
        }
    }
    let component_placement = component_placement(space, component)?;
    let material_overrides = material_overrides(space, component);
    let mut component_classes = Vec::new();
    let attachments = attachments(defs, space, pawn, component, &mut component_classes);
    let light_environment = crate::lighting::environment::read_settings(defs, space, pawn, component); // Lane V3-LIGHTENV hook
    let name = |o| path_of(defs, space, o).unwrap_or_default();
    Ok(PawnDef {
        archetype: archetype.to_string(),
        component: name(component),
        mesh: name(mesh),
        anim_sets,
        tree,
        tree_error,
        component_placement,
        mesh_ref: Some(mesh),
        material_overrides,
        attachments,
        component_classes,
        light_environment,
    })
}

/// The tree's classes: evaluated nodes and `NotYet` ones (passed to their first child), by class.
#[non_exhaustive]
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PawnCensus {
    pub nodes: usize,
    pub evaluated: usize,
    pub not_yet: DetMap<String, usize>,
}

pub fn census(tree: &TreeDef) -> PawnCensus {
    let mut c = PawnCensus {
        nodes: tree.nodes.len(),
        ..PawnCensus::default()
    };
    for n in tree.nodes.values() {
        if matches!(n.kind, Kind::NotYet { .. }) {
            *c.not_yet.entry(n.class.clone()).or_insert(0) += 1;
        } else {
            c.evaluated += 1;
        }
    }
    c
}

/// Lane V2-PAWNS: a second mesh drawn on a pawn (an attachment of its archetype), in its own bind pose.
pub struct ExtraMesh {
    pub name: String,
    pub mesh: SkeletalMesh,
    pub skeleton: Skeleton,
    pub normals: Vec<[f32; 3]>,
    pub materials: Vec<Option<String>>,
    pub component_placement: Placement,
    pub sections: Vec<look::SectionChoice>,
    /// Lane V1-CHARMAT hook: each vertex's packed tangent and the fit's check (`crate::anim::materials::tangents_of`).
    pub tangents: Vec<[f32; 4]>,
    pub tangent_check: crate::anim::materials::TangentCheck,
    /// Lane R7-POLISH: a mesh posed by the body's bones (UE3's parent anim component, as the body composition's
    /// `CustomHead` entry is: `ParentAttachmentIdentifier` "Parent"): for each of its bones, the body bone of the same
    /// name. `None`: drawn in its own bind pose, as before.
    pub follow: Option<Vec<Option<usize>>>,
    /// BL2_MMO fork (decision 2026-12-14-06): per material slot, a scene material whose chain gives the colour
    /// zones' values (`crate::anim::materials::recolour`) while the slot's own material gives the textures: a skin's
    /// head colours on a head that keeps its own textures. Empty: none.
    pub colours_from: Vec<Option<String>>,
    /// BL2_MMO fork (decision 2026-12-14-07): a mesh fixed to one body bone (UE3's attach-to-socket): the body bone
    /// and the transform from this mesh's space into that bone's (the socket's relative placement, scaled). Its own
    /// bones stay in their bind pose.
    pub rigid: Option<(usize, Affine)>,
    /// BL2_MMO fork (decision 2026-12-14-07): the sections to draw, `(material, first index, index count)`, in place
    /// of every section (a gestalt gun's chosen fragments).
    pub sections_only: Option<Vec<(Option<String>, u32, u32)>>,
}

/// Lane R7-POLISH: each bone of `extra`, the bone of `body` with the same name (case ignored), as UE3 matches a parent
/// anim component's bones by name (public UE3; UNVERIFIED for BL2's native).
pub fn follow_map(extra: &Skeleton, body: &Skeleton) -> Vec<Option<usize>> {
    extra.names.iter().map(|n| body.names.iter().position(|b| b.eq_ignore_ascii_case(n))).collect()
}

/// Lane R7-POLISH: the skin matrices of a mesh that follows the body (`map` from [`follow_map`]): a matched bone takes
/// the body bone's posed model matrix; an unmatched bone keeps its bind offset from its own parent (a root keeps its
/// bind place).
pub fn follower_skin(extra: &Skeleton, map: &[Option<usize>], body_pose: &Pose) -> Vec<Affine> {
    let mut model: Vec<Affine> = Vec::with_capacity(extra.bone_count());
    for i in 0..extra.bone_count() {
        let m = match (map.get(i).copied().flatten().and_then(|j| body_pose.model.get(j)), extra.parents[i]) {
            (Some(b), _) => *b,
            (None, Some(p)) => extra.bind_model[i].then(&extra.inverse_bind[p]).then(&model[p]),
            (None, None) => extra.bind_model[i],
        };
        model.push(m);
    }
    extra.inverse_bind.iter().zip(&model).map(|(inv, m)| inv.then(m)).collect()
}

/// BL2_MMO fork (decision 2026-12-14-07): a skeletal mesh fixed to `body`'s bone `bone` by `relative`, placed with the
/// body's mesh component, drawing `sections` (material slot, first index, index count) or every section, its materials
/// (with `overrides`) read into `scene`.
#[allow(clippy::too_many_arguments)]
pub fn rigid_extra(
    defs: &mut DefStore,
    space: &mut ObjectSpace,
    scene: &mut crate::scene::Scene,
    mesh_ref: ObjRef,
    overrides: &[Option<ObjRef>],
    name: String,
    body: &Pawn,
    bone: usize,
    relative: Affine,
    sections: Option<&[(usize, u32, u32)]>,
) -> Result<ExtraMesh, String> {
    let r = mesh::read_package_mesh(defs, space, mesh_ref, overrides)?;
    let skeleton = Skeleton::new(&r.mesh).map_err(|e| e.to_string())?;
    let materials = scene_materials(defs, space, scene, &r.materials);
    let normals = bind_normals(&r.mesh);
    let (tangents, tangent_check) = crate::anim::materials::tangents_of(&r.packed, &normals);
    let sections_only =
        sections.map(|list| list.iter().map(|(slot, first, count)| (materials.get(*slot).cloned().flatten(), *first, *count)).collect());
    Ok(ExtraMesh {
        name,
        normals,
        tangents,
        tangent_check,
        mesh: r.mesh,
        skeleton,
        materials,
        component_placement: body.def.component_placement,
        sections: Vec::new(),
        follow: None,
        colours_from: Vec::new(),
        rigid: Some((bone, relative)),
        sections_only,
    })
}

/// Lane R7-POLISH: a skeletal mesh posed by `body`'s bones and placed with the body's mesh component, its materials
/// read into `scene` (the front end's stand-in head, `crate::menu::scene`).
pub fn follower_extra(
    defs: &mut DefStore,
    space: &mut ObjectSpace,
    scene: &mut crate::scene::Scene,
    mesh_ref: ObjRef,
    name: String,
    body: &Pawn,
) -> Result<ExtraMesh, String> {
    let r = mesh::read_package_mesh(defs, space, mesh_ref, &[])?;
    let skeleton = Skeleton::new(&r.mesh).map_err(|e| e.to_string())?;
    let materials = scene_materials(defs, space, scene, &r.materials);
    let normals = bind_normals(&r.mesh);
    let (tangents, tangent_check) = crate::anim::materials::tangents_of(&r.packed, &normals);
    let follow = follow_map(&skeleton, &body.skeleton);
    Ok(ExtraMesh {
        name,
        normals,
        tangents,
        tangent_check,
        mesh: r.mesh,
        skeleton,
        materials,
        component_placement: body.def.component_placement,
        sections: Vec::new(),
        follow: Some(follow),
        colours_from: Vec::new(),
        rigid: None,
        sections_only: None,
    })
}

/// One pawn, loaded: its look, its tree and clips, and its pose state.
pub struct Pawn {
    pub kind: PawnKind,
    pub def: PawnDef,
    pub mesh: SkeletalMesh,
    pub skeleton: Skeleton,
    /// `None` when the pawn stands in its bind pose ([`Pawn::posed_by`] says why).
    pub tree: Option<TreeDef>,
    pub clips: ClipLibrary,
    pub normals: Vec<[f32; 3]>,
    pub census: PawnCensus,
    /// Where the caller put it: location (uu) and rotation.
    pub actor: Placement,
    /// The world actor it stands for (its object path), when the loaded world placed it (lane H-WORLD).
    pub world_path: Option<String>,
    state: Option<DriverState>,
    /// BL2_MMO fork: the pose the last [`Pawn::advance_steps`] returned (a call of zero steps returns it again: the
    /// tree's state did not move).
    last_pose: Option<Pose>,
    /// `NotYet` nodes passed through, summed over the evaluations so far.
    pub passed_through: u64,
    /// Lane V2-PAWNS: what poses it ("AnimTree ..." or "bind pose: <why>").
    pub posed_by: String,
    /// Lane V2-ANIMSEQ: what its clip library read (sets, sequences decoded and refused).
    pub clip_census: super::package_clips::ClipCensus,
    /// Lane V2-PAWNS: each material slot's scene path (`None`: empty or unresolved), and each section's choice.
    pub materials: Vec<Option<String>>,
    pub sections: Vec<look::SectionChoice>,
    /// Lane V2-PAWNS: attachments drawn, and those not drawn with the reason.
    pub extras: Vec<ExtraMesh>,
    pub extras_skipped: Vec<String>,
    /// Lane V1-CHARMAT hook: each vertex's packed tangent and the fit's check (`crate::anim::materials::tangents_of`).
    pub tangents: Vec<[f32; 4]>,
    pub tangent_check: crate::anim::materials::TangentCheck,
    /// Lane R4-MENUFIX: extra tree inputs by name (`Inputs::select`), on top of [`inputs`]: the front end's stand-in
    /// sets `menu` 1 (`WillowAnimNodeBlendThirdPersonMenu.bMakeThirdPerson`, set by `PlayerStandIn.Initialize`).
    pub select: Vec<(String, usize)>,
    /// Lane R5-PHASELOCK hook: special moves to start on the next pose (node name, play), as the arms' `pending`.
    pub pending: Vec<(String, crate::anim::tree::Play)>,
    /// Lane R13-LOOT: the simple anim asked of this pawn (`WillowAnimNode_Simple.PlaySimpleAnim`, recorded by the
    /// world: clip name, seconds since asked), which poses it in place of its tree (see [`Pawn::advance_steps`]).
    pub simple: Option<(String, f64)>,
    /// BL2_MMO fork (decision 2026-12-13-01): the clip and time a Matinee anim-control track poses this pawn with,
    /// from the world's last frame; it wins over [`Pawn::simple`] and the tree while set.
    pub matinee: Option<crate::world::kismet::MatineeAnim>,
    /// BL2_MMO fork (decision 2026-12-13-02): the actor is hidden (`bHidden`, at load and then from the world's
    /// frames, which a Matinee visibility track changes): not drawn and casts no shadow.
    pub hidden: bool,
}

/// The driver's inputs for a pawn (module notes).
pub fn inputs() -> Inputs {
    let mut inputs = Inputs::default();
    inputs.select.insert("physics".into(), 1);
    inputs
}

/// Loads pawn `kind` at `actor` through the store; the AnimSets' clips from the exports under `roots`.
pub fn load(
    defs: &mut DefStore,
    space: &mut ObjectSpace,
    scene: &mut crate::scene::Scene,
    kind: PawnKind,
    roots: &[PathBuf],
    actor: Placement,
) -> Result<Pawn, String> {
    let def = read_pawn(defs, space, kind.archetype)?;
    load_def(defs, space, scene, kind, def, roots, actor)
}

/// Loads the pawn the loaded world placed at `path` with archetype `archetype`, at `actor` (lane H-WORLD).
#[allow(clippy::too_many_arguments)]
pub fn load_archetype(
    defs: &mut DefStore,
    space: &mut ObjectSpace,
    scene: &mut crate::scene::Scene,
    path: &str,
    archetype: &str,
    roots: &[PathBuf],
    actor: Placement,
) -> Result<Pawn, String> {
    let def = read_pawn(defs, space, archetype)?;
    let mut pawn = load_def(defs, space, scene, WORLD_KIND, def, roots, actor)?;
    pawn.world_path = Some(path.to_string());
    Ok(pawn)
}

/// Lane R11-SKELPROPS: the kind of a placed `SkeletalMeshActor` (`crate::skelprops`); the colour is a host choice
/// for untextured sections.
pub const PROP_KIND: PawnKind = PawnKind { name: "skeletal prop", archetype: "", color: [0.46, 0.44, 0.38] };

/// Lane R11-SKELPROPS: the look of a placed actor's skeletal mesh component, read as [`read_pawn`] reads a pawn's
/// `Mesh` (mesh, AnimSets, AnimTree, placement, material overrides, the actor's other mesh components, its light
/// environment), with `actor` standing where the archetype stands. `label` names the actor in reports.
pub fn read_component(
    defs: &mut DefStore,
    space: &mut ObjectSpace,
    label: &str,
    actor: ObjRef,
    component: ObjRef,
) -> Result<PawnDef, String> {
    defs.ensure_loaded(space, component).map_err(|e| bad("the component", e))?;
    let mesh = object(defs, space, component, "SkeletalMesh")?;
    // Without an AnimTreeTemplate, the component's own `Animations` node (UE3's single-node set-up, public; UNVERIFIED
    // for BL2) stands as the tree's root. It lives in the level's file, so its path takes the file's name in front.
    let (tree, tree_error) = match object(defs, space, component, "AnimTreeTemplate") {
        Ok(t) => (path_of(defs, space, t).unwrap_or_default(), None),
        Err(e) => match object(defs, space, component, "Animations") {
            Ok(a) => match space.heap.get(a).map(|h| h.origin) {
                Ok(Origin::Export { package, index }) => {
                    let pkg = defs.packages().get(package);
                    match pkg.path_of(index) {
                        Ok(p) if p.starts_with("TheWorld.") => (format!("{}.{p}", pkg.name), None),
                        Ok(p) => (p, None),
                        Err(e2) => (String::new(), Some(format!("{e}; Animations: {e2}"))),
                    }
                }
                _ => (String::new(), Some(format!("{e}; Animations is not a package export"))),
            },
            Err(e2) => (String::new(), Some(format!("{e}; {e2}"))),
        },
    };
    let mut anim_sets = Vec::new();
    if let Some(Value::Array(items)) = read(space, component, "AnimSets") {
        for item in items.iter() {
            if let Value::Object(Some(r)) = item {
                anim_sets.push(path_of(defs, space, *r).ok_or("an AnimSet has no export path")?);
            }
        }
    }
    let component_placement = component_placement(space, component)?;
    let material_overrides = material_overrides(space, component);
    let mut component_classes = Vec::new();
    // A placed actor that tags no `Components` of its own shows its class's default list, whose mesh component is the
    // class template of the one read above (`Default__...`), not a second mesh: it is left out.
    let attachments: Vec<Attachment> = attachments(defs, space, actor, component, &mut component_classes)
        .into_iter()
        .filter(|a| !a.component.starts_with("Default__"))
        .collect();
    let light_environment = crate::lighting::environment::read_settings(defs, space, actor, component);
    let name = |o| path_of(defs, space, o).unwrap_or_default();
    Ok(PawnDef {
        archetype: label.to_string(),
        component: name(component),
        mesh: name(mesh),
        anim_sets,
        tree,
        tree_error,
        component_placement,
        mesh_ref: Some(mesh),
        material_overrides,
        attachments,
        component_classes,
        light_environment,
    })
}

/// Lane R11-SKELPROPS: loads a look read by [`read_component`] at `actor` (the placed actor's own transform, draw
/// scale included), as [`PROP_KIND`], with `path` as its world path.
pub fn load_component(
    defs: &mut DefStore,
    space: &mut ObjectSpace,
    scene: &mut crate::scene::Scene,
    path: &str,
    def: PawnDef,
    actor: Placement,
) -> Result<Pawn, String> {
    let mut pawn = load_def(defs, space, scene, PROP_KIND, def, &[], actor)?;
    pawn.world_path = Some(path.to_string());
    Ok(pawn)
}

/// Lane V2-PAWNS: each material handle read into `scene`; its path, or `None` (empty, or the scene refused it).
fn scene_materials(
    defs: &mut DefStore,
    space: &mut ObjectSpace,
    scene: &mut crate::scene::Scene,
    handles: &[Option<ObjRef>],
) -> Vec<Option<String>> {
    handles
        .iter()
        .map(|h| h.and_then(|o| scene.add_material(defs, space, o).ok()))
        .collect()
}

/// [`load`] from a look already read.
fn load_def(
    defs: &mut DefStore,
    space: &mut ObjectSpace,
    scene: &mut crate::scene::Scene,
    kind: PawnKind,
    def: PawnDef,
    roots: &[PathBuf],
    actor: Placement,
) -> Result<Pawn, String> {
    let mesh_ref = def.mesh_ref.ok_or("the archetype names no mesh")?;
    let read = mesh::read_package_mesh(defs, space, mesh_ref, &def.material_overrides).map_err(|e| bad(&def.mesh, e))?;
    let mesh = read.mesh;
    let skeleton = Skeleton::new(&mesh).map_err(|e| bad(&def.mesh, e))?;
    let materials = scene_materials(defs, space, scene, &read.materials);
    let normals = bind_normals(&mesh);
    let (tangents, tangent_check) = crate::anim::materials::tangents_of(&read.packed, &normals); // Lane V1-CHARMAT hook
    // The pose: the tree and the clips when both load, else the bind pose with the reason.
    let mut posed_by = String::new();
    let tree = match (&def.tree_error, def.tree.is_empty()) {
        (Some(e), _) => {
            posed_by = format!("bind pose: no AnimTree ({e})");
            None
        }
        (None, true) => {
            posed_by = "bind pose: no AnimTree".into();
            None
        }
        (None, false) => match load_tree(defs, space, &def.tree) {
            Ok(t) => Some(t),
            Err(e) => {
                posed_by = format!("bind pose: the AnimTree did not load ({e})");
                None
            }
        },
    };
    let census = tree.as_ref().map(census).unwrap_or_default();
    let mut clips = ClipLibrary::new();
    // Lane V2-ANIMSEQ: the clips from the packages' AnimSets, each set's `.psa` export under `roots` winning.
    let mut clip_census = super::package_clips::ClipCensus::default();
    let tree = match tree {
        Some(t) => {
            let sets: Vec<&str> = def.anim_sets.iter().map(String::as_str).collect();
            match super::package_clips::package_library(defs, space, &mesh, &sets, roots) {
                Ok((lib, c)) => {
                    clips = lib;
                    posed_by = format!("AnimTree {} (clips: {})", def.tree, c.line());
                    clip_census = c;
                    Some(t)
                }
                Err(e) => {
                    posed_by = format!("bind pose: the AnimSets' clips did not load ({e})");
                    None
                }
            }
        }
        None => None,
    };
    // Attachments: a skeletal mesh component is drawn in its own bind pose; anything else is listed as skipped.
    let mut extras = Vec::new();
    let mut extras_skipped = Vec::new();
    for a in &def.attachments {
        let Some((m, path)) = &a.mesh else {
            extras_skipped.push(format!("{} ({}): names no mesh", a.component, a.class));
            continue;
        };
        if !class_path(space, *m).ends_with(".SkeletalMesh") {
            extras_skipped.push(format!("{} ({}): a static mesh attachment, not drawn yet", a.component, a.class));
            continue;
        }
        let built = mesh::read_package_mesh(defs, space, *m, &a.material_overrides)
            .and_then(|r| Skeleton::new(&r.mesh).map(|s| (r, s)).map_err(|e| e.to_string()));
        match built {
            Ok((r, sk)) => {
                let materials = scene_materials(defs, space, scene, &r.materials);
                let normals = bind_normals(&r.mesh);
                let (tangents, tangent_check) = crate::anim::materials::tangents_of(&r.packed, &normals); // Lane V1-CHARMAT hook
                extras.push(ExtraMesh {
                    name: path.clone(),
                    normals,
                    tangents,
                    tangent_check,
                    mesh: r.mesh,
                    skeleton: sk,
                    materials,
                    component_placement: a.placement,
                    sections: Vec::new(),
                    follow: None, // Lane R7-POLISH
                    colours_from: Vec::new(),
                    rigid: None,
                    sections_only: None,
                });
            }
            Err(e) => extras_skipped.push(format!("{} ({path}): {e}", a.component)),
        }
    }
    let mut pawn = Pawn {
        kind,
        def,
        mesh,
        skeleton,
        tree,
        clips,
        normals,
        census,
        actor,
        world_path: None,
        state: None,
        passed_through: 0,
        last_pose: None,
        posed_by,
        clip_census,
        materials,
        sections: Vec::new(),
        extras,
        extras_skipped,
        tangents,      // Lane V1-CHARMAT hook
        tangent_check, // Lane V1-CHARMAT hook
        select: Vec::new(), // Lane R4-MENUFIX
        pending: Vec::new(), // Lane R5-PHASELOCK
        simple: None,        // Lane R13-LOOT
        matinee: None,       // decision 2026-12-13-01
        hidden: false,       // decision 2026-12-13-02
    };
    // Evaluate once at load, so a broken set-up shows here and not on the first frame; a tree that fails to evaluate
    // leaves the pawn in its bind pose (the reason kept).
    if let Err(e) = pawn.advance_steps(0, 0.0) {
        pawn.tree = None;
        pawn.state = None;
        pawn.last_pose = None; // BL2_MMO fork: the cached pose goes with the state
        pawn.posed_by = format!("bind pose: the AnimTree did not evaluate ({e})");
    }
    Ok(pawn)
}

/// The classes' last parts with their counts (`3 x SkeletalMeshComponent`), in first-seen order.
fn short_classes(classes: &[String]) -> String {
    let mut counts: ow_core::OrderedMap<String, usize> = ow_core::OrderedMap::new();
    for c in classes {
        let short = c.rsplit('.').next().unwrap_or(c).to_string();
        let n = counts.get(&short).copied().unwrap_or(0);
        counts.insert(short, n + 1);
    }
    if counts.is_empty() {
        return "none".into();
    }
    counts.iter().map(|(c, n)| format!("{n} x {c}")).collect::<Vec<_>>().join(", ")
}

/// `(material path, first index, index count)` of each section of `mesh` with slot paths `materials`.
fn section_list(mesh: &SkeletalMesh, materials: &[Option<String>]) -> Vec<(Option<String>, u32, u32)> {
    mesh.sections
        .iter()
        .map(|s| {
            let first = u32::try_from(s.first_index).unwrap_or(u32::MAX);
            let count = u32::try_from(s.triangle_count.saturating_mul(3)).unwrap_or(0);
            (materials.get(s.material).cloned().flatten(), first, count)
        })
        .collect()
}

impl Pawn {
    /// Lane R4-MENUFIX: [`inputs`] with this pawn's own [`Pawn::select`] entries.
    fn inputs(&self) -> Inputs {
        let mut i = inputs();
        for (k, v) in &self.select {
            i.select.insert(k.clone(), *v);
        }
        i
    }

    /// Ticks the tree `steps` times by `step` seconds and returns the pose (the bind pose without a tree).
    pub fn advance_steps(&mut self, steps: u32, step: f64) -> Result<Pose, String> {
        // Lane R13-LOOT: a simple anim asked of the pawn (a loot container's lid) poses it: the clip of that name from
        // its AnimSets, played once from the request and held on its last frame. A host stand-in for the
        // `WillowAnimNode_Simple` node (`Style` `EC_StopOnLastFrame` in the lootables' tree), whose blend into its
        // child sequence is not read: UNVERIFIED. A clip the AnimSets lack leaves the tree in charge.
        // Decision 2026-12-13-01: a Matinee anim-control track poses the pawn by its clip at the time the Matinee's
        // position gives (the track's slot blend into the tree is not read: the clip replaces the pose, UNVERIFIED).
        if let Some(anim) = &self.matinee
            && let Some((_, info)) = self.clips.find(&anim.clip)
        {
            let length = self.clips.clip_seconds(&anim.clip).unwrap_or(0.0).max(0.0);
            let at = anim.clip_time(length) / f64::from(info.rate_scale.max(1e-3));
            let pose = self.skeleton.sample(&info.clip, at, crate::anim::pose::Wrap::Clamp).map_err(|e| e.to_string())?;
            if std::env::var_os("OW_MATINEE_TRACE").is_some() {
                eprintln!(
                    "matinee pose {}: {} at {at:.2} of {length:.2} s, root {:?}, bone 1 {:?}",
                    self.world_path.as_deref().unwrap_or("?"),
                    anim.clip,
                    pose.bone_position(0),
                    pose.bone_position(1)
                );
            }
            self.last_pose = Some(pose.clone());
            return Ok(pose);
        }
        if let Some((clip, t)) = &mut self.simple
            && let Some((_, info)) = self.clips.find(clip)
        {
            let before = *t;
            *t += f64::from(steps) * step;
            let length = self.clips.clip_seconds(clip).unwrap_or(0.0).max(0.0);
            if before < length && *t >= length {
                println!("population simple anim {clip} on {}: held on its last frame at {:.2} s", self.world_path.as_deref().unwrap_or("?"), *t);
            }
            let at = t.min(length) / f64::from(info.rate_scale.max(1e-3));
            let pose = self.skeleton.sample(&info.clip, at, crate::anim::pose::Wrap::Clamp).map_err(|e| e.to_string())?;
            self.last_pose = Some(pose.clone());
            return Ok(pose);
        }
        let Some(tree) = &self.tree else {
            return Ok(self.skeleton.bind_pose());
        };
        // BL2_MMO fork: no step since the last call: the same state gives the same pose, so it is not evaluated again.
        if steps == 0
            && let Some(pose) = &self.last_pose
        {
            return Ok(pose.clone());
        }
        let mut d = match self.state.take() {
            Some(s) => Driver::resume(tree, &self.clips, &self.skeleton, self.inputs(), s),
            None => Driver::new(tree, &self.clips, &self.skeleton, self.inputs()),
        }
        .map_err(|e| e.to_string())?;
        d.unsupported = Unsupported::PassFirstChild;
        // Lane R5-PHASELOCK hook: start the special moves asked for (a missing node or clip is logged, not fatal).
        for (node, play) in std::mem::take(&mut self.pending) {
            if let Err(e) = d.play(&node, play) {
                eprintln!("ow-host: pawn special move on {node} not started: {e}");
            }
        }
        for _ in 0..steps {
            d.tick(step).map_err(|e| e.to_string())?;
        }
        let locals = d.locals().map_err(|e| e.to_string())?;
        self.passed_through = d.log.passed_through.values().sum();
        // Notifies are reported, not applied (H7); a long session must not keep them.
        d.log.notifies.clear();
        self.state = Some(d.into_state());
        let pose = self.skeleton.pose_from_locals(locals).map_err(|e| e.to_string())?;
        self.last_pose = Some(pose.clone());
        Ok(pose)
    }

    /// The mesh's world placement: the component's, then the actor's. `None` when it is not finite.
    pub fn placement(&self) -> Option<Affine> {
        crate::frame::component_to_world(&self.def.component_placement, &self.actor)
    }

    /// The palette into `out`: each bone's skin matrix in model space, in the engine's form.
    pub fn palette_into(&self, pose: &Pose, out: &mut Vec<Mat4>) {
        out.clear();
        out.extend(
            skin_matrices(&self.skeleton, pose)
                .iter()
                .map(Affine::to_engine),
        );
    }
}

/// An actor placement from a world actor's `Location` (uu) and `Rotation`; `None` for a non-finite location.
pub fn world_placement(location: [f32; 3], rotation: Rotator) -> Option<Placement> {
    location.iter().all(|c| c.is_finite()).then(|| Placement::new(location, rotation, 1.0, [1.0; 3]))
}

/// An actor placement from a location (uu) and a yaw in degrees (the `--pawn` form). The yaw is rounded to the
/// nearest rotator unit; `None` for a non-finite input.
pub fn actor_placement(location: [f32; 3], yaw_degrees: f64) -> Option<Placement> {
    if !(location.iter().all(|c| c.is_finite()) && yaw_degrees.is_finite()) {
        return None;
    }
    let units = ow_core::num::round_half_even(yaw_degrees.rem_euclid(360.0) * 65536.0 / 360.0);
    let yaw = ow_core::num::trunc_i64_wrap_i32(units);
    Some(Placement::new(
        location,
        Rotator::new(0, yaw, 0),
        1.0,
        [1.0; 3],
    ))
}

/// Lane V3-LIGHTENV hook: the bind-pose box of `mesh`'s vertices (model space); `None` for no finite vertex.
fn bind_box(mesh: &SkeletalMesh) -> Option<([f32; 3], [f32; 3])> {
    let mut lo = [f32::INFINITY; 3];
    let mut hi = [f32::NEG_INFINITY; 3];
    for v in mesh.vertices.iter().filter(|v| v.position.iter().all(|c| c.is_finite())) {
        for i in 0..3 {
            lo[i] = lo[i].min(v.position[i]);
            hi[i] = hi[i].max(v.position[i]);
        }
    }
    (lo[0] <= hi[0]).then_some((lo, hi))
}

/// One pawn of the layer and its GPU meshes (the body, then each drawn attachment).
struct Slot {
    pawn: Pawn,
    body: Option<SkinnedMesh>,
    extras: Vec<SkinnedMesh>,
}

/// The pawns in the play window: loaded pawns, their GPU meshes, and the shared clock.
pub struct PawnLayer {
    pawns: Vec<Slot>,
    palette: Vec<Mat4>,
    sim_time: Duration,
    drawn_at: Duration,
    carry: f64,
    /// Lane V2-PAWNS: the decoded diffuse textures, until [`PawnLayer::attach`] uploads them.
    textures: look::TextureCache,
    /// Lane V2-PAWNS: pawns that were not loaded, with the reason (for the report).
    pub not_drawn: Vec<String>,
    /// Lane V3-LIGHTENV hook: the pawns' light environments (`crate::lighting::environment`), and each body mesh's
    /// bind-pose box (model space), read once.
    pub env: crate::lighting::environment::EnvLayer,
    env_boxes: Vec<Option<([f32; 3], [f32; 3])>>,
    /// Lane R7-ENEMY hook: the capture enemy's death move, played after each clock reset (`enemy::play_capture_death`).
    pub capture_death: Option<crate::world::damage::DeathMove>,
}

impl PawnLayer {
    pub fn new(pawns: Vec<Pawn>) -> PawnLayer {
        PawnLayer {
            pawns: pawns.into_iter().map(|pawn| Slot { pawn, body: None, extras: Vec::new() }).collect(),
            palette: Vec::new(),
            sim_time: Duration::ZERO,
            drawn_at: Duration::ZERO,
            carry: 0.0,
            textures: look::TextureCache::default(),
            not_drawn: Vec::new(),
            env: Default::default(),     // Lane V3-LIGHTENV hook
            env_boxes: Vec::new(),       // Lane V3-LIGHTENV hook
            capture_death: None,         // Lane R7-ENEMY hook
        }
    }

    pub fn len(&self) -> usize {
        self.pawns.len()
    }

    pub fn is_empty(&self) -> bool {
        self.pawns.is_empty()
    }

    /// Lane V2-PAWNS: picks each section's look ([`look::choose`]) from the scene's materials and the library, and
    /// decodes the textures through `decode` (the scene's texture source). Call before the store moves away.
    pub fn choose_looks(
        &mut self,
        scene: &crate::scene::Scene,
        library: &crate::material::MaterialLibrary,
        decode: &mut dyn FnMut(&str) -> Result<ow_assets::texture::TextureAsset, String>,
    ) {
        for slot in &mut self.pawns {
            let p = &mut slot.pawn;
            let list = section_list(&p.mesh, &p.materials);
            p.sections = look::choose(&list, scene, library, p.kind.color, &mut self.textures, decode);
            for extra in &mut p.extras {
                let list = extra.sections_only.clone().unwrap_or_else(|| section_list(&extra.mesh, &extra.materials));
                extra.sections = look::choose(&list, scene, library, p.kind.color, &mut self.textures, decode);
                // BL2_MMO fork (decision 2026-12-14-06): a slot's colours from another material.
                for (section, (material, _, _)) in extra.sections.iter_mut().zip(&list) {
                    let from = material.as_ref().and_then(|m| {
                        extra.materials.iter().position(|x| x.as_ref() == Some(m)).and_then(|i| extra.colours_from.get(i).cloned().flatten())
                    });
                    if let Some(from) = from {
                        crate::anim::materials::recolour(&mut section.character, &from, library);
                    }
                }
            }
        }
    }

    /// Uploads every mesh and texture (the textures' CPU copies are dropped after).
    pub fn attach(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
    ) -> Result<(), String> {
        let max = device.limits().max_texture_dimension_2d;
        let views: Vec<Option<wgpu::TextureView>> = self
            .textures
            .decoded
            .iter()
            .enumerate()
            .map(|(index, t)| {
                let chain = crate::render::mip_chain(t, max);
                if chain.is_empty() {
                    return None;
                }
                let levels: Vec<(u32, u32, &[u8])> =
                    chain.iter().map(|&i| (t.mips[i].width, t.mips[i].height, t.mips[i].rgba.as_slice())).collect();
                // Lane V1-CHARMAT hook: normal maps upload linear.
                let srgb = crate::colour::space_of(t).is_srgb() && !self.textures.force_linear.contains(&index);
                Some(crate::render::upload_rgba(device, queue, &levels, srgb).create_view(&Default::default()))
            })
            .collect();
        let gpu_mesh = |mesh: &SkeletalMesh, normals: &[[f32; 3]], tangents: &[[f32; 4]], sections: &[look::SectionChoice], flat: [f32; 3]| {
            let mut gpu = SkinnedMesh::new(device, format, mesh, normals)?;
            gpu.set_tangents(queue, tangents)?; // Lane V1-CHARMAT hook
            if sections.is_empty() {
                // No looks chosen (no scene to read them from): the flat colour, as before lane V2-PAWNS.
                gpu.set_color(flat);
                return Ok::<_, String>(gpu);
            }
            gpu.set_color([1.0; 3]);
            let looks: Vec<super::gpu::SectionLook<'_>> = sections
                .iter()
                .filter(|c| c.outcome != look::Outcome::Blended && c.index_count > 0)
                .map(|c| super::gpu::SectionLook {
                    first_index: c.first_index,
                    index_count: c.index_count,
                    texture: c.texture.and_then(|i| views.get(i)).and_then(Option::as_ref),
                    // A texture that decoded but did not upload: the flat colour, as an untextured section.
                    tint: match c.texture {
                        Some(i) if !views.get(i).is_some_and(Option::is_some) => flat,
                        _ => c.tint,
                    },
                    clip: c.clip,
                    // Lane V1-SPEC hook.
                    specular: c.specular,
                    specular_texture: c.specular_texture.and_then(|i| views.get(i)).and_then(Option::as_ref),
                    unlit: c.unlit, // decision 2026-12-13-03
                    // Lane V1-CHARMAT hook.
                    character: Some(crate::anim::materials::char_look(&c.character, &views)),
                })
                .collect();
            gpu.set_sections(device, &looks)?;
            Ok(gpu)
        };
        for slot in &mut self.pawns {
            let p = &slot.pawn;
            slot.body = Some(gpu_mesh(&p.mesh, &p.normals, &p.tangents, &p.sections, p.kind.color)?);
            slot.extras = p
                .extras
                .iter()
                .map(|e| gpu_mesh(&e.mesh, &e.normals, &e.tangents, &e.sections, p.kind.color))
                .collect::<Result<_, _>>()?;
        }
        self.textures.decoded.clear();
        Ok(())
    }

    /// Lane V1-CHARMAT hook: every section of every pawn (body, then attachments), with its owner and material path,
    /// for `crate::anim::materials::census_lines`; and the summed tangent check.
    pub fn charmat_sections(&self) -> (Vec<(String, Option<String>, &look::SectionChoice)>, crate::anim::materials::TangentCheck) {
        let mut out = Vec::new();
        let mut check = crate::anim::materials::TangentCheck::default();
        for slot in &self.pawns {
            let p = &slot.pawn;
            let owner = p.def.archetype.rsplit('.').next().unwrap_or(&p.def.archetype).to_string();
            check.add(&p.tangent_check);
            for (s, c) in p.mesh.sections.iter().zip(&p.sections) {
                out.push((owner.clone(), p.materials.get(s.material).cloned().flatten(), c));
            }
            for e in &p.extras {
                check.add(&e.tangent_check);
                for (s, c) in e.mesh.sections.iter().zip(&e.sections) {
                    out.push((format!("{owner}+{}", e.name.rsplit('.').next().unwrap_or(&e.name)), e.materials.get(s.material).cloned().flatten(), c));
                }
            }
        }
        (out, check)
    }

    /// Lane V1-CHARMAT hook: each pawn's archetype and placed actor path.
    pub fn identities(&self) -> Vec<(String, Option<String>)> {
        self.pawns.iter().map(|s| (s.pawn.def.archetype.clone(), s.pawn.world_path.clone())).collect()
    }

    /// Lane V1-CHARMAT hook: the pawns whose world path or archetype ends in `name` (any pawn for `*`), by index.
    pub fn pawn_indices(&self, name: &str) -> Vec<usize> {
        self.pawns
            .iter()
            .enumerate()
            .filter(|(_, s)| {
                name == "*"
                    || s.pawn.world_path.as_deref().is_some_and(|w| w.ends_with(name))
                    || s.pawn.def.archetype.ends_with(name)
            })
            .map(|(i, _)| i)
            .collect()
    }

    /// Lane R5-PHASELOCK hook: asks the world pawn `world_path` to play `play` on node `node` (empty: its tree's first
    /// special-move node) at its next pose. `Err` when the pawn, its tree, the node or the clip is missing.
    pub fn play_world(&mut self, world_path: &str, node: &str, play: crate::anim::tree::Play) -> Result<String, String> {
        let slot = self.pawns.iter_mut().find(|s| s.pawn.world_path.as_deref() == Some(world_path)).ok_or("the pawn is not drawn")?;
        let pawn = &mut slot.pawn;
        let tree = pawn.tree.as_ref().ok_or("the pawn has no AnimTree (bind pose)")?;
        pawn.clips.find(&play.clip).ok_or_else(|| format!("its AnimSets hold no {}", play.clip))?;
        let node = if node.is_empty() {
            tree.nodes
                .values()
                .find(|n| matches!(n.kind, crate::anim::tree::data::Kind::SpecialMove))
                .map(|n| if n.name.is_empty() { n.path.rsplit('.').next().unwrap_or(&n.path).to_string() } else { n.name.clone() })
                .ok_or("its AnimTree has no special-move node")?
        } else {
            node.to_string()
        };
        pawn.pending.push((node.clone(), play));
        Ok(node)
    }

    /// Lane R13-LOOT: the world asked simple anim `clip` of actor `world_path`: every pawn drawn for it (its label,
    /// and `label#k` for its other components) is posed by that clip from now ([`Pawn::advance_steps`]). The number
    /// of pawns that hold the clip.
    pub fn play_simple(&mut self, world_path: &str, clip: &str) -> usize {
        let mut n = 0;
        for slot in &mut self.pawns {
            let pawn = &mut slot.pawn;
            let Some(w) = pawn.world_path.as_deref() else { continue };
            let ours = w == world_path || w.strip_prefix(world_path).is_some_and(|rest| rest.starts_with('#'));
            if ours && let Some((_, info)) = pawn.clips.find(clip) {
                // The clip's reach, for the report: how far its first and last frames move any bone (uu).
                let reach = (|| {
                    let len = pawn.clips.clip_seconds(clip)? / f64::from(info.rate_scale.max(1e-3));
                    let a = pawn.skeleton.sample(&info.clip, 0.0, crate::anim::pose::Wrap::Clamp).ok()?;
                    let b = pawn.skeleton.sample(&info.clip, len, crate::anim::pose::Wrap::Clamp).ok()?;
                    // The largest turn of a bone's local rotation (degrees) and move of its position (uu).
                    let turn = a
                        .locals
                        .iter()
                        .zip(&b.locals)
                        .map(|(x, y)| {
                            let dot = (0..4).map(|k| x.rotation[k] * y.rotation[k]).sum::<f64>().abs().min(1.0);
                            2.0 * dot.acos().to_degrees()
                        })
                        .reduce(f64::max)?;
                    let n = pawn.skeleton.bone_count();
                    let moved = (0..n)
                        .filter_map(|i| Some((a.bone_position(i)?, b.bone_position(i)?)))
                        .map(|(p, q)| ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2)).sqrt())
                        .reduce(f64::max)?;
                    Some((turn, moved))
                })();
                println!(
                    "population simple anim {clip} on {w}: {} frames, {:.2} s, first to last frame: largest bone turn {:.1} deg, largest bone move {:.1} uu",
                    info.clip.frame_count,
                    pawn.clips.clip_seconds(clip).unwrap_or(0.0),
                    reach.map_or(-1.0, |r| r.0),
                    reach.map_or(-1.0, |r| r.1)
                );
                pawn.simple = Some((clip.to_string(), 0.0));
                pawn.last_pose = None;
                n += 1;
            }
        }
        n
    }

    /// Lane R5-PHASELOCK hook: the length of clip `clip` in the world pawn `world_path`'s AnimSets, seconds.
    pub fn clip_seconds_world(&self, world_path: &str, clip: &str) -> Option<f64> {
        self.pawns.iter().find(|s| s.pawn.world_path.as_deref() == Some(world_path))?.pawn.clips.clip_seconds(clip)
    }

    /// Lane V1-CHARMAT hook: the pawn whose actor location is nearest `at`, within `radius` uu.
    pub fn nearest(&self, at: [f32; 3], radius: f32) -> Option<usize> {
        let mut best: Option<(usize, f32)> = None;
        for (i, s) in self.pawns.iter().enumerate() {
            let l = s.pawn.actor.location;
            let d = (l[0] - at[0]) * (l[0] - at[0]) + (l[1] - at[1]) * (l[1] - at[1]) + (l[2] - at[2]) * (l[2] - at[2]);
            if d <= radius * radius && best.is_none_or(|(_, b)| d < b) {
                best = Some((i, d));
            }
        }
        best.map(|(i, _)| i)
    }

    /// Lane V1-CHARMAT hook: sets pawn `index`'s status-effect override on its body and attachments
    /// (`crate::anim::materials::StatusLook`; the default clears it).
    pub fn set_status(&mut self, index: usize, status: crate::anim::materials::StatusLook) {
        if let Some(slot) = self.pawns.get_mut(index) {
            for gpu in slot.body.iter_mut().chain(slot.extras.iter_mut()) {
                gpu.set_status(status);
            }
        }
    }

    /// Lane V2-PAWNS: the clock and every pose back to the start (the capture starts each view at 0).
    pub fn reset_clock(&mut self) {
        self.sim_time = Duration::ZERO;
        self.drawn_at = Duration::ZERO;
        self.carry = 0.0;
        for slot in &mut self.pawns {
            slot.pawn.state = None;
            slot.pawn.last_pose = None; // BL2_MMO fork: the cached pose goes with the state
        }
        self.env.reset(); // Lane V3-LIGHTENV hook
    }

    pub fn snapshot(&mut self, sim_time: Duration) {
        self.sim_time = sim_time;
    }

    /// Places each pawn the loaded world placed at its actor's transform in `actors` (matched by object path; a pawn
    /// whose actor is gone, or whose location is not finite, keeps its last placement). Lane H-WORLD.
    pub fn place_world(&mut self, actors: &[crate::world::PawnActor]) {
        for slot in &mut self.pawns {
            let pawn = &mut slot.pawn;
            let Some(path) = &pawn.world_path else { continue };
            let actor = actors.iter().find(|a| &a.path == path);
            if let Some(placement) = actor.and_then(|a| world_placement(a.location, a.rotation)) {
                pawn.actor = placement;
            }
            // Decision 2026-12-13-02: hidden while the actor is.
            if let Some(a) = actor {
                pawn.hidden = a.hidden;
            }
            // Decision 2026-12-13-01: the Matinee's pose request (a gone actor keeps none).
            let matinee = actor.and_then(|a| a.matinee_anim.clone());
            if pawn.matinee.is_some() && matinee.is_none() {
                // Back to the tree from its own state (the pose cache would hold the Matinee's last pose).
                pawn.last_pose = None;
            }
            if let Some(m) = &matinee
                && pawn.matinee.as_ref().is_none_or(|old| old.clip != m.clip)
                && pawn.clips.find(&m.clip).is_none()
            {
                eprintln!("ow-host: Matinee anim {} on {path}: its AnimSets hold no such clip; the tree poses it", m.clip);
            }
            pawn.matinee = matinee;
        }
    }

    /// Advances every pose, skins each pawn and writes its view; call before the scene pass begins, then
    /// [`PawnLayer::draw`] inside it.
    pub fn prepare(
        &mut self,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        view_proj: &Mat4,
        lighting: &Lighting,
    ) -> Result<(), String> {
        self.prepare_lit(queue, encoder, view_proj, lighting, None)
    }

    /// Lane V3-LIGHTENV hook: [`PawnLayer::prepare`], each pawn lit by its own light environment built from
    /// `lights` at clock `t` (`crate::lighting::environment`); `None` draws the camera list as before.
    pub fn prepare_lit(
        &mut self,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        view_proj: &Mat4,
        lighting: &Lighting,
        lights: Option<(&crate::lighting::dynamic::DynamicLights, f64)>,
    ) -> Result<(), String> {
        let candidates = lights.map(|(l, t)| l.pawn_candidates(t)).unwrap_or_default();
        if self.env_boxes.len() != self.pawns.len() {
            self.env_boxes = self.pawns.iter().map(|s| bind_box(&s.pawn.mesh)).collect();
        }
        let delta = self.sim_time.saturating_sub(self.drawn_at).as_secs_f64();
        self.drawn_at = self.sim_time;
        let step = crate::play::step_seconds();
        let steps = whole_steps(&mut self.carry, delta, step);
        for (index, slot) in self.pawns.iter_mut().enumerate() {
            let pawn = &mut slot.pawn;
            let pose = {
                let _p = crate::profile::scope("pawns: advance pose"); // BL2_MMO fork: profiler
                pawn.advance_steps(steps, step)?
            };
            let placement = pawn.placement().ok_or("a pawn's placement is not finite")?;
            {
                let _p = crate::profile::scope("pawns: palette"); // BL2_MMO fork: profiler
                pawn.palette_into(&pose, &mut self.palette);
            }
            let gpu = slot.body.as_ref().ok_or("the pawns are not attached")?;
            gpu.skin(queue, encoder, &self.palette, &placement.to_engine())?;
            let _p = crate::profile::scope("pawns: light environment and extras"); // BL2_MMO fork: profiler
            // Lane V3-LIGHTENV hook: the pawn's environment at its bounds (the attachments share it).
            let env = match (lights, self.env_boxes.get(index).copied().flatten()) {
                (Some((l, t)), Some((lo, hi))) => crate::lighting::environment::Bounds::of_box(lo, hi, &placement.to_engine())
                    .map(|b| *self.env.update(index, l, &candidates, pawn.def.light_environment.as_ref().ok(), b, t)),
                _ => None,
            };
            gpu.set_view_env(queue, view_proj, lighting, env.as_ref());
            for (extra, gpu) in pawn.extras.iter().zip(&slot.extras) {
                let Some(at) = crate::frame::component_to_world(&extra.component_placement, &pawn.actor) else {
                    continue;
                };
                self.palette.clear();
                // Lane R7-POLISH: a follower takes the body's pose.
                let skins = match (&extra.follow, &extra.rigid) {
                    (Some(map), _) => follower_skin(&extra.skeleton, map, &pose),
                    // BL2_MMO fork (decision 2026-12-14-07): fixed to a body bone.
                    (None, Some((bone, relative))) => match pose.model.get(*bone) {
                        Some(b) => {
                            let to_body = relative.then(b);
                            skin_matrices(&extra.skeleton, &extra.skeleton.bind_pose()).iter().map(|s| s.then(&to_body)).collect()
                        }
                        None => skin_matrices(&extra.skeleton, &extra.skeleton.bind_pose()),
                    },
                    (None, None) => skin_matrices(&extra.skeleton, &extra.skeleton.bind_pose()),
                };
                self.palette.extend(skins.iter().map(Affine::to_engine));
                gpu.skin(queue, encoder, &self.palette, &at.to_engine())?;
                gpu.set_view_env(queue, view_proj, lighting, env.as_ref()); // Lane V3-LIGHTENV hook
            }
        }
        Ok(())
    }

    /// Lane V3-LIGHTENV hook: traces each pawn's visibility to its composited lights against `world` ahead, at the
    /// pawns' current placements and the lights at clock `t` (`crate::lighting::environment::EnvLayer::precompute`);
    /// returns the rays traced.
    pub fn precompute_environment(
        &mut self,
        lights: &crate::lighting::dynamic::DynamicLights,
        t: f64,
        world: &crate::movement::CollisionWorld,
    ) -> usize {
        let candidates = lights.pawn_candidates(t);
        let mut rays = 0;
        for (index, slot) in self.pawns.iter().enumerate() {
            let p = &slot.pawn;
            let (Some((lo, hi)), Some(at)) = (bind_box(&p.mesh), p.placement()) else { continue };
            let Some(b) = crate::lighting::environment::Bounds::of_box(lo, hi, &at.to_engine()) else { continue };
            rays += self.env.precompute(index, lights, &candidates, p.def.light_environment.as_ref().ok(), b, world);
        }
        rays
    }

    /// Lane V3-LIGHTENV hook: one line per pawn's light environment settings (or why it has none), prefix-free.
    pub fn environment_settings(&self) -> Vec<String> {
        let mut out = Vec::new();
        let (mut with, mut without) = (0usize, 0usize);
        for slot in &self.pawns {
            let p = &slot.pawn;
            let name = p.world_path.as_deref().unwrap_or(p.kind.name);
            match &p.def.light_environment {
                Ok(s) => {
                    with += 1;
                    out.push(format!("light environment {name} ({}): {}", p.def.archetype, s.line()));
                }
                Err(e) => {
                    without += 1;
                    out.push(format!("light environment {name} ({}): none: {e}", p.def.archetype));
                }
            }
        }
        out.push(format!("light environments: {with} pawns with one, {without} without"));
        out
    }

    /// Lane V3-LIGHTENV hook: the last builds of the pawns' environments, one line per pawn, prefix-free.
    pub fn environment_lines(&self) -> Vec<String> {
        let names: Vec<String> =
            self.pawns.iter().map(|s| s.pawn.world_path.clone().unwrap_or_else(|| s.pawn.kind.name.to_string())).collect();
        self.env.lines(&names)
    }

    /// Lane V3-SHADOWS hook: each pawn's archetype (layer order), for its shadow flags (`crate::lighting::shadows`).
    pub fn archetypes(&self) -> Vec<&str> {
        self.pawns.iter().map(|s| s.pawn.def.archetype.as_str()).collect()
    }

    /// Lane V3-SHADOWS hook: binds the scene's dynamic shadow map on every attached mesh (receiving side).
    pub fn set_shadow_map(&mut self, device: &wgpu::Device, view: &wgpu::TextureView, sampler: &wgpu::Sampler) {
        for slot in &mut self.pawns {
            for gpu in slot.body.iter_mut().chain(slot.extras.iter_mut()) {
                gpu.set_shadow_map(device, view, sampler);
            }
        }
    }

    /// Lane V3-SHADOWS hook: every attached mesh as a shadow caster: its skinned buffers and its bind-pose bounding
    /// sphere through its current placement, widened by `crate::lighting::shadows::PAWN_MARGIN` for the animation.
    pub fn shadow_casters(&self) -> Vec<crate::lighting::shadows::PawnCaster> {
        use crate::lighting::shadows::{PAWN_MARGIN, PawnCaster, world_sphere};
        let bounds = |mesh: &SkeletalMesh| {
            let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
            for v in &mesh.vertices {
                for k in 0..3 {
                    lo[k] = lo[k].min(v.position[k]);
                    hi[k] = hi[k].max(v.position[k]);
                }
            }
            let r = [0, 1, 2].map(|k| (hi[k] - lo[k]) * 0.5);
            ([0, 1, 2].map(|k| (lo[k] + hi[k]) * 0.5), (r[0] * r[0] + r[1] * r[1] + r[2] * r[2]).sqrt() * PAWN_MARGIN)
        };
        let mut out = Vec::new();
        for (index, slot) in self.pawns.iter().enumerate() {
            let p = &slot.pawn;
            if p.hidden {
                continue; // decision 2026-12-13-02
            }
            let mut add = |gpu: &super::gpu::SkinnedMesh, mesh: &SkeletalMesh, at: Option<Affine>| {
                let Some(at) = at else { return };
                if mesh.vertices.is_empty() {
                    return;
                }
                let (centre, radius) = bounds(mesh);
                let (vertices, indices, index_count) = gpu.shadow_buffers();
                out.push(PawnCaster {
                    vertices: vertices.clone(),
                    indices: indices.clone(),
                    index_count,
                    sphere: world_sphere(&at.to_engine(), centre, radius),
                    pawn: index,
                });
            };
            if let Some(gpu) = &slot.body {
                add(gpu, &p.mesh, p.placement());
            }
            for (extra, gpu) in p.extras.iter().zip(&slot.extras) {
                add(gpu, &extra.mesh, crate::frame::component_to_world(&extra.component_placement, &p.actor));
            }
        }
        out
    }

    /// Draws every pawn into the scene pass.
    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        for slot in &self.pawns {
            if slot.pawn.hidden {
                continue; // decision 2026-12-13-02
            }
            if let Some(gpu) = &slot.body {
                gpu.draw_in(pass);
            }
            for gpu in &slot.extras {
                gpu.draw_in(pass);
            }
        }
    }

    /// One line per pawn: what it is, where, and its tree's census.
    pub fn summary(&self) -> Vec<String> {
        self.pawns
            .iter()
            .map(|slot| {
                let p = &slot.pawn;
                let not_yet: Vec<String> = p.census.not_yet.iter().map(|(c, n)| format!("{c} x{n}")).collect();
                format!(
                    "pawn {}: {} ({} bones, {} vertices), tree {} ({} nodes, {} evaluated, NotYet passed to the first \
                     child: {})",
                    p.world_path.as_ref().map_or_else(|| p.kind.name.to_string(), |w| format!("{w} ({})", p.def.archetype)),
                    p.def.mesh,
                    p.skeleton.bone_count(),
                    p.mesh.vertices.len(),
                    p.def.tree,
                    p.census.nodes,
                    p.census.evaluated,
                    if not_yet.is_empty() { "none".to_string() } else { not_yet.join(", ") }
                )
            })
            .collect()
    }

    /// Lane V2-PAWNS: what each pawn draws (pose, sections by outcome, attachments) and the layer's counts.
    pub fn report(&self) -> Vec<String> {
        let mut lines = Vec::new();
        let mut outcomes: DetMap<String, usize> = DetMap::new();
        let (mut posed, mut extras, mut skipped) = (0usize, 0usize, 0usize);
        for slot in &self.pawns {
            let p = &slot.pawn;
            let mut own: DetMap<String, usize> = DetMap::new();
            for c in p.sections.iter().chain(p.extras.iter().flat_map(|e| e.sections.iter())) {
                *own.entry(c.outcome.label()).or_insert(0) += 1;
                *outcomes.entry(c.outcome.label()).or_insert(0) += 1;
            }
            posed += usize::from(p.tree.is_some());
            extras += p.extras.len();
            skipped += p.extras_skipped.len();
            let own: Vec<String> = own.iter().map(|(k, n)| format!("{n} {k}")).collect();
            lines.push(format!(
                "pawn drawn {} ({}): mesh {} LOD 0, {} sections [{}]; {}; components looked through: {}; attachments \
                 drawn {}{}",
                p.world_path.as_deref().unwrap_or(p.kind.name),
                p.def.archetype,
                p.def.mesh,
                p.mesh.sections.len(),
                own.join(", "),
                p.posed_by,
                short_classes(&p.def.component_classes),
                if p.extras.is_empty() {
                    "none".to_string()
                } else {
                    p.extras.iter().map(|e| e.name.as_str()).collect::<Vec<_>>().join(", ")
                },
                if p.extras_skipped.is_empty() {
                    String::new()
                } else {
                    format!("; not drawn: {}", p.extras_skipped.join("; "))
                }
            ));
        }
        for why in &self.not_drawn {
            lines.push(format!("pawn not drawn {why}"));
        }
        // Lane V2-ANIMSEQ: the clip libraries, summed over the pawns.
        let mut clips = super::package_clips::ClipCensus::default();
        for slot in &self.pawns {
            clips.add(&slot.pawn.clip_census);
        }
        lines.push(format!("pawn clips (summed over the pawns' libraries): {}", clips.line()));
        let outcomes: Vec<String> = outcomes.iter().map(|(k, n)| format!("{n} {k}")).collect();
        lines.push(format!(
            "pawns: {} drawn, {} not drawn; {} animated by their AnimTree, {} in the bind pose; sections: {}; \
             attachments: {} drawn, {} not drawn; textures: {} decoded, {} failed",
            self.pawns.len(),
            self.not_drawn.len(),
            posed,
            self.pawns.len() - posed,
            if outcomes.is_empty() { "none".to_string() } else { outcomes.join(", ") },
            extras,
            skipped,
            self.textures.decoded_count(),
            self.textures.failed
        ));
        lines
    }
}

#[cfg(test)]
mod tests;

/// BL2_MMO fork (decision 2026-12-13-01): the `GroupAnimSets` of the Matinee groups in `package` (a map file): the
/// sets a Matinee adds to the actors of its groups for the scene (public UE3's `InterpGroup.GroupAnimSets`; BL2's
/// use is not read, UNVERIFIED), as object paths with each set's `TrackBoneNames`. Read once per map file.
pub fn matinee_group_sets(defs: &mut DefStore, space: &mut ObjectSpace, package: &str) -> Vec<(String, Vec<String>)> {
    let Ok(name) = ow_core::PackageName::parse(package) else { return Vec::new() };
    let Ok(Some(id)) = defs.packages().loaded_named(&name) else { return Vec::new() };
    let groups: Vec<i32> = {
        let pkg = defs.packages().get(id);
        pkg.exports
            .iter()
            .enumerate()
            .filter(|(_, e)| e.class != 0 && pkg.path_of(e.class).is_ok_and(|c| c.rsplit('.').next().is_some_and(|c| c.starts_with("InterpGroup"))))
            .filter_map(|(i, _)| i32::try_from(i + 1).ok())
            .collect()
    };
    let mut out: Vec<(String, Vec<String>)> = Vec::new();
    for index in groups {
        let Ok(group) = defs.handle_of_ref(space, id, index) else { continue };
        if defs.ensure_loaded(space, group).is_err() {
            continue;
        }
        let Some(Value::Array(sets)) = read(space, group, "GroupAnimSets") else { continue };
        for set in sets.iter() {
            let Value::Object(Some(set)) = set else { continue };
            let set = *set;
            if defs.ensure_loaded(space, set).is_err() {
                continue;
            }
            let Some(path) = path_of(defs, space, set) else { continue };
            if out.iter().any(|(p, _)| *p == path) {
                continue;
            }
            let bones = match read(space, set, "TrackBoneNames") {
                Some(Value::Array(a)) => a
                    .iter()
                    .filter_map(|v| match v {
                        Value::Name(n) => Some(space.names.text(*n).into_owned()),
                        _ => None,
                    })
                    .collect(),
                _ => Vec::new(),
            };
            out.push((path, bones));
        }
    }
    out
}

impl Pawn {
    /// BL2_MMO fork (decision 2026-12-13-01): adds to this pawn's clips each Matinee group set that tracks at least
    /// three quarters of its skeleton's bones, at least half of whose tracks are bones of that skeleton (a host test for "made for this character": a set may track extra bones,
    /// such as props, which stay unbound; the game binds a group's sets to the group's actor, which the drawer does
    /// not know at load). The lines say what was added.
    pub fn add_matinee_sets(&mut self, defs: &mut DefStore, space: &mut ObjectSpace, sets: &[(String, Vec<String>)]) -> Vec<String> {
        let mut lines = Vec::new();
        let who = self.world_path.clone().unwrap_or_default();
        for (path, bones) in sets {
            let covered = self.skeleton.names.iter().filter(|n| bones.iter().any(|b| b.eq_ignore_ascii_case(n))).count();
            if self.skeleton.names.is_empty() || covered * 4 < self.skeleton.names.len() * 3 || covered * 2 < bones.len() {
                continue;
            }
            match super::package_clips::package_library(defs, space, &self.mesh, &[path.as_str()], &[]) {
                Ok((lib, census)) => {
                    self.clips.append(lib);
                    lines.push(format!("pawn {who}: Matinee anim set {path} added ({})", census.line()));
                }
                Err(e) => lines.push(format!("pawn {who}: Matinee anim set {path} not added: {e}")),
            }
        }
        lines
    }
}
